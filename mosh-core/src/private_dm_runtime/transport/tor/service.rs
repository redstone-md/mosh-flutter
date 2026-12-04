//! Starting arti and hosting this installation's onion services: its DM
//! service and every contact route it hosts.

use std::sync::{Arc, Weak};
use std::time::Duration;

use arti_client::config::onion_service::OnionServiceConfigBuilder;
use arti_client::{DataStream, TorClient};
use futures::{Stream, StreamExt as _};
use tor_cell::relaycell::msg::{Connected, End, EndReason};
use tor_hsservice::{handle_rend_requests, HsNickname, RendRequest, RunningOnionService};
use tor_proto::stream::IncomingStreamRequest;
use tor_rtcompat::tokio::TokioRustlsRuntime;

use super::framing::read_frame;
use super::keys::{nickname, Keys, DM_SERVICE};
use super::{lock, routes, Shared, TorDirs, TorPhase, TorStatus};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};

pub(super) type Client = TorClient<TokioRustlsRuntime>;

/// The virtual port Mosh listens on behind its onion addresses.
pub(super) const PORT: u16 = 443;
/// A start that has not reached the Tor network by then is reported as
/// failed. arti keeps trying, and a later success clears the failure.
const START_DEADLINE: Duration = Duration::from_secs(120);
const BOOTSTRAP_RETRY: Duration = Duration::from_secs(15);

/// The engine's launch: arti and the services, on the engine's runtime.
pub(super) fn start(shared: Arc<Shared>, dirs: TorDirs, handle: &tokio::runtime::Handle) {
    handle.spawn(run(shared, dirs, handle.clone()));
}

/// Starts the client and the services, then bootstraps until it succeeds.
async fn run(shared: Arc<Shared>, dirs: TorDirs, handle: tokio::runtime::Handle) {
    let service = match launch(&shared, &dirs, handle) {
        Ok(service) => service,
        Err(reason) => {
            dlog::write(LogLevel::Error, kinds::CONNECT, "tor", &reason);
            shared.set_status(TorStatus::failed(reason));
            return;
        }
    };
    for room in shared.routes.hosted() {
        routes::launch_host(&shared, &room);
    }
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
    let Some(client) = shared.client() else {
        return;
    };
    while let Err(error) = client.bootstrap().await {
        dlog::write(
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
    let _service = service;
    std::future::pending::<()>().await;
}

/// The client, the DM service and its accept loop.
fn launch(
    shared: &Arc<Shared>,
    dirs: &TorDirs,
    handle: tokio::runtime::Handle,
) -> Result<Arc<RunningOnionService>, String> {
    // arti leaves the TLS provider to the app and panics without one; a
    // provider installed earlier is just as good.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let keys = Keys::open(dirs)?;
    let client = TorClient::with_runtime(TokioRustlsRuntime::from(handle))
        .config(keys.config().clone())
        .create_unbootstrapped()
        .map_err(|error| error.to_string())?;
    let client = Arc::new(client);
    *lock(&shared.client) = Some(Arc::clone(&client));
    let (service, requests) = launch_service(&client, &nickname(DM_SERVICE)?)?;
    tokio::spawn(accept(Arc::downgrade(shared), requests));
    Ok(service)
}

/// Launches the onion service whose key is kept under `name`.
pub(super) fn launch_service(
    client: &Client,
    name: &HsNickname,
) -> Result<(Arc<RunningOnionService>, impl Stream<Item = RendRequest>), String> {
    let config = OnionServiceConfigBuilder::default()
        .nickname(name.clone())
        .build()
        .map_err(|error| error.to_string())?;
    client
        .launch_onion_service(config)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "onion service disabled".to_string())
}

/// Takes every stream to our port and files the frames it carries.
async fn accept(shared: Weak<Shared>, requests: impl Stream<Item = RendRequest>) {
    let mut streams = Box::pin(handle_rend_requests(requests));
    while let Some(request) = streams.next().await {
        let ours = matches!(
            request.request(),
            IncomingStreamRequest::Begin(begin) if begin.port().get() == PORT
        );
        if !ours {
            let _ = request.reject(End::new_with_reason(EndReason::DONE)).await;
            continue;
        }
        if let Ok(stream) = request.accept(Connected::new_empty()).await {
            tokio::spawn(receive(shared.clone(), stream));
        }
    }
}

async fn receive(shared: Weak<Shared>, mut stream: DataStream) {
    while let Ok(Some(frame)) = read_frame(&mut stream).await {
        let Some(shared) = shared.upgrade() else {
            return;
        };
        shared.file(&frame);
    }
}
