//! What each store effect does (D113): the reducer's reads and writes
//! against the store, with the result as an `AppEvent`. The terminal app and
//! the web demo each run these one at a time and in order on their own
//! worker (so a `Persist` is done before a later `MarkRead` or
//! `LoadMessages`).

use faro_core::domain::ConversationId;
use faro_core::store::{Store, StoreError};

use super::event::{AppEvent, Effect, UpdateEvent};
use super::state::SessionRecord;
use super::update::PAGE;
use super::updates::Release;

/// `app_state` key of the conversation to reopen on start.
const LAST_OPEN: &str = "ui.last_open_conversation";
/// `app_state` key of the saved session record (`restore_session`).
const SESSION: &str = "ui.session";
/// `app_state` key of the reactions last sent from here, most recent first,
/// separated by spaces (D104).
const RECENT_REACTIONS: &str = "ui.recent_reactions";
/// `app_state` key of saved/pinned search queries, newline-separated (#26).
pub const SAVED_SEARCHES: &str = "ui.saved_searches";
/// `app_state` key of the last successful update check, in seconds since
/// the epoch (D148).
const UPDATES_CHECKED_AT: &str = "updates.checked_at";
/// `app_state` key of the newest release it found: `"<version> <published_at>"`.
const UPDATES_LATEST: &str = "updates.latest";

