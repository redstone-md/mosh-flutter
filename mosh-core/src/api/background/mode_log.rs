//! The field log's line for each execution mode change: always written, so
//! a background stall reads against what the node was allowed to do.

use super::BackgroundMode as Mode;
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};

/// What the mode was chosen from.
pub(super) struct Reasons {
    pub calls: u32,
    pub transfers: u32,
    pub interactive: bool,
    pub waiting: bool,
}

/// Writes the move from `previous` to `now`, or the refusal of `wanted`.
/// Reconciling retries a refused move, so refusals fold their repeats.
pub(super) fn applied(
    previous: Option<Mode>,
    now: Option<Mode>,
    wanted: Mode,
    result: &Result<(), String>,
    reasons: &Reasons,
) {
    match line(previous, now, wanted, result, reasons) {
        Some((LogLevel::Warn, line)) => {
            dlog::write_repeating(LogLevel::Warn, kinds::BACKGROUND, "mode", &line)
        }
        Some((level, line)) => dlog::write(level, kinds::BACKGROUND, "mode", &line),
        None => {}
    }
}

fn line(
    previous: Option<Mode>,
    now: Option<Mode>,
    wanted: Mode,
    result: &Result<(), String>,
    reasons: &Reasons,
) -> Option<(LogLevel, String)> {
    if let Err(error) = result {
        let line = format!("{} refused: {error}", named(Some(wanted)));
        return Some((LogLevel::Warn, line));
    }
    (now != previous).then(|| {
        let line = format!(
            "{} -> {} (calls {}, transfers {}, interactive {}, waiting {})",
            named(previous),
            named(now),
            reasons.calls,
            reasons.transfers,
            reasons.interactive,
            reasons.waiting,
        );
        (LogLevel::Info, line)
    })
}

fn named(mode: Option<Mode>) -> String {
    mode.map_or("none".into(), |mode| format!("{mode:?}").to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDLE: Reasons = Reasons {
        calls: 0,
        transfers: 0,
        interactive: false,
        waiting: true,
    };

    #[test]
    fn a_change_names_both_modes_and_why() {
        let line = line(
            Some(Mode::Active),
            Some(Mode::Waiting),
            Mode::Waiting,
            &Ok(()),
            &IDLE,
        );
        assert_eq!(
            line.map(|(_, line)| line).as_deref(),
            Some("active -> waiting (calls 0, transfers 0, interactive false, waiting true)")
        );
    }

    #[test]
    fn an_unchanged_mode_writes_nothing_and_a_refusal_warns() {
        let same = line(
            Some(Mode::Waiting),
            Some(Mode::Waiting),
            Mode::Waiting,
            &Ok(()),
            &IDLE,
        );
        assert!(same.is_none());

        let refused = Err("transport busy".to_owned());
        let (level, line) = line(
            Some(Mode::Waiting),
            Some(Mode::Waiting),
            Mode::Active,
            &refused,
            &IDLE,
        )
        .unwrap();
        assert_eq!(level, LogLevel::Warn);
        assert_eq!(line, "active refused: transport busy");
    }
}
