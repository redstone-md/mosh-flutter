//! A hosted contact route's onion service comes up once, and a launch that
//! failed is tried again, over a network that counts what it is asked for.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use futures::StreamExt as _;
use tor_hsservice::HsNickname;

use super::network::{Connection, Hosted, Network};
use super::{lock, routes, Shared};

const ROOM: &str = "contact-0000";
/// Far above an in-memory launch and the test's 20 ms retry.
const PATIENCE: Duration = Duration::from_secs(10);

/// A network that hosts like arti: a service whose state another launch
/// holds is refused.
struct CountingNetwork {
    launches: AtomicUsize,
    /// How many of the first launches fail.
    failing: usize,
    /// Tells the test a launch began, and holds that launch until told to
    /// go on, as arti's does while it reads the service's state.
    gate: Option<Mutex<(mpsc::Sender<()>, mpsc::Receiver<()>)>>,
}

impl Network for CountingNetwork {
    fn connect(&self, _host: String, _port: u16) -> BoxFuture<'static, Result<Connection, String>> {
        Box::pin(futures::future::pending())
    }

    fn host(&self, _name: &HsNickname) -> Result<Hosted, String> {
        let launch = self.launches.fetch_add(1, Ordering::SeqCst) + 1;
        if launch <= self.failing {
            return Err("already in use: Unable to launch onion service".into());
        }
        if let Some(gate) = &self.gate {
            if launch > 1 {
                return Err("already in use: Unable to launch onion service".into());
            }
            let gate = lock(gate);
            gate.0.send(()).unwrap();
            gate.1.recv_timeout(PATIENCE).unwrap();
        }
        Ok(Hosted {
            service: Box::new(()),
            incoming: futures::stream::pending().boxed(),
        })
    }
}

fn hosting(network: Arc<CountingNetwork>) -> Arc<Shared> {
    let shared = Arc::new(Shared::new());
    shared.routes.host(ROOM, &[format!("{ROOM}-req")]);
    *lock(&shared.network) = Some(network);
    shared
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_time()
        .build()
        .unwrap()
}

// Regression: the engine going online and the runtime hosting the route
// both launched the route's service at a start. The second launch found
// arti's lock taken and wrote "already in use: Unable to launch onion
// service" to the field log on every start.
#[test]
fn two_launches_at_once_bring_the_service_up_once() {
    let (began, begun) = mpsc::channel();
    let (go_on, held) = mpsc::channel();
    let network = Arc::new(CountingNetwork {
        launches: AtomicUsize::new(0),
        failing: 0,
        gate: Some(Mutex::new((began, held))),
    });
    let shared = hosting(Arc::clone(&network));
    let runtime = runtime();

    let first = runtime.spawn(routes::keep_hosted(
        Arc::downgrade(&shared),
        ROOM.to_string(),
    ));
    begun
        .recv_timeout(PATIENCE)
        .expect("the first launch began");
    let second = runtime.spawn(routes::keep_hosted(
        Arc::downgrade(&shared),
        ROOM.to_string(),
    ));
    runtime.block_on(second).unwrap();
    assert_eq!(network.launches.load(Ordering::SeqCst), 1);

    go_on.send(()).unwrap();
    runtime.block_on(first).unwrap();
    assert!(shared.routes.serves(ROOM));
    assert_eq!(network.launches.load(Ordering::SeqCst), 1);
}

// Regression: a launch that failed was only logged, so the contact address
// stayed unreachable until Tor started again.
#[test]
fn a_launch_that_failed_is_tried_again_until_the_service_runs() {
    let network = Arc::new(CountingNetwork {
        launches: AtomicUsize::new(0),
        failing: 2,
        gate: None,
    });
    let shared = hosting(Arc::clone(&network));
    let runtime = runtime();

    runtime.block_on(routes::keep_hosted(
        Arc::downgrade(&shared),
        ROOM.to_string(),
    ));

    assert!(shared.routes.serves(ROOM));
    assert_eq!(network.launches.load(Ordering::SeqCst), 3);
}

// An engine that stopped during a launch must not leave its dead service
// on the route: the next start would take the route for hosted.
#[test]
fn a_service_launched_for_a_stopped_engine_is_not_kept() {
    let shared = Arc::new(Shared::new());
    shared.routes.host(ROOM, &[format!("{ROOM}-req")]);
    let stale = shared.routes.begin_launch(ROOM).unwrap();
    shared.routes.stopped();

    shared.routes.end_launch(ROOM, stale, Some(Box::new(())));

    assert!(!shared.routes.serves(ROOM));
    assert!(
        shared.routes.begin_launch(ROOM).is_some(),
        "the next start launches"
    );
}

// Regression: a launch still under way when the engine restarted ended the
// restarted engine's claim and left its own dead service on the route.
#[test]
fn a_launch_that_outlived_a_restart_leaves_the_new_launch_its_claim() {
    let shared = Arc::new(Shared::new());
    shared.routes.host(ROOM, &[format!("{ROOM}-req")]);
    let stale = shared.routes.begin_launch(ROOM).unwrap();
    shared.routes.stopped();
    let current = shared.routes.begin_launch(ROOM).unwrap();

    shared.routes.end_launch(ROOM, stale, Some(Box::new(())));
    assert!(!shared.routes.serves(ROOM), "the dead service is dropped");
    assert!(
        shared.routes.begin_launch(ROOM).is_none(),
        "the new launch still holds the route"
    );

    shared.routes.end_launch(ROOM, current, Some(Box::new(())));
    assert!(shared.routes.serves(ROOM));
}
