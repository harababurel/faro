//! faro's own database: message history, conversations and UI state (DESIGN §6).
//!
//! The store runs as one task that owns the only connection (D22). The rest
//! of the app holds a cheap, cloneable [`Store`] handle and talks to the task over a
//! channel, so nothing outside this module ever waits on SQLite directly.
//!
//! Two engines serve the same requests: SQLite (`db.rs`, the `sqlite` feature,
//! the native app) and memory (`mem.rs`, always built, the web demo, M13). The
//! test suite runs against both.
//!
//! Applying the same backend event twice is harmless: duplicates are ignored,
//! receipts never regress and only newer edits win.

use std::collections::HashMap;
#[cfg(feature = "sqlite")]
use std::path::Path;
use std::path::PathBuf;
#[cfg(feature = "sqlite")]
use std::str::FromStr as _;

#[cfg(feature = "sqlite")]
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqliteSynchronous};
use tokio::sync::{mpsc, oneshot};

use crate::backend::{BackendEvent, IdentityUpdate};
use crate::domain::{
    AttachmentRef, Contact, ConversationId, DeliveryStatus, Group, IdentityRecord, Message,
    MessageBody, MessageRef, PhoneNumber, ServiceId, Timestamp, VerificationState,
};
#[cfg(feature = "sqlite")]
use crate::paths;

mod codec;
#[cfg(feature = "sqlite")]
mod db;
mod mem;
pub mod search;
#[cfg(test)]
#[cfg(feature = "sqlite")]
mod tests;

#[cfg(feature = "sqlite")]
use db::Db;
use mem::Mem;

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[cfg(feature = "sqlite")]
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[cfg(feature = "sqlite")]
    #[error("database migration failed: {0}")]
    Migration(#[from] sqlx::migrate::MigrateError),
    #[error("could not prepare the database file: {0}")]
    Io(#[from] std::io::Error),
    /// A stored value failed validation; names the column.
    #[error("corrupt value in the database: {0}")]
    Corrupt(&'static str),
    /// A value is too large to store; names what it was.
    #[error("value out of range: {0}")]
    OutOfRange(&'static str),
    /// The store task has stopped (closed, or failed to start).
    #[error("the store is closed")]
    Closed,
    /// The database belongs to the other profile (D87).
    #[error(transparent)]
    Profile(#[from] ProfileMismatch),
}

/// Which world a database belongs to (D87): kept in `app_state` under
/// [`PROFILE_KEY`] so a demo never opens real history and a real run never
/// opens demo data, whatever paths they were given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// `faro demo`: the mock backend's fake world.
    Demo,
    /// A linked Signal account.
    Signal,
}

/// `app_state` key of the database's [`Profile`].
pub const PROFILE_KEY: &str = "profile";

/// `app_state` key of the owning Signal account's [`ServiceId`] (ACI).
/// Recorded on startup and link so `faro link` refuses to mix a different
/// Signal account into an existing `faro.db`.
pub const ACCOUNT_ACI_KEY: &str = "account.aci";

impl Profile {
    /// The database form.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Demo => "demo",
            Self::Signal => "signal",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "demo" => Some(Self::Demo),
            "signal" => Some(Self::Signal),
            _ => None,
        }
    }
}

/// Why [`Store::claim_profile`] refused a database (D87).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProfileMismatch {
    /// A real run was pointed at the demo's database.
    #[error("this is a demo database: run `faro demo` to use it")]
    DemoDatabase,
    /// The demo was pointed at a Signal account's database.
    #[error("this database belongs to a Signal account; `faro demo` never opens it")]
    SignalDatabase,
    /// The demo was pointed at a database with history from before profiles.
    #[error(
        "this database already has history and isn't marked as a demo database; \
         `faro demo` never opens it"
    )]
    UnmarkedHistory,
    /// Marked by something this version doesn't know.
    #[error("this database is marked as `{0}`, which this version of faro doesn't know")]
    Unknown(String),
}

