mod api;
mod background_diagnostics;
mod connection;
pub(crate) mod crypto;
mod dm;
mod history_repair;
mod host;
mod observation;
mod protocol;
mod recording;
mod scenario;
mod slow_steps;
pub(crate) mod stdio;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use mosh_core::account_key::set_account_keystore;
use mosh_core::attachment_store::AttachmentStore;
use mosh_core::chat_names::{ChatNameError, ChatNameSnapshot};
use mosh_core::device_link::DeviceLinkRuntime;
use mosh_core::moss_ffi::MossFfiRuntime;
use mosh_core::persistence::Persistence;
use mosh_core::private_dm_runtime::PrivateDmRuntime;
use mosh_core::shared_node::SharedMossNode;
use serde_json::{json, Value};

const OUTPUT_PREFIX: &str = "MOSH_TEST_JSON ";

/// How long a phase or an error may take to show up. The peers are separate
/// processes whose stores sync every commit to disk, and a transition that
/// takes milliseconds on an idle machine took tens of seconds on a runner
/// whose disk stalled (MOSH-103), so the budget sits far above the healthy
/// value; a real stall still fails the run, and with the budget in the message.
pub(super) const OBSERVATION_BUDGET: Duration = Duration::from_secs(90);

pub use scenario::isolated_network_scenario;
#[allow(
    unused_imports,
    reason = "Only the contact scenarios run Tor on the loopback stand-in"
)]
pub use scenario::isolated_network_scenario_over_loopback_tor;

pub struct Peer {
    child: Child,
    stdin: ChildStdin,
    replies: mpsc::Receiver<Value>,
    dir: PathBuf,
    api: bool,
    manual_dm: bool,
    recording: bool,
    network_scope: u64,
    worker: &'static str,
    pub port: u16,
}

impl Peer {
    pub fn new() -> Self {
        Self::new_installation(false, false, "independent_installation_process", false)
    }

    pub fn new_api() -> Self {
        Self::new_installation(true, false, "independent_installation_process", false)
    }

