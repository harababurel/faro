//! Recording a voice note (D184).
//!
//! `Ctrl+R` in the message box starts recording through `Effect::Record`; the
//! native recorder reports loudness for the meter, and `Ctrl+R` or `Enter`
//! again stops it. The file then waits in the staged attachment bar like any
//! other, so nothing is sent before `Enter` and `Esc` drops it. The recording
//! belongs to the conversation it started in: leaving it, locking the screen
//! or quitting throws it away.

use crate::app::event::{Effect, RecordControl, RecordingEvent};
use crate::app::state::{Focus, Notice, Recording, RecordingPhase, State};
use crate::app::term_event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

/// The longest voice note faro records, in milliseconds. The recording is
/// kept in memory (32 KB a second) until it is saved.
pub const MAX_MS: u32 = 15 * 60 * 1000;
/// How many bars the live meter keeps.
pub const METER_BARS: usize = 24;

/// `Ctrl+R`: start a recording, or stop the one in progress.
pub fn toggle(state: &mut State) -> Vec<Effect> {
    match state.recording.as_ref().map(|r| r.phase) {
        None => start(state),
        Some(RecordingPhase::Starting | RecordingPhase::Recording) => stop(state),
        Some(RecordingPhase::Saving) => vec![],
    }
}

fn start(state: &mut State) -> Vec<Effect> {
    let Some(open) = state.open.as_ref() else {
        state.notice = Some(Notice::info("Open a chat to record a voice note in"));
        return vec![];
    };
    let conversation = open.id;
    if !state.can_play_audio() {
        state.notice = Some(Notice::info(
            "faro can't record over SSH or mosh: the microphone would be the server's. \
             Record on this computer and attach the file with “Send a file…”",
        ));
        return vec![];
    }
    if open.editing.is_some() {
        state.notice = Some(Notice::info("Finish or cancel the edit first"));
        return vec![];
    }
    if open.staged_attachment.is_some() || state.pasting.is_active() {
        state.notice = Some(Notice::info(
            "A file is already attached: send it, or press Esc to remove it",
        ));
        return vec![];
    }
    state.recordings += 1;
    let id = state.recordings;
    state.recording = Some(Recording {
        id,
        conversation,
        phase: RecordingPhase::Starting,
        elapsed_ms: 0,
        levels: Vec::new(),
    });
    state.focus = Focus::Input;
    state.notice = None;
    vec![Effect::Record(RecordControl::Start { id })]
}

/// Stop and attach the recording.
pub fn stop(state: &mut State) -> Vec<Effect> {
    let Some(recording) = state.recording.as_mut() else {
        return vec![];
    };
    if recording.phase == RecordingPhase::Saving {
        return vec![];
    }
    recording.phase = RecordingPhase::Saving;
    vec![Effect::Record(RecordControl::Stop)]
}

/// `Esc`: throw the recording away.
pub fn discard(state: &mut State) -> Vec<Effect> {
    leave(state).into_iter().collect()
}

/// Drop the recording, if there is one: for leaving the conversation, locking
/// the screen and quitting.
pub fn leave(state: &mut State) -> Option<Effect> {
    state.recording.take()?;
    Some(Effect::Record(RecordControl::Cancel))
}

/// Keys while a recording is on and the message box has the keyboard: `Enter`
/// stops it, `Esc` drops it; what would type into the box
/// does nothing. Everything with a modifier still works, so the palette, the
/// lock screen and `Ctrl+Q` do.
pub fn on_key(state: &mut State, key: KeyEvent) -> Option<Vec<Effect>> {
    state.recording.as_ref()?;
    if key.kind == KeyEventKind::Release {
        return None;
    }
    let plain = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
    match key.code {
        KeyCode::Enter if plain => Some(stop(state)),
        KeyCode::Esc if plain => Some(discard(state)),
        KeyCode::Char(_)
        | KeyCode::Backspace
        | KeyCode::Delete
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::Up
        | KeyCode::Down
        | KeyCode::Home
        | KeyCode::End
            if plain =>
        {
            Some(vec![])
        }
        KeyCode::Enter
        | KeyCode::Esc
        | KeyCode::Char(_)
        | KeyCode::Backspace
        | KeyCode::Delete
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::Up
        | KeyCode::Down
        | KeyCode::Home
        | KeyCode::End
        | KeyCode::Tab
        | KeyCode::BackTab
        | KeyCode::PageUp
        | KeyCode::PageDown
        | KeyCode::Insert
        | KeyCode::F(_)
        | KeyCode::Other => None,
    }
}

/// What the recorder reported.
pub fn on_event(state: &mut State, id: u64, event: RecordingEvent) -> Vec<Effect> {
    if state.recording.as_ref().is_none_or(|r| r.id != id) {
        return vec![];
    }
    match event {
        RecordingEvent::Started => {
            if let Some(recording) = state.recording.as_mut()
                && recording.phase == RecordingPhase::Starting
            {
                recording.phase = RecordingPhase::Recording;
            }
            vec![]
        }
        RecordingEvent::Levels { elapsed_ms, levels } => {
            let Some(recording) = state.recording.as_mut() else {
                return vec![];
            };
            if recording.phase == RecordingPhase::Starting {
                recording.phase = RecordingPhase::Recording;
            }
            recording.elapsed_ms = elapsed_ms;
            recording.levels.extend(levels);
            let extra = recording.levels.len().saturating_sub(METER_BARS);
            recording.levels.drain(..extra);
            if elapsed_ms >= MAX_MS && recording.phase == RecordingPhase::Recording {
                state.notice = Some(Notice::info("That's as long as a voice note can be here"));
                return stop(state);
            }
            vec![]
        }
        RecordingEvent::Failed(message) => {
            state.recording = None;
            state.notice = Some(Notice::error(message));
            vec![]
        }
        RecordingEvent::Finished(result) => {
            let Some(recording) = state.recording.take() else {
                return vec![];
            };
            match result {
                Ok(staged) => {
                    match state
                        .open
                        .as_mut()
                        .filter(|open| open.id == recording.conversation)
                    {
                        Some(open) => {
                            open.staged_attachment = Some(staged);
                            state.focus = Focus::Input;
                        }
                        // Left for another chat while it saved.
                        None => return vec![Effect::DiscardStagedImage(staged.path)],
                    }
                }
                Err(message) => state.notice = Some(Notice::error(message)),
            }
            vec![]
        }
    }
}
