//! The app core (D22): the event loop that feeds the reducer and draws the UI.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::Context as _;
use crossterm::event::EventStream;
use faro_core::backend::{Backend, BackendEvents};
use faro_core::domain::{Contact, ConversationId, Group, IdentityRecord, ServiceId};
use faro_core::store::Store;
use futures_util::StreamExt as _;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use crate::config::{self, Startup};
use crate::frames::FrameLog;
use crate::theme::{ColorDepth, Themes};
use crate::tui::Tui;
use crate::ui::{self, View};

pub mod clipboard;
pub mod commands;
mod effects;
pub mod images;
mod linear_runner;
pub mod pictures;
pub mod recorder;
pub mod system;
pub mod updates;

pub use linear_runner::run as run_linear;

// The shared app (state, reducer, key map, palette), as if it were here.
pub use faro_app::app::{event, files, image_cache, keymap, linear, state, term_event, update};

use event::{AppEvent, Effect};
use state::State;
use term_event::Event;

/// At most this often (about 60 fps); floods of events are coalesced into one frame.
const FRAME: Duration = Duration::from_millis(16);

/// Who we are and who we know, loaded before the UI starts.
pub struct Directory {
    pub me: ServiceId,
    pub contacts: Vec<Contact>,
    pub groups: Vec<Group>,
    /// Names the user gave people (D65), from the store.
    pub nicknames: HashMap<ServiceId, String>,
    /// Safety numbers and verification state per person (D163), from the store.
    pub identities: HashMap<ServiceId, IdentityRecord>,
    /// Running behind the allowlist guard (`--allowlist`, D62, D95).
    pub guarded: bool,
    pub capabilities: faro_core::backend::Capabilities,
    /// Earliest message expiration timestamp in the store on startup (D165).
    pub next_expiry: Option<faro_core::domain::Timestamp>,
    pub saved_searches: Vec<String>,
}

/// Read the account, contacts and groups from the backend (local data, no
/// network), copy contacts and groups into the store, and import what the
/// backend received while faro wasn't running (D64).
pub async fn load_directory<B: Backend>(backend: &B, store: &Store) -> anyhow::Result<Directory> {
    let account = backend.whoami().await.context("reading the account")?;
    let contacts = backend.contacts().await.context("reading contacts")?;
    let groups = backend.groups().await.context("reading groups")?;
    tracing::info!(
        account = %account.service_id,
        contacts = contacts.len(),
        groups = groups.len(),
        capabilities = ?backend.capabilities(),
        "backend ready"
    );
    store.upsert_contacts(contacts.clone()).await?;
    store.upsert_groups(groups.clone()).await?;
    match backend.identities().await {
        Ok(identities) => store.upsert_identities(identities).await?,
        Err(error) => tracing::warn!(%error, "reading safety numbers failed"),
    }
    match backend.disappearing_timers().await {
        Ok(timers) => store.upsert_disappearing_timers(timers).await?,
        Err(error) => tracing::warn!(%error, "reading disappearing timers failed"),
    }
    let known: Vec<ConversationId> = std::iter::once(ConversationId::Direct(account.service_id))
        .chain(groups.iter().map(|g| ConversationId::Group(g.id)))
        .chain(
            contacts
                .iter()
                .map(|c| ConversationId::Direct(c.service_id)),
        )
        .collect();
    match backend.stored_events(&known).await {
        Ok(events) => {
            let count = events.len();
            for event in events {
                store.apply(event).await?;
            }
            tracing::info!(events = count, "caught up with what the backend kept");
        }
        Err(error) => tracing::warn!(%error, "reading what the backend kept failed"),
    }
    let now = update::wall_clock();
    let sweep = store.sweep_expired(now).await?;
    if !sweep.messages.is_empty() {
        tracing::info!(
            messages = sweep.messages.len(),
            attachments = sweep.attachment_paths.len(),
            "swept expired disappearing messages on startup"
        );
        if let Err(error) = backend.purge_expired(&sweep.messages).await {
            tracing::warn!(%error, "purging expired messages from backend on startup failed");
        }
        unlink_expired_attachments(sweep.attachment_paths);
    }
    let next_expiry = store.next_expiry().await?;
    let nicknames = store.nicknames().await?;
    let identities = store.identities().await?;
    let saved_searches = store
        .app_state(faro_app::app::storage::SAVED_SEARCHES)
        .await?
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect();
    Ok(Directory {
        me: account.service_id,
        contacts,
        groups,
        nicknames,
        identities,
        guarded: false,
        capabilities: backend.capabilities(),
        next_expiry,
        saved_searches,
    })
}