/// What a database says about its [`Profile`] (D87).
pub(super) enum StoredProfile {
    /// No tables at all: a brand-new (or empty) file.
    #[cfg_attr(
        not(feature = "sqlite"),
        expect(dead_code, reason = "only the SQLite engine has files")
    )]
    New,
    /// No profile yet; `empty` if it holds no history or app state either.
    Unmarked { empty: bool },
    /// The stored value, possibly one this version doesn't know.
    Marked(String),
}

/// Whether a database may be used as `wanted`: `Ok(true)` if it still has to
/// be marked, `Ok(false)` if it already is (D87).
pub(super) fn decide(wanted: Profile, stored: StoredProfile) -> Result<bool, ProfileMismatch> {
    match stored {
        StoredProfile::Marked(text) => match (wanted, Profile::parse(&text)) {
            (Profile::Demo, Some(Profile::Demo)) | (Profile::Signal, Some(Profile::Signal)) => {
                Ok(false)
            }
            (Profile::Signal, Some(Profile::Demo)) => Err(ProfileMismatch::DemoDatabase),
            (Profile::Demo, Some(Profile::Signal)) => Err(ProfileMismatch::SignalDatabase),
            (Profile::Demo | Profile::Signal, None) => Err(ProfileMismatch::Unknown(text)),
        },
        // History from before profiles existed is a real account's; the demo
        // only takes a database with nothing in it.
        StoredProfile::Unmarked { empty: false } if wanted == Profile::Demo => {
            Err(ProfileMismatch::UnmarkedHistory)
        }
        StoredProfile::New | StoredProfile::Unmarked { .. } => Ok(true),
    }
}

/// One row of the conversation list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversationSummary {
    pub id: ConversationId,
    /// Contact or group name, if known. The UI falls back to the phone number or ID.
    pub title: Option<String>,
    /// Direct conversations only, if known.
    pub phone: Option<PhoneNumber>,
    /// Newest message's send time; `None` if there are no messages yet.
    pub last_activity: Option<Timestamp>,
    /// The newest message, shown under the name when message previews are
    /// on (D154); `None` if there are no messages yet.
    pub last_message: Option<Message>,
    pub unread: u32,
    /// Active disappearing-message timer in seconds (`None` when off, D165).
    pub disappearing_timer: Option<u32>,
    pub state: ConversationState,
}

/// Result of sweeping expired disappearing messages from the store (D165).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExpiredSweep {
    /// `(conversation, message_ref)` of every expired message removed.
    pub messages: Vec<(ConversationId, MessageRef)>,
    /// Local attachment paths (`AttachmentStatus::Downloaded`) that belonged
    /// to the removed messages and should be unlinked from disk.
    pub attachment_paths: Vec<PathBuf>,
    /// Updated `(conversation, last_activity, last_message, unread)` for
    /// every conversation that lost at least one message.
    pub conversations: Vec<(ConversationId, Option<Timestamp>, Option<Message>, u32)>,
}

/// Per-conversation UI state, local to this device.
#[expect(
    clippy::struct_excessive_bools,
    reason = "orthogonal per-conversation curation flags mirroring SQLite columns"
)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversationState {
    pub hidden: bool,
    pub archived: bool,
    /// Position among pinned conversations (lower first); `None` if not pinned.
    pub pinned: Option<u32>,
    pub muted_until: Option<Timestamp>,
    pub draft: Option<MessageBody>,
    /// On the allowlist: still shown while allowlist mode is on.
    pub allowed: bool,
    /// What notifies while not muted (D49).
    pub notify: NotifyLevel,
    /// Whether remote voice note transcription is allowed in this chat (M10, D82).
    pub remote_transcription: RemoteTranscription,
    /// Unaccepted message request: quarantined in Archive with receipts,
    /// typing indicators and auto-downloads suppressed until accepted (D176).
    pub request: bool,
    /// Blocked conversation: quarantined in Archive and silenced (D176).
    pub blocked: bool,
}