/// Run one store effect; what the app loop should hear back, if anything. A
/// failure is logged and reported as `AppEvent::StoreFailed`. Effects that
/// aren't the store's are dropped with an error in the log.
pub async fn execute(store: &Store, effect: Effect) -> Option<AppEvent> {
    match run(store, effect).await {
        Ok(event) => event,
        Err(error) => {
            tracing::warn!(%error, "store operation failed");
            Some(AppEvent::StoreFailed(error.to_string()))
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "flat dispatch table over every Store Effect variant"
)]
async fn run(store: &Store, effect: Effect) -> Result<Option<AppEvent>, StoreError> {
    Ok(match effect {
        Effect::LoadConversations => {
            let conversations = store.conversations().await?;
            let last_open = store
                .app_state(LAST_OPEN)
                .await?
                .and_then(|id| id.parse::<ConversationId>().ok());
            let recent_reactions = store
                .app_state(RECENT_REACTIONS)
                .await?
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            Some(AppEvent::Loaded {
                conversations,
                last_open,
                recent_reactions,
            })
        }
        Effect::LoadMessages(conversation) => Some(AppEvent::MessagesLoaded {
            conversation,
            messages: store.messages(conversation, None, PAGE).await?,
        }),
        Effect::LoadOlder {
            conversation,
            before,
        } => Some(AppEvent::OlderLoaded {
            conversation,
            messages: store.messages(conversation, Some(before), PAGE).await?,
        }),
        Effect::LoadMessagesAround {
            conversation,
            target,
        } => Some(AppEvent::MessagesAroundLoaded {
            conversation,
            target,
            messages: store
                .messages_around(conversation, target.sent_at, 100)
                .await?,
        }),
        Effect::LoadQuoteThread {
            conversation,
            target,
        } => Some(AppEvent::QuoteThreadLoaded {
            conversation,
            target,
            messages: store.quote_thread(conversation, target).await?,
        }),
        Effect::SearchMessages {
            conversation,
            query,
        } => Some(AppEvent::SearchResults {
            conversation,
            hits: store.search_messages(conversation, &query, 50).await?,
            query,
        }),
        Effect::LoadMessageReceipts {
            conversation,
            message,
        } => Some(AppEvent::MessageReceiptsLoaded {
            conversation,
            message,
            receipts: store.message_receipts(message).await?,
        }),
        Effect::ReadElsewhere(messages) => {
            let cleared = store.read_elsewhere(messages).await?;
            (!cleared.is_empty()).then_some(AppEvent::UnreadCleared(cleared))
        }
        Effect::SweepExpired(now) => {
            let sweep = store.sweep_expired(now).await?;
            let next_expiry = store.next_expiry().await?;
            Some(AppEvent::ExpiredSwept { sweep, next_expiry })
        }
        Effect::DeleteConversation(conversation) => {
            let attachment_paths = store.delete_conversation(conversation).await?;
            if attachment_paths.is_empty() {
                None
            } else {
                let next_expiry = store.next_expiry().await?;
                Some(AppEvent::ExpiredSwept {
                    sweep: faro_core::store::ExpiredSweep {
                        attachment_paths,
                        ..Default::default()
                    },
                    next_expiry,
                })
            }
        }
        Effect::LoadUpdateState => Some(load_update_state(store).await?),
        Effect::LoadSession => {
            let record = store
                .app_state(SESSION)
                .await?
                .as_deref()
                .and_then(SessionRecord::from_stored);
            Some(AppEvent::SessionLoaded(record))
        }
        Effect::Persist(_)
        | Effect::SaveAttachment { .. }
        | Effect::InlineLongText { .. }
        | Effect::SaveConversationState(..)
        | Effect::SaveDisappearingTimer(..)
        | Effect::MarkRead(_)
        | Effect::RememberOpen(_)
        | Effect::SaveSession(_)
        | Effect::SaveNickname(..)
        | Effect::SaveVerification(..)
        | Effect::SaveRecentReactions(_)
        | Effect::SaveSavedSearches(_)
        | Effect::SaveUpdateState { .. } => {
            write(store, effect).await?;
            None
        }
        Effect::Backend(_)
        | Effect::CheckForUpdate
        | Effect::Copy(_)
        | Effect::OpenUrl(_)
        | Effect::OpenFile(_)
        | Effect::PlayAudio { .. }
        | Effect::StopAudio
        | Effect::ControlAudio(_)
        | Effect::SaveToDownloads { .. }
        | Effect::ListFiles(_)
        | Effect::ListPictures
        | Effect::CheckCommand(_)
        | Effect::StageFile(_)
        | Effect::CheckPaste { .. }
        | Effect::CheckTerminal
        | Effect::ReadClipboardImage { .. }
        | Effect::CancelClipboardPaste
        | Effect::DiscardStagedImage(_)
        | Effect::Bell
        | Effect::DesktopNotify { .. }
        | Effect::ReleaseFocus
        | Effect::SaveSetting(_) => {
            tracing::error!("a non-store effect reached the store worker; dropped");
            None
        }
    })
}

/// What the last run knew about updates (D148).
async fn load_update_state(store: &Store) -> Result<AppEvent, StoreError> {
    Ok(AppEvent::Updates(UpdateEvent::StateLoaded {
        checked_at: store
            .app_state(UPDATES_CHECKED_AT)
            .await?
            .and_then(|t| t.trim().parse().ok()),
        latest: store
            .app_state(UPDATES_LATEST)
            .await?
            .as_deref()
            .and_then(Release::from_stored),
    }))
}

async fn write(store: &Store, effect: Effect) -> Result<(), StoreError> {
    match effect {
        Effect::Persist(event) => store.apply(*event).await,
        Effect::SaveAttachment {
            message,
            index,
            attachment,
        } => store.set_attachment(message, index, attachment).await,
        Effect::InlineLongText { message, body } => store.inline_long_text(message, body).await,
        Effect::SaveConversationState(conversation, state) => {
            store.set_conversation_state(conversation, *state).await
        }
        Effect::SaveDisappearingTimer(conversation, seconds) => {
            store.set_disappearing_timer(conversation, seconds).await
        }
        Effect::MarkRead(conversation) => store.mark_read(conversation).await,
        Effect::RememberOpen(conversation) => {
            store
                .set_app_state(LAST_OPEN, &conversation.to_string())
                .await
        }
        Effect::SaveSession(record) => store.set_app_state(SESSION, &record.to_stored()).await,
        Effect::SaveNickname(id, nickname) => store.set_nickname(id, nickname).await,
        Effect::SaveVerification(id, verified) => store.set_verification(id, verified).await,
        Effect::SaveRecentReactions(recent) => {
            store
                .set_app_state(RECENT_REACTIONS, &recent.join(" "))
                .await
        }
        Effect::SaveSavedSearches(saved) => {
            store.set_app_state(SAVED_SEARCHES, &saved.join("\n")).await
        }
        Effect::SaveUpdateState { checked_at, latest } => {
            store
                .set_app_state(UPDATES_CHECKED_AT, &checked_at.to_string())
                .await?;
            store
                .set_app_state(UPDATES_LATEST, &latest.to_stored())
                .await
        }
        Effect::LoadConversations
        | Effect::LoadSession
        | Effect::LoadUpdateState
        | Effect::CheckForUpdate
        | Effect::LoadMessages(_)
        | Effect::LoadOlder { .. }
        | Effect::LoadMessagesAround { .. }
        | Effect::SearchMessages { .. }
        | Effect::LoadMessageReceipts { .. }
        | Effect::LoadQuoteThread { .. }
        | Effect::ReadElsewhere(_)
        | Effect::SweepExpired(_)
        | Effect::DeleteConversation(_)
        | Effect::Backend(_)
        | Effect::Copy(_)
        | Effect::OpenUrl(_)
        | Effect::OpenFile(_)
        | Effect::PlayAudio { .. }
        | Effect::StopAudio
        | Effect::ControlAudio(_)
        | Effect::SaveToDownloads { .. }
        | Effect::ListFiles(_)
        | Effect::ListPictures
        | Effect::CheckCommand(_)
        | Effect::StageFile(_)
        | Effect::CheckPaste { .. }
        | Effect::CheckTerminal
        | Effect::ReadClipboardImage { .. }
        | Effect::CancelClipboardPaste
        | Effect::DiscardStagedImage(_)
        | Effect::Bell
        | Effect::DesktopNotify { .. }
        | Effect::ReleaseFocus
        | Effect::SaveSetting(_) => Ok(()),
    }
}