/// The state before anything else is known: who we are, who we know, and what
/// the terminal and user themes look like.
pub(super) fn initial_state(
    directory: Directory,
    detected: state::Detected,
    startup: &mut Startup,
) -> State {
    let mut state = State::new(directory.me, directory.contacts, directory.groups)
        .with_nicknames(directory.nicknames)
        .with_identities(directory.identities)
        .with_saved_searches(directory.saved_searches)
        .with_passphrase_verifier(startup.passphrase_verifier.take());
    state.capabilities = directory.capabilities;
    state.set_next_expiry(directory.next_expiry, update::wall_clock(), Instant::now());
    if directory.guarded {
        state.guard = state::Guard::On;
    }
    state.profile = startup.profile;
    state.updates.built = updates::BUILT;
    state.attachments_dir.clone_from(&startup.attachments_dir);
    state.pictures_dir.clone_from(&startup.pictures_dir);
    state.config_path.clone_from(&startup.path);
    sense_terminal(&mut state, detected);
    for problem in state.user_themes.load(std::mem::take(&mut startup.themes)) {
        startup
            .problems
            .push(faro_core::config::Problem::warning(format!(
                "themes/{problem}"
            )));
    }
    state
}

/// Run the TUI until the user quits or faro is told to stop. Must run inside a
/// `LocalSet`: the backend is driven by a local task (`commands.rs`).
#[expect(
    clippy::too_many_lines,
    reason = "the app loop: one select over every input source reads best in one place"
)]
pub async fn run<B: Backend + 'static>(
    backend: B,
    mut backend_events: BackendEvents,
    store: Store,
    directory: Directory,
    tz: jiff::tz::TimeZone,
    detected: state::Detected,
    mut startup: Startup,
) -> anyhow::Result<()> {
    let mut terminate = signal(SignalKind::terminate()).context("listening for SIGTERM")?;
    let mut hangup = signal(SignalKind::hangup()).context("listening for SIGHUP")?;
    let (results_tx, mut results) = mpsc::unbounded_channel();
    let (effects, worker) = effects::spawn(store, results_tx.clone());
    let (commands, command_task) = commands::spawn(
        backend,
        directory.me,
        startup.attachments_dir.clone(),
        startup.pictures_dir.clone(),
        results_tx.clone(),
    );
    let (config_writer, config_task) =
        config::spawn_writer(startup.path.clone(), results_tx.clone());
    // Hot reload (D48); without it, faro still works with what it read.
    let watch = config::try_watch(&startup.path, &results_tx, &mut startup.problems);
    let (router, mut clipboard_requests) =
        Router::new(commands, effects, config_writer, results_tx);
    let mut state = initial_state(directory, detected, &mut startup);
    clipboard::sweep(state.attachments_dir.clone());
    let configured = update::configure(&mut state, startup.config, startup.problems);
    router.dispatch(configured, &state);
    let mut tui = Tui::enter(state.config.mouse.enabled).context("setting up the terminal")?;
    let mut images = detect_images(&mut state).await;
    images.asked_for(&state.env.tmux_clients);
    let frame_log = FrameLog::from_env().map(|(log, task)| {
        tui.log_frames(log);
        task
    });
    // `None` while a clipboard read or an image probe has the tty (D90).
    let mut input = Some(EventStream::new());
    let mut paste = clipboard::Paste::default();
    // Asking the terminal about images mid-session (D137).
    let (probe_tx, mut probe_rx) =
        tokio::sync::mpsc::unbounded_channel::<(images::probe::Probe, Vec<String>)>();
    let mut probing = false;
    router.dispatch(vec![Effect::LoadConversations], &state);

    let mut themes = Themes::default();
    let mut dirty = true;
    let mut last_draw: Option<Instant> = None;
    let mut logo_since: Option<Instant> = None;
    loop {
        if tui.mouse() != state.config.mouse.enabled {
            tui.set_mouse(state.config.mouse.enabled)
                .context("switching the mouse")?;
        }
        if dirty && last_draw.is_none_or(|t| t.elapsed() >= FRAME) {
            let logo = logo_time(&mut logo_since, &state);
            let geometry = draw(&mut tui, &mut state, &mut themes, &mut images, &tz, logo)?;
            images.spawn_wanted(&geometry.images_wanted);
            last_draw = Some(Instant::now());
            dirty = false;
            // Same picture; only bookkeeping (and maybe loading older messages).
            let drawn_effects = update::update(&mut state, AppEvent::Drawn(geometry));
            router.dispatch(drawn_effects, &state);
        }
        if state.quit {
            break;
        }
        let redraw_at = last_draw.map_or_else(Instant::now, |t| t + FRAME);
        let deadline = state.next_deadline();
        let logo_at = logo_frame(&state, last_draw);
        let held_until = paste.deadline();
        let events = tokio::select! {
            terminal = next_input(&mut input), if input.is_some() => match terminal {
                Some(Ok(event)) => paste.filter(&mut input, event, &router.results),
                Some(Err(error)) => {
                    tracing::error!(%error, "terminal input failed");
                    vec![AppEvent::Shutdown]
                }
                None => vec![AppEvent::Shutdown],
            },
            () = sleep_until(held_until.unwrap_or_else(Instant::now)), if held_until.is_some() => {
                paste.flush()
            }
            Some(action) = clipboard_requests.recv(), if !probing => {
                match action {
                    clipboard::Action::Read(request) => {
                        let dir = state.attachments_dir.clone();
                        paste.begin(&mut input, request, dir, &router.results);
                    }
                    clipboard::Action::Cancel => paste.cancel(),
                }
                continue;
            }
            // A panic elsewhere already gave the terminal back: leave now,
            // before another frame lands on the shell (D151).
            () = crate::crash::stopped() => break,
            Some(event) = backend_events.recv() => vec![AppEvent::Backend(event)],
            Some(event) = results.recv() => vec![event],
            Some((answer, clients)) = probe_rx.recv() => {
                probing = false;
                // Focus reports read with the answer still count (D42).
                if let Some(gained) = answer.focus {
                    let focus = if gained {
                        Event::FocusGained
                    } else {
                        Event::FocusLost
                    };
                    handle(AppEvent::Terminal(focus), &mut state, &router);
                }
                images.adopt(answer, clients);
                state.env.image_protocol = (state.config.media.inline_images
                    == faro_core::config::InlineImages::Auto
                    && state.env.graphics == state::GraphicsSupport::Direct)
                    .then(|| images.detected_mode());
                input.get_or_insert_with(EventStream::new);
                dirty = true;
                continue;
            }
            // Decoded off the UI thread (D79): straight into the cache.
            Some(decoded) = images.next_decoded() => {
                images.insert(decoded);
                dirty = true;
                continue;
            }
            () = sleep_until(redraw_at), if dirty => continue,
            () = sleep_until(logo_at.unwrap_or_else(Instant::now)), if logo_at.is_some() => {
                dirty = true;
                continue;
            }
            () = sleep_until(deadline.unwrap_or_else(Instant::now)), if deadline.is_some() => {
                vec![AppEvent::Tick]
            }
            _ = terminate.recv() => vec![AppEvent::Shutdown],
            _ = hangup.recv() => vec![AppEvent::Shutdown],
        };
        for event in events {
            paste.resume(&mut input, &event);
            if let AppEvent::ExpiredSwept { sweep, .. } = &event
                && !sweep.attachment_paths.is_empty()
            {
                images.evict_paths(&sweep.attachment_paths);
                unlink_expired_attachments(sweep.attachment_paths.clone());
            }
            dirty |= update::affects_view(&event);
            // Mouse moves cost a frame only when they light up or dim the
            // list's border (D156).
            let hover = state.resize.hover;
            let was_locked = state.is_locked();
            handle(event, &mut state, &router);
            if !was_locked && state.is_locked() {
                images.clear();
                clipboard::sweep(state.attachments_dir.clone());
            }
            dirty |= state.resize.hover != hover || state.is_locked() != was_locked;
        }
        // Graphics became possible (the mosh or other client left), or
        // another terminal attached: ask the terminal now instead of at the
        // next start, and send the pictures again (D137).
        if !probing && input.is_some() && images.wants_probe(&state) {
            probing = true;
            input = None;
            let answer = probe_tx.clone();
            let clients = state.env.tmux_clients.clone();
            tokio::spawn(async move {
                let _ = answer.send((images::probe::ask().await, clients));
            });
        }
    }

    paste.stop();
    drop(tui);
    let attachments_dir = state.attachments_dir.clone();
    if let Some(task) = frame_log {
        finish(task, "frame log").await;
    }
    drop(watch);
    shutdown(router, command_task, worker, config_task, attachments_dir).await;
    Ok(())
}

