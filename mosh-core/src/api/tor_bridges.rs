//! Tor bridges: where the network blocks Tor, it is entered through
//! unlisted relays the user got from bridges.torproject.org. obfs4 and
//! webtunnel bridges are built in. Off until a line is saved.

use crate::api::shared_runtime::anonymity;

/// The saved bridge lines; none means Tor is entered openly. An error when
/// they were saved but cannot be read: Tor does not start then.
pub fn tor_bridges() -> Result<Vec<String>, String> {
    anonymity().tor.bridges()
}

/// Saves the bridge lines in `pasted`, one per line of text, in place of
/// the saved ones; an empty text goes back to no bridges. A running Tor
/// restarts through them. A line that is no bridge, or needs another
/// transport, refuses the whole text as `line N: reason`. Gives the lines
/// as saved.
pub fn set_tor_bridges(pasted: String) -> Result<Vec<String>, String> {
    anonymity().tor.set_bridges(&pasted)
}

/// The transports a bridge line may use in this build, by the name the
/// line starts with: Snowflake is a library some platforms do not ship yet.
pub fn tor_bridge_transports() -> Vec<String> {
    crate::private_dm_runtime::bridge_transports()
}
