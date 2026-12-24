//! Recording a voice note (D184): `Ctrl+R` starts, `Enter` stops and stages
//! it, `Esc` drops it; nothing is sent before `Enter` on the staged file.

use std::path::PathBuf;

use super::*;
use crate::app::event::{RecordControl, RecordingEvent};
use crate::app::state::{RecordingPhase, StagedAttachment, StagedVoice};

fn ctrl_r() -> AppEvent {
    key(KeyCode::Char('r'), KeyModifiers::CONTROL)
}

fn plain(code: KeyCode) -> AppEvent {
    key(code, KeyModifiers::NONE)
}

fn voice() -> StagedAttachment {
    StagedAttachment {
        path: PathBuf::from("/data/attachments/recording-20261224-101500.m4a"),
        name: "voice-20261224-101500.m4a".into(),
        content_type: "audio/aac".into(),
        size: 21_000,
        width: None,
        height: None,
        voice: Some(StagedVoice {
            duration_secs: 7,
            waveform: vec![1, 3, 5, 7, 5, 3, 1, 0, 2, 4, 6, 7, 5, 3, 2, 1],
        }),
    }
}

fn phase(state: &State) -> Option<RecordingPhase> {
    state.recording.as_ref().map(|r| r.phase)
}

/// A state with a recording that has been going on for a moment.
fn recording_state() -> State {
    let mut state = loaded_state();
    update(&mut state, ctrl_r());
    update(
        &mut state,
        AppEvent::Recording {
            id: 1,
            event: RecordingEvent::Started,
        },
    );
    state
}

fn from_recorder(state: &mut State, event: RecordingEvent) -> Vec<Effect> {
    update(state, AppEvent::Recording { id: 1, event })
}

#[test]
fn ctrl_r_starts_a_recording_in_the_open_chat() {
    let mut state = loaded_state();
    let open = state.open.as_ref().unwrap().id;
    let effects = update(&mut state, ctrl_r());
    assert_eq!(
        effects,
        vec![Effect::Record(RecordControl::Start { id: 1 })]
    );
    let recording = state.recording.as_ref().expect("a recording");
    assert_eq!(recording.conversation, open);
    assert_eq!(recording.phase, RecordingPhase::Starting);
    assert_eq!(state.focus, Focus::Input);
    // The microphone is on once audio comes.
    from_recorder(&mut state, RecordingEvent::Started);
    assert_eq!(phase(&state), Some(RecordingPhase::Recording));
}

#[test]
fn the_palette_records_too() {
    let mut state = loaded_state();
    update(&mut state, key(KeyCode::Char('p'), KeyModifiers::CONTROL));
    typed(&mut state, ">Record a voice");
    let effects = update(&mut state, plain(KeyCode::Enter));
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::Record(RecordControl::Start { id: 1 })]
        ),
        "{effects:?}"
    );
    assert_eq!(phase(&state), Some(RecordingPhase::Starting));
    assert!(state.palette.is_none());
}

#[test]
fn it_wont_record_where_the_microphone_isnt_yours() {
    for remote in [true, false] {
        let mut state = loaded_state();
        if remote {
            state.env.over_ssh = true;
        } else {
            state.env.emoji.mosh = true;
        }
        assert_eq!(update(&mut state, ctrl_r()), vec![]);
        assert_eq!(state.recording, None);
        let notice = state.notice.as_ref().expect("a notice");
        assert!(notice.text.contains("SSH or mosh"), "{}", notice.text);
        assert!(notice.text.contains("Send a file"), "{}", notice.text);
    }
}

#[test]
fn it_wont_start_over_an_attached_file_or_with_no_chat_open() {
    let mut state = loaded_state();
    state.open.as_mut().unwrap().staged_attachment = Some(voice());
    assert_eq!(update(&mut state, ctrl_r()), vec![]);
    assert!(
        state
            .notice
            .as_ref()
            .unwrap()
            .text
            .contains("already attached")
    );
    assert_eq!(state.recording, None);

    // With nothing open there's nowhere to attach it.
    let mut state = loaded_state();
    update(&mut state, plain(KeyCode::Esc));
    assert!(state.open.is_none());
    assert_eq!(update(&mut state, ctrl_r()), vec![]);
    assert_eq!(state.recording, None);
}