/// The inline image protocol to use, asking the terminal at startup if it's
/// `auto` and safe to ask (D78, D84).
async fn detect_images(state: &mut State) -> images::Images {
    let images = images::Images::detect(state.config.media.inline_images, state.env.graphics).await;
    state.env.image_protocol = (state.config.media.inline_images
        == faro_core::config::InlineImages::Auto
        && state.env.graphics == state::GraphicsSupport::Direct)
        .then(|| images.detected_mode());
    images
}

/// One event, through the reducer.
fn handle(event: AppEvent, state: &mut State, router: &Router) {
    let effects = update::update(state, event);
    router.dispatch(effects, state);
}

/// The next terminal event; never, while a clipboard read has the tty.
async fn next_input(input: &mut Option<EventStream>) -> Option<std::io::Result<Event>> {
    match input {
        Some(stream) => stream
            .next()
            .await
            .map(|e| e.map(crate::tui::input::convert)),
        None => std::future::pending().await,
    }
}

/// Abort in-flight backend commands and wait for store and config writes to finish.
pub(super) async fn shutdown(
    router: Router,
    command_task: tokio::task::JoinHandle<()>,
    worker: tokio::task::JoinHandle<()>,
    config_task: tokio::task::JoinHandle<()>,
    attachments_dir: std::path::PathBuf,
) {
    // A send still in flight is abandoned; the store marks it failed on the
    // next start (`Store::fail_unsent`).
    command_task.abort();
    router.audio.borrow_mut().stop();
    router.recorder.borrow_mut().cancel();
    let Router {
        effects, config, ..
    } = router;
    // Let queued writes finish before the caller closes the store.
    drop(effects);
    finish(worker, "effects worker").await;
    // Same for a setting changed just before quitting.
    drop(config);
    finish(config_task, "config writer").await;
    let _ = tokio::task::spawn_blocking(move || {
        faro_core::paths::sweep_temp_plaintext(&attachments_dir)
    })
    .await;
}

