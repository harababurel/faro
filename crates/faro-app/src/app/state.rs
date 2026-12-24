//! Everything the UI shows. Changed only by the reducer (`update.rs`); read by the
//! views (`ui/`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::time::Duration;

use faro_core::backend::{BackendEvent, Capabilities};
use faro_core::config::{
    ActiveSkin, BubbleStyle, ColorChoice, Config, InlineImages, MessageDensity, Skin,
    TimestampFormat, TranscribeMode,
};
use faro_core::domain::{
    AttachmentRef, BodyPart, CallKind, CallState, ConnectionState, Contact, ConversationId,
    Direction, Group, GroupId, IdentityRecord, LinkedDevice, Mention, Message, MessageBody,
    MessageRef, Quote, ServiceId, StyleSpan, StyledSegment, SystemEvent, TextStyle, Timestamp,
    format_disappearing_timer, mention_parts, styled_parts,
};
use faro_core::rt::Instant;
use faro_core::store::{ConversationSummary, NotifyLevel, Profile, RecipientReceipt};
use ratatui::layout::Rect;

use super::input::Input;
use super::keymap::Keymap;
use super::palette::{Palette, PaletteCommand, SettingChoice};
use crate::theme::{ColorDepth, UserThemes};

/// Signal clients stop showing a typing indicator after this long without an update.
pub const TYPING_TIMEOUT: Duration = Duration::from_secs(15);
/// A draft is saved this long after the last edit (and on switching or quitting).
pub const DRAFT_SAVE_DELAY: Duration = Duration::from_secs(1);
/// After this long without an edit we tell the others we stopped typing (D42).
pub const TYPING_PAUSE: Duration = Duration::from_secs(3);
/// While typing goes on, "started typing" is repeated this often, so the
/// others' indicators don't time out (`TYPING_TIMEOUT`).
pub const TYPING_REFRESH: Duration = Duration::from_secs(10);
/// At most one terminal bell this often, so a flood doesn't ring on and on (D49).
pub const BELL_INTERVAL: Duration = Duration::from_secs(2);
/// Informational notices ("Copied") disappear after this long.
pub const INFO_NOTICE_TIME: Duration = Duration::from_secs(3);
/// Signal's default reactions, in its order. The reaction picker's quick row
/// shows the reactions last sent from here first and fills the rest of its
/// `REACTIONS.len()` slots with these (D104).
pub const REACTIONS: [&str; 6] = ["❤️", "👍", "👎", "😂", "😮", "😢"];

/// The same emoji, with or without variation selectors (`❤` and `❤️`):
/// clients differ on whether they send U+FE0F.
pub fn same_emoji(a: &str, b: &str) -> bool {
    let plain = |s: &'_ str| s.chars().filter(|c| *c != '\u{fe0f}').collect::<String>();
    a == b || plain(a) == plain(b)
}

/// At most this many attachments download at the same time (D75).
pub const MAX_DOWNLOADS_IN_FLIGHT: usize = 3;
/// Auto-download size ceiling: 25 MB (D75). Larger files wait for `d`.
pub const AUTO_DOWNLOAD_LIMIT: u64 = 25 * 1024 * 1024;
/// Maximum size of an outgoing attachment: 100 MB, Signal's limit (D77).
pub const MAX_ATTACHMENT_SIZE: u64 = 100 * 1024 * 1024;
/// The mute picker's choices: label and length (`None`: until unmuted).
pub const MUTE_CHOICES: [(&str, Option<Duration>); 5] = [
    ("1 hour", Some(Duration::from_hours(1))),
    ("8 hours", Some(Duration::from_hours(8))),
    ("1 day", Some(Duration::from_hours(24))),
    ("1 week", Some(Duration::from_hours(7 * 24))),
    ("Until unmuted", None),
];
/// The disappearing-messages timer picker's choices (D165): label and seconds (`None`: off).
pub const DISAPPEARING_CHOICES: [(&str, Option<u32>); 7] = [
    ("Off", None),
    ("5 minutes", Some(5 * 60)),
    ("1 hour", Some(60 * 60)),
    ("8 hours", Some(8 * 60 * 60)),
    ("1 day", Some(24 * 60 * 60)),
    ("1 week", Some(7 * 24 * 60 * 60)),
    ("4 weeks", Some(28 * 24 * 60 * 60)),
];
/// Choices in `Popup::ConfirmRemoteTranscription` (D82): label and shortcut key.
pub const REMOTE_CONSENT_CHOICES: [(&str, &str); 3] = [
    ("Allow for this conversation", "1"),
    ("Transcribe this voice note once", "2"),
    ("Never for this conversation", "3"),
];

/// An attachment queued to download (D75).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadJob {
    pub conversation: ConversationId,
    pub message: MessageRef,
    pub index: usize,
    pub attachment: AttachmentRef,
}

/// A local file attached to the next message in the open conversation (D77).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedAttachment {
    pub path: PathBuf,
    pub name: String,
    pub content_type: String,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// A voice note currently playing in an external audio player (D81, D183).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayingVoiceNote {
    pub conversation: ConversationId,
    pub message: MessageRef,
    pub index: usize,
    /// Where in the note the player was at `anchor`, in milliseconds. The
    /// reducer extrapolates from here; the player corrects it now and then.
    pub position_ms: u32,
    pub anchor: Instant,
    /// How fast it plays, in percent (100 = normal).
    pub speed_pct: u16,
    pub paused: bool,
    /// Whether the player takes pause, seek and speed; `None` until it says.
    pub controls: Option<bool>,
    /// Progress reports from the player are ignored until then, so one that
    /// was on its way when the user seeked doesn't jerk the position back.
    pub trust_player_after: Option<Instant>,
    pub elapsed_secs: u32,
    pub duration_secs: Option<u32>,
}

impl PlayingVoiceNote {
    /// The position at `now`, in milliseconds.
    pub fn position_at(&self, now: Instant) -> u32 {
        let position = if self.paused {
            self.position_ms
        } else {
            let wall = now.saturating_duration_since(self.anchor).as_millis();
            let moved = wall * u128::from(self.speed_pct) / 100;
            self.position_ms
                .saturating_add(u32::try_from(moved).unwrap_or(u32::MAX))
        };
        match self.duration_secs {
            Some(total) if total > 0 => position.min(total.saturating_mul(1000)),
            Some(_) | None => position,
        }
    }

    /// Bring `elapsed_secs` up to date.
    pub fn refresh(&mut self, now: Instant) {
        self.elapsed_secs = self.position_at(now) / 1000;
    }

    /// Start over from `position_ms` at `now`.
    pub fn move_to(&mut self, position_ms: u32, now: Instant) {
        self.position_ms = position_ms;
        self.anchor = now;
        self.refresh(now);
    }

    /// When the shown second changes next; never while paused or once the
    /// note is over (the player's finish then comes by itself).
    pub fn next_tick(&self) -> Option<Instant> {
        if self.paused || self.duration_secs.is_some_and(|d| self.elapsed_secs >= d) {
            return None;
        }
        let boundary = (self.elapsed_secs + 1).saturating_mul(1000);
        let media_ms = u64::from(boundary.saturating_sub(self.position_ms));
        let wall_ms = media_ms * 100 / u64::from(self.speed_pct.max(1));
        Some(self.anchor + Duration::from_millis(wall_ms.max(1)))
    }
}

/// One entry in a folder listed for the palette's file picker (D77).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    /// What query string entering this folder should set in the palette.
    pub dir_query: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Conversations' pictures (D160): what the pictures folder holds and what
/// is being fetched. Each picture is fetched once and kept; `faro
/// refresh-pictures` empties the folder so they're fetched again.
#[derive(Debug, Default)]
pub struct Pictures {
    /// The folder has been read: until then nothing is fetched, so a
    /// picture already on disk isn't fetched again.
    pub listed: bool,
    /// Pictures on disk.
    pub files: HashMap<ConversationId, PathBuf>,
    /// Conversations known to have no picture.
    pub none: HashSet<ConversationId>,
    /// Being fetched now.
    pub fetching: HashSet<ConversationId>,
    /// Couldn't be fetched this run (offline, not allowed, no profile key
    /// yet); tried again next run.
    pub failed: HashSet<ConversationId>,
}

