//! Recording voice notes (D184).
//!
//! `ffmpeg` captures the microphone (`PulseAudio` or `PipeWire`'s pulse
//! interface, or ALSA, on Linux; `AVFoundation` on macOS) and writes raw mono
//! 16-bit little-endian PCM at 16 kHz to its standard output. faro keeps the
//! audio in memory, reports how loud each tenth of a second was for the
//! meter, and on stop has `ffmpeg` turn it into AAC, which is what Signal's
//! own apps send. The file lands in `attachments/` as
//! `recording-<time>.m4a`, `0600`, and waits there staged until it is sent
//! (like pasted images, D93, it is removed once sent and swept at startup).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use faro_core::audio;
use faro_core::paths;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::event::{AppEvent, RecordControl, RecordingEvent};
use super::state::{StagedAttachment, StagedVoice};

/// What the capture programs are asked for.
const SAMPLE_RATE: u32 = 16_000;
/// Bytes of PCM in a tenth of a second.
const WINDOW: usize = (SAMPLE_RATE as usize / 10) * 2;
/// Shorter than this is a slip of the finger, not a voice note.
const MIN_BYTES: usize = (SAMPLE_RATE as usize / 3) * 2;
/// The start of every recorded file's name in `attachments/`.
pub const PREFIX: &str = "recording-";
/// How long encoding may take.
const ENCODE_TIMEOUT: Duration = Duration::from_secs(120);

/// A capture program and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Capture {
    program: String,
    args: Vec<String>,
}

impl Capture {
    fn new(program: &str, args: &[&str]) -> Self {
        Self {
            program: program.to_owned(),
            args: args.iter().map(|&a| a.to_owned()).collect(),
        }
    }
}

/// The ways `ffmpeg` can capture the microphone here, best first.
fn candidates() -> Vec<Capture> {
    let ffmpeg = |input: &[&str]| {
        let mut args = vec!["-hide_banner", "-loglevel", "error"];
        args.extend_from_slice(input);
        args.extend(["-ac", "1", "-ar", "16000", "-f", "s16le", "pipe:1"]);
        Capture::new("ffmpeg", &args)
    };
    if cfg!(target_os = "macos") {
        vec![
            ffmpeg(&["-f", "avfoundation", "-i", ":default"]),
            ffmpeg(&["-f", "avfoundation", "-i", ":0"]),
        ]
    } else {
        vec![
            ffmpeg(&["-f", "pulse", "-i", "default"]),
            ffmpeg(&["-f", "alsa", "-i", "default"]),
        ]
    }
}

enum Control {
    Stop,
}