/// Which new messages in a conversation notify (bell, window title), D49.
/// A mute silences everything whatever the level.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum NotifyLevel {
    #[default]
    All,
    /// Only messages that mention us (D72). They ring the bell but don't
    /// count in the window title.
    Mentions,
}

/// Whether a conversation is permitted to send voice notes to a remote
/// transcription endpoint (`[voice] transcribe = "remote"`, D82).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RemoteTranscription {
    /// Never send this conversation's audio to a remote endpoint (the default).
    #[default]
    Disallowed,
    /// Permitted to use remote transcription once global consent is given.
    Allowed,
}

impl RemoteTranscription {
    pub fn is_allowed(self) -> bool {
        matches!(self, Self::Allowed)
    }

    pub fn as_bool(self) -> bool {
        self.is_allowed()
    }

    pub fn from_bool(allowed: bool) -> Self {
        if allowed {
            Self::Allowed
        } else {
            Self::Disallowed
        }
    }
}

impl NotifyLevel {
    /// The database form.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Mentions => "mentions",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "all" => Some(Self::All),
            "mentions" => Some(Self::Mentions),
            _ => None,
        }
    }
}

impl ConversationState {
    /// `muted_until` for a mute with no end.
    pub const MUTED_FOREVER: Timestamp = Timestamp::from_millis(9_223_372_036_854_775_807);

    /// Whether the conversation is muted at `now`.
    pub fn muted_at(&self, now: Timestamp) -> bool {
        self.muted_until.is_some_and(|until| until > now)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreStats {
    pub conversations: u64,
    pub messages: u64,
}

/// Per-recipient delivery or read receipt for an outgoing message (M12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecipientReceipt {
    pub recipient: ServiceId,
    pub status: DeliveryStatus,
    pub updated_at: Timestamp,
}

/// One full-text search hit across message bodies and voice note transcripts (M12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub conversation: ConversationId,
    pub message: Message,
    pub matched_transcript: Option<String>,
}

/// Handle to the store task. Cheap to clone; the task stops when [`Store::close`]
/// is called or every handle is dropped.
#[derive(Debug, Clone)]
pub struct Store {
    requests: mpsc::Sender<Request>,
}

/// Requests queued beyond this make callers wait (backpressure), not grow memory.
const QUEUE: usize = 256;

type Reply<T> = oneshot::Sender<Result<T>>;

enum Request {
    Apply(Box<BackendEvent>, Reply<()>),
    UpsertContacts(Vec<Contact>, Reply<()>),
    UpsertGroups(Vec<Group>, Reply<()>),
    Conversations(Reply<Vec<ConversationSummary>>),
    Messages {
        conversation: ConversationId,
        before: Option<MessageRef>,
        limit: u32,
        reply: Reply<Vec<Message>>,
    },
    MessagesAround {
        conversation: ConversationId,
        target: Timestamp,
        radius: u32,
        reply: Reply<Vec<Message>>,
    },
    QuoteThread {
        conversation: ConversationId,
        target: MessageRef,
        reply: Reply<Vec<Message>>,
    },
    SearchMessages {
        conversation: Option<ConversationId>,
        query: String,
        limit: u32,
        reply: Reply<Vec<SearchHit>>,
    },
    MessageReceipts(MessageRef, Reply<Vec<RecipientReceipt>>),
    SetConversationState(ConversationId, Box<ConversationState>, Reply<()>),
    SetAttachment(MessageRef, usize, Box<AttachmentRef>, Reply<()>),
    InlineLongText(MessageRef, MessageBody, Reply<()>),
    MarkRead(ConversationId, Reply<()>),
    ReadElsewhere(Vec<MessageRef>, Reply<Vec<(ConversationId, u32)>>),
    FailUnsent(Reply<u64>),
    ClaimProfile(Profile, Reply<()>),
    AppState(String, Reply<Option<String>>),
    SetAppState(String, String, Reply<()>),
    RemoveAppState(String, Reply<()>),
    Nicknames(Reply<HashMap<ServiceId, String>>),
    SetNickname(ServiceId, Option<String>, Reply<()>),
    Identities(Reply<HashMap<ServiceId, IdentityRecord>>),
    UpsertIdentities(Vec<IdentityUpdate>, Reply<()>),
    SetVerification(ServiceId, VerificationState, Reply<()>),
    UpsertDisappearingTimers(Vec<(ConversationId, u32)>, Reply<()>),
    SetDisappearingTimer(ConversationId, Option<u32>, Reply<()>),
    DeleteConversation(ConversationId, Reply<Vec<PathBuf>>),
    SweepExpired(Timestamp, Reply<ExpiredSweep>),
    NextExpiry(Reply<Option<Timestamp>>),
    Stats(Reply<StoreStats>),
    Close(Reply<()>),
}