    #[allow(
        dead_code,
        reason = "Shared harness scheduling mode used by the DM admission tests."
    )]
    pub fn new_manual_dm() -> Self {
        Self::new_installation(false, true, "independent_installation_process", false)
    }

    #[allow(
        dead_code,
        reason = "Used by the core's independent legacy migration workers."
    )]
    pub fn new_with_worker(worker: &'static str) -> Self {
        Self::new_installation(false, false, worker, false)
    }

    fn new_installation(api: bool, manual_dm: bool, worker: &'static str, recording: bool) -> Self {
        let dir = std::env::temp_dir().join(format!("mosh-link-flow-{}", rand::random::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("storage-key.bin"), rand::random::<[u8; 32]>()).unwrap();
        let scope = scenario::network_scope();
        Self::start(dir, api, manual_dm, scope, worker, recording)
    }

    fn start(
        dir: PathBuf,
        api: bool,
        manual_dm: bool,
        network_scope: u64,
        worker: &'static str,
        recording: bool,
    ) -> Self {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", worker, "--ignored", "--nocapture"])
            .env("MOSH_LINK_TEST_DIR", &dir)
            .env("MOSH_LINK_TEST_PORT", "0")
            .env("MOSH_LINK_TEST_API", if api { "1" } else { "0" })
            .env("MOSH_DM_MANUAL_SERVICE", if manual_dm { "1" } else { "0" })
            .env("MOSH_TEST_NETWORK_SCOPE", network_scope.to_string())
            // Scenarios run on loopback Moss; none of them may reach the
            // live Tor network (MOSH-177).
            .envs(scenario::tor_env(network_scope))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if recording {
            command.env("MOSH_DEBUG_RECORD_DIR", &dir);
        }
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let replies = read_replies(stdout);
        let mut peer = Self {
            child,
            stdin,
            replies,
            dir,
            api,
            manual_dm,
            recording,
            network_scope,
            worker,
            port: 0,
        };
        peer.ask(json!({"action":"snapshot"}));
        if !api {
            peer.port = peer.ask(json!({"action":"network"}))["listen_port"]
                .as_u64()
                .unwrap()
                .try_into()
                .unwrap();
        }
        peer
    }

    pub fn ask(&mut self, command: Value) -> Value {
        self.ask_until(command, Instant::now() + OBSERVATION_BUDGET)
    }

    /// A command cannot outlive the observation that requested it.
    pub fn ask_until(&mut self, command: Value, deadline: Instant) -> Value {
        assert!(Instant::now() < deadline, "peer command deadline expired");
        writeln!(self.stdin, "{command}").unwrap();
        self.stdin.flush().unwrap();
        let budget = deadline
            .saturating_duration_since(Instant::now())
            .min(OBSERVATION_BUDGET);
        let response = self.replies.recv_timeout(budget).unwrap_or_else(|error| {
            let deadline = Instant::now() + Duration::from_millis(250);
            let status = loop {
                let status = self.child.try_wait();
                if !matches!(status, Ok(None)) || Instant::now() >= deadline {
                    break status;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            panic!(
                "peer {} action {} failed: {error}; budget: {:?}; process status: {:?}",
                self.child.id(),
                command["action"],
                budget,
                status
            )
        });
        assert!(Instant::now() < deadline, "peer command deadline expired");
        response
    }

    pub fn restart(&mut self) {
        self.stop();
        let mut replacement = Self::start(
            self.dir.clone(),
            self.api,
            self.manual_dm,
            self.network_scope,
            self.worker,
            self.recording,
        );
        std::mem::swap(self, &mut replacement);
        // Keep this installation's persistent state; only the killed process is old.
        replacement.dir = PathBuf::new();
    }

    pub fn stop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = writeln!(self.stdin, "{}", json!({"action":"shutdown"}));
            let _ = self.stdin.flush();
            let status = self.child.wait().unwrap();
            if !status.success() {
                eprintln!("peer exited unsuccessfully: {status}");
            }
        }
    }

    #[allow(dead_code)] // Shared helper also compiles in the DM test executable.
    pub fn crash(&mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

fn read_replies(stdout: ChildStdout) -> mpsc::Receiver<Value> {
    let (send, replies) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    eprintln!("peer stdout read failed: {error:?}");
                    break;
                }
            };
            if let Some(json) = line.strip_prefix(OUTPUT_PREFIX) {
                if send.send(serde_json::from_str(json).unwrap()).is_err() {
                    break;
                }
            } else if !line.is_empty() {
                eprintln!("peer: {line}");
            }
        }
    });
    replies
}

