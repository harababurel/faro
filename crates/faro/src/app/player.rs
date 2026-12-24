//! The voice-note player (D81, D183): an external program, mpv whenever it
//! can be, because mpv can be told to pause, seek and change speed while it
//! plays. It is started with a private IPC socket; faro speaks mpv's JSON
//! protocol over it, and mpv's `time-pos`, `pause` and `speed` come back as
//! `AppEvent::PlaybackProgress`. Every other player (`afplay`, `ffplay`,
//! `paplay`, `aplay`, `play`) plays the note once, without controls.
//!
//! One note plays at a time: starting another or [`AudioPlayer::stop`] aborts
//! the task, which drops the child and kills it (`kill_on_drop`).

use std::fmt::Write as _;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use faro_core::domain::MessageRef;
use faro_core::paths;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::net::UnixStream;
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::event::{AppEvent, AudioControl};

/// How long to wait for mpv to open its socket.
const SOCKET_WAIT: Duration = Duration::from_secs(3);
/// How often mpv's position is passed on while it plays.
const REPORT_EVERY: Duration = Duration::from_secs(1);

/// What to play.
pub struct Request {
    pub message: MessageRef,
    pub index: usize,
    pub path: PathBuf,
    /// `[voice] player`: "auto" or a command.
    pub player: String,
    /// The speed to start at, in percent.
    pub speed_pct: u16,
}

/// Manages a single external audio player child process.
#[derive(Default)]
pub struct AudioPlayer {
    task: Option<JoinHandle<()>>,
    controls: Option<mpsc::UnboundedSender<AudioControl>>,
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

impl AudioPlayer {
    pub fn stop(&mut self) {
        self.controls = None;
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }

    /// Pause, seek or change the speed of what plays; ignored when nothing
    /// does or the player can't.
    pub fn control(&self, control: AudioControl) {
        if let Some(controls) = &self.controls {
            let _ = controls.send(control);
        }
    }

    pub fn play(&mut self, request: Request, results: mpsc::UnboundedSender<AppEvent>) {
        self.stop();
        let (send, receive) = mpsc::unbounded_channel();
        self.controls = Some(send);
        self.task = Some(tokio::spawn(async move {
            let tell = Tell {
                results,
                message: request.message,
                index: request.index,
            };
            let error = run(&request, receive, &tell).await.err();
            if let Some(ref err) = error {
                tracing::warn!(%err, "audio playback failed");
            }
            tell.send(AppEvent::PlaybackFinished {
                message: request.message,
                index: request.index,
                error,
            });
        }));
    }
}

/// How the player talks back to the app.
struct Tell {
    results: mpsc::UnboundedSender<AppEvent>,
    message: MessageRef,
    index: usize,
}

impl Tell {
    fn send(&self, event: AppEvent) {
        let _ = self.results.send(event);
    }

    fn controls(&self, available: bool) {
        self.send(AppEvent::PlaybackControls {
            message: self.message,
            index: self.index,
            available,
        });
    }

    fn progress(&self, mpv: &Mpv) {
        self.send(AppEvent::PlaybackProgress {
            message: self.message,
            index: self.index,
            position_ms: to_ms(mpv.position),
            duration_ms: mpv.duration.map(to_ms),
            paused: mpv.paused,
            speed_pct: to_percent(mpv.speed),
        });
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "seconds from mpv, clamped to what fits"
)]
fn to_ms(seconds: f64) -> u32 {
    (seconds.max(0.0) * 1000.0).round().min(f64::from(u32::MAX)) as u32
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a speed from mpv, clamped to what fits"
)]
fn to_percent(speed: f64) -> u16 {
    (speed.max(0.0) * 100.0).round().min(f64::from(u16::MAX)) as u16
}

/// A program to try.
enum Candidate {
    /// mpv, with whatever else the user's command line says.
    Mpv { program: String, extra: Vec<String> },
    /// Anything else: played once, no controls.
    Plain { program: String, args: Vec<String> },
}