/// The recording in progress, if any: one at a time. Dropping it or
/// [`Recorder::cancel`] ends the capture program at once (`kill_on_drop`).
#[derive(Default)]
pub struct Recorder {
    task: Option<JoinHandle<()>>,
    controls: Option<mpsc::UnboundedSender<Control>>,
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Recorder {
    pub fn cancel(&mut self) {
        self.controls = None;
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }

    pub fn control(
        &mut self,
        control: RecordControl,
        dir: &Path,
        results: &mpsc::UnboundedSender<AppEvent>,
    ) {
        match control {
            RecordControl::Start { id } => self.start(candidates(), id, dir, results),
            RecordControl::Stop => self.send(Control::Stop),
            RecordControl::Cancel => self.cancel(),
        }
    }

    /// Record as `id` with the first of `captures` that works.
    fn start(
        &mut self,
        captures: Vec<Capture>,
        id: u64,
        dir: &Path,
        results: &mpsc::UnboundedSender<AppEvent>,
    ) {
        self.cancel();
        let (tx, rx) = mpsc::unbounded_channel();
        self.controls = Some(tx);
        let dir = dir.to_owned();
        let results = results.clone();
        self.task = Some(tokio::spawn(async move {
            let say = |event| {
                let _ = results.send(AppEvent::Recording { id, event });
            };
            let event = match record(&captures, &dir, rx, &say).await {
                Ok(Some(staged)) => RecordingEvent::Finished(Ok(staged)),
                Ok(None) => return,
                Err(message) => RecordingEvent::Failed(message),
            };
            say(event);
        }));
    }

    fn send(&self, control: Control) {
        if let Some(controls) = &self.controls {
            let _ = controls.send(control);
        }
    }
}

/// Capture until told to stop, then save. `Ok(None)`: nothing to show.
async fn record(
    captures: &[Capture],
    dir: &Path,
    mut controls: mpsc::UnboundedReceiver<Control>,
    say: &impl Fn(RecordingEvent),
) -> Result<Option<StagedAttachment>, String> {
    let mut last_error = None;
    for capture in captures {
        match capture_with(capture, &mut controls, say).await {
            Ok(Outcome::Audio(pcm)) => return save(&pcm, dir, "ffmpeg").await.map(Some),
            Ok(Outcome::Dropped) => return Ok(None),
            Ok(Outcome::Nothing) => return Err("Nothing was recorded".to_owned()),
            // No ffmpeg: no other way of capturing would help.
            Err(Failure::Missing) => break,
            Err(Failure::Failed(why)) => last_error = Some(why),
        }
    }
    Err(match last_error {
        None => "Recording needs ffmpeg: install it to record voice notes".to_owned(),
        Some(last) => format!("Couldn't record: {last}"),
    })
}

enum Failure {
    /// The program isn't installed.
    Missing,
    /// It ran but gave no audio.
    Failed(String),
}

/// How a capture program's run ended.
enum Outcome {
    /// Told to stop (or it ended) after recording this.
    Audio(Vec<u8>),
    /// Told to stop before any audio came.
    Nothing,
    /// The recorder was dropped.
    Dropped,
}

/// Run one capture program; `Err` when it never produced audio.
async fn capture_with(
    capture: &Capture,
    controls: &mut mpsc::UnboundedReceiver<Control>,
    say: &impl Fn(RecordingEvent),
) -> Result<Outcome, Failure> {
    let mut child = Command::new(&capture.program)
        .args(&capture.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Failure::Missing
            } else {
                Failure::Failed(error.to_string())
            }
        })?;
    let Some(mut stdout) = child.stdout.take() else {
        return Err(Failure::Failed("no output".to_owned()));
    };
    let mut meter = Meter::default();
    let mut buffer = vec![0_u8; 8192];
    let mut started = false;
    loop {
        tokio::select! {
            read = stdout.read(&mut buffer) => {
                let read = read.unwrap_or(0);
                if read == 0 {
                    // It ended: with audio that is a stop, without it a failure.
                    if started {
                        return Ok(Outcome::Audio(meter.finish()));
                    }
                    return Err(Failure::Failed(stderr_of(&mut child).await));
                }
                if !started {
                    started = true;
                    say(RecordingEvent::Started);
                }
                if let Some((elapsed_ms, levels)) = meter.add(buffer.get(..read).unwrap_or(&[])) {
                    say(RecordingEvent::Levels { elapsed_ms, levels });
                }
            }
            control = controls.recv() => match control {
                Some(Control::Stop) => {
                    let _ = child.start_kill();
                    return Ok(if started { Outcome::Audio(meter.finish()) } else { Outcome::Nothing });
                }
                // The reducer let go of us.
                None => return Ok(Outcome::Dropped),
            },
        }
    }
}

/// What a capture program said when it gave up.
async fn stderr_of(child: &mut Child) -> String {
    let mut text = String::new();
    if let Some(stderr) = child.stderr.take() {
        let _ = tokio::time::timeout(
            Duration::from_millis(500),
            stderr.take(4096).read_to_string(&mut text),
        )
        .await;
    }
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(|| "it recorded nothing".to_owned(), str::to_owned)
}

/// Keeps what came in, in whole tenths of a second, and its loudness.
#[derive(Default)]
struct Meter {
    pcm: Vec<u8>,
    pending: Vec<u8>,
}

impl Meter {
    /// Take in `bytes`: the elapsed time and the new bars, once a tenth of a
    /// second or more has gathered.
    fn add(&mut self, bytes: &[u8]) -> Option<(u32, Vec<u8>)> {
        self.pending.extend_from_slice(bytes);
        let mut levels = Vec::new();
        while self.pending.len() >= WINDOW {
            let window: Vec<u8> = self.pending.drain(..WINDOW).collect();
            levels.push(audio::level_s16le(&window));
            self.pcm.extend_from_slice(&window);
        }
        (!levels.is_empty()).then(|| (self.elapsed_ms(), levels))
    }

    fn elapsed_ms(&self) -> u32 {
        u32::try_from(self.pcm.len() / (SAMPLE_RATE as usize / 500)).unwrap_or(u32::MAX)
    }

    /// Everything kept, with the last partial window.
    fn finish(mut self) -> Vec<u8> {
        self.pcm.append(&mut self.pending);
        self.pcm
    }
}

