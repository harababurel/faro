//! What flows into the reducer (`AppEvent`) and out of it (`Effect`), D22.

use std::path::PathBuf;

use faro_core::backend::{
    BackendError, BackendEvent, MessageRequestAction, OutgoingEdit, OutgoingMessage, ReactionChange,
};
use faro_core::clipboard::ReadError;
use faro_core::config::{SettingEdit, Voice};
use faro_core::domain::{
    AttachmentRef, ConversationId, LinkedDevice, Message, MessageBody, MessageRef, ServiceId,
    Timestamp, TranscriptSource, TypingState, VerificationState,
};
use faro_core::store::{ConversationState, ConversationSummary, RecipientReceipt, SearchHit};

use super::state::{Geometry, Notice};
use super::updates::Release;
use crate::theme::ThemeText;

#[derive(Debug)]
pub enum AppEvent {
    Terminal(crate::app::term_event::Event),
    Backend(BackendEvent),
    /// Startup data from the store.
    Loaded {
        conversations: Vec<ConversationSummary>,
        last_open: Option<ConversationId>,
        /// The reactions last sent from here, most recent first, as stored
        /// (D104).
        recent_reactions: Vec<String>,
    },
    /// The previous session record (`Effect::LoadSession`,
    /// `[conversations] restore_session`).
    SessionLoaded(Option<super::state::SessionRecord>),
    MessagesLoaded {
        conversation: ConversationId,
        messages: Vec<Message>,
    },
    /// A page of messages older than the first one loaded.
    OlderLoaded {
        conversation: ConversationId,
        messages: Vec<Message>,
    },
    /// A page of messages around a target message (`Effect::LoadMessagesAround`).
    MessagesAroundLoaded {
        conversation: ConversationId,
        target: MessageRef,
        messages: Vec<Message>,
    },
    /// A quote thread loaded for `Popup::Thread` (`Effect::LoadQuoteThread`, D166).
    QuoteThreadLoaded {
        conversation: ConversationId,
        target: MessageRef,
        messages: Vec<Message>,
    },
    /// Search hits across message bodies and transcripts (`Effect::SearchMessages`).
    SearchResults {
        conversation: Option<ConversationId>,
        query: String,
        hits: Vec<SearchHit>,
    },
    /// Per-recipient receipts loaded for `Popup::MessageInfo` (M12).
    MessageReceiptsLoaded {
        conversation: ConversationId,
        message: MessageRef,
        receipts: Vec<RecipientReceipt>,
    },
    /// The backend finished (or gave up) sending our message `sent_at`.
    SendResult {
        sent_at: Timestamp,
        result: Result<(), BackendError>,
    },
    /// The backend finished (or gave up) sending our reaction; on failure,
    /// `previous` is restored.
    ReactResult {
        conversation: ConversationId,
        target: MessageRef,
        previous: Option<String>,
        result: Result<(), BackendError>,
    },
    /// The backend finished (or gave up) editing our message.
    EditResult(Result<(), BackendError>),
    /// The backend finished (or gave up) deleting our message for everyone.
    DeleteResult(Result<(), BackendError>),
    /// Linked devices fetched from the backend (`Command::ListDevices`).
    DevicesListed(Result<Vec<LinkedDevice>, BackendError>),
    /// A linked device was unlinked (or unlinking failed) (`Command::UnlinkDevice`).
    DeviceUnlinked {
        id: u32,
        name: String,
        result: Result<(), BackendError>,
    },
    /// An attachment finished downloading (or failed) (D75).
    Fetched {
        conversation: ConversationId,
        message: MessageRef,
        index: usize,
        result: Result<AttachmentRef, BackendError>,
    },
    /// A `text/x-signal-plain` attachment finished downloading and was decoded
    /// as the full UTF-8 message body.
    LongTextFetched {
        conversation: ConversationId,
        message: MessageRef,
        index: usize,
        body: MessageBody,
    },
    /// The pictures folder was read (`Effect::ListPictures`, D160): each
    /// conversation faro already knows about, with its picture or `None`
    /// when it has none.
    PicturesListed(Vec<(ConversationId, Option<PathBuf>)>),
    /// A conversation's picture was fetched and saved (`Command::FetchPicture`,
    /// D160): `Ok(None)` when it has none.
    PictureFetched {
        conversation: ConversationId,
        result: Result<Option<PathBuf>, BackendError>,
    },
    /// A voice-note transcription finished (`Command::Transcribe`, D82).
    Transcribed {
        conversation: ConversationId,
        message: MessageRef,
        index: usize,
        result: Result<(String, TranscriptSource), String>,
    },
    /// Copying a downloaded attachment to `~/Downloads/` finished (D75).
    SavedToDownloads(Result<PathBuf, String>),
    /// Whether the local transcription command is installed (D145).
    CommandChecked {
        program: String,
        found: bool,
    },
    /// The voice note recorder (D184): `id` is the recording it speaks of, so
    /// what arrives after it was dropped is ignored.
    Recording {
        id: u64,
        event: RecordingEvent,
    },
    /// Directory entries read for the palette's file picker (`Level::AttachFile`, D77).
    FilesListed {
        query: String,
        entries: Vec<super::state::FileEntry>,
    },
    /// A file chosen in the palette was inspected and staged (D77).
    FileStaged(Result<super::state::StagedAttachment, String>),
    /// A pasted path candidate was checked on disk (D77). `None` means it is
    /// not a regular file, so `raw` should be pasted as text.
    PasteChecked {
        raw: String,
        staged: Option<super::state::StagedAttachment>,
    },
    /// A clipboard image read (`Ctrl+V`, D91) is over: the image to stage in
    /// `conversation`, or why not. The app loop makes a new `EventStream`
    /// first (input was paused for the read, D90).
    ClipboardImage {
        conversation: ConversationId,
        result: Result<super::state::StagedAttachment, ClipboardError>,
    },
    /// The clipboard has an image and the terminal is about to ask the user
    /// for permission: say whose prompt to answer (D150).
    ClipboardPrompt(super::state::TerminalName),
    /// Live decoded byte count while receiving `OSC 5522` image chunks.
    ClipboardProgress {
        bytes: u64,
    },
    /// The terminal tty has been released before an off-tty step (`SystemRead`
    /// or `Processing`), so the app loop can resume `EventStream` early.
    ClipboardStage(PasteStage),
    /// User cancelled mid-stream (`Esc` / `Ctrl+C`); UI clears immediately
    /// while the tty finishes draining remaining packets (`ClipboardDrained`).
    ClipboardCancelled,
    /// A late or cancelled clipboard reply was drained (D90); input resumes.
    ClipboardDrained,
    /// External audio playback finished or failed (D81).
    PlaybackFinished {
        message: MessageRef,
        index: usize,
        error: Option<String>,
    },
    /// Opening a link or attachment failed; the text is safe to show.
    OpenFailed(String),
    /// The platform can't do what an effect asked for (the web demo has no
    /// files or processes, D115); the text is safe to show.
    Unavailable(String),
    /// What's between faro and the user: mosh (D47), and who draws block
    /// glyphs (D58).
    TerminalChecked(super::state::Terminal),
    /// The config file changed and was read again (D48); the error is safe
    /// to show.
    ConfigRead(Result<String, String>),
    /// Writing a setting to the config file failed; the text is safe to show.
    SettingNotSaved(String),
    /// A file in the user's `themes/` directory changed; every theme file,
    /// read again (D54).
    ThemesRead(Vec<ThemeText>),
    /// A frame was drawn; this is where things ended up.
    Drawn(Geometry),
    /// A store operation failed; the text is safe to show (no message content).
    StoreFailed(String),
    /// Messages read on another device lowered these conversations' unread
    /// counts in the store by this much (D70); answers
    /// `Effect::ReadElsewhere`.
    UnreadCleared(Vec<(ConversationId, u32)>),
    /// Expired disappearing messages were swept from the store (D165); answers
    /// `Effect::SweepExpired`.
    ExpiredSwept {
        sweep: faro_core::store::ExpiredSweep,
        next_expiry: Option<Timestamp>,
    },
    /// Update checks (D148).
    Updates(UpdateEvent),
    /// A deadline from `State::next_deadline` passed.
    Tick,
    /// SIGTERM or SIGHUP (e.g. the tmux pane was closed), or the terminal went away.
    Shutdown,
}

