//! The Moss mesh as detailed diagnostics see it: peer counts every few
//! seconds, written when they change. Counts only, never an address or a
//! key. A thread runs while detailed diagnostics are on and ends with them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;

use super::mesh::{mesh_info, MeshInfo};
use crate::api::shared_runtime::built_shared_node;
use crate::diagnostics_log::{detailed, kinds};

const EVERY: Duration = Duration::from_secs(5);

static RUNNING: AtomicBool = AtomicBool::new(false);

/// What one line says about the mesh.
#[derive(Debug, Default, PartialEq, Serialize)]
struct Peers {
    connected: i32,
    direct: i32,
    relayed: i32,
    known: i32,
    relay_capable: i32,
    relay_sessions: i32,
    relay_routes: i32,
    nat: String,
    supernode: bool,
}

impl From<&MeshInfo> for Peers {
    fn from(info: &MeshInfo) -> Self {
        Self {
            connected: info.peer_count,
            direct: info.direct_peer_count,
            relayed: info.relayed_peer_count,
            known: info.known_peer_count,
            relay_capable: info.relay_capable_peer_count,
            relay_sessions: info.relay_session_count,
            relay_routes: info.relay_route_count,
            nat: info.nat_type.clone(),
            supernode: info.supernode_ready,
        }
    }
}

/// Starts the sampler if detailed diagnostics are on and it is not running.
pub(crate) fn follow() {
    if detailed::enabled() && !RUNNING.swap(true, Ordering::AcqRel) {
        let spawned = std::thread::Builder::new()
            .name("mosh-mesh-log".into())
            .spawn(sample);
        if spawned.is_err() {
            RUNNING.store(false, Ordering::Release);
        }
    }
}

fn sample() {
    let mut last = None;
    let mut capture = detailed::capture();
    loop {
        // A new capture starts with the counts, even unchanged ones.
        if detailed::capture() != capture {
            capture = detailed::capture();
            last = None;
        }
        if !detailed::enabled() {
            RUNNING.store(false, Ordering::Release);
            // Switched back on between the check and the store: carry on.
            if !detailed::enabled() || RUNNING.swap(true, Ordering::AcqRel) {
                return;
            }
        }
        let peers = built_shared_node()
            .and_then(|shared| shared.current())
            .and_then(|node| mesh_info(&node))
            .map(|info| Peers::from(&info));
        if let Some(line) = changed(&mut last, peers) {
            detailed::write_detailed(kinds::NETWORK, "moss", &line);
        }
        std::thread::sleep(EVERY);
    }
}

/// The line for `now` when it differs from the last one written.
fn changed(last: &mut Option<Peers>, now: Option<Peers>) -> Option<String> {
    let now = now?;
    if last.as_ref() == Some(&now) {
        return None;
    }
    let line = format!("mesh {}", serde_json::to_string(&now).ok()?);
    *last = Some(now);
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_written_only_when_the_counts_change_and_names_no_peer() {
        let info = MeshInfo {
            peer_count: 3,
            direct_peer_count: 2,
            relayed_peer_count: 1,
            advertised_addr: "203.0.113.7:4001".into(),
            public_key: "ab".repeat(32),
            ..MeshInfo::default()
        };
        let mut last = None;

        let first = changed(&mut last, Some(Peers::from(&info))).unwrap();
        assert!(
            first.starts_with("mesh {\"connected\":3,\"direct\":2,\"relayed\":1"),
            "{first}"
        );
        assert!(
            !first.contains("203.0.113.7") && !first.contains("abab"),
            "{first}"
        );
        assert_eq!(changed(&mut last, Some(Peers::from(&info))), None);
        assert_eq!(changed(&mut last, None), None, "a node with nothing to say");

        let fewer = MeshInfo {
            peer_count: 2,
            ..info
        };
        assert!(changed(&mut last, Some(Peers::from(&fewer))).is_some());
    }
}