#[test]
fn the_meter_keeps_the_latest_bars_and_the_time() {
    let mut state = recording_state();
    from_recorder(
        &mut state,
        RecordingEvent::Levels {
            elapsed_ms: 300,
            levels: vec![1, 2, 3],
        },
    );
    let recording = state.recording.as_ref().unwrap();
    assert_eq!(recording.elapsed_ms, 300);
    assert_eq!(recording.levels, vec![1, 2, 3]);
    from_recorder(
        &mut state,
        RecordingEvent::Levels {
            elapsed_ms: 3_000,
            levels: (0..30).map(|i| i % 8).collect(),
        },
    );
    let recording = state.recording.as_ref().unwrap();
    assert_eq!(recording.levels.len(), 24);
    assert_eq!(recording.levels.last(), Some(&(29 % 8)));
    // Reports of a recording that was dropped are ignored.
    let before = state.recording.clone();
    update(
        &mut state,
        AppEvent::Recording {
            id: 99,
            event: RecordingEvent::Failed("old".into()),
        },
    );
    assert_eq!(state.recording, before);
}

#[test]
fn what_would_type_into_the_box_does_nothing_meanwhile() {
    let mut state = recording_state();
    typed(&mut state, "hello world");
    update(&mut state, plain(KeyCode::Backspace));
    update(&mut state, plain(KeyCode::Left));
    update(
        &mut state,
        AppEvent::Terminal(Event::Paste("pasted".into())),
    );
    assert!(state.open.as_ref().unwrap().input.is_empty());
    assert_eq!(phase(&state), Some(RecordingPhase::Recording));
}

#[test]
fn enter_or_ctrl_r_stops_and_the_file_waits_staged() {
    for stop in [plain(KeyCode::Enter), ctrl_r()] {
        let mut state = recording_state();
        let effects = update(&mut state, stop);
        assert_eq!(effects, vec![Effect::Record(RecordControl::Stop)]);
        assert_eq!(phase(&state), Some(RecordingPhase::Saving));
        // Keys while it saves do nothing more.
        assert_eq!(update(&mut state, plain(KeyCode::Enter)), vec![]);
        let effects = from_recorder(&mut state, RecordingEvent::Finished(Ok(voice())));
        assert_eq!(effects, vec![], "nothing is sent");
        assert_eq!(state.recording, None);
        assert_eq!(
            state.open.as_ref().unwrap().staged_attachment,
            Some(voice())
        );
    }
}

#[test]
fn sending_the_staged_recording_sends_a_voice_note() {
    let mut state = recording_state();
    update(&mut state, plain(KeyCode::Enter));
    from_recorder(&mut state, RecordingEvent::Finished(Ok(voice())));
    let effects = update(&mut state, plain(KeyCode::Enter));
    let sent = effects.iter().find_map(|e| {
        if let Effect::Backend(Command::Send { message, .. }) = e {
            Some(message)
        } else {
            None
        }
    });
    let attachment = &sent.expect("it is sent").attachments[0];
    assert!(attachment.voice_note);
    assert_eq!(attachment.content_type, "audio/aac");
    assert_eq!(attachment.path, voice().path);
    // And it shows as a voice note at once, with its length and waveform.
    let shown = &state
        .open
        .as_ref()
        .unwrap()
        .messages
        .last()
        .unwrap()
        .attachments[0];
    assert!(shown.is_voice_note());
    assert_eq!(shown.duration_secs, Some(7));
    assert_eq!(shown.waveform.as_ref().map(Vec::len), Some(16));
}

#[test]
fn esc_throws_the_recording_away_and_only_then_the_chat_closes() {
    let mut state = recording_state();
    let effects = update(&mut state, plain(KeyCode::Esc));
    assert_eq!(effects, vec![Effect::Record(RecordControl::Cancel)]);
    assert_eq!(state.recording, None);
    assert!(state.open.is_some(), "the chat stays open");
    assert_eq!(state.open.as_ref().unwrap().staged_attachment, None);
}

