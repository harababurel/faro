//! What each messaging command does (D113): the reducer's backend commands
//! run against any `Backend`, with the result as an `AppEvent`. The terminal
//! app and the web demo each run these one at a time and in order on their
//! own command task; downloads and transcription are theirs (files, processes
//! and memory differ).

use faro_core::backend::Backend;

use super::event::{AppEvent, Command};

/// Run one command; what the app loop should hear back, if anything.
/// Outgoing attachments must already be where the backend can read them.
/// `Fetch`, `FetchPicture` and `Transcribe` aren't run here: they return
/// `None`.
pub async fn execute<B: Backend>(backend: &B, command: Command) -> Option<AppEvent> {
    let event = match command {
        Command::Send {
            conversation,
            message,
        } => {
            let sent_at = message.sent_at;
            let result = backend.send(conversation, message).await;
            if let Err(error) = &result {
                tracing::warn!(%error, %conversation, "sending failed");
            }
            AppEvent::SendResult { sent_at, result }
        }
        Command::React {
            conversation,
            target,
            change,
            previous,
        } => {
            let result = backend.react(conversation, target, change).await;
            if let Err(error) = &result {
                tracing::warn!(%error, %conversation, "reacting failed");
            }
            AppEvent::ReactResult {
                conversation,
                target,
                previous,
                result,
            }
        }
        Command::Edit {
            conversation,
            target,
            edit,
        } => {
            let result = backend.edit(conversation, target, edit).await;
            if let Err(error) = &result {
                tracing::warn!(%error, %conversation, "editing message failed");
            }
            AppEvent::EditResult(result)
        }
        Command::DeleteForEveryone {
            conversation,
            target,
        } => {
            let result = backend.delete_for_everyone(conversation, target).await;
            if let Err(error) = &result {
                tracing::warn!(%error, %conversation, "deleting message failed");
            }
            AppEvent::DeleteResult(result)
        }
        Command::ListDevices => {
            let result = backend.devices().await;
            if let Err(error) = &result {
                tracing::warn!(%error, "listing linked devices failed");
            }
            AppEvent::DevicesListed(result)
        }
        Command::UnlinkDevice { id, name } => {
            let result = backend.unlink_device(id).await;
            if let Err(error) = &result {
                tracing::warn!(%error, id, "unlinking device failed");
            }
            AppEvent::DeviceUnlinked { id, name, result }
        }
        command @ (Command::Fetch { .. }
        | Command::Transcribe { .. }
        | Command::FetchPicture(_)
        | Command::MarkRead { .. }
        | Command::MarkDelivered { .. }
        | Command::Typing { .. }
        | Command::SetVerification { .. }
        | Command::SetDisappearingTimer { .. }
        | Command::RespondMessageRequest { .. }
        | Command::PurgeExpired(_)) => {
            execute_quiet(backend, command).await;
            return None;
        }
    };
    Some(event)
}

async fn execute_quiet<B: Backend>(backend: &B, command: Command) {
    match command {
        Command::MarkRead { messages, receipts } => {
            if let Err(error) = backend.mark_read(&messages, receipts).await {
                let what = if receipts {
                    "sending read receipts failed"
                } else {
                    "sending read sync failed"
                };
                tracing::warn!(%error, count = messages.len(), "{what}");
            }
        }
        Command::MarkDelivered { messages } => {
            if let Err(error) = backend.mark_delivered(&messages).await {
                tracing::warn!(%error, count = messages.len(), "sending delivery receipts failed");
            }
        }
        Command::Typing {
            conversation,
            state,
        } => {
            if let Err(error) = backend.send_typing(conversation, state).await {
                tracing::debug!(%error, %conversation, "sending a typing indicator failed");
            }
        }
        Command::SetVerification { peer, verified } => {
            if let Err(error) = backend.set_verification(peer, verified).await {
                tracing::warn!(%error, %peer, "updating verification state failed");
            }
        }
        Command::SetDisappearingTimer {
            conversation,
            seconds,
        } => {
            if let Err(error) = backend.set_disappearing_timer(conversation, seconds).await {
                tracing::warn!(%error, %conversation, "updating disappearing timer failed");
            }
        }
        Command::RespondMessageRequest {
            conversation,
            action,
        } => {
            if let Err(error) = backend.respond_message_request(conversation, action).await {
                tracing::warn!(%error, %conversation, ?action, "syncing message request response failed");
            }
        }
        Command::PurgeExpired(messages) => {
            if let Err(error) = backend.purge_expired(&messages).await {
                tracing::warn!(%error, count = messages.len(), "purging expired messages from backend failed");
            }
        }
        Command::Fetch { .. }
        | Command::Transcribe { .. }
        | Command::FetchPicture(_)
        | Command::Send { .. }
        | Command::React { .. }
        | Command::Edit { .. }
        | Command::DeleteForEveryone { .. }
        | Command::ListDevices
        | Command::UnlinkDevice { .. } => {}
    }
}