#[derive(Debug)]
pub struct State {
    /// This account.
    pub me: ServiceId,
    pub contacts: HashMap<ServiceId, Contact>,
    pub groups: HashMap<GroupId, Group>,
    /// Safety numbers and verification state per person (D163).
    pub identities: HashMap<ServiceId, IdentityRecord>,
    /// Names the user gave people, shown instead of theirs (D65).
    pub nicknames: HashMap<ServiceId, String>,
    /// Names (lowercased) that more than one person goes by; those people
    /// get a short tag after their name (D65). Kept by `recount_names`.
    pub names_clash: HashSet<String>,
    /// Every known conversation, in display order (see `sort_conversations`).
    pub conversations: Vec<ConversationSummary>,
    /// The conversation list hasn't arrived from the store yet.
    pub loading: bool,
    /// Backend events that came before the store's list, applied on top of it
    /// when it arrives (D92): the list is read before they are stored, so
    /// applying them first would let the list wipe them out.
    pub early_events: Vec<BackendEvent>,
    pub open: Option<OpenConversation>,
    pub connection: ConnectionState,
    pub typing: HashMap<ConversationId, Vec<Typist>>,
    pub panels: Panels,
    pub layout: MessageLayout,
    /// Which pane keys go to (Tab cycles).
    pub focus: Focus,
    pub sidebar: SidebarScroll,
    /// Dragging the conversation list's border (D156).
    pub resize: SidebarResize,
    /// How fast voice notes play, in percent (100 = normal): the last speed
    /// chosen with `<` and `>`, kept until faro closes (D183).
    pub playback_speed: u16,
    /// Which conversations the sidebar lists (D41).
    pub list: ConversationList,
    /// Where things were on the last frame, for mouse hits and page sizes.
    pub geometry: Geometry,
    pub notice: Option<Notice>,
    /// A menu or picker over the message area; takes the keys while open.
    pub popup: Option<Popup>,
    pub env: Environment,
    /// What each key does (D43).
    pub keymap: Keymap,
    /// The command palette, while open (D44); takes the keys.
    pub palette: Option<Palette>,
    /// Commands last run from the palette, most recent first.
    pub recent_commands: Vec<PaletteCommand>,
    /// Reactions last sent from here, most recent first, at most
    /// `REACTIONS.len()` (D104); kept in `app_state`.
    pub recent_reactions: Vec<String>,
    /// Saved/pinned search queries (`Level::Search`, #26); kept in `app_state`.
    pub saved_searches: Vec<String>,
    /// `sent_at` of the last message sent from here; the next one is later, so
    /// two quick sends can't share an identity.
    pub last_sent_at: Timestamp,
    /// The config file as last read (or as changed from the palette), D48.
    /// Live values that can also change otherwise (`layout`, `list.allowlist`,
    /// `env.emoji`) are kept in step with it.
    pub config: Config,
    /// What was wrong with the config file last time, so the same problems
    /// aren't reported again on every reload.
    pub config_problems: Vec<String>,
    /// The user's theme files (D54), as last read.
    pub user_themes: UserThemes,
    /// Directory where downloaded and outgoing attachments are stored (D75, D77).
    pub attachments_dir: PathBuf,
    /// Profile and group pictures, for `avatars = "pictures"` (D160).
    pub pictures: Pictures,
    /// Where they're kept (`faro_core::pictures`).
    pub pictures_dir: PathBuf,
    /// The config file faro read at startup (the default or `--config`),
    /// shown in About (D94).
    pub config_path: PathBuf,
    /// Clipboard image paste state (`Ctrl+V`, D91, D150).
    pub pasting: PasteState,
    /// Attachments currently downloading (`<= MAX_DOWNLOADS_IN_FLIGHT`, D75).
    pub downloading: HashSet<(MessageRef, usize)>,
    /// Attachments waiting for a download slot (D75).
    pub download_queue: VecDeque<DownloadJob>,
    /// Attachments that should be copied to `~/Downloads/` as soon as their
    /// download finishes (when `s` was pressed on an undownloaded attachment).
    pub save_when_downloaded: HashSet<(MessageRef, usize)>,
    /// Voice notes that should be transcribed as soon as their download
    /// finishes (when `t` was pressed on an undownloaded voice note, D82).
    pub transcribe_when_downloaded: HashSet<(MessageRef, usize)>,
    /// Voice notes currently being transcribed (D82).
    pub transcribing: HashSet<(MessageRef, usize)>,
    /// Whether the local transcription program was found on the `PATH`
    /// (`Effect::CheckCommand`, D145): `(program, found)`.
    pub transcriber: Option<(String, bool)>,
    /// Voice note currently playing in an external audio player (D81).
    pub playing: Option<PlayingVoiceNote>,
    /// When the terminal bell last rang (`BELL_INTERVAL`, D49).
    pub last_bell: Option<Instant>,
    /// Ctrl+C was pressed once; a second press quits.
    pub quit_armed: bool,
    pub quit: bool,
    /// On behind the allowlist guard (`--allowlist`, D95); the footer says
    /// so.
    pub guard: Guard,
    /// [`Profile::Demo`] for `faro demo` (D87): the footer, the window title
    /// and the logo screen say so.
    pub profile: Profile,
    /// Optional backend features supported by the active backend.
    pub capabilities: Capabilities,
    /// Update checks (D148): what's known, and when to ask next.
    pub updates: crate::app::updates::Updates,
    /// Earliest known message expiration (`(expires_at, deadline)`, D165).
    pub next_expiry: Option<(Timestamp, Instant)>,
    /// In-session lock screen and idle auto-lock state (D168).
    pub lock: LockState,
    /// Unread summary strip shown on cold-open when `restore_session` is on.
    pub since_you_left: Option<SinceYouLeft>,
    /// Loaded session record from `ui.session` at startup.
    pub restoring_session: RestoringSession,
    /// Last session record written to `ui.session`, to avoid redundant writes.
    pub saved_session: Option<SessionRecord>,
    /// Linked devices on this account (`Level::Devices`); `None` while fetching.
    pub devices: Option<Vec<LinkedDevice>>,
}

#[derive(Debug)]
pub struct OpenConversation {
    pub id: ConversationId,
    /// The newest page of history plus anything that arrived since, oldest first.
    pub messages: Vec<Message>,
    /// History is being loaded; events for this conversation wait in `pending`.
    pub loading: bool,
    pub pending: Vec<BackendEvent>,
    /// Unread count when the conversation was opened (for the "new" marker).
    pub unread_on_open: u32,
    /// First message that was unread when the conversation was opened.
    pub unread_marker: Option<MessageRef>,
    pub input: Input,
    /// When the input last changed without being saved as a draft.
    pub draft_edited: Option<Instant>,
    /// `None` follows the newest message; otherwise the view is pinned to a
    /// message, so new arrivals don't move it.
    pub scroll: Option<Anchor>,
    /// Scroll anchor restored from the previous session (`restore_session`);
    /// kept until history and inline images settle or the user scrolls.
    pub restored_anchor: Option<Anchor>,
    /// The store may have older messages than the first one loaded.
    pub has_older: bool,
    pub loading_older: bool,
    /// Messages that arrived while scrolled up.
    pub unseen: u32,
    /// The selected message (message selection, M4 task 4); highlighted while
    /// the message pane has focus.
    pub selected: Option<Selection>,
    /// The next message sent replies to this.
    pub reply_to: Option<Quote>,
    /// `sent_at` of an outgoing message currently being edited in `input`.
    pub editing: Option<Timestamp>,
    /// Mentions inserted via `@` autocomplete (or loaded when editing), as
    /// `(who, person_name)`.
    pub mentions: Vec<(ServiceId, String)>,
    /// Highlighted candidate row in the inline `@` autocomplete popup.
    pub mention_selected: usize,
    /// Byte offset of an `@` token whose completion popup was dismissed with `Esc`.
    pub mention_dismissed_at: Option<usize>,
    /// Highlighted candidate row in the inline `:shortcode:` autocomplete popup.
    pub shortcode_selected: usize,
    /// Byte offset of a `:` token whose completion popup was dismissed with `Esc`.
    pub shortcode_dismissed_at: Option<usize>,
    /// Highlighted candidate row in the inline `/command` autocomplete popup.
    pub slash_selected: usize,
    /// Input text for which the `/command` popup was dismissed with `Esc`.
    pub slash_dismissed_for: Option<String>,
    /// Local file attached to the next message sent here (D77).
    pub staged_attachment: Option<StagedAttachment>,
    /// Incoming messages not yet marked read: receipts wait until they've been
    /// seen (`State::seeing_open`, D42).
    pub unreceipted: Vec<MessageRef>,
    /// Messages in this conversation whose spoiler spans have been revealed (D177).
    pub revealed_spoilers: HashSet<MessageRef>,
    /// We told the others we're typing here.
    pub typing_sent: Option<TypingSent>,
}

impl OpenConversation {
    /// The `@<query>` token right before the cursor (byte offset of `@` and
    /// the query after it), if `@` starts the input or follows whitespace, has
    /// no whitespace between `@` and the cursor, and wasn't dismissed with `Esc`.
    pub fn active_mention_token(&self) -> Option<(usize, &str)> {
        let before = self.input.text().get(..self.input.cursor())?;
        let at_pos = before.rfind('@')?;
        let preceded_by_space = at_pos == 0
            || before
                .get(..at_pos)
                .and_then(|s| s.chars().next_back())
                .is_some_and(char::is_whitespace);
        if !preceded_by_space || self.mention_dismissed_at == Some(at_pos) {
            return None;
        }
        let query = before.get(at_pos + 1..)?;
        (!query.chars().any(char::is_whitespace)).then_some((at_pos, query))
    }

    /// The `:<query>` token right before the cursor (byte offset of `:` and
    /// the query after it), if `:` starts the input or follows whitespace, the
    /// query has at least 2 characters (`a-z`, `A-Z`, `0-9`, `_`, `+`, `-`),
    /// and wasn't dismissed with `Esc`.
    pub fn active_shortcode_token(&self) -> Option<(usize, &str)> {
        let before = self.input.text().get(..self.input.cursor())?;
        let colon_pos = before.rfind(':')?;
        let preceded_by_space = colon_pos == 0
            || before
                .get(..colon_pos)
                .and_then(|s| s.chars().next_back())
                .is_some_and(char::is_whitespace);
        if !preceded_by_space || self.shortcode_dismissed_at == Some(colon_pos) {
            return None;
        }
        let query = before.get(colon_pos + 1..)?;
        let valid_chars = query
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'));
        (query.len() >= 2 && valid_chars).then_some((colon_pos, query))
    }