/// Assemble the `faro doctor` plain-text diagnostic report without starting
/// the TUI or opening the Signal backend (`#47`).
pub fn doctor(detected: state::Detected, mut startup: Startup) -> String {
    let directory = Directory {
        me: ServiceId::Aci(uuid::Uuid::nil()),
        contacts: Vec::new(),
        groups: Vec::new(),
        nicknames: HashMap::new(),
        identities: HashMap::new(),
        guarded: false,
        capabilities: faro_core::backend::Capabilities::default(),
        next_expiry: None,
        saved_searches: Vec::new(),
    };
    let mut state = initial_state(directory, detected, &mut startup);
    let _ = update::configure(&mut state, startup.config, startup.problems);
    if state.config.voice.transcribe == faro_core::config::TranscribeMode::Local {
        let program = state.config.voice.program().to_owned();
        let found = system::command_exists(&program);
        state.transcriber = Some((program, found));
    }
    faro_app::app::doctor::report(&state)
}

/// What faro knows about the terminal before the first frame.
fn sense_terminal(state: &mut State, detected: state::Detected) {
    state.env.over_ssh = system::over_ssh();
    state.env.emoji = detected.emoji;
    state.env.glyphs = detected.glyphs;
    state.env.graphics = detected.graphics;
    state.env.graphics_blocker = detected.graphics_blocker;
    state.env.tmux_clients = detected.tmux_clients;
    state.env.colors = ColorDepth::detect(|var| std::env::var(var).ok());
    tracing::info!(colors = ?state.env.colors, "colour depth detected");
}