#[test]
fn failing_says_why_and_leaves_nothing_behind() {
    let mut state = recording_state();
    from_recorder(
        &mut state,
        RecordingEvent::Failed("Couldn't record: no such microphone".into()),
    );
    assert_eq!(state.recording, None);
    assert_eq!(
        state.notice.as_ref().unwrap().text,
        "Couldn't record: no such microphone"
    );
    // Too short is a notice as well.
    let mut state = recording_state();
    update(&mut state, plain(KeyCode::Enter));
    from_recorder(
        &mut state,
        RecordingEvent::Finished(Err("That was too short to send".into())),
    );
    assert_eq!(state.recording, None);
    assert_eq!(state.open.as_ref().unwrap().staged_attachment, None);
    assert!(state.notice.as_ref().unwrap().text.contains("too short"));
}

#[test]
fn leaving_the_chat_locking_or_quitting_drops_it() {
    // Another chat.
    let mut state = recording_state();
    let other = state
        .conversations
        .iter()
        .map(|c| c.id)
        .find(|id| Some(*id) != state.open.as_ref().map(|o| o.id))
        .unwrap();
    let effects = open_conversation(&mut state, other);
    assert!(effects.contains(&Effect::Record(RecordControl::Cancel)));
    assert_eq!(state.recording, None);
    // The file that was still being saved isn't kept.
    let mut state = recording_state();
    update(&mut state, plain(KeyCode::Enter));
    open_conversation(&mut state, other);
    let effects = from_recorder(&mut state, RecordingEvent::Finished(Ok(voice())));
    assert_eq!(effects, vec![]);
    // Closing the chat.
    let mut state = recording_state();
    let effects = crate::app::update::curation::close(&mut state);
    assert!(effects.contains(&Effect::Record(RecordControl::Cancel)));
    // Locking.
    let mut state = recording_state();
    let effects = update(&mut state, key(KeyCode::Char('l'), KeyModifiers::ALT));
    assert!(effects.contains(&Effect::Record(RecordControl::Cancel)));
    assert_eq!(state.recording, None);
    // Quitting.
    let mut state = recording_state();
    let effects = update(&mut state, key(KeyCode::Char('q'), KeyModifiers::CONTROL));
    assert!(effects.contains(&Effect::Record(RecordControl::Cancel)));
}

#[test]
fn a_finished_file_for_a_chat_that_was_left_is_deleted() {
    let mut state = recording_state();
    update(&mut state, plain(KeyCode::Enter));
    // The user got to another chat before the file was saved, and the
    // recorder's report reached us first.
    let id = state.recording.as_ref().unwrap().id;
    state.recording.as_mut().unwrap().conversation = ConversationId::Direct(fixtures::BOB);
    let effects = update(
        &mut state,
        AppEvent::Recording {
            id,
            event: RecordingEvent::Finished(Ok(voice())),
        },
    );
    assert_eq!(effects, vec![Effect::DiscardStagedImage(voice().path)]);
    assert_eq!(state.recording, None);
}

#[test]
fn a_voice_note_stops_by_itself_at_the_longest_length() {
    let mut state = recording_state();
    let effects = from_recorder(
        &mut state,
        RecordingEvent::Levels {
            elapsed_ms: crate::app::update::recording::MAX_MS,
            levels: vec![2],
        },
    );
    assert_eq!(effects, vec![Effect::Record(RecordControl::Stop)]);
    assert_eq!(phase(&state), Some(RecordingPhase::Saving));
}

#[test]
fn keys_with_modifiers_still_work_while_recording() {
    let mut state = recording_state();
    update(&mut state, key(KeyCode::Char('p'), KeyModifiers::CONTROL));
    assert!(state.palette.is_some(), "the palette opens");
    assert_eq!(phase(&state), Some(RecordingPhase::Recording));
}