    /// The `/<query>` text when the composer holds a slash command (starts
    /// with `/`, not `//`, single line, not editing a past message, and not
    /// dismissed with `Esc`).
    pub fn active_slash_query(&self) -> Option<&str> {
        if self.editing.is_some() {
            return None;
        }
        let text = self.input.text();
        if !super::slash::is_slash_input(text) {
            return None;
        }
        if self.slash_dismissed_for.as_deref() == Some(text) {
            return None;
        }
        text.strip_prefix('/')
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypingSent {
    /// When "started typing" was last sent.
    pub started: Instant,
    pub last_edit: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub message: MessageRef,
    /// Scroll so the message is on screen on the next frame.
    pub reveal: bool,
}

/// Facts about where faro runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environment {
    /// Running over SSH: links are copied instead of opened (a browser would
    /// open on the remote machine, if at all). Read once at startup.
    pub over_ssh: bool,
    /// The terminal has focus (focus reporting; assumed until it says
    /// otherwise, and whenever a key or click arrives). D42.
    pub focused: bool,
    /// Clear the screen and draw everything again on the next frame (the
    /// app loop takes it).
    pub repaint: bool,
    pub emoji: EmojiSetting,
    /// Whether the terminal draws block, Powerline and Legacy Computing
    /// glyphs itself (`[messages] bubble_style = "auto"`, D58).
    pub glyphs: BlockGlyphs,
    /// Whether terminal graphics protocols can reach the user's terminal
    /// (`[media] inline_images = "auto"`, D78).
    pub graphics: GraphicsSupport,
    /// What stops them, when something does (D137): named in the Inline
    /// images note so the user can fix it.
    pub graphics_blocker: Option<GraphicsBlocker>,
    /// The ttys of the tmux clients attached to faro's session (empty
    /// outside tmux): when they change, a new terminal may be looking, so
    /// images are measured and sent again (D137).
    pub tmux_clients: Vec<String>,
    /// Startup image query result; None when no query was attempted (D84).
    pub image_protocol: Option<InlineImages>,
    /// The colours the terminal shows, guessed at startup (D50); the
    /// config's `ui.colors` can override it (`State::colors`).
    pub colors: ColorDepth,
}

impl Environment {
    /// Whether faro is running in a remote session (SSH or mosh), where local
    /// audio playback would play on the remote host instead of the user's
    /// speakers (D81).
    pub const fn is_remote(&self) -> bool {
        self.over_ssh || self.emoji.mosh
    }
}

/// How emoji are drawn (D47).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EmojiMode {
    /// As they are: for terminals that measure emoji like faro (kitty,
    /// recent tmux).
    #[default]
    Full,
    /// Emoji whose width depends on the terminal are drawn in a simpler form
    /// with the same width everywhere (for mosh and other old-style terminals).
    Compatible,
    /// As they are, with none of the terminal workarounds: for renderers that
    /// draw each cell themselves at faro's width (the web demo, D118). What
    /// `Full` becomes when [`EmojiSetting::exact`] is set.
    Exact,
}

/// What the terminal checks found at startup (D47, D58, D78).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Detected {
    pub emoji: EmojiSetting,
    pub glyphs: BlockGlyphs,
    pub graphics: GraphicsSupport,
    pub graphics_blocker: Option<GraphicsBlocker>,
    pub tmux_clients: Vec<String>,
}

/// What faro can find out about the terminals between it and the user.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Terminal {
    /// mosh is in the way: it measures emoji the old way (D47).
    pub mosh: bool,
    /// Who draws block, Powerline and Legacy Computing glyphs (D58).
    pub glyphs: BlockGlyphs,
    /// Whether terminal graphics protocols are safe to use, or mixed/mosh
    /// clients require Unicode half-blocks (D78).
    pub graphics: GraphicsSupport,
    /// A kitty can be reached without mosh: directly, or as at least one of
    /// the clients attached to faro's tmux session (clipboard images, D91).
    pub kitty: bool,
    /// Why `graphics` is [`GraphicsSupport::HalfblocksOnly`] (D137).
    pub graphics_blocker: Option<GraphicsBlocker>,
    /// The attached tmux clients' ttys, sorted (empty outside tmux).
    pub tmux_clients: Vec<String>,
    /// Which terminal the user has, for wording (clipboard paste, D150).
    pub name: TerminalName,
    /// Someone reaches faro over SSH or mosh (inside tmux: any attached
    /// client), so the computer's own clipboard isn't theirs (D150).
    pub remote: bool,
}

/// Which terminal the user has, as far as faro can tell (D150).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalName {
    Kitty,
    Ghostty,
    #[default]
    Other,
}

impl TerminalName {
    /// As said in a sentence ("Waiting for Ghostty…").
    pub const fn label(self) -> &'static str {
        match self {
            Self::Kitty => "kitty",
            Self::Ghostty => "Ghostty",
            Self::Other => "the terminal",
        }
    }
}

/// Clipboard image paste state (`Ctrl+V`, D91, D150).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum PasteState {
    #[default]
    Idle,
    Active(ClipboardPaste),
    /// Cancelled while an off-tty step was in flight; any raced image is discarded.
    Cancelled,
}

impl PasteState {
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active(_))
    }

    pub const fn active_mut(&mut self) -> Option<&mut ClipboardPaste> {
        match self {
            Self::Active(paste) => Some(paste),
            Self::Idle | Self::Cancelled => None,
        }
    }
}

/// Active clipboard image read (`Ctrl+V`, D91, D150).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardPaste {
    pub conversation: ConversationId,
    pub phase: PastePhase,
}

/// Where an active clipboard image read currently sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PastePhase {
    /// Checking terminal support, listing types, or reading the OS clipboard.
    Checking,
    /// Waiting for the user to answer the terminal's permission prompt.
    WaitingForPrompt(TerminalName),
    /// Streaming `OSC 5522` image data (`bytes` decoded so far).
    Receiving { bytes: u64 },
    /// Converting (e.g. TIFF → PNG) and saving the image file off-thread.
    Processing,
}

/// Who draws the glyphs rounded bubbles are made of (D58).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlockGlyphs {
    /// The font, which may not have them (tofu): not known to be safe.
    #[default]
    Font,
    /// The terminal itself, pixel-exact (kitty), for every terminal between
    /// faro and the user.
    Native,
}

/// Whether terminal graphics protocols (kitty, sixel, iTerm2) can reach the
/// user's terminal intact (`[media] inline_images = "auto"`, D78).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GraphicsSupport {
    /// Every hop between faro and the user supports graphics passthrough.
    #[default]
    Direct,
    /// mosh is in the way, tmux has no attached client, or tmux clients are
    /// on different terminal types: only Unicode half-blocks are safe.
    HalfblocksOnly,
}

/// What makes graphics protocols unsafe (D137), named so the user can act:
/// a forgotten client still attached to faro's tmux session is the usual
/// one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphicsBlocker {
    /// faro itself runs under mosh (no tmux).
    Mosh,
    /// This tmux client (its tty) reaches faro's session through mosh.
    MoshClient(String),
    /// The attached tmux clients are different terminals; this one (its
    /// tty and `TERM`) differs.
    OtherClient { tty: String, term: String },
    /// No tmux client is attached to faro's session.
    NoClient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "four independent facts: following mosh, chosen on the command line, mosh seen, the renderer draws cells"
)]
pub struct EmojiSetting {
    pub mode: EmojiMode,
    /// Follow mosh detection (`auto`); otherwise `mode` is fixed.
    pub auto: bool,
    /// Chosen with `--emoji` or `FARO_EMOJI`, which beat the config file.
    pub from_cli: bool,
    /// Whether mosh is between faro and the user (D47, D81).
    pub mosh: bool,
    /// When the terminal was last checked (for mosh and for who draws block
    /// glyphs).
    pub checked_at: Option<Instant>,
    /// The renderer draws every cell itself, at faro's width (the web demo):
    /// emoji in full need no terminal workarounds (D118).
    pub exact: bool,
}

impl EmojiSetting {
    /// The mode that draws emoji in full here.
    pub const fn full(&self) -> EmojiMode {
        if self.exact {
            EmojiMode::Exact
        } else {
            EmojiMode::Full
        }
    }
}

/// A small modal over the message area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Popup {
    /// What can be done with a message (`Enter` or right-click on it).
    Actions {
        target: MessageRef,
        items: Vec<MessageAction>,
        selected: usize,
    },
    /// Pick one of `State::quick_reactions` (D104), or search every emoji
    /// (`/`, `:` or typing a letter).
    React {
        target: MessageRef,
        selected: usize,
        query: Option<String>,
    },
    /// Metadata and per-recipient delivery/read receipts for a message (`i`, M12).
    MessageInfo {
        target: MessageRef,
        receipts: Vec<RecipientReceipt>,
    },
    /// Chronological quote chain rooted at `target`'s ancestor (`T` / `t`, D166).
    Thread {
        conversation: ConversationId,
        target: MessageRef,
        messages: Vec<Message>,
        selected: usize,
    },
    /// Larger inline preview of a downloaded image attachment (`v`, D75).
    ImageViewer { target: MessageRef, index: usize },
    /// Consent prompt before sending a voice note to a remote transcription
    /// endpoint (`[voice] transcribe = "remote"`, D82).
    ConfirmRemoteTranscription {
        conversation: ConversationId,
        target: MessageRef,
        index: usize,
        selected: usize,
    },
    /// Confirmation prompt before deleting one of our own messages for everyone.
    ConfirmDelete { target: MessageRef },
    /// The staged attachment, full size, before it's sent (`Ctrl+O`, D91).
    StagedImage,
    /// Version, links, licence and credits, with the lighthouse (D94).
    About,
    /// What can be done with a conversation (`Space` or right-click in the
    /// sidebar, D41).
    Conversation {
        target: ConversationId,
        items: Vec<ConversationAction>,
        selected: usize,
    },
    /// Pick one of `MUTE_CHOICES`.
    Mute {
        target: ConversationId,
        selected: usize,
    },
    /// Pick one of `DISAPPEARING_CHOICES` (D165).
    DisappearingTimer {
        target: ConversationId,
        selected: usize,
    },
    /// View and verify someone's 60-digit safety number (D163).
    SafetyNumber(ServiceId),
    /// Confirmation prompt before unlinking a device (`Level::Devices`).
    ConfirmUnlinkDevice { id: u32, name: String },
}