/// mpv first (the one that takes controls), then what the system has.
#[cfg(target_os = "macos")]
const AUTO_PLAIN: &[(&str, &[&str])] = &[
    ("afplay", &[]),
    ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
    ("play", &["-q"]),
];
#[cfg(not(target_os = "macos"))]
const AUTO_PLAIN: &[(&str, &[&str])] = &[
    ("ffplay", &["-nodisp", "-autoexit", "-loglevel", "quiet"]),
    ("paplay", &[]),
    ("aplay", &["-q"]),
    ("play", &["-q"]),
];

fn candidates(player: &str) -> Vec<Candidate> {
    let trimmed = player.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        let mut all = vec![Candidate::Mpv {
            program: "mpv".to_owned(),
            extra: Vec::new(),
        }];
        all.extend(AUTO_PLAIN.iter().map(|&(program, args)| Candidate::Plain {
            program: program.to_owned(),
            args: args.iter().map(|&a| a.to_owned()).collect(),
        }));
        return all;
    }
    let mut parts = trimmed.split_whitespace().map(str::to_owned);
    let Some(program) = parts.next() else {
        return Vec::new();
    };
    let rest: Vec<String> = parts.collect();
    let is_mpv = Path::new(&program)
        .file_name()
        .is_some_and(|name| name == "mpv");
    if is_mpv {
        vec![Candidate::Mpv {
            program,
            extra: rest,
        }]
    } else {
        vec![Candidate::Plain {
            program,
            args: rest,
        }]
    }
}

/// How starting a player went.
enum Launch {
    /// The program isn't installed: try the next one.
    Missing,
    /// It played (or failed to).
    Played(Result<(), String>),
}

async fn run(
    request: &Request,
    mut controls: mpsc::UnboundedReceiver<AudioControl>,
    tell: &Tell,
) -> Result<(), String> {
    let src = request.path.clone();
    let plain = tokio::task::spawn_blocking(move || paths::TempPlaintext::for_path(&src))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("reading {}: {e}", request.path.display()))?;
    let all = candidates(&request.player);
    if all.is_empty() {
        return Err("no audio player configured".to_owned());
    }
    let custom = all.len() == 1;
    for candidate in all {
        let launch = match candidate {
            Candidate::Mpv { program, extra } => {
                run_mpv(
                    &program,
                    &extra,
                    plain.path(),
                    request.speed_pct,
                    &mut controls,
                    tell,
                )
                .await
            }
            Candidate::Plain { program, args } => {
                run_plain(&program, &args, plain.path(), tell).await
            }
        };
        match launch {
            Launch::Played(outcome) => return outcome,
            Launch::Missing if custom => return Err("couldn't run the audio player".to_owned()),
            Launch::Missing => {}
        }
    }
    Err(
        "no audio player found (install mpv, ffplay, paplay or aplay, or set [voice] player)"
            .to_owned(),
    )
}

fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    command
}

/// Whether spawning failed because the program isn't there.
fn missing(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::NotFound
}

fn finished(
    program: &str,
    status: std::io::Result<std::process::ExitStatus>,
) -> Result<(), String> {
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("{program} exited with {status}")),
        Err(error) => Err(format!("couldn't run {program}: {error}")),
    }
}

async fn run_plain(program: &str, args: &[String], file: &Path, tell: &Tell) -> Launch {
    let mut child = match command(program).args(args).arg(file).spawn() {
        Ok(child) => child,
        Err(error) if missing(&error) => return Launch::Missing,
        Err(error) => return Launch::Played(Err(format!("couldn't run {program}: {error}"))),
    };
    tell.controls(false);
    Launch::Played(finished(program, child.wait().await))
}

/// A private directory for mpv's socket (`0700`, so no one else can connect).
struct SocketDir(PathBuf);

impl SocketDir {
    /// Blocking: call from `spawn_blocking`.
    #[expect(clippy::disallowed_methods, reason = "called from spawn_blocking")]
    fn create() -> std::io::Result<Self> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let dir = std::env::temp_dir().join(format!("faro-{}", id.get(..8).unwrap_or("mpv")));
        std::fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Self(dir))
    }

    fn socket(&self) -> PathBuf {
        self.0.join("s")
    }
}