impl Drop for Peer {
    fn drop(&mut self) {
        self.stop();
        if !self.dir.as_os_str().is_empty() {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

pub fn peer_process() {
    peer_process_with(|_, _, _| None);
}

pub fn peer_process_with(extra: fn(&Persistence, &str, &Value) -> Option<Value>) {
    stdio::isolate_from_moss();
    let dir = PathBuf::from(std::env::var("MOSH_LINK_TEST_DIR").unwrap());
    if std::env::var("MOSH_LINK_TEST_API").as_deref() == Ok("1") {
        return api::run(dir);
    }
    mosh_core::api::private_dm::set_app_data_dir(dir.to_string_lossy().into_owned()).unwrap();
    let port = std::env::var("MOSH_LINK_TEST_PORT")
        .unwrap()
        .parse()
        .unwrap();
    let key = std::fs::read(dir.join("storage-key.bin"))
        .unwrap()
        .try_into()
        .unwrap();
    let store = Arc::new(Persistence::open_with_dek(&dir.join("history.redb"), key).unwrap());
    set_account_keystore(store.clone());
    let moss = Arc::new(MossFfiRuntime::load_default().unwrap());
    let shared = SharedMossNode::new(moss);
    let node = shared.acquire(port, None).unwrap();
    let runtime = Arc::new(Mutex::new(
        DeviceLinkRuntime::open(shared.clone(), store.clone()).unwrap(),
    ));
    let dm = dm_runtime(shared, store.clone(), dir);
    let service = runtime.clone();
    std::thread::spawn(move || loop {
        let _ = slow_steps::step("link service", || service.lock().unwrap().service());
        std::thread::sleep(Duration::from_millis(100));
    });
    let own_store = store.clone();
    let installation = Installation {
        runtime,
        node,
        dm,
        store,
    };
    serve(|action, command| {
        extra(&own_store, action, command).unwrap_or_else(|| installation.answer(action, command))
    });
}

/// Answers the parent's commands until it asks the worker to shut down.
/// Every answer is a step of the peer and is timed as one, the commands a
/// worker adds for its scenario included.
fn serve(answer: impl Fn(&str, &Value) -> Value) {
    slow_steps::watch();
    for line in std::io::stdin().lock().lines() {
        let command: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let action = command["action"].as_str().unwrap();
        if action == "shutdown" {
            break;
        }
        let response = slow_steps::step(&format!("command {action}"), || answer(action, &command));
        println!("{OUTPUT_PREFIX}{response}");
        std::io::stdout().flush().unwrap();
    }
}

/// A line on the process's own stderr. `eprintln!` would hand it to the test
/// harness, which shows a test's output only when the test fails.
fn say(line: std::fmt::Arguments) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

fn dm_runtime(
    shared: Arc<SharedMossNode>,
    store: Arc<Persistence>,
    dir: PathBuf,
) -> Arc<Mutex<PrivateDmRuntime>> {
    let attachments = Arc::new(AttachmentStore::new(dir.clone()).unwrap());
    let mut dm = PrivateDmRuntime::from_shared_node(shared, attachments, Some(store));
    dm.rehydrate();
    let dm = Arc::new(Mutex::new(dm));
    let dm_service = dm.clone();
    if std::env::var("MOSH_DM_MANUAL_SERVICE").as_deref() != Ok("1") {
        std::thread::spawn(move || loop {
            slow_steps::step("DM service", || dm_service.lock().unwrap().service());
            std::thread::sleep(Duration::from_millis(100));
        });
    }
    dm
}

/// The runtimes of one installation, which its worker process answers commands with.
struct Installation {
    runtime: Arc<Mutex<DeviceLinkRuntime>>,
    node: Arc<mosh_core::moss_ffi::MossNode>,
    dm: Arc<Mutex<PrivateDmRuntime>>,
    store: Arc<Persistence>,
}

impl Installation {
    fn answer(&self, action: &str, command: &Value) -> Value {
        let arg = command["argument"].as_str().unwrap_or_default().to_string();
        if action.starts_with("protocol_") {
            return protocol::command(&self.store, &self.node, action, &arg, command);
        }
        if action.starts_with("crypto_") {
            // Each worker inspects only its own encrypted MLS state. The parent
            // receives ciphertext and public metadata, never a private snapshot.
            return crypto::command(&self.store, action, &arg, command);
        }
        if action.starts_with("dm_") {
            return dm::command(&mut self.dm.lock().unwrap(), action, &arg, command);
        }
        let mut rt = self.runtime.lock().unwrap();
        let result = match action {
            "names" => return names(rt.chat_names_snapshot()),
            "name_set" => return names(rt.rename_chat(&arg, command["name"].as_str().unwrap())),
            "name_reset" => return names(rt.reset_chat_name(&arg)),
            "connect" => return connection::command(&self.node, &arg),
            "network" => {
                return serde_json::from_str(&self.node.mesh_info_json().unwrap()).unwrap()
            }
            "snapshot" => rt.snapshot(),
            "qr" => rt.begin_link(),
            "import" => rt.join_link(arg, command["name"].as_str().unwrap_or_default().into()),
            "approve" => rt.approve(arg),
            "cancel" => rt.cancel(),
            "revoke" => rt.revoke(arg),
            _ => panic!("unknown command"),
        };
        match result {
            Ok(snapshot) => serde_json::to_value(snapshot).unwrap(),
            Err(error) => json!({"error":error.kind}),
        }
    }
}

fn names(result: Result<ChatNameSnapshot, ChatNameError>) -> Value {
    match result {
        Ok(snapshot) => serde_json::to_value(snapshot).unwrap(),
        Err(error) => json!({"error":format!("{:?}", error.kind)}),
    }
}
