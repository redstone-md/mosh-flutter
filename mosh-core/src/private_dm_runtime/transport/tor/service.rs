//! arti as the transport's network: the client, its onion services and the
//! bootstrap that brings it onto the Tor network.

use std::sync::Arc;
use std::time::Duration;

use arti_client::config::onion_service::OnionServiceConfigBuilder;
use arti_client::TorClient;
use futures::future::BoxFuture;
use futures::StreamExt as _;
use tor_cell::relaycell::msg::{Connected, End, EndReason};
use tor_hsservice::{handle_rend_requests, HsNickname, StreamRequest};
use tor_proto::stream::IncomingStreamRequest;
use tor_rtcompat::tokio::TokioRustlsRuntime;

use super::keys::Keys;
use super::network::{go_online, Connection, Hosted, Hosting, Network, PORT};
use super::{Shared, TorDirs, TorPhase, TorStatus};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};

type Client = TorClient<TokioRustlsRuntime>;

/// A start that has not reached the Tor network by then is reported as
/// failed. arti keeps trying, and a later success clears the failure.
const START_DEADLINE: Duration = Duration::from_secs(120);
const BOOTSTRAP_RETRY: Duration = Duration::from_secs(15);

struct Arti(Arc<Client>);

impl Network for Arti {
    fn connect(&self, host: String, port: u16) -> BoxFuture<'static, Result<Connection, String>> {
        let client = Arc::clone(&self.0);
        Box::pin(async move {
            match client.connect((host, port)).await {
                Ok(stream) => Ok(Box::new(stream) as Connection),
                Err(error) => Err(error.to_string()),
            }
        })
    }

    fn host(&self, name: &HsNickname) -> Result<Hosted, String> {
        let config = OnionServiceConfigBuilder::default()
            .nickname(name.clone())
            .build()
            .map_err(|error| error.to_string())?;
        let (service, requests) = self
            .0
            .launch_onion_service(config)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "onion service disabled".to_string())?;
        Ok(Hosted {
            service: Box::new(service),
            incoming: handle_rend_requests(requests)
                .filter_map(accept_on_port)
                .boxed(),
        })
    }
}

/// Takes a stream to our port and turns away any other.
async fn accept_on_port(request: StreamRequest) -> Option<Connection> {
    let ours = matches!(
        request.request(),
        IncomingStreamRequest::Begin(begin) if begin.port().get() == PORT
    );
    if !ours {
        let _ = request.reject(End::new_with_reason(EndReason::DONE)).await;
        return None;
    }
    let stream = request.accept(Connected::new_empty()).await.ok()?;
    Some(Box::new(stream))
}

/// The engine's launch: arti and the services, on the engine's runtime.
pub(super) fn start(shared: Arc<Shared>, dirs: TorDirs, handle: &tokio::runtime::Handle) {
    handle.spawn(run(shared, dirs, handle.clone()));
}

/// Starts the client and the services, then bootstraps until it succeeds.
async fn run(shared: Arc<Shared>, dirs: TorDirs, handle: tokio::runtime::Handle) {
    let (client, dm) = match launch(&shared, &dirs, handle) {
        Ok(launched) => launched,
        Err(reason) => {
            dlog::write(LogLevel::Error, kinds::CONNECT, "tor", &reason);
            shared.set_status(TorStatus::failed(reason));
            return;
        }
    };
    let watchdog = Arc::downgrade(&shared);
    tokio::spawn(async move {
        tokio::time::sleep(START_DEADLINE).await;
        if let Some(shared) = watchdog.upgrade() {
            if shared.status().phase == TorPhase::Starting {
                shared.set_status(TorStatus::failed(format!(
                    "no Tor network after {}s",
                    START_DEADLINE.as_secs()
                )));
            }
        }
    });
    while let Err(error) = client.bootstrap().await {
        dlog::write_repeating(
            LogLevel::Warn,
            kinds::CONNECT,
            "tor",
            &format!("bootstrap failed: {error}"),
        );
        tokio::time::sleep(BOOTSTRAP_RETRY).await;
    }
    shared.set_status(TorStatus::of(TorPhase::Running));
    // The service stops when its last handle drops; this task lives as long
    // as the runtime does.
    let _dm = dm;
    std::future::pending::<()>().await;
}

/// The client, online with the DM service.
fn launch(
    shared: &Arc<Shared>,
    dirs: &TorDirs,
    handle: tokio::runtime::Handle,
) -> Result<(Arc<Client>, Hosting), String> {
    // arti leaves the TLS provider to the app and panics without one; a
    // provider installed earlier is just as good.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let keys = Keys::open(dirs)?;
    let client = TorClient::with_runtime(TokioRustlsRuntime::from(handle))
        .config(keys.config().clone())
        .create_unbootstrapped()
        .map_err(|error| error.to_string())?;
    let dm = go_online(shared, Arc::new(Arti(Arc::clone(&client))))?;
    Ok((client, dm))
}