impl Drop for SocketDir {
    #[expect(
        clippy::disallowed_methods,
        reason = "removing a directory with one socket in it on drop"
    )]
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What mpv last said about itself.
struct Mpv {
    position: f64,
    duration: Option<f64>,
    paused: bool,
    speed: f64,
}

/// What a line from mpv means for us.
#[derive(Debug, PartialEq)]
enum Heard {
    Nothing,
    /// The position moved: worth reporting once a second.
    Position,
    /// Paused, resumed, speed or length changed: report at once.
    Changed,
    /// The file ended.
    Ended,
}

fn hear(line: &str, mpv: &mut Mpv) -> Heard {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Heard::Nothing;
    };
    match value.get("event").and_then(Value::as_str) {
        Some("end-file") => return Heard::Ended,
        Some("property-change") => {}
        Some(_) | None => return Heard::Nothing,
    }
    let data = value.get("data");
    match value.get("name").and_then(Value::as_str) {
        Some("time-pos") => match data.and_then(Value::as_f64) {
            Some(seconds) => {
                mpv.position = seconds;
                Heard::Position
            }
            None => Heard::Nothing,
        },
        Some("duration") => match data.and_then(Value::as_f64) {
            Some(seconds) => {
                mpv.duration = Some(seconds);
                Heard::Changed
            }
            None => Heard::Nothing,
        },
        Some("pause") => match data.and_then(Value::as_bool) {
            Some(paused) => {
                mpv.paused = paused;
                Heard::Changed
            }
            None => Heard::Nothing,
        },
        Some("speed") => match data.and_then(Value::as_f64) {
            Some(speed) => {
                mpv.speed = speed;
                Heard::Changed
            }
            None => Heard::Nothing,
        },
        Some(_) | None => Heard::Nothing,
    }
}

/// The line to send mpv for `control`.
fn say(control: AudioControl) -> String {
    let command = match control {
        AudioControl::Pause(paused) => serde_json::json!(["set_property", "pause", paused]),
        AudioControl::SeekTo(ms) => {
            serde_json::json!(["seek", f64::from(ms) / 1000.0, "absolute+exact"])
        }
        AudioControl::Speed(percent) => {
            serde_json::json!(["set_property", "speed", f64::from(percent) / 100.0])
        }
    };
    format!("{}\n", serde_json::json!({ "command": command }))
}