/// Curating the conversation list (M4 task 5, D41).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConversationAction {
    Pin,
    Unpin,
    /// Move a pinned conversation up (earlier) or down the pinned list.
    MoveUp,
    MoveDown,
    /// Opens the mute picker.
    Mute,
    Unmute,
    /// Notify only for mentions, or for every message again (D49).
    MentionsOnly,
    AllMessages,
    Hide,
    Unhide,
    Archive,
    Unarchive,
    Allow,
    Disallow,
    /// Turn allowlist mode on (`true`) or off.
    AllowlistMode(bool),
    /// Allow or disallow remote voice-note transcription for this conversation (D82).
    AllowRemoteTranscription,
    DisallowRemoteTranscription,
    /// Give the person in a direct chat a nickname (D65).
    Nickname,
    /// Set or clear the disappearing-message timer for a direct chat (D165).
    DisappearingTimer,
    /// View and verify a safety number (D163).
    SafetyNumber,
    /// Accept an unaccepted message request (D176).
    AcceptRequest,
    /// Delete a message request or blocked conversation (D176).
    DeleteRequest,
    /// Block a conversation (D176).
    Block,
    /// Unblock a blocked conversation (D176).
    Unblock,
    /// Block and report spam on a message request (D176).
    ReportSpam,
}

impl ConversationAction {
    /// Menu label and the key that does the same in the sidebar.
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::Pin => ("Pin", "p"),
            Self::Unpin => ("Unpin", "p"),
            Self::MoveUp => ("Move up", "K"),
            Self::MoveDown => ("Move down", "J"),
            Self::Mute => ("Mute…", "m"),
            Self::Unmute => ("Unmute", "m"),
            Self::MentionsOnly => ("Notify for mentions only", "@"),
            Self::AllMessages => ("Notify for every message", "@"),
            Self::Hide => ("Hide", "h"),
            Self::Unhide => ("Unhide", "h"),
            Self::Archive => ("Archive", "a"),
            Self::Unarchive => ("Unarchive", "a"),
            Self::Allow => ("Add to allowlist", "l"),
            Self::Disallow => ("Remove from allowlist", "l"),
            Self::AllowlistMode(true) => ("Turn allowlist mode on", "L"),
            Self::AllowlistMode(false) => ("Turn allowlist mode off", "L"),
            Self::AllowRemoteTranscription => ("Allow remote transcription", ""),
            Self::DisallowRemoteTranscription => ("Disallow remote transcription", ""),
            Self::Nickname => ("Set a nickname…", ""),
            Self::DisappearingTimer => ("Disappearing messages…", ""),
            Self::SafetyNumber => ("Verify safety number…", ""),
            Self::AcceptRequest => ("Accept request", "y"),
            Self::DeleteRequest => ("Delete conversation", "D"),
            Self::Block => ("Block", "b"),
            Self::Unblock => ("Unblock", "b"),
            Self::ReportSpam => ("Block & report spam", "!"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MessageAction {
    Reply,
    React,
    Copy,
    Forward,
    Info,
    ViewThread,
    Edit,
    Delete,
    OpenLink(String),
    PlayVoiceNote { index: usize },
    StopVoiceNote { index: usize },
    TranscribeVoiceNote { index: usize },
    DownloadAttachment { index: usize, name: String },
    ViewAttachment { index: usize, name: String },
    OpenAttachment { index: usize, name: String },
    SaveAttachment { index: usize, name: String },
    CopyAttachmentPath { index: usize, name: String },
    ToggleSpoiler { revealed: bool },
    Retry,
}

impl MessageAction {
    /// Menu label and the key that does the same from the message pane.
    pub fn label(&self) -> (String, &'static str) {
        match self {
            Self::Reply => ("Reply".to_owned(), "r"),
            Self::React => ("React…".to_owned(), "+"),
            Self::Copy => ("Copy text".to_owned(), "y"),
            Self::Forward => ("Forward…".to_owned(), "f"),
            Self::Info => ("Message info".to_owned(), "i"),
            Self::ViewThread => ("View quote thread".to_owned(), "T"),
            Self::Edit => ("Edit message".to_owned(), "e"),
            Self::Delete => ("Delete for everyone".to_owned(), "D"),
            Self::OpenLink(url) => (format!("Open {url}"), "o"),
            Self::PlayVoiceNote { .. } => ("Play voice note".to_owned(), "x"),
            Self::StopVoiceNote { .. } => ("Stop voice note".to_owned(), "x"),
            Self::TranscribeVoiceNote { .. } => ("Transcribe voice note".to_owned(), "t"),
            Self::DownloadAttachment { name, .. } => (format!("Download {name}"), "d"),
            Self::ViewAttachment { name, .. } => (format!("View {name}"), "v"),
            Self::OpenAttachment { name, .. } => (format!("Open {name} with system viewer"), "v"),
            Self::SaveAttachment { name, .. } => (format!("Save {name} to Downloads"), "s"),
            Self::CopyAttachmentPath { name, .. } => (format!("Copy path of {name}"), ""),
            Self::ToggleSpoiler { revealed: true } => ("Hide spoilers".to_owned(), "S"),
            Self::ToggleSpoiler { revealed: false } => ("Reveal spoilers".to_owned(), "S"),
            Self::Retry => ("Retry sending".to_owned(), ""),
        }
    }
}

/// A scroll position: the bottom row of the message view is `offset` rows above
/// the last row of `message` (negative: below it). The renderer normalises it
/// so `0 <= offset < height of that message`, or back to `None` at the bottom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anchor {
    pub message: MessageRef,
    pub offset: isize,
}

/// Where the user stopped last run (`[conversations] restore_session`,
/// stored in `app_state` under `ui.session`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionRecord {
    pub conversation: Option<ConversationId>,
    pub anchor: Option<Anchor>,
    pub selected: Option<MessageRef>,
    pub palette: Option<super::palette::Level>,
}

impl SessionRecord {
    pub fn to_stored(&self) -> String {
        let mut lines = Vec::new();
        if let Some(id) = self.conversation {
            lines.push(format!("conversation {id}"));
        }
        if let Some(anchor) = self.anchor {
            lines.push(format!(
                "anchor {} {} {}",
                anchor.message.sender,
                anchor.message.sent_at.as_millis(),
                anchor.offset
            ));
        }
        if let Some(selected) = self.selected {
            lines.push(format!(
                "selected {} {}",
                selected.sender,
                selected.sent_at.as_millis()
            ));
        }
        if let Some(level) = self.palette {
            lines.push(format!("palette {}", level.to_stored()));
        }
        lines.join("\n")
    }

    pub fn from_stored(text: &str) -> Option<Self> {
        let mut record = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            if let Some(rest) = line.strip_prefix("conversation ") {
                record.conversation = Some(rest.trim().parse().ok()?);
            } else if let Some(rest) = line.strip_prefix("anchor ") {
                let mut parts = rest.split_whitespace();
                let sender = parts.next()?.parse().ok()?;
                let sent_at = Timestamp::from_millis(parts.next()?.parse().ok()?);
                let offset = parts.next()?.parse().ok()?;
                record.anchor = Some(Anchor {
                    message: MessageRef { sender, sent_at },
                    offset,
                });
            } else if let Some(rest) = line.strip_prefix("selected ") {
                let mut parts = rest.split_whitespace();
                let sender = parts.next()?.parse().ok()?;
                let sent_at = Timestamp::from_millis(parts.next()?.parse().ok()?);
                record.selected = Some(MessageRef { sender, sent_at });
            } else if let Some(rest) = line.strip_prefix("palette ") {
                record.palette = Some(super::palette::Level::from_stored(rest)?);
            }
        }
        Some(record)
    }
}

/// Whether the stored session record (`ui.session`) has arrived from the store.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RestoringSession {
    #[default]
    NotLoaded,
    Loaded(Option<SessionRecord>),
}

/// Unread arithmetic shown in the 1-row strip when a session is restored on
/// cold-open (`[conversations] restore_session`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SinceYouLeft {
    pub here: u32,
    pub other_messages: u32,
    pub other_chats: usize,
}

impl SinceYouLeft {
    pub fn compute(state: &State, open_id: Option<ConversationId>, here_unread: u32) -> Self {
        let mut other_messages = 0;
        let mut other_chats = 0;
        for c in state.listed_in(SidebarView::Chats) {
            if Some(c.id) != open_id && c.unread > 0 {
                other_messages += c.unread;
                other_chats += 1;
            }
        }
        Self {
            here: here_unread,
            other_messages,
            other_chats,
        }
    }

    pub const fn has_unread(&self) -> bool {
        self.here > 0 || self.other_messages > 0
    }

