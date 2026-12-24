//! Voice note recording with scripted capture programs (D184).
//!
//! The capture programs are scripts that print PCM; only turning it into AAC
//! needs a real `ffmpeg`, so those tests do nothing where there is none.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

#[expect(
    clippy::disallowed_methods,
    reason = "tests write their fake capture programs to a scratch directory"
)]
fn script(dir: &Path, name: &str, body: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
    path.to_str().unwrap().to_owned()
}

/// `seconds` of a 440 Hz-ish square wave, then silence for a long while.
fn speaking(dir: &Path, seconds: usize) -> String {
    // 16 kHz s16le: 32000 bytes a second. Alternating 0x2000 / 0xE000.
    let body = format!(
        "i=0; while [ $i -lt {} ]; do printf '\\000\\040\\000\\340'; i=$((i+1)); done; exec sleep 30",
        seconds * 8000
    );
    script(dir, "capture.sh", &body)
}

async fn next(events: &mut mpsc::UnboundedReceiver<AppEvent>) -> RecordingEvent {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), events.recv())
            .await
            .expect("an event in time")
            .expect("the channel is open");
        if let AppEvent::Recording { id, event } = event {
            assert_eq!(id, 7);
            return event;
        }
    }
}

/// Record with a script standing in for `ffmpeg`'s capture.
fn start(recorder: &mut Recorder, capture: &str, dir: &Path, tx: &mpsc::UnboundedSender<AppEvent>) {
    recorder.start(vec![Capture::new(capture, &[])], 7, dir, tx);
}

#[expect(
    clippy::disallowed_methods,
    reason = "tests may block while probing for ffmpeg"
)]
fn has_ffmpeg() -> bool {
    std::process::Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok()
}

#[test]
fn ffmpeg_captures_16_khz_mono_pcm_to_standard_output() {
    let all = candidates();
    assert_eq!(all.len(), 2);
    for capture in &all {
        assert_eq!(capture.program, "ffmpeg");
        let args = capture.args.join(" ");
        assert!(args.contains("-ac 1 -ar 16000 -f s16le pipe:1"), "{args}");
    }
}

#[test]
fn the_meter_keeps_whole_tenths() {
    let mut meter = Meter::default();
    // Less than a tenth of a second: nothing to report yet.
    assert_eq!(meter.add(&[0; 1000]), None);
    let (elapsed, levels) = meter.add(&[0; 2400 + WINDOW]).unwrap();
    assert_eq!(elapsed, 200);
    assert_eq!(levels, vec![0, 0]);
    let (elapsed, _) = meter.add(&[0; WINDOW]).unwrap();
    assert_eq!(elapsed, 300);
    assert_eq!(meter.finish().len(), WINDOW * 3 + 200);
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "#[tokio::test] expands to block_on; the test writes a script"
)]
async fn a_recording_reports_levels_then_saves_what_was_said() {
    if !has_ffmpeg() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut events) = mpsc::unbounded_channel();
    let mut recorder = Recorder::default();
    start(&mut recorder, &speaking(dir.path(), 2), dir.path(), &tx);

    assert_eq!(next(&mut events).await, RecordingEvent::Started);
    let mut elapsed = 0;
    let mut loud = false;
    while elapsed < 2000 {
        let RecordingEvent::Levels { elapsed_ms, levels } = next(&mut events).await else {
            panic!("levels expected");
        };
        elapsed = elapsed_ms;
        loud |= levels.iter().any(|&l| l >= 6);
    }
    assert!(loud, "a loud square wave fills the meter");
    recorder.control(RecordControl::Stop, dir.path(), &tx);
    let RecordingEvent::Finished(Ok(staged)) = next(&mut events).await else {
        panic!("a saved file expected");
    };
    assert!(is_recording(&staged.path, dir.path()), "{:?}", staged.path);
    assert!(staged.name.starts_with("voice-"), "{}", staged.name);
    assert_eq!(staged.content_type, "audio/aac");
    let voice = staged.voice.clone().expect("it is a voice note");
    assert_eq!(voice.duration_secs, 2);
    assert_eq!(voice.waveform.len(), 16);
    assert!(voice.waveform.iter().any(|&bar| bar > 0));
    let on_disk = std::fs::metadata(&staged.path).unwrap();
    assert_eq!(on_disk.len(), staged.size);
    assert_eq!(on_disk.permissions().mode() & 0o777, 0o600);
    assert_eq!(
        std::fs::read(&staged.path).unwrap().get(4..8),
        Some(&b"ftyp"[..]),
        "an MPEG-4 audio file"
    );
    // Nothing but the file is left behind (the capture script is ours).
    let left: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with('.'))
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