async fn connect(socket: &Path, child: &mut Child) -> Option<UnixStream> {
    let deadline = Instant::now() + SOCKET_WAIT;
    while Instant::now() < deadline {
        if let Ok(stream) = UnixStream::connect(socket).await {
            return Some(stream);
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    None
}

async fn run_mpv(
    program: &str,
    extra: &[String],
    file: &Path,
    speed_pct: u16,
    controls: &mut mpsc::UnboundedReceiver<AudioControl>,
    tell: &Tell,
) -> Launch {
    let dir = match tokio::task::spawn_blocking(SocketDir::create).await {
        Ok(Ok(dir)) => dir,
        Ok(Err(error)) => {
            tracing::warn!(%error, "no private directory for mpv's socket; playing without controls");
            return run_plain(program, &quiet_args(extra), file, tell).await;
        }
        Err(error) => return Launch::Played(Err(error.to_string())),
    };
    let mut child = match command(program)
        .args(extra)
        .args(quiet_args(&[]))
        .arg(format!("--speed={:.2}", f64::from(speed_pct) / 100.0))
        .arg(format!("--input-ipc-server={}", dir.socket().display()))
        .arg("--")
        .arg(file)
        .spawn()
    {
        Ok(child) => child,
        Err(error) if missing(&error) => return Launch::Missing,
        Err(error) => return Launch::Played(Err(format!("couldn't run {program}: {error}"))),
    };
    let Some(stream) = connect(&dir.socket(), &mut child).await else {
        // Playing, but we can't talk to it.
        tell.controls(false);
        return Launch::Played(finished(program, child.wait().await));
    };
    let outcome = talk(
        stream,
        &mut child,
        f64::from(speed_pct) / 100.0,
        controls,
        tell,
    )
    .await;
    let status = child.wait().await;
    drop(dir);
    Launch::Played(outcome.and_then(|()| finished(program, status)))
}

/// What keeps mpv a quiet, finite background player whatever the user's own
/// `mpv.conf` says.
fn quiet_args(extra: &[String]) -> Vec<String> {
    let mut args: Vec<String> = extra.to_vec();
    args.extend(
        [
            "--no-video",
            "--really-quiet",
            "--no-terminal",
            "--audio-display=no",
            "--idle=no",
            "--keep-open=no",
            "--loop-file=no",
            "--pause=no",
        ]
        .map(str::to_owned),
    );
    args
}

/// Speak to mpv until it ends.
async fn talk(
    stream: UnixStream,
    child: &mut Child,
    speed: f64,
    controls: &mut mpsc::UnboundedReceiver<AudioControl>,
    tell: &Tell,
) -> Result<(), String> {
    let (read, mut write) = stream.into_split();
    let mut lines = BufReader::new(read).lines();
    let mut observe = String::new();
    for (id, name) in ["time-pos", "duration", "pause", "speed"]
        .iter()
        .enumerate()
    {
        let _ = writeln!(
            observe,
            "{{\"command\":[\"observe_property\",{},\"{name}\"]}}",
            id + 1
        );
    }
    write
        .write_all(observe.as_bytes())
        .await
        .map_err(|e| format!("talking to mpv: {e}"))?;
    tell.controls(true);
    let mut mpv = Mpv {
        position: 0.0,
        duration: None,
        paused: false,
        speed,
    };
    let mut last_report: Option<Instant> = None;
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Ok(Some(line)) = line else { break };
                match hear(&line, &mut mpv) {
                    Heard::Ended => break,
                    Heard::Nothing => {}
                    Heard::Changed => {
                        tell.progress(&mpv);
                        last_report = Some(Instant::now());
                    }
                    Heard::Position => {
                        if last_report.is_none_or(|at| at.elapsed() >= REPORT_EVERY) {
                            tell.progress(&mpv);
                            last_report = Some(Instant::now());
                        }
                    }
                }
            }
            control = controls.recv() => {
                let Some(control) = control else { break };
                if write.write_all(say(control).as_bytes()).await.is_err() {
                    break;
                }
            }
            _ = child.wait() => break,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Mpv {
        Mpv {
            position: 0.0,
            duration: None,
            paused: false,
            speed: 1.0,
        }
    }

    #[test]
    fn mpv_property_changes_are_understood() {
        let mut mpv = fresh();
        assert_eq!(
            hear(
                r#"{"event":"property-change","id":1,"name":"time-pos","data":12.345}"#,
                &mut mpv
            ),
            Heard::Position
        );
        assert!((mpv.position - 12.345).abs() < 1e-9);
        assert_eq!(
            hear(
                r#"{"event":"property-change","id":2,"name":"duration","data":42.5}"#,
                &mut mpv
            ),
            Heard::Changed
        );
        assert_eq!(mpv.duration, Some(42.5));
        assert_eq!(
            hear(
                r#"{"event":"property-change","id":3,"name":"pause","data":true}"#,
                &mut mpv
            ),
            Heard::Changed
        );
        assert!(mpv.paused);
        assert_eq!(
            hear(
                r#"{"event":"property-change","id":4,"name":"speed","data":1.5}"#,
                &mut mpv
            ),
            Heard::Changed
        );
        assert!((mpv.speed - 1.5).abs() < 1e-9);
        assert_eq!(to_percent(mpv.speed), 150);
        assert_eq!(to_ms(mpv.position), 12_345);
    }

    #[test]
    fn mpv_noise_is_ignored_and_the_end_is_noticed() {
        let mut mpv = fresh();
        for line in [
            "",
            "not json",
            r#"{"error":"success","request_id":0}"#,
            r#"{"event":"playback-restart"}"#,
            r#"{"event":"property-change","id":1,"name":"time-pos"}"#,
            r#"{"event":"property-change","id":1,"name":"time-pos","data":null}"#,
        ] {
            assert_eq!(hear(line, &mut mpv), Heard::Nothing, "{line}");
        }
        assert_eq!(
            hear(r#"{"event":"end-file","reason":"eof"}"#, &mut mpv),
            Heard::Ended
        );
    }

    #[test]
    fn controls_become_mpv_commands() {
        assert_eq!(
            say(AudioControl::Pause(true)),
            "{\"command\":[\"set_property\",\"pause\",true]}\n"
        );
        assert_eq!(
            say(AudioControl::SeekTo(12_500)),
            "{\"command\":[\"seek\",12.5,\"absolute+exact\"]}\n"
        );
        assert_eq!(
            say(AudioControl::Speed(150)),
            "{\"command\":[\"set_property\",\"speed\",1.5]}\n"
        );
    }

    #[test]
    fn auto_tries_mpv_first_and_a_configured_mpv_keeps_its_arguments() {
        let auto = candidates("auto");
        assert!(matches!(
            auto.first(),
            Some(Candidate::Mpv { program, extra }) if program == "mpv" && extra.is_empty()
        ));
        assert!(auto.len() > 2);
        let custom = candidates("/usr/bin/mpv --ao=null");
        assert!(matches!(
            custom.as_slice(),
            [Candidate::Mpv { program, extra }]
                if program == "/usr/bin/mpv" && extra == &["--ao=null".to_owned()]
        ));
        assert!(matches!(
            candidates("paplay --volume=30000").as_slice(),
            [Candidate::Plain { program, args }]
                if program == "paplay" && args == &["--volume=30000".to_owned()]
        ));
    }

    /// 16-bit mono WAV of silence.
    fn silence(seconds: u32) -> Vec<u8> {
        let rate = 8_000u32;
        let data = rate * 2 * seconds;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data.to_le_bytes());
        wav.resize(wav.len() + usize::try_from(data).unwrap_or(0), 0);
        wav
    }

    async fn next(events: &mut mpsc::UnboundedReceiver<AppEvent>) -> AppEvent {
        tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .expect("mpv answered in time")
            .expect("the player is still there")
    }

    /// Plays with the real mpv (silent output) when it is installed: speed,
    /// pause and seek reach the player and come back as progress.
    #[tokio::test]
    #[expect(
        clippy::disallowed_methods,
        reason = "#[tokio::test] expands to block_on; tests may block"
    )]
    async fn mpv_takes_pause_seek_and_speed() {
        if std::process::Command::new("mpv")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("mpv isn't installed: skipping");
            return;
        }
        let dir = std::env::temp_dir().join(format!("faro-player-test-{}", std::process::id()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let file = dir.join("three-seconds.wav");
        tokio::fs::write(&file, silence(3)).await.unwrap();

        let message = MessageRef {
            sender: faro_core::domain::ServiceId::Aci(uuid::Uuid::from_u128(2)),
            sent_at: faro_core::domain::Timestamp::from_millis(10),
        };
        let (results, mut events) = mpsc::unbounded_channel();
        let mut player = AudioPlayer::default();
        player.play(
            Request {
                message,
                index: 0,
                path: file,
                player: "mpv --ao=null".to_owned(),
                speed_pct: 100,
            },
            results,
        );
        let first = next(&mut events).await;
        assert!(
            matches!(
                first,
                AppEvent::PlaybackControls {
                    available: true,
                    ..
                }
            ),
            "{first:?}"
        );

        // Speed, then pause: each comes back as progress that says so.
        player.control(AudioControl::Speed(200));
        loop {
            if let AppEvent::PlaybackProgress { speed_pct, .. } = next(&mut events).await
                && speed_pct == 200
            {
                break;
            }
        }
        player.control(AudioControl::Pause(true));
        loop {
            if let AppEvent::PlaybackProgress { paused, .. } = next(&mut events).await
                && paused
            {
                break;
            }
        }
        // Seek to just before the end, play on: it ends by itself.
        player.control(AudioControl::SeekTo(2_900));
        player.control(AudioControl::Pause(false));
        loop {
            let event = next(&mut events).await;
            if let AppEvent::PlaybackFinished { error, .. } = event {
                assert_eq!(error, None);
                break;
            }
            assert!(
                matches!(event, AppEvent::PlaybackProgress { .. }),
                "unexpected {event:?}"
            );
        }
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