/// What update checks hear back (D148).
#[derive(Debug)]
pub enum UpdateEvent {
    /// What the last run knew (`Effect::LoadUpdateState`): when GitHub was
    /// last asked (seconds since the epoch) and the newest release it named.
    StateLoaded {
        checked_at: Option<i64>,
        latest: Option<Release>,
    },
    /// GitHub's answer to `Effect::CheckForUpdate`; the error is safe to log.
    Checked(Result<Release, String>),
}

/// What the voice note recorder is told to do (D184).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordControl {
    /// Start recording as recording `id`.
    Start { id: u64 },
    /// Stop, encode and answer with the file to stage.
    Stop,
    /// Stop and throw the recording away.
    Cancel,
}

/// What the voice note recorder reports (D184).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordingEvent {
    /// The microphone is on: audio is coming in.
    Started,
    /// Loudness of what came in since the last report, `0..=7` per 100 ms,
    /// and how much has been recorded.
    Levels { elapsed_ms: u32, levels: Vec<u8> },
    /// Stopped and saved: the file to stage, or why there is none.
    Finished(Result<super::state::StagedAttachment, String>),
    /// It can't record, or stopped doing so.
    Failed(String),
}

/// Work the reducer asks for; run by the effects worker (`effects.rs`, store
/// work) or the command task (`commands.rs`, `Effect::Backend`), whose results
/// come back as `AppEvent`s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Answered with `AppEvent::Loaded`.
    LoadConversations,
    /// Answered with `AppEvent::MessagesLoaded`.
    LoadMessages(ConversationId),
    /// Answered with `AppEvent::OlderLoaded`.
    LoadOlder {
        conversation: ConversationId,
        before: MessageRef,
    },
    /// Answered with `AppEvent::MessagesAroundLoaded` (M12).
    LoadMessagesAround {
        conversation: ConversationId,
        target: MessageRef,
    },
    /// Answered with `AppEvent::QuoteThreadLoaded` (D166).
    LoadQuoteThread {
        conversation: ConversationId,
        target: MessageRef,
    },
    /// Answered with `AppEvent::SearchResults` (M12).
    SearchMessages {
        conversation: Option<ConversationId>,
        query: String,
    },
    /// Answered with `AppEvent::MessageReceiptsLoaded` (M12).
    LoadMessageReceipts {
        conversation: ConversationId,
        message: MessageRef,
    },
    Persist(Box<BackendEvent>),
    /// Record an attachment's status and dimensions in the store (D75).
    SaveAttachment {
        message: MessageRef,
        index: usize,
        attachment: AttachmentRef,
    },
    /// Fold a downloaded `text/x-signal-plain` attachment into `message.body`
    /// and remove its attachment row from the store.
    InlineLongText {
        message: MessageRef,
        body: MessageBody,
    },
    MarkRead(ConversationId),
    /// Apply messages read on another device to the unread counts (D70);
    /// answered with `AppEvent::UnreadCleared` if any count dropped.
    ReadElsewhere(Vec<MessageRef>),
    /// Hard-delete messages whose `expires_at <= now` from the store (D165);
    /// answered with `AppEvent::ExpiredSwept`.
    SweepExpired(Timestamp),
    /// Store the disappearing-message timer (`seconds`) for a conversation (D165).
    SaveDisappearingTimer(ConversationId, Option<u32>),
    /// Delete every message in `conversation` from the store (D176).
    DeleteConversation(ConversationId),
    /// Store hide/archive/pin/mute/draft for a conversation.
    SaveConversationState(ConversationId, Box<ConversationState>),
    /// Reopen this conversation on the next start.
    RememberOpen(ConversationId),
    /// Read the previous session record (`ui.session`,
    /// `[conversations] restore_session`); answered with
    /// `AppEvent::SessionLoaded`.
    LoadSession,
    /// Store the current session record (`ui.session`).
    SaveSession(super::state::SessionRecord),
    /// Store someone's nickname, or remove it (`None`) (D65).
    SaveNickname(ServiceId, Option<String>),
    /// Store someone's safety-number verification state and clear `key_changed` (D163).
    SaveVerification(ServiceId, VerificationState),
    /// Store the reactions last sent from here, most recent first (D104).
    SaveRecentReactions(Vec<String>),
    /// Store the user's saved/pinned search queries (#26).
    SaveSavedSearches(Vec<String>),
    /// Read what the last run knew about updates (D148); answered with
    /// `UpdateEvent::StateLoaded`.
    LoadUpdateState,
    /// Remember a successful update check (D148): when (seconds since the
    /// epoch) and the release GitHub named.
    SaveUpdateState {
        checked_at: i64,
        latest: Release,
    },
    /// Ask GitHub for the latest release (D148); answered with
    /// `UpdateEvent::Checked`. Only the terminal app does this.
    CheckForUpdate,
    /// Write a setting to the config file (D48); routed to the config writer.
    SaveSetting(SettingEdit),
    /// Ask the backend to do something; routed to the command task.
    Backend(Command),
    /// Put text on the clipboard (OSC 52; works over SSH and tmux).
    Copy(String),
    /// Open an http(s) link with the system's opener.
    OpenUrl(String),
    /// Open a local file with the system's opener (local session only, D75).
    OpenFile(PathBuf),
    /// Play a downloaded voice note with an external player (local session
    /// only, D81). Answered with `AppEvent::PlaybackFinished`.
    PlayAudio {
        message: MessageRef,
        index: usize,
        path: PathBuf,
        player: String,
    },
    /// Stop any currently playing voice note (D81).
    StopAudio,
    /// Copy a downloaded attachment into `~/Downloads/`, numbering collisions
    /// (D75). Answered with `AppEvent::SavedToDownloads`.
    SaveToDownloads {
        source: PathBuf,
        file_name: Option<String>,
        content_type: String,
    },
    /// List a directory for the palette's file picker (`Level::AttachFile`, D77).
    /// Answered with `AppEvent::FilesListed`.
    ListFiles(String),
    /// Read the pictures folder (D160). Answered with
    /// `AppEvent::PicturesListed`.
    ListPictures,
    /// Look for a program on `PATH` (the local transcription command, D145).
    /// Answered with `AppEvent::CommandChecked`.
    CheckCommand(String),
    /// Start, pause, stop or drop the voice note being recorded (D184).
    /// Answered with `AppEvent::Recording`.
    Record(RecordControl),
    /// Inspect and stage a local file to send in the open conversation (D77).
    /// Answered with `AppEvent::FileStaged`.
    StageFile(PathBuf),
    /// Check off the UI thread whether a single-line pasted path names a
    /// regular file (D77). Answered with `AppEvent::PasteChecked`.
    CheckPaste {
        raw: String,
        path: PathBuf,
    },
    /// Look at the terminal (mosh, kitty); answered with
    /// `AppEvent::TerminalChecked` (D47, D58).
    CheckTerminal,
    /// Read an image from the clipboard for `conversation` (D91, D150). The
    /// app loop pauses input and answers with `AppEvent::ClipboardImage`.
    /// `system`: the computer's own clipboard may be read when the terminal
    /// can't share its own (`[media] paste_from_system`).
    ReadClipboardImage {
        conversation: ConversationId,
        system: bool,
    },
    /// Abort an in-progress clipboard image read (`Esc` / `Ctrl+C`).
    CancelClipboardPaste,
    /// Unlink a staged clipboard file that arrived after cancellation.
    DiscardStagedImage(PathBuf),
    /// Ring the terminal bell (D49).
    Bell,
    /// Send a desktop notification through the terminal (OSC 99 / OSC 777) or
    /// native OS notifier (DESIGN.md §8).
    DesktopNotify {
        title: String,
        body: String,
    },
    /// `Escape` had nothing left to dismiss (WEBSITE.md §4.3): the host may
    /// release keyboard focus. The terminal app ignores it (faro keeps its
    /// own focus); the web demo blurs the canvas so the page takes keys.
    ReleaseFocus,
}