impl Store {
    /// Open (creating if needed) the database at `path` for `profile` and
    /// start the store task. The parent directory must exist. A new file is
    /// created as `0600`.
    ///
    /// An existing database that belongs to the other profile is refused
    /// before anything touches it (no permission change, journal mode switch
    /// or migration); one that fits is marked as `profile` once it's up to
    /// date ([`Store::claim_profile`], D87).
    #[cfg(feature = "sqlite")]
    pub async fn open(path: &Path, profile: Profile) -> Result<Self> {
        let owned: PathBuf = path.to_owned();
        let exists = tokio::task::spawn_blocking(move || paths::exists(&owned))
            .await
            .map_err(|e| StoreError::Io(std::io::Error::other(e)))??;
        if exists {
            Db::check_profile(path, profile).await?;
        }
        let owned: PathBuf = path.to_owned();
        // SQLite creates its `-wal`/`-shm` files with the database file's mode, so
        // creating the file ourselves keeps all three private.
        tokio::task::spawn_blocking(move || paths::open_private_append(&owned))
            .await
            .map_err(|e| StoreError::Io(std::io::Error::other(e)))??;
        let mut options = SqliteConnectOptions::new()
            .filename(path)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true);
        if let Some(pragma) = crate::vault::faro_db_pragma_for(path) {
            options = options.pragma("key", pragma);
        }
        let store = Self::start(&options).await?;
        store.claim_profile(profile).await?;
        Ok(store)
    }

    /// The profile the database at `path` is marked with, read without
    /// changing anything; `None` if it isn't marked (D87). For `faro demo
    /// --fresh`, which only deletes a demo database.
    #[cfg(feature = "sqlite")]
    pub async fn profile_of(path: &Path) -> Result<Option<Profile>> {
        db::profile_of(path).await
    }

    /// The Signal account ACI that owns the database at `path`, read without
    /// changing anything; `None` if the file doesn't exist or has no recorded
    /// owner yet.
    #[cfg(feature = "sqlite")]
    pub async fn account_aci_of(path: &Path) -> Result<Option<ServiceId>> {
        db::account_aci_of(path).await
    }

    /// A throwaway SQLite database in memory, for tests.
    #[cfg(feature = "sqlite")]
    pub async fn open_in_memory() -> Result<Self> {
        let options = SqliteConnectOptions::from_str("sqlite::memory:")?.foreign_keys(true);
        Self::start(&options).await
    }

    #[cfg(feature = "sqlite")]
    async fn start(options: &SqliteConnectOptions) -> Result<Self> {
        let db = Db::open(options).await?;
        Ok(Self::serving(Engine::Sqlite(db)))
    }

    /// A store on the in-memory engine (no SQLite): the web demo's (M13).
    /// Nothing outlives the store. Starts the store task, so it must be called
    /// where [`crate::rt::spawn`] works.
    pub fn memory() -> Self {
        Self::serving(Engine::Memory(Mem::default()))
    }

    fn serving(engine: Engine) -> Self {
        let (requests, queue) = mpsc::channel(QUEUE);
        // Runs until every `Store` handle is dropped; the handle isn't needed.
        let _server = crate::rt::spawn(serve(engine, queue));
        Self { requests }
    }

    /// Persist a backend event. Transient events (connection, typing, errors) are ignored.
    pub async fn apply(&self, event: BackendEvent) -> Result<()> {
        self.call(|reply| Request::Apply(Box::new(event), reply))
            .await
    }

    /// Insert or update contacts; each gets a (possibly empty) direct conversation.
    pub async fn upsert_contacts(&self, contacts: Vec<Contact>) -> Result<()> {
        self.call(|reply| Request::UpsertContacts(contacts, reply))
            .await
    }

    /// Insert or update groups, replacing their titles and member lists.
    pub async fn upsert_groups(&self, groups: Vec<Group>) -> Result<()> {
        self.call(|reply| Request::UpsertGroups(groups, reply))
            .await
    }

    /// All conversations: pinned first, then by most recent activity, then empty ones.
    pub async fn conversations(&self) -> Result<Vec<ConversationSummary>> {
        self.call(Request::Conversations).await
    }

    /// Up to `limit` messages older than `before` (the newest ones if `None`),
    /// oldest first. Pass the first message of a page as `before` to get the
    /// previous page.
    pub async fn messages(
        &self,
        conversation: ConversationId,
        before: Option<MessageRef>,
        limit: u32,
    ) -> Result<Vec<Message>> {
        self.call(|reply| Request::Messages {
            conversation,
            before,
            limit,
            reply,
        })
        .await
    }

    /// Up to `radius` messages at or before `target` plus up to `radius`
    /// messages after `target` in `conversation`, ordered oldest first (M12).
    pub async fn messages_around(
        &self,
        conversation: ConversationId,
        target: Timestamp,
        radius: u32,
    ) -> Result<Vec<Message>> {
        self.call(|reply| Request::MessagesAround {
            conversation,
            target,
            radius,
            reply,
        })
        .await
    }

    /// Walk up the quote chain from `target` in `conversation` to the root
    /// message (or missing root reference) and return the root plus every
    /// direct and transitive quote-reply in chronological order (D166).
    pub async fn quote_thread(
        &self,
        conversation: ConversationId,
        target: MessageRef,
    ) -> Result<Vec<Message>> {
        self.call(|reply| Request::QuoteThread {
            conversation,
            target,
            reply,
        })
        .await
    }

    /// Search non-deleted messages matching all whitespace-separated tokens of
    /// `query` in `body` or attachment `transcript`, ordered newest first (M12).
    pub async fn search_messages(
        &self,
        conversation: Option<ConversationId>,
        query: &str,
        limit: u32,
    ) -> Result<Vec<SearchHit>> {
        let query = query.to_owned();
        self.call(|reply| Request::SearchMessages {
            conversation,
            query,
            limit,
            reply,
        })
        .await
    }

    /// Per-recipient delivery and read receipts for `message`, ordered by
    /// `updated_at` ascending (M12).
    pub async fn message_receipts(&self, message: MessageRef) -> Result<Vec<RecipientReceipt>> {
        self.call(|reply| Request::MessageReceipts(message, reply))
            .await
    }

    pub async fn set_conversation_state(
        &self,
        conversation: ConversationId,
        state: ConversationState,
    ) -> Result<()> {
        self.call(|reply| Request::SetConversationState(conversation, Box::new(state), reply))
            .await
    }

    /// Update the status and dimensions of the `index`-th attachment on
    /// `message` (e.g. after downloading and decoding it).
    pub async fn set_attachment(
        &self,
        message: MessageRef,
        index: usize,
        attachment: AttachmentRef,
    ) -> Result<()> {
        self.call(|reply| Request::SetAttachment(message, index, Box::new(attachment), reply))
            .await
    }

    /// Replace `message`'s truncated inline body with the full UTF-8 body from
    /// its `text/x-signal-plain` attachment and delete that attachment row.
    pub async fn inline_long_text(&self, message: MessageRef, body: MessageBody) -> Result<()> {
        self.call(|reply| Request::InlineLongText(message, body, reply))
            .await
    }

    pub async fn mark_read(&self, conversation: ConversationId) -> Result<()> {
        self.call(|reply| Request::MarkRead(conversation, reply))
            .await
    }

    /// Messages read on another device (D70): lower each conversation's
    /// unread count to the incoming messages after the newest one read, and
    /// return how much each count dropped (conversations that didn't change
    /// are left out). Messages the store doesn't have are ignored.
    pub async fn read_elsewhere(
        &self,
        messages: Vec<MessageRef>,
    ) -> Result<Vec<(ConversationId, u32)>> {
        self.call(|reply| Request::ReadElsewhere(messages, reply))
            .await
    }

    /// Mark outgoing messages still "sending" as failed and return how many.
    /// Call on startup: a send that was in flight when faro stopped has an
    /// unknown outcome, and showing it as failed lets the user retry it.
    pub async fn fail_unsent(&self) -> Result<u64> {
        self.call(Request::FailUnsent).await
    }

    /// Check that the database belongs to `profile`, marking it if it isn't
    /// marked yet (D87). [`Store::open`] does this (after a read-only check
    /// before migrating); in-memory stores can call it directly.
    ///
    /// - [`Profile::Signal`]: refuses a demo database; an unmarked one is
    ///   real history (from before profiles existed) and is marked `signal`.
    /// - [`Profile::Demo`]: refuses anything not marked `demo`, except a
    ///   brand-new empty database, which it marks `demo`.
    ///
    /// A refusal is [`StoreError::Profile`].
    pub async fn claim_profile(&self, profile: Profile) -> Result<()> {
        self.call(|reply| Request::ClaimProfile(profile, reply))
            .await
    }

    /// A small piece of app state (last open conversation, panel sizes…).
    pub async fn app_state(&self, key: &str) -> Result<Option<String>> {
        let key = key.to_owned();
        self.call(|reply| Request::AppState(key, reply)).await
    }

    pub async fn set_app_state(&self, key: &str, value: &str) -> Result<()> {
        let (key, value) = (key.to_owned(), value.to_owned());
        self.call(|reply| Request::SetAppState(key, value, reply))
            .await
    }

    /// Forget a piece of app state (e.g. a preference that moved to the
    /// config file).
    pub async fn remove_app_state(&self, key: &str) -> Result<()> {
        let key = key.to_owned();
        self.call(|reply| Request::RemoveAppState(key, reply)).await
    }

    pub async fn stats(&self) -> Result<StoreStats> {
        self.call(Request::Stats).await
    }

    /// Everyone the user gave a nickname (D65).
    pub async fn nicknames(&self) -> Result<HashMap<ServiceId, String>> {
        self.call(Request::Nicknames).await
    }

    /// Give someone a nickname, or take it away (`None`).
    pub async fn set_nickname(&self, id: ServiceId, nickname: Option<String>) -> Result<()> {
        self.call(|reply| Request::SetNickname(id, nickname, reply))
            .await
    }

    /// Everyone whose safety number or verification state is recorded (D163).
    pub async fn identities(&self) -> Result<HashMap<ServiceId, IdentityRecord>> {
        self.call(Request::Identities).await
    }

    /// Record safety numbers and optional synced verification states from the
    /// backend, flagging any changed safety numbers (D163).
    pub async fn upsert_identities(&self, updates: Vec<IdentityUpdate>) -> Result<()> {
        self.call(|reply| Request::UpsertIdentities(updates, reply))
            .await
    }

    /// Record a user-chosen verification state (or approval of a changed key),
    /// clearing `key_changed` (D163).
    pub async fn set_verification(&self, id: ServiceId, verified: VerificationState) -> Result<()> {
        self.call(|reply| Request::SetVerification(id, verified, reply))
            .await
    }

    /// Record active disappearing-message timers reported by the backend on
    /// startup (D165).
    pub async fn upsert_disappearing_timers(
        &self,
        timers: Vec<(ConversationId, u32)>,
    ) -> Result<()> {
        self.call(|reply| Request::UpsertDisappearingTimers(timers, reply))
            .await
    }

    /// Set or clear (`None` or `Some(0)`) the disappearing-message timer for
    /// `conversation` (D165).
    pub async fn set_disappearing_timer(
        &self,
        conversation: ConversationId,
        seconds: Option<u32>,
    ) -> Result<()> {
        self.call(|reply| Request::SetDisappearingTimer(conversation, seconds, reply))
            .await
    }

    /// Delete every message in `conversation` (cascading to reactions,
    /// attachments, mentions and receipts), clear its `request` flag and draft,
    /// and return local downloaded attachment paths to unlink from disk (D176).
    pub async fn delete_conversation(&self, conversation: ConversationId) -> Result<Vec<PathBuf>> {
        self.call(|reply| Request::DeleteConversation(conversation, reply))
            .await
    }

    /// Hard-delete every message whose disappearing countdown has reached or
    /// passed `now`, cascading to reactions, attachments, mentions and
    /// receipts, and recomputing affected conversation summaries (D165).
    pub async fn sweep_expired(&self, now: Timestamp) -> Result<ExpiredSweep> {
        self.call(|reply| Request::SweepExpired(now, reply)).await
    }

    /// Earliest expiration timestamp among messages with a running countdown
    /// (`None` if no message is currently ticking, D165).
    pub async fn next_expiry(&self) -> Result<Option<Timestamp>> {
        self.call(Request::NextExpiry).await
    }

    /// Stop the store task and close the database cleanly (checkpointing the WAL).
    /// Other handles get [`StoreError::Closed`] afterwards.
    pub async fn close(self) -> Result<()> {
        self.call(Request::Close).await
    }

    async fn call<T>(&self, request: impl FnOnce(Reply<T>) -> Request) -> Result<T> {
        let (reply, response) = oneshot::channel();
        self.requests
            .send(request(reply))
            .await
            .map_err(|_| StoreError::Closed)?;
        response.await.map_err(|_| StoreError::Closed)?
    }
}

