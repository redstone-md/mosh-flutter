//! The Tor bridges the user gave: unlisted relays that Tor is entered
//! through where the network blocks the listed ones.
//!
//! A bridge line is what bridges.torproject.org hands out, with or without
//! its leading `Bridge`. Lines are kept as a plain JSON file beside arti's
//! state: they are read before the encrypted store opens, and with any
//! line saved Tor is never entered without a bridge.

use std::path::Path;

use arti_client::config::pt::TransportConfigBuilder;
use arti_client::config::{BridgeConfigBuilder, TorClientConfig, TorClientConfigBuilder};
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;

use super::obfuscation::{self, Gate, Transport, SETTINGS_LIMIT};
use super::{TorDirs, TorDmTransport};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use crate::json_setting;

const FILE_NAME: &str = "bridges.json";

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    lines: Vec<String>,
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// The bridge lines in `pasted`, one per line of text. Refuses the whole
/// text at the first line that is no bridge or needs a transport that is
/// not built in, naming the line by its number.
pub fn checked(pasted: &str) -> Result<Vec<String>, String> {
    let lines = pasted
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    lines
        .enumerate()
        .map(|(index, line)| {
            bridge(line)
                .map(|_| line.to_string())
                .map_err(|reason| format!("line {}: {reason}", index + 1))
        })
        .collect()
}

/// A bridge and the transport it is reached through; none is a bridge
/// that speaks plain Tor.
fn bridge(line: &str) -> Result<(BridgeConfigBuilder, Option<Transport>), String> {
    let mut bridge: BridgeConfigBuilder = line.parse().map_err(text)?;
    bridge.build().map_err(text)?;
    let transport = match bridge.get_transport() {
        None | Some("") => return Ok((bridge, None)),
        Some(name) => usable(name)?,
    };
    fits(&mut bridge)?;
    Ok((bridge, Some(transport)))
}

fn usable(name: &str) -> Result<Transport, String> {
    match Transport::named(name) {
        Some(transport) if transport.available() => Ok(transport),
        Some(_) => Err(format!("{name} bridges are not part of this build")),
        None => Err(format!("{name} bridges are not supported")),
    }
}

/// Whether the settings of `bridge`, with Tor's word, reach its transport:
/// arti hands them over as a SOCKS5 username and password, `key=value;…`
/// with `;` and `\` escaped.
fn fits(bridge: &mut BridgeConfigBuilder) -> Result<(), String> {
    let encoded = |text: &String| text.len() + text.matches([';', '\\']).count();
    let settings = bridge.settings().iter();
    let length: usize = settings
        .map(|(key, value)| encoded(key) + encoded(value) + 2)
        .sum();
    if length + Gate::LENGTH > SETTINGS_LIMIT {
        return Err("the bridge's settings are too long".to_string());
    }
    Ok(())
}

fn dir(dirs: &TorDirs) -> &Path {
    dirs.state.parent().unwrap_or(&dirs.state)
}

/// The saved lines. A file that cannot be read is an error, not "no
/// bridges": Tor must not be entered openly because a file was damaged.
fn load(dirs: &TorDirs) -> Result<Vec<String>, String> {
    json_setting::read::<Stored>(dir(dirs), FILE_NAME)
        .map(|stored| stored.unwrap_or_default().lines)
        .map_err(|error| format!("the saved bridges cannot be read: {error}"))
}

/// arti's config for `dirs`: through the saved bridges when there are any,
/// with the transports they need listening on `handle`'s runtime.
pub(super) fn config(dirs: &TorDirs, handle: &Handle) -> Result<TorClientConfig, String> {
    let lines = load(dirs)?;
    let mut builder = TorClientConfigBuilder::from_directories(&dirs.state, &dirs.cache);
    if !lines.is_empty() {
        let gate = Gate::new();
        through(&mut builder, &lines, handle, &gate)?;
        let note = format!("entering through {} bridge(s)", lines.len());
        dlog::write(LogLevel::Info, kinds::CONNECT, "tor", &note);
    }
    builder.build().map_err(text)
}

fn through(
    builder: &mut TorClientConfigBuilder,
    lines: &[String],
    handle: &Handle,
    gate: &Gate,
) -> Result<(), String> {
    let mut transports = Vec::new();
    for line in lines {
        let (mut bridge, transport) = bridge(line)?;
        if transport.is_some() {
            let (key, word) = gate.setting();
            bridge.push_setting(key, word);
        }
        builder.bridges().bridges().push(bridge);
        transports.extend(transport.filter(|needed| !transports.contains(needed)));
    }
    for (transport, port) in obfuscation::listen(handle, &transports, gate)? {
        let mut config = TransportConfigBuilder::default();
        config
            .protocols(vec![transport.name().parse().map_err(text)?])
            .proxy_addr(port);
        builder.bridges().transports().push(config);
    }
    Ok(())
}

/// The names of the transports a bridge line may use in this build.
pub fn transports() -> Vec<String> {
    let usable = Transport::ALL.into_iter().filter(|known| known.available());
    usable
        .map(|transport| transport.name().to_string())
        .collect()
}

impl TorDmTransport {
    /// The bridges Tor is entered through; none means the open network.
    pub fn bridges(&self) -> Result<Vec<String>, String> {
        load(&self.dirs)
    }

    /// Replaces the bridges with the lines in `pasted` (empty: none) and
    /// restarts a running Tor, so the change holds from now on.
    pub fn set_bridges(&self, pasted: &str) -> Result<Vec<String>, String> {
        let lines = checked(pasted)?;
        // One save and its restart at a time: of two at once, Tor would
        // otherwise run on the lines of whichever restarted first.
        static SAVING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _saving = SAVING
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        save(&self.dirs, &lines).map_err(text)?;
        self.engine.restart(&self.shared, &self.dirs);
        Ok(lines)
    }
}

/// Writes the lines beside the file and moves them over it, so a start of
/// Tor reads the old lines or the new ones, never half a file.
fn save(dirs: &TorDirs, lines: &[String]) -> std::io::Result<()> {
    let stored = Stored {
        lines: lines.to_vec(),
    };
    let written = format!("{FILE_NAME}.new");
    json_setting::save(dir(dirs), &written, &stored)?;
    std::fs::rename(dir(dirs).join(written), dir(dirs).join(FILE_NAME))
}

#[cfg(test)]
mod tests;