/// Work for the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Answered with `AppEvent::SendResult`. The message is already stored
    /// locally as `Sending`.
    Send {
        conversation: ConversationId,
        message: OutgoingMessage,
    },
    /// Answered with `AppEvent::ReactResult`. Already applied locally;
    /// `previous` is what to restore if it fails.
    React {
        conversation: ConversationId,
        target: MessageRef,
        change: ReactionChange,
        previous: Option<String>,
    },
    /// Answered with `AppEvent::EditResult`. Already applied locally.
    Edit {
        conversation: ConversationId,
        target: MessageRef,
        edit: OutgoingEdit,
    },
    /// Answered with `AppEvent::DeleteResult`. Already applied locally.
    DeleteForEveryone {
        conversation: ConversationId,
        target: MessageRef,
    },
    /// Download an attachment and write it to `attachments/` (`0600`, D75).
    /// Answered with `AppEvent::Fetched`.
    Fetch {
        conversation: ConversationId,
        message: MessageRef,
        index: usize,
        attachment: AttachmentRef,
    },
    /// Fetch a conversation's picture and save it in the pictures folder
    /// (D160). Answered with `AppEvent::PictureFetched`.
    FetchPicture(ConversationId),
    /// Transcribe a downloaded voice note (`local` or `remote`, D82).
    /// Answered with `AppEvent::Transcribed`.
    Transcribe {
        conversation: ConversationId,
        message: MessageRef,
        index: usize,
        path: PathBuf,
        /// How long the note is, if known: the local timeout grows with it (D145).
        duration_secs: Option<u32>,
        voice: Voice,
    },
    /// Messages that have been seen (D42): a read sync to our other devices,
    /// and read receipts to their senders unless `receipts` is off. No
    /// answer; failures are only logged.
    MarkRead {
        messages: Vec<MessageRef>,
        receipts: bool,
    },
    /// Our typing indicator (D42). No answer; failures are only logged.
    Typing {
        conversation: ConversationId,
        state: TypingState,
    },
    /// Save someone's safety-number verification state in the backend and sync
    /// it to other linked devices (D163). No answer; failures are only logged.
    SetVerification {
        peer: ServiceId,
        verified: VerificationState,
    },
    /// Set or clear the disappearing-message timer for a conversation (D165).
    /// No answer; failures are only logged.
    SetDisappearingTimer {
        conversation: ConversationId,
        seconds: Option<u32>,
    },
    /// Sync a message-request response or block/unblock change across our
    /// linked devices (D176). No answer; failures are only logged.
    RespondMessageRequest {
        conversation: ConversationId,
        action: MessageRequestAction,
    },
    /// Delete expired messages from the backend's own message store so they
    /// cannot be replayed on restart (D165). No answer; failures are only logged.
    PurgeExpired(Vec<(ConversationId, MessageRef)>),
    /// List linked devices on this account (`Level::Devices`). Answered with
    /// `AppEvent::DevicesListed`.
    ListDevices,
    /// Unlink a device (`id`) from this account. Answered with
    /// `AppEvent::DeviceUnlinked`.
    UnlinkDevice { id: u32, name: String },
}

