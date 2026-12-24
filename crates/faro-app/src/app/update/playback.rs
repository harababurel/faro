//! Pause, seek and speed for the voice note that is playing (D183).
//!
//! The reducer is the one that knows where in the note we are: it extrapolates
//! from the last position the player reported (`PlayingVoiceNote::position_at`)
//! and tells the player what to do with `Effect::ControlAudio`. Players that
//! can't take controls say so with `AppEvent::PlaybackControls`.

use std::time::Duration;

use faro_core::audio::format_speed;
use faro_core::domain::MessageRef;
use faro_core::rt::Instant;

use crate::app::event::{AudioControl, Effect};
use crate::app::keymap::PlaybackKey;
use crate::app::state::{Notice, State};

/// `←` and `→`.
const STEP_MS: i64 = 5_000;
/// The speeds `<` and `>` step through, in percent.
pub const SPEEDS: [u16; 6] = [75, 100, 125, 150, 175, 200];
/// How long after the user acts that progress the player had already sent is
/// ignored.
const HOLD_OFF: Duration = Duration::from_millis(500);

/// A playback key. With nothing playing they do nothing: `x` starts a note.
pub fn on_key(state: &mut State, key: PlaybackKey) -> Vec<Effect> {
    if state.playing.is_none() {
        return vec![];
    }
    match key {
        PlaybackKey::Toggle => toggle(state),
        PlaybackKey::Back => seek_by(state, -STEP_MS),
        PlaybackKey::Forward => seek_by(state, STEP_MS),
        PlaybackKey::Slower => step_speed(state, false),
        PlaybackKey::Faster => step_speed(state, true),
    }
}

/// Whether the player takes controls; if it can't, say so.
fn controls_usable(state: &mut State) -> bool {
    let usable = state
        .playing
        .as_ref()
        .is_some_and(|p| p.controls != Some(false));
    if !usable {
        state.notice = Some(Notice::info(
            "This player can't pause, seek or change speed (mpv can)",
        ));
    }
    usable
}

fn toggle(state: &mut State) -> Vec<Effect> {
    if !controls_usable(state) {
        return vec![];
    }
    let now = Instant::now();
    let Some(playing) = state.playing.as_mut() else {
        return vec![];
    };
    let position = playing.position_at(now);
    playing.paused = !playing.paused;
    playing.move_to(position, now);
    playing.trust_player_after = Some(now + HOLD_OFF);
    vec![Effect::ControlAudio(AudioControl::Pause(playing.paused))]
}

/// Move `delta_ms` from where the note is now, kept inside the note.
fn seek_by(state: &mut State, delta_ms: i64) -> Vec<Effect> {
    if !controls_usable(state) {
        return vec![];
    }
    let now = Instant::now();
    let Some(playing) = state.playing.as_mut() else {
        return vec![];
    };
    let end = playing
        .duration_secs
        .map_or(i64::from(u32::MAX), |d| i64::from(d) * 1000);
    let target = i64::from(playing.position_at(now)) + delta_ms;
    let target = u32::try_from(target.clamp(0, end)).unwrap_or(0);
    playing.move_to(target, now);
    playing.trust_player_after = Some(now + HOLD_OFF);
    vec![Effect::ControlAudio(AudioControl::SeekTo(target))]
}

/// `<` and `>`: the next listed speed. It stays for the notes after this one.
fn step_speed(state: &mut State, faster: bool) -> Vec<Effect> {
    if !controls_usable(state) {
        return vec![];
    }
    let current = state.playback_speed;
    let next = if faster {
        SPEEDS.iter().find(|&&s| s > current)
    } else {
        SPEEDS.iter().rev().find(|&&s| s < current)
    };
    let Some(&percent) = next else {
        state.notice = Some(Notice::info(format!(
            "Already at the {} speed: {}",
            if faster { "highest" } else { "lowest" },
            format_speed(current)
        )));
        return vec![];
    };
    let now = Instant::now();
    state.playback_speed = percent;
    if let Some(playing) = state.playing.as_mut() {
        let position = playing.position_at(now);
        playing.speed_pct = percent;
        playing.move_to(position, now);
        playing.trust_player_after = Some(now + HOLD_OFF);
    }
    state.notice = Some(Notice::info(format!("Speed {}", format_speed(percent))));
    vec![Effect::ControlAudio(AudioControl::Speed(percent))]
}

/// The player told us whether it takes controls.
pub fn on_controls(state: &mut State, message: MessageRef, index: usize, available: bool) {
    let notify = !available && state.playback_speed != 100;
    let Some(playing) = state
        .playing
        .as_mut()
        .filter(|p| p.message == message && p.index == index)
    else {
        return;
    };
    playing.controls = Some(available);
    if !available {
        // It plays at normal speed and can't pause: don't pretend.
        let now = Instant::now();
        let position = playing.position_at(now);
        playing.speed_pct = 100;
        playing.paused = false;
        playing.move_to(position, now);
        if notify {
            state.notice = Some(Notice::info("This player can't change the speed (mpv can)"));
        }
    }
}

/// Where the player really is.
pub fn on_progress(
    state: &mut State,
    message: MessageRef,
    index: usize,
    position_ms: u32,
    duration_ms: Option<u32>,
    paused: bool,
    speed_pct: u16,
) {
    let now = Instant::now();
    let Some(playing) = state
        .playing
        .as_mut()
        .filter(|p| p.message == message && p.index == index)
    else {
        return;
    };
    playing.controls = Some(true);
    if playing.trust_player_after.is_some_and(|t| now < t) {
        return;
    }
    playing.trust_player_after = None;
    if playing.duration_secs.is_none() {
        playing.duration_secs = duration_ms.map(|ms| (ms + 500) / 1000);
    }
    playing.paused = paused;
    playing.speed_pct = speed_pct;
    playing.move_to(position_ms, now);
}