    pub fn text(&self) -> String {
        let chats_label = |n: usize, other: bool| match (n, other) {
            (1, true) => "1 other chat".to_owned(),
            (1, false) => "1 chat".to_owned(),
            (n, true) => format!("{n} other chats"),
            (n, false) => format!("{n} chats"),
        };
        match (self.here, self.other_messages, self.other_chats) {
            (0, 0, _) => "Since you left: 0 unread".to_owned(),
            (h, 0, _) => format!("Since you left: {h} unread here"),
            (0, m, c) => format!("Since you left: {m} unread in {}", chats_label(c, false)),
            (h, m, c) => format!(
                "Since you left: {h} unread here · {m} unread in {}",
                chats_label(c, true)
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidebarScroll {
    /// First row shown (rows include section headers).
    pub offset: usize,
    /// Scroll so the open conversation is visible on the next frame.
    pub reveal: bool,
}

/// Resizing the conversation list with the mouse (D156).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SidebarResize {
    /// The width while its border is held down: drawn, but saved only on
    /// release.
    pub dragging: Option<u16>,
    /// The border moved while held: a click alone saves nothing.
    pub moved: bool,
    /// The pointer is over the border: it's drawn highlighted.
    pub hover: bool,
}

/// The sidebar's two lists (D41).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarView {
    /// Pinned and recent conversations.
    Chats,
    /// Archived, hidden and (in allowlist mode) not-allowed conversations.
    Archive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationList {
    pub view: SidebarView,
    /// Allowlist mode: only allowed (and pinned) conversations are in `Chats`.
    pub allowlist: bool,
    /// The row highlighted while no conversation is open (D60): moved
    /// without opening anything, so nothing is read. See
    /// `State::highlighted`.
    pub cursor: Option<ConversationId>,
}

/// Where a conversation is listed, in display order (D41, D176).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    Pinned,
    Recent,
    Request,
    Archived,
    /// Comes back to `Recent` when a message arrives.
    Hidden,
    /// Allowlist mode is on and this conversation isn't on the list.
    NotAllowed,
    Blocked,
}

impl Section {
    pub fn view(self) -> SidebarView {
        match self {
            Self::Pinned | Self::Recent => SidebarView::Chats,
            Self::Request | Self::Archived | Self::Hidden | Self::NotAllowed | Self::Blocked => {
                SidebarView::Archive
            }
        }
    }
}

/// What's on a sidebar row (reported by the renderer for mouse hits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarRow {
    /// A section header or a note.
    Label,
    Conversation(ConversationId),
    /// "› Archive" / "‹ Chats": switches the list.
    SwitchView,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Conversations,
    Messages,
    Input,
}

/// What the last frame looked like, reported by the renderer (`ui::render`)
/// and stored by the reducer (`AppEvent::Drawn`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Geometry {
    /// Inside the sidebar's border; `None` when hidden.
    pub sidebar: Option<Rect>,
    /// The sidebar with its border, whose right edge is the handle for
    /// resizing it (D156); `None` when hidden.
    pub sidebar_border: Option<Rect>,
    /// The widest the sidebar can be drawn in this terminal (D156).
    pub sidebar_max: u16,
    /// What's on each sidebar row from the top.
    pub sidebar_rows: Vec<SidebarRow>,
    /// The sidebar offset actually used (clamped, selection revealed).
    pub sidebar_offset: usize,
    /// The message history area.
    pub history: Option<Rect>,
    /// The input panel, border included.
    pub input: Option<Rect>,
    /// The normalised scroll position used for the frame.
    pub scroll: Option<Anchor>,
    /// The first loaded message is on screen.
    pub at_top: bool,
    /// The message on each row of the history area from the top (`None`:
    /// blank, or a date or unread rule).
    pub history_rows: Vec<Option<MessageRef>>,
    /// The palette, while open.
    pub palette: Option<PaletteGeometry>,
    /// The logo was drawn moving (D61): it needs another frame soon.
    pub logo_animated: bool,
    /// Inline image slices that the frame wanted to draw but weren't in the
    /// cache yet (D78); decoded off-thread by `app::run`.
    pub images_wanted: Vec<super::image_cache::ImageKey>,
}

/// Where the palette was drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PaletteGeometry {
    /// The whole box, border included (clicks outside close it).
    pub area: Rect,
    /// The result rows.
    pub list: Rect,
    /// The first result shown.
    pub offset: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Typist {
    pub who: ServiceId,
    pub since: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Panels {
    pub left: bool,
    pub right: bool,
}

/// How messages are laid out (DESIGN.md §7.3, D45); a setting since M5.
pub use faro_core::config::MessageLayout;

/// Whether faro runs behind the allowlist guard (`--allowlist`, D62). Off
/// is the normal case (D95).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Guard {
    On,
    #[default]
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub level: NoticeLevel,
    /// Disappears by itself at this time (info notices).
    pub until: Option<Instant>,
}

impl Notice {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            level: NoticeLevel::Info,
            until: Some(Instant::now() + INFO_NOTICE_TIME),
        }
    }

    pub fn warning(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            level: NoticeLevel::Warning,
            until: None,
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            level: NoticeLevel::Error,
            until: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeLevel {
    Info,
    Warning,
    Error,
}

/// Verifies a passphrase against the active vault or an in-session lock passphrase (D168).
pub type PassphraseVerifier = std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// In-session screen lock state (D168).
#[derive(Default)]
pub struct LockState {
    /// Verifier for the vault passphrase (set at startup when `vault.json` is
    /// present, or set in-session when locking an unencrypted session).
    pub verifier: Option<PassphraseVerifier>,
    /// Active lock or passphrase-setup screen covering the UI.
    pub screen: Option<LockScreen>,
    /// When the user last interacted with the terminal (key, paste, mouse).
    pub last_activity: Option<Instant>,
}

impl std::fmt::Debug for LockState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LockState")
            .field("has_verifier", &self.verifier.is_some())
            .field("screen", &self.screen)
            .field("last_activity", &self.last_activity)
            .finish()
    }
}

/// What the full-screen lock overlay shows (D168).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LockScreen {
    /// Setting a session lock passphrase when no vault passphrase exists yet.
    SetPassphrase {
        input: String,
        confirm: Option<String>,
        error: Option<String>,
    },
    /// Locked: requires the passphrase to return to the UI.
    Locked {
        input: String,
        error: Option<String>,
    },
}

impl State {
    pub fn new(me: ServiceId, contacts: Vec<Contact>, groups: Vec<Group>) -> Self {
        let mut state = Self {
            me,
            contacts: contacts.into_iter().map(|c| (c.service_id, c)).collect(),
            groups: groups.into_iter().map(|g| (g.id, g)).collect(),
            identities: HashMap::new(),
            nicknames: HashMap::new(),
            names_clash: HashSet::new(),
            conversations: Vec::new(),
            loading: true,
            early_events: Vec::new(),
            open: None,
            connection: ConnectionState::Connecting,
            typing: HashMap::new(),
            panels: Panels {
                left: true,
                right: false,
            },
            layout: MessageLayout::default(),
            focus: Focus::Input,
            sidebar: SidebarScroll {
                offset: 0,
                reveal: true,
            },
            resize: SidebarResize::default(),
            playback_speed: 100,
            list: ConversationList {
                view: SidebarView::Chats,
                allowlist: false,
                cursor: None,
            },
            geometry: Geometry::default(),
            notice: None,
            popup: None,
            env: Environment {
                over_ssh: false,
                focused: true,
                repaint: false,
                emoji: EmojiSetting::default(),
                glyphs: BlockGlyphs::default(),
                graphics: GraphicsSupport::default(),
                graphics_blocker: None,
                tmux_clients: Vec::new(),
                image_protocol: None,
                colors: ColorDepth::default(),
            },
            keymap: Keymap::default(),
            palette: None,
            recent_commands: Vec::new(),
            recent_reactions: Vec::new(),
            saved_searches: Vec::new(),
            last_sent_at: Timestamp::from_millis(0),
            config: Config::default(),
            config_problems: Vec::new(),
            user_themes: UserThemes::default(),
            attachments_dir: PathBuf::from("attachments"),
            pictures: Pictures::default(),
            pictures_dir: PathBuf::from("pictures"),
            config_path: PathBuf::new(),
            pasting: PasteState::Idle,
            downloading: HashSet::new(),
            download_queue: VecDeque::new(),
            save_when_downloaded: HashSet::new(),
            transcribe_when_downloaded: HashSet::new(),
            transcriber: None,
            transcribing: HashSet::new(),
            playing: None,
            last_bell: None,
            quit_armed: bool::default(),
            quit: false,
            guard: Guard::Off,
            profile: Profile::Signal,
            capabilities: Capabilities::all(),
            updates: crate::app::updates::Updates::default(),
            next_expiry: None,
            lock: LockState {
                verifier: None,
                screen: None,
                last_activity: Some(Instant::now()),
            },
            since_you_left: None,
            restoring_session: RestoringSession::NotLoaded,
            saved_session: None,
            devices: None,
        };
        state.recount_names();
        state
    }

    /// With a passphrase verifier for the lock screen and idle auto-lock (D168).
    #[must_use]
    pub fn with_passphrase_verifier(mut self, verifier: Option<PassphraseVerifier>) -> Self {
        self.lock.verifier = verifier;
        self
    }

    /// Active clipboard paste phase for `conversation`, if any.
    pub fn pasting_in(&self, conversation: ConversationId) -> Option<PastePhase> {
        match self.pasting {
            PasteState::Active(p) if p.conversation == conversation => Some(p.phase),
            PasteState::Active(_) | PasteState::Idle | PasteState::Cancelled => None,
        }
    }

    /// Whether the session is currently locked behind a passphrase (D168).
    pub const fn is_locked(&self) -> bool {
        matches!(self.lock.screen, Some(LockScreen::Locked { .. }))
    }

    /// Whether the full-screen lock or passphrase-setup overlay is open (D168).
    pub const fn has_lock_overlay(&self) -> bool {
        self.lock.screen.is_some()
    }

    /// When idle auto-lock should trigger next, if enabled and unlocked (D168).
    pub fn auto_lock_deadline(&self) -> Option<Instant> {
        let mins = self.config.security.auto_lock_mins;
        if mins == 0 || self.has_lock_overlay() || self.lock.verifier.is_none() {
            return None;
        }
        self.lock
            .last_activity
            .map(|last| last + Duration::from_secs(u64::from(mins) * 60))
    }

    /// The session record (`ui.session`) describing where the user is right now.
    pub fn session_record(&self) -> SessionRecord {
        let (conversation, anchor, selected) = match &self.open {
            Some(open) => {
                let anchor = open.scroll.or(open.restored_anchor).or_else(|| {
                    open.messages.last().map(|m| Anchor {
                        message: m.reference(),
                        offset: 0,
                    })
                });
                (Some(open.id), anchor, open.selected.map(|s| s.message))
            }
            None => (None, None, None),
        };
        SessionRecord {
            conversation,
            anchor,
            selected,
            palette: self.palette.as_ref().map(Palette::level),
        }
    }

    /// With the nicknames the user gave people (D65).
    #[must_use]
    pub fn with_nicknames(mut self, nicknames: HashMap<ServiceId, String>) -> Self {
        self.nicknames = nicknames;
        self.recount_names();
        self
    }

    /// With stored safety numbers and verification state (D163).
    #[must_use]
    pub fn with_identities(mut self, identities: HashMap<ServiceId, IdentityRecord>) -> Self {
        self.identities = identities;
        self
    }

