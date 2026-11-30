use super::{
    helper::{Exit, Helper},
    wall_ms, Captured, Health,
};
// The owner can kill and reap a blocked driver without blocking audio.
use super::super::{
    library::{artifact, i420_size},
    types::Device,
};
use crate::diagnostics_log::{self as dlog, kinds, LogLevel};
use std::{
    io::{BufRead, BufReader, Read},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    sync::{Arc, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Output {
    ready: Option<Instant>,
    frame: Option<Arc<Captured>>,
    done: bool,
    error: Option<String>,
}

pub(crate) struct Capture {
    helper: Helper,
    stdin: Option<ChildStdin>,
    output: Arc<Mutex<Output>>,
    started: Instant,
    stderr: Option<JoinHandle<Vec<u8>>>,
    failure: Option<String>,
}

impl Capture {
    pub fn start(id: Option<&str>) -> Result<Self, String> {
        let mut command = helper()?;
        command.arg("--capture");
        if let Some(id) = id {
            command.arg(id);
        }
        let mut child = command
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| error.to_string())?;
        let stdout = child.stdout.take().ok_or("missing camera output")?;
        let stderr = child.stderr.take().ok_or("missing camera diagnostics")?;
        let stdin = child.stdin.take();
        let stderr = Some(std::thread::spawn(move || read_stderr(stderr)));
        let output = Arc::new(Mutex::new(Output::default()));
        let sink = output.clone();
        std::thread::spawn(move || {
            let result = read_capture(BufReader::new(stdout), &sink);
            let mut output = sink.lock().unwrap_or_else(|error| error.into_inner());
            output.error = result.err();
            output.done = true;
        });
        Ok(Self {
            helper: Helper::new(child),
            stdin,
            output,
            started: Instant::now(),
            stderr,
            failure: None,
        })
    }

    pub fn health(&mut self) -> Health {
        let status = self.helper.try_wait();
        let output = self
            .output
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        self.failure = if output.done {
            Some(format!(
                "output ended: {}",
                output.error.as_deref().unwrap_or("EOF")
            ))
        } else if let Ok(Some(exit)) = &status {
            Some(format!("helper exited: {exit}"))
        } else if let Err(error) = status {
            Some(format!("waiting for helper: {error}"))
        } else if output.ready.map_or_else(
            || self.started.elapsed() > Duration::from_secs(65),
            |ready| {
                output
                    .frame
                    .as_ref()
                    .map_or(ready, |frame| frame.received)
                    .elapsed()
                    > Duration::from_secs(4)
            },
        ) {
            Some(
                if output.ready.is_some() {
                    "no camera frames for 4 seconds"
                } else {
                    "camera startup exceeded 65 seconds"
                }
                .to_string(),
            )
        } else {
            None
        };
        if self.failure.is_some() {
            Health::Failed
        } else {
            Health::Live
        }
    }

    pub fn frame(&self, after: u64) -> Option<Arc<Captured>> {
        self.output
            .lock()
            .ok()?
            .frame
            .as_ref()
            .filter(|frame| frame.sequence > after)
            .cloned()
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let stopped = self.helper.stop();
        let status = stopped.exit.map_or_else(
            |error| format!("unknown ({error})"),
            |exit| exit.to_string(),
        );
        let stderr = self
            .stderr
            .take()
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default();
        let level = if self.failure.is_some() {
            LogLevel::Warn
        } else {
            LogLevel::Info
        };
        let message = format!(
            "camera capture stopped: reason={}; exit={status}; terminated_by_owner={}; stderr={}",
            self.failure.as_deref().unwrap_or("camera disabled"),
            stopped.killed,
            String::from_utf8_lossy(&stderr).trim(),
        );
        dlog::write(level, kinds::CALL, "", &message);
    }
}

// Drain continuously so a verbose native driver cannot block capture. Keep
// only its last 8 KiB; stdout contains frames and never enters the field log.
fn read_stderr(mut reader: impl Read) -> Vec<u8> {
    let mut tail = Vec::new();
    let mut chunk = [0; 1024];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(count) => {
                tail.extend_from_slice(&chunk[..count]);
                if tail.len() > 8192 {
                    tail.drain(..tail.len() - 8192);
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    tail
}

fn read_capture(mut reader: impl BufRead, output: &Mutex<Output>) -> Result<(), String> {
    let mut initial = Vec::new();
    Read::by_ref(&mut reader)
        .take(8193)
        .read_until(b'\n', &mut initial)
        .map_err(|e| e.to_string())?;
    if initial.len() > 8192 || initial.last() != Some(&b'\n') {
        return Err("invalid camera readiness".into());
    }
    let ready: serde_json::Value = serde_json::from_slice(&initial).map_err(|e| e.to_string())?;
    if ready["ready"] != true {
        return Err("camera is not ready".into());
    }
    output.lock().map_err(|_| "camera state poisoned")?.ready = Some(Instant::now());
    let mut sequence = 0u64;
    loop {
        let mut header = [0; HEADER_LENGTH];
        reader.read_exact(&mut header).map_err(|e| e.to_string())?;
        let (width, height, length, timestamp) =
            header_fields(&header).ok_or("invalid camera frame")?;
        let mut planes = vec![0; length];
        reader.read_exact(&mut planes).map_err(|e| e.to_string())?;
        sequence = sequence.saturating_add(1);
        output.lock().map_err(|_| "camera state poisoned")?.frame = Some(Arc::new(Captured {
            sequence,
            width,
            height,
            planes,
            received: Instant::now(),
            source_age_ms: wall_ms().saturating_sub(timestamp).min(u32::MAX as u64) as u32,
        }));
    }
}

/// A frame header of the helper's protocol, version 2: `MCP2`, the pixel
/// format's FourCC, then big-endian width, height and payload length (u32
/// each) and the capture time in Unix milliseconds (u64).
const HEADER_LENGTH: usize = 28;

/// Width, height, payload length and capture time of a packed I420 frame the
/// engine takes; none for any other version, format or size.
fn header_fields(header: &[u8; HEADER_LENGTH]) -> Option<(u32, u32, usize, u64)> {
    if &header[..8] != b"MCP2I420" {
        return None;
    }
    let field = |at: usize| header[at..at + 4].try_into().map(u32::from_be_bytes).ok();
    let (width, height, length) = (field(8)?, field(12)?, field(16)? as usize);
    if i420_size(width, height) != Some(length) {
        return None;
    }
    Some((
        width,
        height,
        length,
        u64::from_be_bytes(header[20..].try_into().ok()?),
    ))
}

fn helper() -> Result<Command, String> {
    let name = if cfg!(target_os = "windows") {
        "mosh-camera-capture.exe"
    } else {
        "mosh-camera-capture"
    };
    Ok(helper_command(artifact("MOSH_CAMERA_CAPTURE", name)?))
}

fn helper_command(executable: std::path::PathBuf) -> Command {
    let mut command = Command::new(executable);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Both enumeration and capture are background console executables.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

pub(crate) struct Query {
    helper: Helper,
    stdout: Option<ChildStdout>,
    started: Instant,
}
impl Query {
    pub fn start() -> Result<Self, String> {
        Self::spawn(helper()?.arg("--list"))
    }
    fn spawn(command: &mut Command) -> Result<Self, String> {
        let mut child = command
            .stdin(Stdio::null())
            .spawn()
            .map_err(|error| error.to_string())?;
        Ok(Self {
            stdout: child.stdout.take(),
            helper: Helper::new(child),
            started: Instant::now(),
        })
    }
    pub fn poll(&mut self) -> Option<Result<Vec<Device>, String>> {
        let finished = match self.helper.try_wait() {
            Ok(status) => status,
            Err(error) => return Some(Err(format!("camera enumeration wait: {error}"))),
        };
        if finished.is_none() && self.started.elapsed() < Duration::from_secs(3) {
            return None;
        }
        let Some(exit) = finished else {
            return Some(Err("camera enumeration timed out".into()));
        };
        // A status collected elsewhere is unknown; the JSON on stdout decides.
        if let Exit::Status(status) = exit {
            if !status.success() {
                return Some(Err(format!("camera enumeration exited: {status}")));
            }
        }
        let Some(stdout) = self.stdout.take() else {
            return Some(Err("missing camera enumeration output".into()));
        };
        Some(read_devices(stdout))
    }
}
impl Drop for Query {
    fn drop(&mut self) {
        let _ = self.helper.stop();
    }
}

fn read_devices(reader: impl Read) -> Result<Vec<Device>, String> {
    let mut bytes = Vec::new();
    reader
        .take(65_537)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() > 65_536 {
        return Err("camera enumeration output too large".into());
    }
    let devices: Vec<Device> = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    Ok(devices
        .into_iter()
        .filter(|device| {
            !device.id.is_empty() && device.id.len() <= 4096 && device.name.len() <= 512
        })
        .take(32)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn camera_helpers_have_no_console_window() {
        // Use a console executable to observe the actual process-creation flags.
        let script = r#"
Add-Type -Name CameraConsole -Namespace Mosh -MemberDefinition '[DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();'
[Mosh.CameraConsole]::GetConsoleWindow().ToInt64()
"#;
        let output = helper_command("powershell.exe".into())
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "0");
    }
    #[cfg(unix)]
    #[test]
    fn enumeration_reaped_by_another_waiter_still_returns_devices() {
        // dart:io's exit-code handler collects any child while a Dart `Process` runs.
        let mut command = helper_command("sh".into());
        command.args(["-c", r#"printf '[{"id":"usb","name":"USB 2.0 Camera"}]'"#]);
        let mut query = Query::spawn(&mut command).unwrap();
        super::super::helper::reap_elsewhere(query.helper.id());
        let devices = query.poll().unwrap().unwrap();
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].name, "USB 2.0 Camera");
    }
    fn header(magic: &[u8; 8], width: u32, height: u32, length: u32) -> [u8; HEADER_LENGTH] {
        let mut header = [0; HEADER_LENGTH];
        header[..8].copy_from_slice(magic);
        for (at, field) in [(8, width), (12, height), (16, length)] {
            header[at..at + 4].copy_from_slice(&field.to_be_bytes());
        }
        header[20..].copy_from_slice(&1234u64.to_be_bytes());
        header
    }

    #[test]
    fn a_frame_header_is_taken_only_as_packed_i420_of_its_declared_size() {
        // 1280x720 I420 is 1.38 MB: a luma plane and two quarter-size chroma planes.
        let i420 = b"MCP2I420";
        assert_eq!(
            header_fields(&header(i420, 1280, 720, 1_382_400)),
            Some((1280, 720, 1_382_400, 1234))
        );
        for (magic, width, height, length) in [
            (b"MCP1I420", 1280, 720, 1_382_400),
            (b"MCP2NV12", 1280, 720, 1_382_400),
            (i420, 1280, 720, 1280 * 720 * 4),
            (i420, 1281, 720, 1_382_400),
            (i420, u32::MAX, 720, 1_382_400),
            (i420, 3840, 2160, 3840 * 2160 * 3 / 2),
            (i420, 0, 0, 0),
        ] {
            assert!(
                header_fields(&header(magic, width, height, length)).is_none(),
                "{width}x{height} in {length} bytes"
            );
        }
    }
}