/// Where effects go: store work to the effects worker, backend commands to
/// the command task, settings to the config writer; terminal and system
/// effects run here, on the app loop.
pub(super) struct Router {
    commands: mpsc::UnboundedSender<event::Command>,
    effects: mpsc::UnboundedSender<Effect>,
    config: mpsc::UnboundedSender<faro_core::config::SettingEdit>,
    results: mpsc::UnboundedSender<AppEvent>,
    audio: std::cell::RefCell<system::AudioPlayer>,
    /// The voice note being recorded (D184).
    recorder: std::cell::RefCell<recorder::Recorder>,
    /// Clipboard reads and cancellations go to the app loop, which owns the terminal input (D90).
    clipboard: mpsc::UnboundedSender<clipboard::Action>,
}

impl Router {
    /// The router, and where clipboard reads arrive for the app loop.
    pub(super) fn new(
        commands: mpsc::UnboundedSender<event::Command>,
        effects: mpsc::UnboundedSender<Effect>,
        config: mpsc::UnboundedSender<faro_core::config::SettingEdit>,
        results: mpsc::UnboundedSender<AppEvent>,
    ) -> (Self, mpsc::UnboundedReceiver<clipboard::Action>) {
        let (clipboard, requests) = mpsc::unbounded_channel();
        let router = Self {
            commands,
            effects,
            config,
            results,
            audio: std::cell::RefCell::new(system::AudioPlayer::default()),
            recorder: std::cell::RefCell::default(),
            clipboard,
        };
        (router, requests)
    }

    /// Clipboard reads go to the app loop, which owns the input (D90).
    fn read_clipboard(
        &self,
        conversation: faro_core::domain::ConversationId,
        system: bool,
    ) -> bool {
        self.clipboard
            .send(clipboard::Action::Read(clipboard::Request {
                conversation,
                system,
            }))
            .is_ok()
    }

    pub(super) fn dispatch(&self, list: Vec<Effect>, state: &State) {
        for effect in list {
            if !self.deliver(effect, state) {
                tracing::error!("a worker task stopped; dropping an effect");
            }
        }
    }