    /// With saved/pinned search queries (#26).
    #[must_use]
    pub fn with_saved_searches(mut self, saved_searches: Vec<String>) -> Self {
        self.saved_searches = saved_searches;
        self
    }

    /// Participants in `conversation` whose safety number changed since it was
    /// first recorded and hasn't been verified or approved yet (D163).
    pub fn changed_identities(&self, conversation: ConversationId) -> Vec<ServiceId> {
        match conversation {
            ConversationId::Direct(peer) => (peer != self.me
                && self.identities.get(&peer).is_some_and(|i| i.key_changed))
            .then_some(peer)
            .into_iter()
            .collect(),
            ConversationId::Group(group) => self
                .groups
                .get(&group)
                .into_iter()
                .flat_map(|g| g.members.iter().copied())
                .filter(|&m| m != self.me && self.identities.get(&m).is_some_and(|i| i.key_changed))
                .collect(),
        }
    }

    /// The reaction picker's quick row (D104): the reactions last sent from
    /// here, then Signal's defaults, each once, `REACTIONS.len()` in all.
    pub fn quick_reactions(&self) -> Vec<&str> {
        let mut row: Vec<&str> = Vec::with_capacity(REACTIONS.len());
        let candidates = self
            .recent_reactions
            .iter()
            .map(String::as_str)
            .chain(REACTIONS);
        for emoji in candidates {
            if row.len() == REACTIONS.len() {
                break;
            }
            if !row.iter().any(|e| same_emoji(e, emoji)) {
                row.push(emoji);
            }
        }
        row
    }

    /// Put `emoji` first among the recent reactions (D104).
    pub fn remember_reaction(&mut self, emoji: &str) {
        self.recent_reactions.retain(|e| !same_emoji(e, emoji));
        self.recent_reactions.insert(0, emoji.to_owned());
        self.recent_reactions.truncate(REACTIONS.len());
    }

    /// Conversations listed in the sidebar's current view, in display order
    /// (section by section, D41).
    pub fn visible_conversations(&self) -> impl Iterator<Item = &ConversationSummary> {
        self.listed_in(self.list.view)
    }

    /// Conversations listed in `view`, in display order. Empty conversations
    /// aren't listed (DESIGN.md §7.7) unless open, pinned, a request/blocked
    /// conversation, or allowed.
    pub fn listed_in(&self, view: SidebarView) -> impl Iterator<Item = &ConversationSummary> {
        let sections: &[Section] = match view {
            SidebarView::Chats => &[Section::Pinned, Section::Recent],
            SidebarView::Archive => &[
                Section::Request,
                Section::Archived,
                Section::Hidden,
                Section::NotAllowed,
                Section::Blocked,
            ],
        };
        let open = self.open.as_ref().map(|o| o.id);
        sections.iter().flat_map(move |&section| {
            self.conversations.iter().filter(move |c| {
                self.section(c) == section
                    && (c.last_activity.is_some()
                        || Some(c.id) == open
                        || c.state.pinned.is_some()
                        || c.state.request
                        || c.state.blocked
                        || (self.list.allowlist && c.state.allowed))
            })
        })
    }

    /// Where `summary` is listed.
    pub fn section(&self, summary: &ConversationSummary) -> Section {
        let state = &summary.state;
        if state.blocked {
            Section::Blocked
        } else if state.request {
            Section::Request
        } else if state.archived {
            Section::Archived
        } else if state.hidden {
            Section::Hidden
        } else if state.pinned.is_some() {
            Section::Pinned
        } else if self.list.allowlist && !state.allowed {
            Section::NotAllowed
        } else {
            Section::Recent
        }
    }

    /// Whether `id` is an unaccepted message request or blocked (D176):
    /// read receipts, typing indicators and automatic attachment downloads are
    /// suppressed until accepted or unblocked.
    pub fn is_restricted(&self, id: ConversationId) -> bool {
        self.summary(id)
            .is_some_and(|s| s.state.request || s.state.blocked)
    }

    /// Whether `peer` is not in the address book (has neither a contact name
    /// nor a phone number), so a new incoming direct chat from them starts as a
    /// message request (D176).
    pub fn is_unknown_peer(&self, peer: ServiceId) -> bool {
        if peer == self.me {
            return false;
        }
        match self.contacts.get(&peer) {
            Some(c) => c.name.is_none() && c.phone.is_none(),
            None => !self.contacts.is_empty(),
        }
    }

    pub fn summary(&self, id: ConversationId) -> Option<&ConversationSummary> {
        self.conversations.iter().find(|c| c.id == id)
    }

    /// Unread messages in conversations that notify (`notifies`): the
    /// footer's count and the window title's (D49).
    pub fn unread_total(&self, now: Timestamp) -> u32 {
        self.listed_in(SidebarView::Chats)
            .filter(|c| self.notifies(c, now))
            .map(|c| c.unread)
            .sum()
    }

    /// The window title (D49): "faro" ("faro demo" in the demo, D87), with
    /// the unread total if there is one; `None` if the title is left to the
    /// terminal (`[notifications] title = false`).
    pub fn window_title(&self, now: Timestamp) -> Option<String> {
        let name = match self.profile {
            Profile::Demo => "faro demo",
            Profile::Signal => "faro",
        };
        if self.is_locked() {
            return self
                .config
                .notifications
                .title
                .then(|| format!("{name} (locked)"));
        }
        self.config
            .notifications
            .title
            .then(|| match self.unread_total(now) {
                0 => name.to_owned(),
                unread => format!("{name} ({unread})"),
            })
    }

    /// Whether this is `faro demo` (D87).
    pub fn is_demo(&self) -> bool {
        self.profile == Profile::Demo
    }

    /// Whether new messages in `summary` ring the bell and count in the
    /// window title (D49): it's in the main list (not archived, hidden or
    /// left out by allowlist mode), not muted, and notifies for every
    /// message. "Mentions only" conversations ring for mentions of this
    /// account ([`State::rings_for`], D72) but don't count: the unread count
    /// doesn't know which messages mention us.
    pub fn notifies(&self, summary: &ConversationSummary, now: Timestamp) -> bool {
        self.listens(summary, now) && summary.state.notify == NotifyLevel::All
    }

    /// Whether `message`, new and unseen in `summary`, rings the bell: when
    /// the conversation [`notifies`](State::notifies), or is "Mentions only"
    /// and the message mentions this account (D72). A mute silences mentions
    /// too.
    pub fn rings_for(
        &self,
        summary: &ConversationSummary,
        message: &Message,
        now: Timestamp,
    ) -> bool {
        self.listens(summary, now)
            && match summary.state.notify {
                NotifyLevel::All => true,
                NotifyLevel::Mentions => message.mentions_person(self.me),
            }
    }

    /// In the main list and not muted: something in it may notify.
    fn listens(&self, summary: &ConversationSummary, now: Timestamp) -> bool {
        self.section(summary).view() == SidebarView::Chats && !summary.state.muted_at(now)
    }

    /// Name to show for a conversation: for a person, `person_name`; else
    /// the known title, then phone number, then a short form of the ID.
    pub fn conversation_title(&self, id: ConversationId) -> String {
        if let ConversationId::Direct(peer) = id
            && peer != self.me
        {
            return self.person_name(peer);
        }
        let summary = self.summary(id);
        if let Some(title) = summary.and_then(|s| s.title.as_deref()) {
            return title.to_owned();
        }
        match id {
            ConversationId::Direct(peer) => {
                if peer == self.me {
                    return "Note to self".to_owned();
                }
                if let Some(phone) = summary.and_then(|s| s.phone.as_ref()) {
                    return phone.expose().to_owned();
                }
                short_id(peer, 8)
            }
            ConversationId::Group(group) => self
                .groups
                .get(&group)
                .map_or_else(|| "Unnamed group".to_owned(), |g| g.title.clone()),
        }
    }

    /// Human-readable status text for a [`SystemEvent`] in `message` (D167).
    pub fn system_event_text(&self, message: &Message, event: &SystemEvent) -> String {
        match event {
            SystemEvent::DisappearingTimer { seconds } => {
                let who = self.sender_name(message);
                match seconds {
                    Some(secs) => format!(
                        "◷ {who} set disappearing messages to {}",
                        format_disappearing_timer(*secs)
                    ),
                    None => format!("◷ {who} turned off disappearing messages"),
                }
            }
            SystemEvent::GroupRenamed { title } => {
                let who = self.sender_name(message);
                format!("{who} named the group \"{title}\"")
            }
            SystemEvent::MembersJoined { members } => {
                if members.as_slice() == [message.sender] {
                    format!("{} joined the group", self.person_name(message.sender))
                } else {
                    let names = members
                        .iter()
                        .map(|&m| self.person_name(m))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{} added {names}", self.sender_name(message))
                }
            }
            SystemEvent::MembersLeft { members } => {
                if members.as_slice() == [message.sender] {
                    format!("{} left the group", self.person_name(message.sender))
                } else {
                    let names = members
                        .iter()
                        .map(|&m| self.person_name(m))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{} removed {names}", self.sender_name(message))
                }
            }
            SystemEvent::Call { kind, state } => {
                let label = match kind {
                    CallKind::Voice => "voice call",
                    CallKind::Video => "video call",
                    CallKind::Group => "group call",
                };
                let own = matches!(message.direction, Direction::Outgoing(_))
                    || message.sender == self.me;
                match state {
                    CallState::Incoming => {
                        format!(
                            "☎ Incoming {label} from {}",
                            self.person_name(message.sender)
                        )
                    }
                    CallState::Missed if own => format!("☎ Unanswered {label}"),
                    CallState::Missed => format!("☎ Missed {label}"),
                    CallState::Accepted if own => format!("☎ Outgoing {label}"),
                    CallState::Accepted => format!("☎ Answered {label}"),
                }
            }
        }
    }

    /// Whether spoiler spans in `message` have been revealed in the open conversation (D177).
    pub fn is_spoiler_revealed(&self, message: MessageRef) -> bool {
        self.open
            .as_ref()
            .is_some_and(|o| o.revealed_spoilers.contains(&message))
    }

