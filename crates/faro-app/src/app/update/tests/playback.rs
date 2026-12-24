//! Pause, seek and speed of voice notes (D183).

use std::path::PathBuf;

use faro_core::config::AutoDownload;
use faro_core::domain::{AttachmentRef, AttachmentStatus};
use faro_core::rt::Instant;

use super::*;
use crate::app::event::AudioControl;
use crate::app::keymap::PlaybackKey;

fn voice_note(at: u64) -> Message {
    let mut message = text(climbing(), BOB, at, "");
    message.body = None;
    message.attachments = vec![AttachmentRef {
        file_name: Some("voice.wav".into()),
        size: Some(16_000),
        status: AttachmentStatus::Downloaded(PathBuf::from("/tmp/faro-test/voice.wav")),
        voice_note: true,
        duration_secs: Some(8),
        waveform: Some(vec![1, 2, 3, 4]),
        ..AttachmentRef::remote("att-vn", "audio/wav")
    }];
    message
}

/// Two voice notes, the first one playing at its start, and its player able
/// to take controls.
fn playing_state() -> (State, MessageRef, MessageRef) {
    let mut state = loaded_state();
    state.config.media.auto_download = AutoDownload::Off;
    state.config.voice.player = "mpv".into();
    let first = voice_note(fixtures::NOW_MS + 30);
    let second = voice_note(fixtures::NOW_MS + 40);
    let (first_ref, second_ref) = (first.reference(), second.reference());
    update(&mut state, AppEvent::Backend(BackendEvent::Message(first)));
    update(&mut state, AppEvent::Backend(BackendEvent::Message(second)));
    update(&mut state, key(KeyCode::Up, KeyModifiers::NONE));
    press(&mut state, 'k');
    assert_eq!(selected_ref(&state), Some(first_ref));
    let effects = press(&mut state, 'x');
    assert!(matches!(effects.as_slice(), [Effect::PlayAudio { .. }]));
    update(
        &mut state,
        AppEvent::PlaybackControls {
            message: first_ref,
            index: 0,
            available: true,
        },
    );
    (state, first_ref, second_ref)
}

/// Stand still `ms` into the note, so seeks are exact.
fn freeze(state: &mut State, ms: u32) {
    let playing = state.playing.as_mut().unwrap();
    playing.paused = true;
    playing.move_to(ms, Instant::now());
}

fn control(effects: &[Effect]) -> Option<AudioControl> {
    effects.iter().find_map(|e| {
        if let Effect::ControlAudio(control) = e {
            Some(*control)
        } else {
            None
        }
    })
}

#[test]
fn p_pauses_and_resumes() {
    let (mut state, ..) = playing_state();
    let effects = press(&mut state, 'p');
    assert_eq!(control(&effects), Some(AudioControl::Pause(true)));
    assert!(state.playing.as_ref().unwrap().paused);
    let effects = press(&mut state, 'p');
    assert_eq!(control(&effects), Some(AudioControl::Pause(false)));
    assert!(!state.playing.as_ref().unwrap().paused);
}

#[test]
fn arrows_and_h_l_seek_five_seconds_and_stay_inside_the_note() {
    let (mut state, ..) = playing_state();
    freeze(&mut state, 2_000);
    let effects = update(&mut state, key(KeyCode::Right, KeyModifiers::NONE));
    assert_eq!(control(&effects), Some(AudioControl::SeekTo(7_000)));
    assert_eq!(state.playing.as_ref().unwrap().elapsed_secs, 7);
    // The note is 8 seconds long: no further than its end.
    let effects = press(&mut state, 'l');
    assert_eq!(control(&effects), Some(AudioControl::SeekTo(8_000)));
    // And no earlier than its start.
    freeze(&mut state, 3_000);
    let effects = press(&mut state, 'h');
    assert_eq!(control(&effects), Some(AudioControl::SeekTo(0)));
    freeze(&mut state, 7_000);
    let effects = update(&mut state, key(KeyCode::Left, KeyModifiers::NONE));
    assert_eq!(control(&effects), Some(AudioControl::SeekTo(2_000)));
}