fn is_recording(path: &Path, dir: &Path) -> bool {
    path.parent() == Some(dir)
        && path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(PREFIX))
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "#[tokio::test] expands to block_on; the test writes a script"
)]
async fn a_program_that_cant_record_says_why_and_no_ffmpeg_says_what_to_install() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut events) = mpsc::unbounded_channel();
    let mut recorder = Recorder::default();
    let broken = script(
        dir.path(),
        "broken.sh",
        "echo 'no such microphone' >&2\nexit 1",
    );
    start(&mut recorder, &broken, dir.path(), &tx);
    match next(&mut events).await {
        RecordingEvent::Failed(message) => {
            assert!(message.starts_with("Couldn't record: "), "{message}");
            assert!(message.contains("no such microphone"), "{message}");
        }
        unexpected @ (RecordingEvent::Started
        | RecordingEvent::Levels { .. }
        | RecordingEvent::Finished(_)) => panic!("unexpected {unexpected:?}"),
    }
    start(&mut recorder, "/nonexistent/ffmpeg", dir.path(), &tx);
    match next(&mut events).await {
        RecordingEvent::Failed(message) => {
            assert!(message.starts_with("Recording needs ffmpeg"), "{message}");
        }
        unexpected @ (RecordingEvent::Started
        | RecordingEvent::Levels { .. }
        | RecordingEvent::Finished(_)) => panic!("unexpected {unexpected:?}"),
    }
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "#[tokio::test] expands to block_on; the test writes a script"
)]
async fn stopping_before_any_audio_and_cancelling_say_nothing_misleading() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut events) = mpsc::unbounded_channel();
    let mut recorder = Recorder::default();
    let silent = script(dir.path(), "silent.sh", "exec sleep 30");
    start(&mut recorder, &silent, dir.path(), &tx);
    recorder.control(RecordControl::Stop, dir.path(), &tx);
    assert_eq!(
        next(&mut events).await,
        RecordingEvent::Failed("Nothing was recorded".to_owned())
    );
    // Cancelling drops the capture, and nothing is reported.
    start(&mut recorder, &speaking(dir.path(), 1), dir.path(), &tx);
    assert_eq!(next(&mut events).await, RecordingEvent::Started);
    recorder.control(RecordControl::Cancel, dir.path(), &tx);
    tokio::time::sleep(Duration::from_millis(300)).await;
    while let Ok(event) = events.try_recv() {
        assert!(
            matches!(
                event,
                AppEvent::Recording {
                    event: RecordingEvent::Levels { .. },
                    ..
                }
            ),
            "{event:?}"
        );
    }
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "#[tokio::test] expands to block_on; the test reads the saved file"
)]
async fn too_short_and_no_encoder_are_said_plainly() {
    let dir = tempfile::tempdir().unwrap();
    let pcm: Vec<u8> = [0_u8, 0x20, 0, 0xE0].repeat(8000 * 2);
    assert_eq!(
        save(&pcm[..1000], dir.path(), "ffmpeg").await,
        Err("That was too short to send".to_owned())
    );
    assert_eq!(
        save(&pcm, dir.path(), "faro-no-such-ffmpeg").await,
        Err("Couldn't encode the recording (is ffmpeg installed?)".to_owned())
    );
}