    /// One effect to its owner: store work to the effects worker, backend
    /// commands to the command task, settings to the config writer; terminal
    /// and system effects run here, on the app loop. Whether it was delivered.
    #[expect(
        clippy::too_many_lines,
        reason = "flat dispatch table over every Effect variant"
    )]
    fn deliver(&self, effect: Effect, state: &State) -> bool {
        match effect {
            Effect::Backend(command) => self.commands.send(command).is_ok(),
            Effect::Copy(text) => {
                system::copy(&text);
                true
            }
            Effect::OpenUrl(url) => {
                system::open_url(url, self.results.clone());
                true
            }
            Effect::OpenFile(path) => {
                system::open_file(path, self.results.clone());
                true
            }
            Effect::PlayAudio {
                message,
                index,
                path,
                player,
            } => {
                self.audio
                    .borrow_mut()
                    .play(message, index, path, player, self.results.clone());
                true
            }
            Effect::StopAudio => {
                self.audio.borrow_mut().stop();
                true
            }
            Effect::SaveToDownloads {
                source,
                file_name,
                content_type,
            } => {
                system::save_to_downloads(source, file_name, content_type, self.results.clone());
                true
            }
            Effect::ListFiles(query) => {
                system::list_files(query, self.results.clone());
                true
            }
            Effect::ListPictures => {
                pictures::list(state.pictures_dir.clone(), self.results.clone());
                true
            }
            Effect::CheckCommand(program) => {
                system::check_command(program, self.results.clone());
                true
            }
            Effect::StageFile(path) => {
                system::stage_file(path, self.results.clone());
                true
            }
            Effect::CheckPaste { raw, path } => {
                system::check_paste(raw, path, self.results.clone());
                true
            }
            Effect::CheckTerminal => {
                system::check_terminal(self.results.clone());
                true
            }
            Effect::ReadClipboardImage {
                conversation,
                system,
            } => self.read_clipboard(conversation, system),
            Effect::CancelClipboardPaste => self.clipboard.send(clipboard::Action::Cancel).is_ok(),
            Effect::DiscardStagedImage(path) => {
                clipboard::discard_file(path);
                true
            }
            Effect::Record(control) => {
                self.recorder
                    .borrow_mut()
                    .control(control, &state.attachments_dir, &self.results);
                true
            }
            Effect::Bell => {
                system::bell();
                true
            }
            Effect::ReleaseFocus => true, // the terminal keeps its own focus (§4.3)
            Effect::DesktopNotify { title, body } => {
                system::desktop_notify(
                    title,
                    body,
                    state.config.notifications.desktop,
                    state.env.glyphs,
                    state.env.is_remote(),
                );
                true
            }
            Effect::CheckForUpdate => {
                updates::check(&self.results);
                true
            }
            Effect::SaveSetting(edit) => self.config.send(edit).is_ok(),
            store @ (Effect::LoadConversations
            | Effect::LoadMessages(_)
            | Effect::LoadOlder { .. }
            | Effect::LoadMessagesAround { .. }
            | Effect::LoadQuoteThread { .. }
            | Effect::SearchMessages { .. }
            | Effect::LoadMessageReceipts { .. }
            | Effect::Persist(_)
            | Effect::SaveAttachment { .. }
            | Effect::InlineLongText { .. }
            | Effect::MarkRead(_)
            | Effect::ReadElsewhere(_)
            | Effect::SweepExpired(_)
            | Effect::SaveDisappearingTimer(..)
            | Effect::DeleteConversation(_)
            | Effect::SaveConversationState(..)
            | Effect::SaveNickname(..)
            | Effect::SaveVerification(..)
            | Effect::SaveRecentReactions(_)
            | Effect::SaveSavedSearches(_)
            | Effect::LoadUpdateState
            | Effect::SaveUpdateState { .. }
            | Effect::LoadSession
            | Effect::SaveSession(_)
            | Effect::RememberOpen(_)) => self.effects.send(store).is_ok(),
        }
    }
}

/// Wait for a worker to finish its queue.
async fn finish(task: tokio::task::JoinHandle<()>, name: &str) {
    if let Err(error) = task.await {
        tracing::error!(%error, "{name} failed");
    }
}