#[test]
fn the_speed_keys_step_through_the_speeds() {
    let (mut state, ..) = playing_state();
    let effects = press(&mut state, '>');
    assert_eq!(control(&effects), Some(AudioControl::Speed(125)));
    assert_eq!(state.playback_speed, 125);
    assert_eq!(state.playing.as_ref().unwrap().speed_pct, 125);
    assert_eq!(state.notice.as_ref().unwrap().text, "Speed 1.25×");

    press(&mut state, '>');
    press(&mut state, '>');
    press(&mut state, '>');
    assert_eq!(state.playback_speed, 200);
    // Nothing above 2×.
    let effects = press(&mut state, '>');
    assert_eq!(control(&effects), None);
    assert!(state.notice.as_ref().unwrap().text.contains("highest"));

    for _ in 0..5 {
        press(&mut state, '<');
    }
    assert_eq!(state.playback_speed, 75);
    assert_eq!(state.playing.as_ref().unwrap().speed_pct, 75);
    let effects = press(&mut state, '<');
    assert_eq!(control(&effects), None);
    assert!(state.notice.as_ref().unwrap().text.contains("lowest"));
}

#[test]
fn the_next_note_starts_at_the_chosen_speed() {
    let (mut state, first, second) = playing_state();
    press(&mut state, '>');
    press(&mut state, '>');
    assert_eq!(state.playback_speed, 150);
    update(
        &mut state,
        AppEvent::PlaybackFinished {
            message: first,
            index: 0,
            error: None,
        },
    );
    assert!(state.playing.is_none());
    update(&mut state, key(KeyCode::Down, KeyModifiers::NONE));
    assert_eq!(selected_ref(&state), Some(second));
    let effects = press(&mut state, 'x');
    assert!(matches!(
        effects.as_slice(),
        [Effect::PlayAudio { speed_pct: 150, .. }]
    ));
    assert_eq!(state.playing.as_ref().unwrap().speed_pct, 150);
}

#[test]
fn a_player_without_controls_says_so_and_plays_on() {
    let (mut state, first, _) = playing_state();
    update(
        &mut state,
        AppEvent::PlaybackControls {
            message: first,
            index: 0,
            available: false,
        },
    );
    for c in ['p', '>', 'h'] {
        let effects = press(&mut state, c);
        assert_eq!(control(&effects), None, "{c:?}");
    }
    assert!(state.notice.as_ref().unwrap().text.contains("can't"));
    let playing = state.playing.as_ref().unwrap();
    assert!(!playing.paused);
    assert_eq!(playing.speed_pct, 100);
}

#[test]
fn a_player_without_controls_resets_a_speed_it_cant_play() {
    let mut state = loaded_state();
    state.playback_speed = 200;
    state.config.voice.player = "afplay".into();
    let note = voice_note(fixtures::NOW_MS + 30);
    let target = note.reference();
    update(&mut state, AppEvent::Backend(BackendEvent::Message(note)));
    update(&mut state, key(KeyCode::Up, KeyModifiers::NONE));
    let effects = press(&mut state, 'x');
    assert!(matches!(
        effects.as_slice(),
        [Effect::PlayAudio { speed_pct: 200, .. }]
    ));
    update(
        &mut state,
        AppEvent::PlaybackControls {
            message: target,
            index: 0,
            available: false,
        },
    );
    assert_eq!(state.playing.as_ref().unwrap().speed_pct, 100);
    assert!(state.notice.as_ref().unwrap().text.contains("speed"));
}