    /// A message's text with spoiler spans masked as `░`, for sidebar previews
    /// and desktop notifications so spoilers never leak before being revealed (D177).
    pub fn preview_body(&self, message: &Message) -> Option<String> {
        if let Some(event) = &message.system_event {
            return Some(self.system_event_text(message, event));
        }
        if let Some(body) = message.body.as_ref() {
            return Some(
                styled_parts(body, &message.mentions)
                    .into_iter()
                    .map(|seg| {
                        let (text, flags) = match seg {
                            StyledSegment::Text(t, flags) => (t.to_owned(), flags),
                            StyledSegment::Mention(who, flags) => (self.mention_name(who), flags),
                        };
                        if flags.spoiler {
                            text.chars()
                                .map(|c| if c == '\n' { '\n' } else { '░' })
                                .collect()
                        } else {
                            text
                        }
                    })
                    .collect(),
            );
        }
        self.readable_body(message)
    }

    /// Expand `@Name` mentions in `body` while shifting its `StyleSpan`s to
    /// match the expanded text (D177).
    pub fn expand_mentions(&self, body: &MessageBody, mentions: &[Mention]) -> MessageBody {
        let mut out = String::with_capacity(body.expose().len());
        let mut spans = Vec::new();
        for seg in styled_parts(body, mentions) {
            let start = out.len();
            let flags = match seg {
                StyledSegment::Text(t, flags) => {
                    out.push_str(t);
                    flags
                }
                StyledSegment::Mention(who, flags) => {
                    out.push_str(&self.mention_name(who));
                    flags
                }
            };
            let len = out.len() - start;
            if len == 0 {
                continue;
            }
            for (on, style) in [
                (flags.bold, TextStyle::Bold),
                (flags.italic, TextStyle::Italic),
                (flags.spoiler, TextStyle::Spoiler),
                (flags.strikethrough, TextStyle::Strikethrough),
                (flags.monospace, TextStyle::Monospace),
            ] {
                if on {
                    spans.push(StyleSpan { start, len, style });
                }
            }
        }
        MessageBody::with_styles(out, spans)
    }

    /// A message's text for quoting (`r`), preserving inline styles and spoilers (D177).
    pub fn quoted_body(&self, message: &Message) -> Option<MessageBody> {
        if let Some(body) = message.body.as_ref() {
            return Some(self.expand_mentions(body, &message.mentions));
        }
        self.readable_body(message).map(MessageBody::new)
    }

    /// A message's text as people read it: system events (D167), mentions
    /// written as `@Name` (D72), or a voice note's transcript if there is no
    /// text body (D82). For copying and quoting; drawing styles the names too
    /// (`ui::messages::content`).
    pub fn readable_body(&self, message: &Message) -> Option<String> {
        if let Some(event) = &message.system_event {
            return Some(self.system_event_text(message, event));
        }
        if let Some(body) = message.body.as_ref() {
            let parts = mention_parts(body.expose(), &message.mentions);
            return Some(
                parts
                    .into_iter()
                    .map(|part| match part {
                        BodyPart::Text(text) => text.to_owned(),
                        BodyPart::Mention(who) => self.mention_name(who),
                    })
                    .collect(),
            );
        }
        message
            .attachments
            .iter()
            .find_map(|a| a.transcript.as_deref())
            .map(faro_core::domain::transcript_paragraph)
            .filter(|t| !t.is_empty())
    }

    /// A message's text body with mentions written as `@Name`, for editing an
    /// outgoing message in the input box.
    pub fn editable_body(&self, message: &Message) -> String {
        let Some(body) = message.body.as_ref() else {
            return String::new();
        };
        mention_parts(body.expose(), &message.mentions)
            .into_iter()
            .map(|part| match part {
                BodyPart::Text(text) => text.to_owned(),
                BodyPart::Mention(who) => self.mention_name(who),
            })
            .collect()
    }

    /// An [`Input`] populated with `message`'s body, `@Name` mentions, and
    /// inline [`StyleSpan`]s for editing (D177).
    pub fn editable_input(&self, message: &Message) -> Input {
        let Some(body) = message.body.as_ref() else {
            return Input::default();
        };
        let expanded = self.expand_mentions(body, &message.mentions);
        Input::with_styles(expanded.expose(), expanded.styles().to_vec())
    }