/// The engine behind a [`Store`].
enum Engine {
    #[cfg(feature = "sqlite")]
    Sqlite(Db),
    Memory(Mem),
}

/// Close the engine (flush and close SQLite; nothing to do in memory).
#[cfg_attr(
    not(feature = "sqlite"),
    expect(clippy::unused_async, reason = "only the SQLite engine awaits")
)]
async fn close(engine: Engine) -> Result<()> {
    match engine {
        #[cfg(feature = "sqlite")]
        Engine::Sqlite(db) => db.close().await,
        Engine::Memory(_) => Ok(()),
    }
}

/// Run the same operation on either engine (SQLite's are async).
macro_rules! call {
    ($engine:expr, $method:ident($($arg:expr),*)) => {
        match $engine {
            #[cfg(feature = "sqlite")]
            Engine::Sqlite(db) => db.$method($($arg),*).await,
            Engine::Memory(mem) => mem.$method($($arg),*),
        }
    };
}

/// The store task: handle requests one at a time until closed or every handle is gone.
async fn serve(mut engine: Engine, mut queue: mpsc::Receiver<Request>) {
    while let Some(request) = queue.recv().await {
        if let Some(reply) = handle(&mut engine, request).await {
            queue.close();
            // The caller may have stopped waiting; nothing to do then.
            let _ = reply.send(close(engine).await);
            return;
        }
    }
    if let Err(error) = close(engine).await {
        tracing::warn!(%error, "closing the store failed");
    }
}