/// Off-tty clipboard step after `Tty` has let go of `stdin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteStage {
    /// Reading from the local OS clipboard (`wl-paste` / `xclip` / `osascript`).
    SystemRead,
    /// Converting (e.g. TIFF → PNG) and saving the image file to disk.
    Processing,
}

/// Why no image was staged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardError {
    /// Cancelled by the user (`Esc` or `Ctrl+C`).
    Cancelled,
    /// faro runs over SSH and the terminal can't share its clipboard (D150).
    OverSsh,
    /// The terminal can't share its clipboard and reading the computer's own
    /// is turned off (`[media] paste_from_system = false`, D150).
    SystemOff,
    /// No `wl-paste` or `xclip` to read the computer's clipboard with.
    NeedsTool,
    /// No desktop session (no Wayland or X11 display) to read a clipboard
    /// from.
    NoDesktop,
    /// mosh relays the screen, not the bytes: the request never arrives.
    Mosh,
    /// The clipboard has no image type faro can send.
    NoImage,
    /// The type list never came.
    NoAnswer,
    /// The prompt wasn't answered in time.
    PromptTimedOut,
    Read(ReadError),
    /// Reading the tty or saving the file failed.
    Failed(String),
}

impl ClipboardError {
    /// What the footer says.
    pub fn notice(&self) -> Notice {
        match self {
            Self::Cancelled => Notice::info("Clipboard paste cancelled"),
            Self::OverSsh => {
                Notice::warning("Pasting images over SSH needs kitty or a newer Ghostty")
            }
            Self::SystemOff => Notice::warning(
                "This terminal can't paste images (Settings › Paste from the system clipboard is off)",
            ),
            Self::NeedsTool => Notice::warning("Install wl-clipboard (or xclip) to paste images"),
            Self::NoDesktop => Notice::warning("No desktop clipboard to paste images from"),
            Self::Mosh => Notice::warning("Pasting images doesn't work over mosh"),
            Self::NoImage => Notice::info("No image on the clipboard"),
            Self::NoAnswer => Notice::warning("No answer from the terminal"),
            Self::PromptTimedOut => {
                Notice::warning("No answer: the clipboard prompt wasn't answered")
            }
            Self::Read(ReadError::Denied) => Notice::info("Clipboard access denied"),
            Self::Read(ReadError::Busy) => Notice::warning("The clipboard is busy; try again"),
            Self::Read(ReadError::Unavailable) => {
                Notice::warning("The terminal can't share its clipboard here")
            }
            Self::Read(ReadError::TooLarge { limit }) => Notice::warning(format!(
                "Image too large (over {})",
                faro_core::domain::format_byte_size(u64::try_from(*limit).unwrap_or(u64::MAX))
            )),
            Self::Read(ReadError::Malformed(_) | ReadError::Incomplete) => {
                Notice::warning("The image didn't arrive intact; try again")
            }
            Self::Read(error) => Notice::warning(format!("Couldn't paste the image: {error}")),
            Self::Failed(error) => Notice::error(format!("Couldn't paste the image: {error}")),
        }
    }
}
