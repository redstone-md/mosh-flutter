//! The once-a-second call line that detailed diagnostics add: what carries
//! the call, what each sender lane holds and drops, and how video fares on
//! both ends. Kept compact, since it repeats for the whole call.
use super::packets::{Carrier, Lanes};
use crate::private_dm_runtime::transport::PeerTransport;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Detail {
    /// When the last line was written, with the encoder's bytes then.
    written: Option<(Instant, u64)>,
}

impl Detail {
    /// The call's measurements once a second while `detailed`; `None` off
    /// it and between seconds.
    pub fn line(
        &mut self,
        carrier: Carrier,
        route: PeerTransport,
        engine: &Value,
        sender: Lanes,
        now: Instant,
        detailed: bool,
    ) -> Option<String> {
        if !detailed {
            self.written = None;
            return None;
        }
        if self
            .written
            .is_some_and(|(at, _)| now.saturating_duration_since(at) < EVERY)
        {
            return None;
        }
        let encoder = &engine["encoder"];
        let bytes = encoder["bytes_sent"].as_u64().unwrap_or(0);
        let bps = self.written.map(|(at, before)| {
            let seconds = now.saturating_duration_since(at).as_secs_f64();
            (bytes.saturating_sub(before) as f64 * 8.0 / seconds).round() as u64
        });
        self.written = Some((now, bytes));
        let video = &engine["video"];
        let audio = &engine["audio"];
        let metrics = json!({
            "carrier": format!("{carrier:?}"), "route": format!("{route:?}"),
            "ice": engine["connection"], "sender": sender,
            "video_in": {"received": video["received"], "decoded": video["decoded"],
                "dropped": video["dropped"], "keyframes": video["keyframes"],
                "freezes": video["freezes"], "pli": video["pli"], "fir": video["fir"],
                "nack": video["nack"], "fps": video["fps"]},
            "video_out": {"bps": bps, "target_bps": encoder["target_bps"],
                "fps": encoder["fps"], "encoded": encoder["encoded"], "sent": encoder["sent"],
                "keyframes": encoder["keyframes"], "pli": encoder["pli"], "fir": encoder["fir"],
                "nack": encoder["nack"], "limit": encoder["quality_limitation"]},
            "audio_in": {"packets": audio["packets_received"], "lost": audio["packets_lost"],
                "concealed_percent": audio["concealed_percent"]},
        });
        Some(format!("call metrics {metrics}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_call::sender_lanes::Cause;

    #[test]
    fn detailed_metrics_are_written_once_a_second_only_while_on() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let engine = |bytes: u64| {
            json!({"connection": "Connected", "encoder": {"bytes_sent": bytes, "pli": 2},
                "video": {"received": 40, "decoded": 31, "pli": 3}})
        };
        let mut sender = Lanes::default();
        sender.count(false, Cause::Aged);
        sender.count(true, Cause::TooLarge);
        let mut detail = Detail::default();
        let mut line = |bytes: u64, ms: u64, detailed: bool| {
            let (carrier, route) = (Carrier::Onion, PeerTransport::None);
            detail.line(carrier, route, &engine(bytes), sender, at(ms), detailed)
        };

        assert!(line(0, 0, false).is_none(), "off writes nothing");
        let first = line(1_000, 0, true).expect("on writes at once");
        assert!(first.contains(r#""carrier":"Onion""#), "{first}");
        assert!(
            first.contains(r#""video":{"aged":1,"full":0,"queued":0,"refused":0,"too_large":0}"#),
            "{first}"
        );
        assert!(
            first.contains(r#""audio":{"aged":0,"full":0,"queued":0,"refused":0,"too_large":1}"#),
            "{first}"
        );
        assert!(
            first.contains(r#""received":40"#) && first.contains(r#""pli":3"#),
            "{first}"
        );
        assert!(line(1_500, 500, true).is_none(), "once a second");
        let second = line(13_000, 1_000, true).expect("the next second");
        assert!(second.contains(r#""bps":96000"#), "{second}");
        assert!(line(14_000, 2_000, false).is_none(), "off again");
    }
}