/// Handle one request. Returns the reply channel if it was `Close`.
#[expect(
    clippy::too_many_lines,
    reason = "flat dispatch table over every Store Request variant"
)]
#[cfg_attr(
    not(feature = "sqlite"),
    expect(clippy::unused_async, reason = "only the SQLite engine awaits")
)]
async fn handle(engine: &mut Engine, request: Request) -> Option<Reply<()>> {
    // A caller that stopped waiting (dropped its future) just misses the reply,
    // hence the ignored `send` results.
    match request {
        Request::Apply(event, reply) => {
            let _ = reply.send(call!(engine, apply(*event)));
        }
        Request::UpsertContacts(contacts, reply) => {
            let _ = reply.send(call!(engine, upsert_contacts(&contacts)));
        }
        Request::UpsertGroups(groups, reply) => {
            let _ = reply.send(call!(engine, upsert_groups(&groups)));
        }
        Request::Conversations(reply) => {
            let _ = reply.send(call!(engine, conversations()));
        }
        Request::Messages {
            conversation,
            before,
            limit,
            reply,
        } => {
            let _ = reply.send(call!(engine, messages(conversation, before, limit)));
        }
        Request::MessagesAround {
            conversation,
            target,
            radius,
            reply,
        } => {
            let _ = reply.send(call!(engine, messages_around(conversation, target, radius)));
        }
        Request::QuoteThread {
            conversation,
            target,
            reply,
        } => {
            let _ = reply.send(call!(engine, quote_thread(conversation, target)));
        }
        Request::SearchMessages {
            conversation,
            query,
            limit,
            reply,
        } => {
            let _ = reply.send(call!(engine, search_messages(conversation, &query, limit)));
        }
        Request::MessageReceipts(message, reply) => {
            let _ = reply.send(call!(engine, message_receipts(message)));
        }
        Request::SetConversationState(conversation, state, reply) => {
            let _ = reply.send(call!(engine, set_conversation_state(conversation, &state)));
        }
        Request::SetAttachment(message, index, attachment, reply) => {
            let _ = reply.send(call!(engine, set_attachment(message, index, &attachment)));
        }
        Request::InlineLongText(message, body, reply) => {
            let _ = reply.send(call!(engine, inline_long_text(message, &body)));
        }
        Request::MarkRead(conversation, reply) => {
            let _ = reply.send(call!(engine, mark_read(conversation)));
        }
        Request::ReadElsewhere(messages, reply) => {
            let _ = reply.send(call!(engine, read_elsewhere(&messages)));
        }
        Request::FailUnsent(reply) => {
            let _ = reply.send(call!(engine, fail_unsent()));
        }
        Request::ClaimProfile(profile, reply) => {
            let _ = reply.send(call!(engine, claim_profile(profile)));
        }
        Request::AppState(key, reply) => {
            let _ = reply.send(call!(engine, app_state(&key)));
        }
        Request::SetAppState(key, value, reply) => {
            let _ = reply.send(call!(engine, set_app_state(&key, &value)));
        }
        Request::RemoveAppState(key, reply) => {
            let _ = reply.send(call!(engine, remove_app_state(&key)));
        }
        Request::Stats(reply) => {
            let _ = reply.send(call!(engine, stats()));
        }
        Request::Nicknames(reply) => {
            let _ = reply.send(call!(engine, nicknames()));
        }
        Request::SetNickname(id, nickname, reply) => {
            let _ = reply.send(call!(engine, set_nickname(id, nickname.as_deref())));
        }
        Request::Identities(reply) => {
            let _ = reply.send(call!(engine, identities()));
        }
        Request::UpsertIdentities(updates, reply) => {
            let _ = reply.send(call!(engine, upsert_identities(&updates)));
        }
        Request::SetVerification(id, verified, reply) => {
            let _ = reply.send(call!(engine, set_verification(id, verified)));
        }
        Request::UpsertDisappearingTimers(timers, reply) => {
            let _ = reply.send(call!(engine, upsert_disappearing_timers(&timers)));
        }
        Request::SetDisappearingTimer(conversation, seconds, reply) => {
            let _ = reply.send(call!(engine, set_disappearing_timer(conversation, seconds)));
        }
        Request::DeleteConversation(conversation, reply) => {
            let _ = reply.send(call!(engine, delete_conversation(conversation)));
        }
        Request::SweepExpired(now, reply) => {
            let _ = reply.send(call!(engine, sweep_expired(now)));
        }
        Request::NextExpiry(reply) => {
            let _ = reply.send(call!(engine, next_expiry()));
        }
        Request::Close(reply) => return Some(reply),
    }
    None
}