#[test]
fn the_players_progress_corrects_the_position_unless_the_user_just_acted() {
    let (mut state, first, _) = playing_state();
    let progress = |position_ms, paused, speed_pct| AppEvent::PlaybackProgress {
        message: first,
        index: 0,
        position_ms,
        duration_ms: Some(8_040),
        paused,
        speed_pct,
    };
    update(&mut state, progress(3_000, false, 150));
    let playing = state.playing.as_ref().unwrap();
    assert_eq!((playing.position_ms, playing.speed_pct), (3_000, 150));
    assert!(!playing.paused);
    assert_eq!(playing.elapsed_secs, 3);

    // A seek: what the player sent before it knew is ignored for a moment.
    freeze(&mut state, 1_000);
    press(&mut state, 'p');
    update(&mut state, progress(900, true, 100));
    assert!(!state.playing.as_ref().unwrap().paused);
    // Not for another note.
    update(
        &mut state,
        AppEvent::PlaybackProgress {
            message: MessageRef {
                sender: BOB,
                sent_at: Timestamp::from_millis(1),
            },
            index: 0,
            position_ms: 7_000,
            duration_ms: None,
            paused: false,
            speed_pct: 100,
        },
    );
    assert_ne!(state.playing.as_ref().unwrap().position_ms, 7_000);
}

#[test]
fn the_player_knows_the_length_when_the_message_didnt() {
    let mut state = loaded_state();
    let mut note = voice_note(fixtures::NOW_MS + 30);
    note.attachments[0].duration_secs = None;
    let target = note.reference();
    update(&mut state, AppEvent::Backend(BackendEvent::Message(note)));
    update(&mut state, key(KeyCode::Up, KeyModifiers::NONE));
    press(&mut state, 'x');
    assert_eq!(state.playing.as_ref().unwrap().duration_secs, None);
    update(
        &mut state,
        AppEvent::PlaybackProgress {
            message: target,
            index: 0,
            position_ms: 100,
            duration_ms: Some(12_400),
            paused: false,
            speed_pct: 100,
        },
    );
    assert_eq!(state.playing.as_ref().unwrap().duration_secs, Some(12));
}

#[test]
fn with_nothing_playing_the_keys_do_nothing() {
    let mut state = loaded_state();
    state.config.media.auto_download = AutoDownload::Off;
    let note = voice_note(fixtures::NOW_MS + 30);
    update(&mut state, AppEvent::Backend(BackendEvent::Message(note)));
    update(&mut state, key(KeyCode::Up, KeyModifiers::NONE));
    for c in ['p', '>', 'h', 'l'] {
        assert_eq!(press(&mut state, c), vec![], "{c:?}");
    }
    assert!(state.playing.is_none());
    assert_eq!(state.playback_speed, 100);
}

#[test]
fn the_shown_second_changes_at_the_pace_of_the_speed() {
    let (mut state, ..) = playing_state();
    let anchor = Instant::now();
    let playing = state.playing.as_mut().unwrap();
    playing.move_to(0, anchor);
    playing.paused = false;
    assert_eq!(playing.next_tick(), Some(anchor + Duration::from_secs(1)));
    playing.speed_pct = 200;
    assert_eq!(
        playing.next_tick(),
        Some(anchor + Duration::from_millis(500))
    );
    playing.speed_pct = 100;
    playing.move_to(2_400, anchor);
    assert_eq!(
        playing.next_tick(),
        Some(anchor + Duration::from_millis(600))
    );
    // No ticking while paused, or once the note's last second shows.
    playing.paused = true;
    assert_eq!(playing.next_tick(), None);
    playing.paused = false;
    playing.elapsed_secs = 8;
    assert_eq!(playing.next_tick(), None);
}

#[test]
fn playback_keys_can_be_rebound() {
    let (mut state, ..) = playing_state();
    assert_eq!(
        state.keymap.apply("messages", "z", "playback.faster"),
        Ok(())
    );
    assert_eq!(state.keymap.apply("messages", ">", "none"), Ok(()));
    assert_eq!(control(&press(&mut state, '>')), None);
    assert_eq!(
        control(&press(&mut state, 'z')),
        Some(AudioControl::Speed(125))
    );
    assert_eq!(
        crate::app::keymap::Action::parse("playback.toggle"),
        Some(crate::app::keymap::Action::Playback(PlaybackKey::Toggle))
    );
}