    /// Up to 5 participants in the open conversation matching the active
    /// `@<query>` token before the input cursor.
    pub fn mention_candidates(&self) -> Vec<(ServiceId, String)> {
        let Some(open) = &self.open else {
            return Vec::new();
        };
        let Some((_, query)) = open.active_mention_token() else {
            return Vec::new();
        };
        let participants: Vec<ServiceId> = match open.id {
            ConversationId::Direct(peer) if peer != self.me => vec![peer],
            ConversationId::Direct(_) => Vec::new(),
            ConversationId::Group(group_id) => self
                .groups
                .get(&group_id)
                .map(|g| {
                    g.members
                        .iter()
                        .copied()
                        .filter(|&id| id != self.me)
                        .collect()
                })
                .unwrap_or_default(),
        };
        let query_lower = query.to_lowercase();
        let mut matches: Vec<(bool, ServiceId, String)> = participants
            .into_iter()
            .filter_map(|id| {
                let name = self.person_name(id);
                let name_lower = name.to_lowercase();
                let base_lower = self.base_name(id).map(|b| b.to_lowercase());
                if query_lower.is_empty() {
                    return Some((true, id, name));
                }
                let prefix = name_lower.starts_with(&query_lower)
                    || base_lower
                        .as_ref()
                        .is_some_and(|b| b.starts_with(&query_lower));
                let contains = prefix
                    || name_lower.contains(&query_lower)
                    || base_lower
                        .as_ref()
                        .is_some_and(|b| b.contains(&query_lower));
                contains.then_some((prefix, id, name))
            })
            .collect();
        matches.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.cmp(&b.2)));
        matches.dedup_by(|a, b| a.1 == b.1);
        matches
            .into_iter()
            .take(5)
            .map(|(_, id, name)| (id, name))
            .collect()
    }

    /// Up to 5 `:shortcode:` matches for the active `:<query>` token before
    /// the input cursor.
    pub fn shortcode_candidates(&self) -> Vec<(&'static str, &'static str)> {
        let Some(open) = &self.open else {
            return Vec::new();
        };
        let Some((_, query)) = open.active_shortcode_token() else {
            return Vec::new();
        };
        crate::ui::shortcodes::search_shortcodes(query, 5)
    }

    /// Inline `/command` completion candidates for the active composer slash query.
    pub fn slash_candidates(&self) -> Vec<super::slash::SlashCandidate> {
        let Some(open) = &self.open else {
            return Vec::new();
        };
        let Some(query) = open.active_slash_query() else {
            return Vec::new();
        };
        super::slash::candidates(self, query)
    }

    /// How a mention of `who` reads: `@` and their name ("@You" for us).
    pub fn mention_name(&self, who: ServiceId) -> String {
        format!("@{}", self.person_name(who))
    }

    /// Name to show for a message's sender.
    pub fn sender_name(&self, message: &Message) -> String {
        if matches!(message.direction, Direction::Outgoing(_)) || message.sender == self.me {
            return "You".to_owned();
        }
        self.person_name(message.sender)
    }

    /// "You"; else their name (`base_name`), with a short tag from their ID
    /// if someone else goes by the same name (D65); else the first
    /// characters of their ID.
    pub fn person_name(&self, id: ServiceId) -> String {
        if id == self.me {
            return "You".to_owned();
        }
        match self.base_name(id) {
            Some(name) if self.names_clash.contains(&name.to_lowercase()) => {
                format!("{name} · {}", short_id(id, 4))
            }
            Some(name) => name,
            None => short_id(id, 8),
        }
    }

    /// A person's name before clashes are told apart: their nickname (D65),
    /// else their address-book or profile name, else their phone number.
    pub fn base_name(&self, id: ServiceId) -> Option<String> {
        if let Some(nickname) = self.nicknames.get(&id) {
            return Some(nickname.clone());
        }
        let contact = self.contacts.get(&id);
        if let Some(name) = contact.and_then(Contact::display_name) {
            return Some(name.to_owned());
        }
        let summary = self.summary(ConversationId::Direct(id));
        summary.and_then(|s| s.title.clone()).or_else(|| {
            contact
                .and_then(|c| c.phone.as_ref())
                .or_else(|| summary.and_then(|s| s.phone.as_ref()))
                .map(|p| p.expose().to_owned())
        })
    }

    /// Everyone faro knows (contacts and people with a direct chat), but
    /// not this account.
    pub fn people(&self) -> Vec<ServiceId> {
        let mut people: Vec<ServiceId> = self.contacts.keys().copied().collect();
        people.extend(self.conversations.iter().filter_map(|c| match c.id {
            ConversationId::Direct(peer) => Some(peer),
            ConversationId::Group(_) => None,
        }));
        people.sort();
        people.dedup();
        people.retain(|id| *id != self.me);
        people
    }

    /// Find the names more than one person goes by again. Call after
    /// contacts, conversations or nicknames change.
    pub fn recount_names(&mut self) {
        let mut seen = HashSet::new();
        let mut clash = HashSet::new();
        for id in self.people() {
            if let Some(name) = self.base_name(id) {
                let key = name.to_lowercase();
                if !seen.insert(key.clone()) {
                    clash.insert(key);
                }
            }
        }
        self.names_clash = clash;
    }

    /// The conversation the sidebar highlights (and curation keys act on):
    /// the open one, else the cursor if it's listed, else the first listed
    /// (D60).
    pub fn highlighted(&self) -> Option<ConversationId> {
        if let Some(open) = &self.open {
            return Some(open.id);
        }
        let mut first = None;
        for summary in self.visible_conversations() {
            if Some(summary.id) == self.list.cursor {
                return Some(summary.id);
            }
            first = first.or(Some(summary.id));
        }
        first
    }

    /// The theme to draw with: the one being previewed in the palette
    /// (D54), else the config's.
    pub fn theme_name(&self) -> &str {
        self.palette
            .as_ref()
            .and_then(Palette::previewed_theme)
            .unwrap_or(&self.config.theme)
    }

    /// The setting value being tried on in the palette (D59).
    fn previewed(&self) -> Option<SettingChoice> {
        self.palette.as_ref().and_then(Palette::previewed_setting)
    }

    /// The colours to draw with: the config's `ui.colors` (or the value
    /// being previewed, D59), or what was detected (D50).
    pub fn colors(&self) -> ColorDepth {
        let choice = match self.previewed() {
            Some(SettingChoice::Colors(colors)) => colors,
            Some(_) | None => self.config.ui.colors,
        };
        match choice {
            ColorChoice::Auto => self.env.colors,
            ColorChoice::Truecolor => ColorDepth::Truecolor,
            ColorChoice::Colors256 => ColorDepth::Indexed256,
            ColorChoice::Colors16 => ColorDepth::Ansi16,
        }
    }

    /// Whether profile pictures can be drawn now (D162): a graphics
    /// protocol reaches the terminal (not mosh, half-blocks or 16 colours)
    /// and entries have two rows (previews on). What the renderer decides
    /// from the image cache, as far as the reducer can tell.
    pub fn draws_pictures(&self) -> bool {
        use super::image_cache::{ImageProtocol, resolve_protocol};

        let detected = match self.env.image_protocol {
            Some(InlineImages::Kitty) => ImageProtocol::Kitty,
            Some(InlineImages::Sixel) => ImageProtocol::Sixel,
            Some(InlineImages::Iterm2) => ImageProtocol::Iterm2,
            Some(InlineImages::Auto | InlineImages::Halfblocks | InlineImages::Off) | None => {
                ImageProtocol::Halfblocks
            }
        };
        self.config.conversations.previews
            && resolve_protocol(
                self.config.media.inline_images,
                self.colors(),
                self.env.graphics,
                detected,
            )
            .is_some_and(ImageProtocol::is_graphics)
    }

    /// The conversation list's width to draw (D156): the one being dragged,
    /// else the one being previewed (D59), else the config's. The renderer
    /// draws it narrower if the terminal can't fit it.
    pub fn sidebar_width(&self) -> u16 {
        if let Some(width) = self.resize.dragging {
            return width;
        }
        match self.previewed() {
            Some(SettingChoice::SidebarWidth(width)) => width,
            Some(_) | None => self.config.ui.sidebar_width,
        }
    }

    /// The message layout to draw: the one being previewed (D59), else the
    /// one in use.
    pub fn message_layout(&self) -> MessageLayout {
        match self.previewed() {
            Some(SettingChoice::Layout(layout)) => layout,
            Some(_) | None => self.layout,
        }
    }

    /// The bubble style to draw: the one being previewed (D59), else the
    /// config's.
    pub fn bubble_style(&self) -> BubbleStyle {
        match self.previewed() {
            Some(SettingChoice::BubbleStyle(style)) => style,
            Some(_) | None => self.config.messages.bubble_style,
        }
    }

    /// The configured (or currently previewed) skin choice.
    pub fn skin(&self) -> Skin {
        match self.previewed() {
            Some(SettingChoice::Skin(skin)) => skin,
            Some(_) | None => self.config.ui.skin,
        }
    }

    /// The concrete skin to draw for `now` in `tz`, resolving `Skin::Auto` by
    /// local calendar date.
    pub fn active_skin(&self, now: jiff::Timestamp, tz: &jiff::tz::TimeZone) -> ActiveSkin {
        let date = now.to_zoned(tz.clone()).date();
        self.skin().resolve_month_day(date.month(), date.day())
    }

    /// The message density to draw: the one being previewed (D59), else the
    /// config's.
    pub fn message_density(&self) -> MessageDensity {
        match self.previewed() {
            Some(SettingChoice::Density(density)) => density,
            Some(_) | None => self.config.messages.density,
        }
    }

    /// The timestamp format to draw: the one being previewed (D59), else the
    /// config's.
    pub fn timestamp_format(&self) -> TimestampFormat {
        match self.previewed() {
            Some(SettingChoice::Timestamps(timestamps)) => timestamps,
            Some(_) | None => self.config.messages.timestamps,
        }
    }

    /// Whether the logo should move (D61): it's on screen (nothing is open),
    /// the terminal has focus and `reduce_motion` is off. It also needs the
    /// last frame to have drawn its moving form (`Geometry::logo_animated`;
    /// small panes and 16 colours draw a still one).
    pub fn logo_moves(&self) -> bool {
        !self.has_lock_overlay()
            && self.open.is_none()
            && self.env.focused
            && !self.config.reduce_motion
    }

    /// The open conversation's newest messages are in front of the user: the
    /// terminal has focus, the history has loaded, and the view is at the
    /// bottom. Only then are messages read (D42).
    pub fn seeing_open(&self) -> bool {
        !self.has_lock_overlay()
            && self.env.focused
            && self
                .open
                .as_ref()
                .is_some_and(|o| !o.loading && o.scroll.is_none())
    }

    pub fn typists(&self, id: ConversationId) -> &[Typist] {
        self.typing.get(&id).map_or(&[], Vec::as_slice)
    }

    /// Whether the `index`-th attachment on `message` is downloading or queued
    /// to download (D75).
    pub fn is_downloading(&self, message: MessageRef, index: usize) -> bool {
        let key = (message, index);
        self.downloading.contains(&key)
            || self
                .download_queue
                .iter()
                .any(|j| (j.message, j.index) == key)
    }

    /// Whether the `index`-th attachment on `message` is currently being
    /// transcribed (D82).
    pub fn is_transcribing(&self, message: MessageRef, index: usize) -> bool {
        self.transcribing.contains(&(message, index))
    }

    /// The local transcription program, if transcription is local and the
    /// program wasn't found on the `PATH` (D145).
    pub fn transcriber_missing(&self) -> Option<&str> {
        let voice = &self.config.voice;
        match &self.transcriber {
            Some((program, false))
                if voice.transcribe == TranscribeMode::Local && program == voice.program() =>
            {
                Some(program)
            }
            Some(_) | None => None,
        }
    }

    /// Whether faro can play voice notes locally (not over SSH or mosh, D81).
    pub const fn can_play_audio(&self) -> bool {
        !self.env.is_remote()
    }

    /// Elapsed seconds of `message`'s `index`-th attachment if it is currently
    /// playing (D81).
    pub fn playing_voice_note(&self, message: MessageRef, index: usize) -> Option<u32> {
        self.playing_note(message, index).map(|p| p.elapsed_secs)
    }

    /// `message`'s `index`-th attachment, if it is the one playing (D183).
    pub fn playing_note(&self, message: MessageRef, index: usize) -> Option<&PlayingVoiceNote> {
        self.playing
            .as_ref()
            .filter(|p| p.message == message && p.index == index)
    }

    /// Schedule a message expiration sweep at or before `expires_at` (D165).
    pub fn note_expiry(&mut self, expires_at: Timestamp, now_wall: Timestamp, now_inst: Instant) {
        if self.next_expiry.is_some_and(|(ts, _)| ts <= expires_at) {
            return;
        }
        let delay =
            Duration::from_millis(expires_at.as_millis().saturating_sub(now_wall.as_millis()));
        self.next_expiry = Some((expires_at, now_inst + delay));
    }

    /// Replace the next expiration deadline with the store's earliest `expires_at` (D165).
    pub fn set_next_expiry(
        &mut self,
        next: Option<Timestamp>,
        now_wall: Timestamp,
        now_inst: Instant,
    ) {
        self.next_expiry = None;
        if let Some(expires_at) = next {
            self.note_expiry(expires_at, now_wall, now_inst);
        }
    }

    /// When the reducer next needs a `Tick` (a typing indicator expiring, a
    /// draft to save, a notice to clear, "stopped typing" to send, voice
    /// note playback progress, the next update check, D148, or a disappearing
    /// message expiring, D165).
    pub fn next_deadline(&self) -> Option<Instant> {
        let typing = self
            .typing
            .values()
            .flatten()
            .map(|t| t.since + TYPING_TIMEOUT);
        let draft = self
            .open
            .as_ref()
            .and_then(|o| o.draft_edited)
            .map(|t| t + DRAFT_SAVE_DELAY);
        let notice = self.notice.as_ref().and_then(|n| n.until);
        let typing_sent = self
            .open
            .as_ref()
            .and_then(|o| o.typing_sent)
            .map(|t| t.last_edit + TYPING_PAUSE);
        let playing = self.playing.as_ref().and_then(PlayingVoiceNote::next_tick);
        typing
            .chain(draft)
            .chain(notice)
            .chain(typing_sent)
            .chain(playing)
            .chain(self.updates.next_check)
            .chain(self.next_expiry.map(|(_, at)| at))
            .chain(self.auto_lock_deadline())
            .min()
    }
}

/// Same order as the store: pinned first (by position), then most recent
/// activity, then empty conversations.
pub fn sort_conversations(conversations: &mut [ConversationSummary]) {
    conversations.sort_by(|a, b| {
        let key = |c: &ConversationSummary| {
            (
                c.state.pinned.is_none(),
                c.state.pinned,
                c.last_activity.is_none(),
                std::cmp::Reverse(c.last_activity),
            )
        };
        key(a)
            .cmp(&key(b))
            .then_with(|| a.id.to_string().cmp(&b.id.to_string()))
    });
}

/// The first `len` hex digits of someone's ID: who they are when faro knows
/// no name, or which one when names clash (D65).
fn short_id(id: ServiceId, len: usize) -> String {
    id.uuid().simple().to_string().chars().take(len).collect()
}