/// Turn the recording into a file in `dir` and describe it for the staged bar.
async fn save(pcm: &[u8], dir: &Path, ffmpeg: &str) -> Result<StagedAttachment, String> {
    if pcm.len() < MIN_BYTES {
        return Err("That was too short to send".to_owned());
    }
    let info = audio::pcm_s16le_info(pcm, SAMPLE_RATE)
        .ok_or_else(|| "Couldn't read the recording".to_owned())?;
    let bytes = encode_aac(pcm, dir, ffmpeg)
        .await
        .ok_or_else(|| "Couldn't encode the recording (is ffmpeg installed?)".to_owned())?;
    let dir = dir.to_owned();
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let (path, name) = tokio::task::spawn_blocking(move || write(&dir, &bytes))
        .await
        .map_err(|error| error.to_string())??;
    Ok(StagedAttachment {
        path,
        name,
        content_type: "audio/aac".to_owned(),
        size,
        width: None,
        height: None,
        voice: Some(StagedVoice {
            duration_secs: info.duration_secs.unwrap_or(0),
            waveform: info.waveform,
        }),
    })
}

/// `pcm` as AAC in an MPEG-4 audio file, or `None` without a usable ffmpeg.
async fn encode_aac(pcm: &[u8], dir: &Path, ffmpeg: &str) -> Option<Vec<u8>> {
    let temp = temp_file(dir).await.ok()?;
    let output = run_ffmpeg(pcm, &temp, ffmpeg).await;
    let bytes = if output {
        read_file(temp.clone()).await
    } else {
        None
    };
    remove(temp).await;
    bytes.filter(|bytes| !bytes.is_empty())
}

async fn run_ffmpeg(pcm: &[u8], output: &Path, ffmpeg: &str) -> bool {
    let child = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "s16le", "-ar", "16000", "-ac", "1", "-i", "pipe:0"])
        .args(["-c:a", "aac", "-b:a", "32k", "-f", "ipod"])
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let Ok(mut child) = child else {
        return false;
    };
    let Some(mut stdin) = child.stdin.take() else {
        return false;
    };
    let pcm = pcm.to_owned();
    let feed = tokio::spawn(async move {
        let result = stdin.write_all(&pcm).await;
        drop(stdin);
        result
    });
    let done = tokio::time::timeout(ENCODE_TIMEOUT, child.wait_with_output()).await;
    let _ = feed.await;
    match done {
        Ok(Ok(output)) if output.status.success() => true,
        Ok(Ok(output)) => {
            tracing::warn!(
                status = %output.status,
                error = %String::from_utf8_lossy(&output.stderr).trim(),
                "ffmpeg couldn't encode the voice note"
            );
            false
        }
        Ok(Err(_)) | Err(_) => false,
    }
}

/// An empty `0600` file for ffmpeg to write in, named so a crash leaves
/// something the startup sweep removes (`paths::sweep_temp_plaintext`).
async fn temp_file(dir: &Path) -> std::io::Result<PathBuf> {
    let dir = dir.to_owned();
    tokio::task::spawn_blocking(move || {
        let path = dir.join(format!(".dec-rec-{}.m4a", uuid::Uuid::new_v4().simple()));
        paths::write_raw_private_atomic(&path, b"")?;
        Ok(path)
    })
    .await
    .map_err(std::io::Error::other)?
}

#[expect(
    clippy::disallowed_methods,
    reason = "runs inside spawn_blocking off the UI thread"
)]
async fn read_file(path: PathBuf) -> Option<Vec<u8>> {
    tokio::task::spawn_blocking(move || std::fs::read(path).ok())
        .await
        .ok()
        .flatten()
}

#[expect(
    clippy::disallowed_methods,
    reason = "runs inside spawn_blocking off the UI thread"
)]
async fn remove(path: PathBuf) {
    let _ = tokio::task::spawn_blocking(move || std::fs::remove_file(path)).await;
}

/// Save `bytes` as `<dir>/recording-<local time>.m4a` (`0600`, and encrypted
/// when a vault is unlocked, D168). The name to send it under.
#[expect(
    clippy::disallowed_methods,
    reason = "runs inside spawn_blocking off the UI thread"
)]
fn write(dir: &Path, bytes: &[u8]) -> Result<(PathBuf, String), String> {
    let stamp = jiff::Zoned::now().strftime("%Y%m%d-%H%M%S").to_string();
    let mut suffix = String::new();
    let mut n = 2;
    while std::fs::symlink_metadata(dir.join(format!("{PREFIX}{stamp}{suffix}.m4a"))).is_ok() {
        suffix = format!("-{n}");
        n += 1;
    }
    let path = dir.join(format!("{PREFIX}{stamp}{suffix}.m4a"));
    paths::write_private_atomic(&path, bytes)
        .map_err(|error| format!("saving {}: {error}", path.display()))?;
    Ok((path, format!("voice-{stamp}{suffix}.m4a")))
}

#[cfg(test)]
mod tests;