#[expect(
    clippy::disallowed_methods,
    reason = "unlinking expired attachment files runs inside spawn_blocking"
)]
pub(super) fn unlink_expired_attachments(paths: Vec<std::path::PathBuf>) {
    if paths.is_empty() {
        return;
    }
    tokio::task::spawn_blocking(move || {
        for path in paths {
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(%error, path = %path.display(), "removing expired attachment failed");
            }
        }
    });
}

/// Draw a frame (clearing the screen first if asked to) and report where
/// things ended up.
fn draw(
    tui: &mut Tui,
    state: &mut State,
    themes: &mut Themes,
    images: &mut images::Images,
    tz: &jiff::tz::TimeZone,
    logo_time: Option<f64>,
) -> anyhow::Result<state::Geometry> {
    images.prepare_frame(state);
    // Unknown names were reported when the config was read.
    let theme = themes.get(state.theme_name(), state.colors(), &state.user_themes);
    let view = View {
        theme,
        tz,
        now: jiff::Timestamp::now(),
        logo_time,
        images,
    };
    let mut geometry = state::Geometry::default();
    if std::mem::take(&mut state.env.repaint) {
        tui.clear().context("clearing the screen")?;
    }
    tui.draw(|frame| geometry = ui::render(frame, state, &view))
        .context("drawing")?;
    // Follows what's on screen, so it's checked once per frame (D49).
    tui.set_title(state.window_title(view.now_timestamp()).as_deref())
        .context("setting the window title")?;
    Ok(geometry)
}

/// When the logo needs its next frame (D61): only while the last frame drew
/// it moving and it should still move. Otherwise nothing is scheduled, so a
/// still logo costs no wakeups.
fn logo_frame(state: &State, last_draw: Option<Instant>) -> Option<Instant> {
    (state.geometry.logo_animated && state.logo_moves())
        .then(|| last_draw.map_or_else(Instant::now, |t| t + ui::logo::FRAME))
}

/// Seconds into the logo's animation, counted from when it started moving
/// so that it starts from the still picture; `None` while it stands still.
fn logo_time(since: &mut Option<Instant>, state: &State) -> Option<f64> {
    if !state.logo_moves() {
        *since = None;
        return None;
    }
    let start = *since.get_or_insert_with(Instant::now);
    Some(ui::logo::STILL + start.elapsed().as_secs_f64())
}

#[cfg(test)]
mod tests {
    use tokio::time::Instant;

    use super::{logo_frame, logo_time};
    use crate::fixtures::loaded_state;
    use crate::ui::logo::{FRAME, STILL};

    #[test]
    fn the_logo_timer_runs_only_while_the_logo_moves_on_screen() {
        let mut state = loaded_state();
        state.geometry.logo_animated = true;
        let drawn = Instant::now();
        assert_eq!(logo_frame(&state, Some(drawn)), None, "a chat is open");
        state.open = None;
        assert_eq!(logo_frame(&state, Some(drawn)), Some(drawn + FRAME));
        state.env.focused = false;
        assert_eq!(logo_frame(&state, Some(drawn)), None, "unfocused");
        state.env.focused = true;
        state.config.reduce_motion = true;
        assert_eq!(logo_frame(&state, Some(drawn)), None, "reduce motion");
        state.config.reduce_motion = false;
        state.geometry.logo_animated = false;
        assert_eq!(
            logo_frame(&state, Some(drawn)),
            None,
            "drawn still (small pane, 16 colours)"
        );
    }

    #[test]
    fn the_animation_starts_from_the_still_picture() {
        let mut state = loaded_state();
        state.open = None;
        let mut since = None;
        let t = logo_time(&mut since, &state).unwrap();
        assert!((STILL..STILL + 1.0).contains(&t), "{t}");
        assert!(since.is_some());
        state.config.reduce_motion = true;
        assert_eq!(logo_time(&mut since, &state), None);
        assert_eq!(since, None);
    }
}
