//! The command palette (M4 task 8, D44).

use crate::app::term_event::{MouseButton, MouseEvent, MouseEventKind};
use faro_core::config::{BubbleStyle, ColorChoice, ConfigValue, EmojiChoice, SettingEdit, key};
use faro_core::store::ConversationState;
use ratatui::layout::Rect;

use super::*;
use crate::app::keymap::Action;
use crate::app::palette::{ItemKind, Level, PaletteCommand, Setting};
use crate::app::state::{
    ConversationAction, EmojiMode, Focus, MessageLayout, PaletteGeometry, SidebarView,
};
use crate::theme::ColorDepth;

fn ctrl(c: char) -> AppEvent {
    key(KeyCode::Char(c), KeyModifiers::CONTROL)
}

fn palette_open(state: &mut State, query: &str) {
    update(state, ctrl('p'));
    typed(state, query);
}

fn selected(state: &State) -> Option<ItemKind> {
    state
        .palette
        .as_ref()
        .and_then(|p| p.selected_item())
        .map(|i| i.kind.clone())
}

fn selected_title(state: &State) -> String {
    state
        .palette
        .as_ref()
        .and_then(|p| p.selected_item())
        .map(|i| i.title.clone())
        .unwrap_or_default()
}

fn kinds(state: &State) -> Vec<ItemKind> {
    let palette = state.palette.as_ref().unwrap();
    palette
        .matches
        .iter()
        .map(|m| palette.items[m.item].kind.clone())
        .collect()
}

fn titles(state: &State) -> Vec<String> {
    let palette = state.palette.as_ref().unwrap();
    palette
        .matches
        .iter()
        .map(|m| palette.items[m.item].title.clone())
        .collect()
}

fn breadcrumb(state: &State) -> String {
    state.palette.as_ref().unwrap().breadcrumb()
}

fn level(state: &State) -> Level {
    state.palette.as_ref().unwrap().level()
}

fn enter(state: &mut State) -> Vec<Effect> {
    update(state, key(KeyCode::Enter, KeyModifiers::NONE))
}

#[test]
fn image_protocols_are_selected_saved_and_explained() {
    use crate::app::palette::{self, SettingChoice};
    use crate::app::state::GraphicsSupport;
    use faro_core::config::InlineImages;

    let mut state = loaded_state();
    state.env.colors = ColorDepth::Truecolor;
    state.env.graphics = GraphicsSupport::HalfblocksOnly;
    palette_open(&mut state, ":Inline images");
    enter(&mut state);
    assert_eq!(level(&state), Level::Setting(Setting::InlineImages));
    assert_eq!(
        titles(&state),
        vec![
            "auto (halfblocks)",
            "kitty",
            "sixel",
            "iterm2",
            "halfblocks",
            "off"
        ]
    );
    assert!(
        palette::note(&state, level(&state))
            .unwrap()
            .contains("mixed or detached")
    );
    press(&mut state, KeyCode::Down);
    let effects = enter(&mut state);
    assert_eq!(state.config.media.inline_images, InlineImages::Kitty);
    assert!(effects.contains(&Effect::SaveSetting(SettingEdit {
        path: key::INLINE_IMAGES,
        value: ConfigValue::Text("kitty".to_owned()),
    })));
    assert_eq!(level(&state), Level::Settings);
    assert_eq!(
        palette::cycled(&state, Setting::InlineImages, true),
        Some(SettingChoice::InlineImages(InlineImages::Sixel))
    );
    let note = palette::note(&state, Level::Setting(Setting::InlineImages)).unwrap();
    assert!(note.contains("Forced kitty") && note.contains("passthrough"));
    update(
        &mut state,
        AppEvent::ConfigRead(Ok("[media]\ninline_images = \"iterm2\"\n".to_owned())),
    );
    assert_eq!(state.config.media.inline_images, InlineImages::Iterm2);
}

#[test]
fn auto_image_notes_explain_detection_and_fallbacks() {
    use crate::app::palette;
    use crate::app::state::GraphicsSupport;
    use faro_core::config::InlineImages;

    let mut state = loaded_state();
    let level = Level::Setting(Setting::InlineImages);
    state.env.colors = ColorDepth::Truecolor;
    state.env.graphics = GraphicsSupport::Direct;
    assert!(
        palette::note(&state, level)
            .unwrap()
            .contains("asking the terminal")
    );
    state.env.image_protocol = Some(InlineImages::Kitty);
    assert!(
        palette::note(&state, level)
            .unwrap()
            .contains("Auto: kitty")
    );
    state.env.emoji.mosh = true;
    state.env.graphics_blocker = Some(crate::app::state::GraphicsBlocker::Mosh);
    assert!(palette::note(&state, level).unwrap().contains("mosh"));
    state.env.colors = ColorDepth::Indexed256;
    assert!(
        palette::note(&state, level)
            .unwrap()
            .contains("256 colours")
    );
    state.env.colors = ColorDepth::Ansi16;
    assert!(palette::note(&state, level).unwrap().contains("Images off"));
}

fn press(state: &mut State, code: KeyCode) {
    update(state, key(code, KeyModifiers::NONE));
}

/// Type `query` in the level shown and open (or run) the best match.
fn pick(state: &mut State, query: &str) -> Vec<Effect> {
    typed(state, query);
    enter(state)
}

#[test]
fn ctrl_p_opens_the_categories_and_esc_closes() {
    let mut state = loaded_state();
    update(&mut state, ctrl('p'));
    assert_eq!(level(&state), Level::Root);
    assert_eq!(breadcrumb(&state), "Command palette");
    assert_eq!(
        kinds(&state),
        Level::categories(Some(climbing()))
            .map(ItemKind::Level)
            .to_vec()
    );
    assert_eq!(
        titles(&state),
        vec!["Chats", "Themes", "Settings", "Commands", "Keys", "Search"]
    );
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
    assert!(state.palette.is_none());
    // The message input wasn't touched.
    assert_eq!(state.open.as_ref().unwrap().input.text(), "");
}

#[test]
fn typing_filters_only_the_level_shown() {
    let mut state = loaded_state();
    // The root lists categories, not conversations.
    palette_open(&mut state, "ali");
    assert_eq!(kinds(&state), vec![]);
    update(&mut state, ctrl('u'));
    // Opening Chats and typing there finds her.
    pick(&mut state, "chats");
    assert_eq!(breadcrumb(&state), "Chats");
    typed(&mut state, "ali");
    assert_eq!(selected(&state), Some(ItemKind::Conversation(alice())));
    // The query isn't typed into the message input.
    assert_eq!(state.open.as_ref().unwrap().input.text(), "");
    let effects = enter(&mut state);
    assert!(state.palette.is_none());
    assert_eq!(open_id(&state), Some(alice()));
    assert_eq!(state.focus, Focus::Input);
    assert!(effects.contains(&Effect::LoadMessages(alice())));
}

#[test]
fn prefixes_jump_into_a_category() {
    let mut state = loaded_state();
    palette_open(&mut state, ">");
    assert_eq!(level(&state), Level::Commands);
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "");
    assert!(kinds(&state).iter().all(|k| matches!(
        k,
        ItemKind::Command(_)
            | ItemKind::Level(
                Level::People
                    | Level::Devices
                    | Level::Doctor
                    | Level::Nickname(_)
                    | Level::AttachFile
                    | Level::ChatLinks
            )
    )));
    // Backspace on an empty query goes back up.
    press(&mut state, KeyCode::Backspace);
    assert_eq!(level(&state), Level::Root);
    assert_eq!(selected(&state), Some(ItemKind::Level(Level::Commands)));
    typed(&mut state, "@");
    assert_eq!(
        kinds(&state),
        vec![
            ItemKind::Conversation(bob()),
            ItemKind::Conversation(climbing()),
            ItemKind::Conversation(alice()),
            ItemKind::Conversation(ConversationId::Direct(ME)),
        ]
    );
    press(&mut state, KeyCode::Backspace);
    typed(&mut state, "?");
    assert!(kinds(&state).iter().all(|k| *k == ItemKind::Key));
    press(&mut state, KeyCode::Backspace);
    typed(&mut state, ":");
    assert_eq!(titles(&state), SETTINGS_LIST.to_vec());
    // What follows the prefix is the category's query.
    press(&mut state, KeyCode::Backspace);
    press(&mut state, KeyCode::Backspace);
    typed(&mut state, "@bo");
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "bo");
    assert_eq!(selected(&state), Some(ItemKind::Conversation(bob())));
    // Below the root a prefix is just a character.
    update(&mut state, ctrl('u'));
    typed(&mut state, ">zzz");
    assert_eq!(level(&state), Level::Chats);
    assert_eq!(kinds(&state), vec![]);
    // Enter with nothing to run keeps the palette open.
    enter(&mut state);
    assert!(state.palette.is_some());
}

/// `Settings ›` with nothing typed: every setting under its section.
const SETTINGS_LIST: [&str; 46] = [
    "Appearance",
    "Colours",
    "Skin",
    "Emoji",
    "Sidebar width",
    "Reduce motion",
    "Messages",
    "Message layout",
    "Timestamps",
    "Read receipts",
    "Bubbles",
    "Bubble style",
    "Bubble padding",
    "Match bubble widths",
    "Message density",
    "Notifications",
    "Bell",
    "Unread count in the window title",
    "Desktop notifications",
    "Notification privacy",
    "Conversations",
    "Allowlist mode",
    "Restore last session",
    "Message previews",
    "Time in the list",
    "Typing and drafts",
    "Avatars",
    "Media",
    "Inline images",
    "Auto-download media",
    "Paste from the system clipboard",
    "Voice notes",
    "Transcription",
    "Auto-transcribe",
    "Auto-transcribe notes up to",
    "Model",
    "Command",
    "Endpoint",
    "Remote model",
    "Language",
    "Input",
    "Mouse",
    "Security",
    "Auto-lock after inactivity",
    "Updates",
    "Check for updates",
];

#[test]
fn moving_down_and_up_the_tree() {
    let mut state = loaded_state();
    update(&mut state, ctrl('p'));
    pick(&mut state, "sett");
    assert_eq!(breadcrumb(&state), "Settings");
    typed(&mut state, "colo");
    let item = state.palette.as_ref().unwrap().selected_item().unwrap();
    assert_eq!(item.title, "Colours");
    assert_eq!(item.detail, "auto (truecolor detected)");
    // Enter opens a setting's sub-level; it lists its values, the current one marked.
    enter(&mut state);
    assert_eq!(breadcrumb(&state), "Settings › Colours");
    let values: Vec<(String, Option<bool>)> = {
        let palette = state.palette.as_ref().unwrap();
        palette
            .items
            .iter()
            .map(|i| (i.title.clone(), i.current))
            .collect()
    };
    assert_eq!(
        values,
        vec![
            ("auto (truecolor detected)".to_owned(), Some(true)),
            ("truecolor".to_owned(), Some(false)),
            ("256".to_owned(), Some(false)),
            ("16 (system theme)".to_owned(), Some(false)),
        ]
    );
    // → on a value doesn't run it.
    press(&mut state, KeyCode::Right);
    assert_eq!(level(&state), Level::Setting(Setting::Colors));
    // ← goes back, the setting selected; so does Backspace on an empty query.
    press(&mut state, KeyCode::Left);
    assert_eq!(breadcrumb(&state), "Settings");
    assert_eq!(
        selected(&state),
        Some(ItemKind::Level(Level::Setting(Setting::Colors)))
    );
    press(&mut state, KeyCode::Backspace);
    assert_eq!(level(&state), Level::Root);
    assert_eq!(selected(&state), Some(ItemKind::Level(Level::Settings)));
    pick(&mut state, "sett");
    // With a query, ← and Backspace edit it.
    typed(&mut state, "ab");
    press(&mut state, KeyCode::Left);
    press(&mut state, KeyCode::Backspace);
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "b");
    assert_eq!(level(&state), Level::Settings);
    // ← at the start of a non-empty query goes up; at the root, ← and Backspace
    // do nothing.
    press(&mut state, KeyCode::Left);
    assert_eq!(level(&state), Level::Root);
    press(&mut state, KeyCode::Left);
    press(&mut state, KeyCode::Backspace);
    assert_eq!(level(&state), Level::Root);
    assert!(state.palette.is_some());
}

#[test]
fn headers_are_skipped() {
    let mut state = loaded_state();
    palette_open(&mut state, ":");
    let at = |state: &State| state.palette.as_ref().unwrap().selected;
    // Opening starts on the first setting, under the first header.
    assert_eq!(at(&state), 1);
    assert_eq!(selected_title(&state), "Colours");
    press(&mut state, KeyCode::Up);
    assert_eq!(
        selected_title(&state),
        "Auto-lock after inactivity",
        "wraps past the header"
    );
    press(&mut state, KeyCode::Up);
    assert_eq!(selected_title(&state), "Mouse", "skips Security");
    press(&mut state, KeyCode::Up);
    assert_eq!(
        selected_title(&state),
        "Transcription",
        "skips Input and the transcription settings (transcription off)"
    );
    press(&mut state, KeyCode::Down);
    press(&mut state, KeyCode::Down);
    press(&mut state, KeyCode::Down);
    assert_eq!(selected_title(&state), "Colours", "wraps past Appearance");
    for _ in 0..8 {
        press(&mut state, KeyCode::Down);
    }
    assert_eq!(selected_title(&state), "Bell", "skips Notifications");
    press(&mut state, KeyCode::Up);
    assert_eq!(
        selected_title(&state),
        "Read receipts",
        "skips Notifications and the bubble settings (IRC layout)"
    );
    // A page that lands on a header takes the setting below it.
    press(&mut state, KeyCode::PageUp);
    assert_eq!(at(&state), 1);
    // The wheel skips them too.
    state.geometry.palette = Some(PaletteGeometry {
        area: Rect::new(10, 2, 60, 18),
        list: Rect::new(11, 5, 58, 14),
        offset: 0,
    });
    let wheel = AppEvent::Terminal(Event::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollUp,
        column: 20,
        row: 6,
        modifiers: KeyModifiers::NONE,
    }));
    update(&mut state, wheel);
    assert_eq!(selected_title(&state), "Auto-lock after inactivity");
}

#[test]
fn typing_keeps_the_headers_of_groups_with_matches() {
    let mut state = loaded_state();
    palette_open(&mut state, ":bell");
    assert_eq!(titles(&state), vec!["Notifications", "Bell"]);
    assert_eq!(selected_title(&state), "Bell");
    // A section's title matches its settings.
    update(&mut state, ctrl('u'));
    typed(&mut state, "notif");
    assert_eq!(
        titles(&state),
        vec![
            "Notifications",
            "Bell",
            "Unread count in the window title",
            "Desktop notifications",
            "Notification privacy",
        ]
    );
    update(&mut state, ctrl('u'));
    typed(&mut state, "zzz");
    assert_eq!(titles(&state), Vec::<String>::new());
}

#[test]
fn on_off_settings_flip_in_place() {
    let mut state = loaded_state();
    palette_open(&mut state, ":bell");
    let effects = enter(&mut state);
    assert_eq!(effects, vec![saved(key::BELL, ConfigValue::Bool(false))]);
    assert!(!state.config.notifications.bell);
    // Still open, the query kept, the row showing its new value.
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "bell");
    assert_eq!(selected(&state), Some(ItemKind::Switch(Setting::Bell)));
    let item = state.palette.as_ref().unwrap().selected_item().unwrap();
    assert_eq!(item.detail, "off");
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("Do not disturb: the bell is off")
    );
    let effects = enter(&mut state);
    assert_eq!(effects, vec![saved(key::BELL, ConfigValue::Bool(true))]);
    assert!(state.config.notifications.bell);
    // → doesn't flip it (it opens nothing).
    press(&mut state, KeyCode::End);
    press(&mut state, KeyCode::Right);
    assert!(state.config.notifications.bell);
    assert_eq!(level(&state), Level::Settings);
}

#[test]
fn the_theme_list_says_how_the_colour_depth_changes_it() {
    let mut state = loaded_state();
    let note = |state: &mut State| {
        palette_open(state, "themes");
        enter(state);
        let note = state.palette.as_ref().unwrap().note.clone();
        press(state, KeyCode::Esc);
        note
    };
    state.env.colors = ColorDepth::Truecolor;
    assert_eq!(note(&mut state), None);
    state.env.colors = ColorDepth::Indexed256;
    assert_eq!(
        note(&mut state).as_deref(),
        Some("256 colours: themes are approximated (truecolor: Settings › Colours)")
    );
    // The config's override counts, not just what was detected.
    state.config.ui.colors = ColorChoice::Colors16;
    assert_eq!(
        note(&mut state).as_deref(),
        Some("16 colours: the system theme is drawn; others need 256 colours or more")
    );
    // Only at Themes.
    palette_open(&mut state, ":");
    assert_eq!(state.palette.as_ref().unwrap().note, None);
    press(&mut state, KeyCode::Esc);
    palette_open(&mut state, "themes");
    enter(&mut state);
    assert_eq!(breadcrumb(&state), "Themes");
    assert!(state.palette.as_ref().unwrap().note.is_some());
    press(&mut state, KeyCode::Left);
    assert_eq!(state.palette.as_ref().unwrap().note, None);
}

#[test]
fn a_theme_chosen_at_16_colours_is_saved_for_later() {
    let mut state = loaded_state();
    state.config.ui.colors = ColorChoice::Colors16;
    palette_open(&mut state, "themes");
    enter(&mut state);
    let effects = pick(&mut state, "nord");
    assert_eq!(level(&state), Level::Themes);
    assert_eq!(state.config.theme, "nord");
    assert_eq!(
        effects,
        vec![saved(key::THEME, ConfigValue::Text("nord".into()))]
    );
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("Theme: nord (drawn as system until 256 colours or more)")
    );
    // Choosing system itself needs no explanation (and the Themes list is still open).
    update(&mut state, ctrl('u'));
    pick(&mut state, "system");
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("Theme: system")
    );
}

#[test]
fn commands_run_and_recent_ones_come_first() {
    let mut state = loaded_state();
    palette_open(&mut state, ">conversation list");
    assert_eq!(selected_title(&state), "Hide the conversation list");
    enter(&mut state);
    assert!(!state.panels.left);
    assert_eq!(
        state.recent_commands,
        vec![PaletteCommand::Action(Action::ToggleLeftSidebar)]
    );

    // Reopened with nothing typed: the same command (now "Show…") on top.
    palette_open(&mut state, ">");
    assert_eq!(selected_title(&state), "Show the conversation list");
    enter(&mut state);
    assert!(state.panels.left);
}

#[test]
fn curating_the_open_conversation() {
    let mut state = loaded_state();
    palette_open(&mut state, ">pin");
    assert_eq!(
        selected(&state),
        Some(ItemKind::Command(PaletteCommand::Conversation(
            ConversationAction::Pin
        )))
    );
    // Its path is the conversation, its key the sidebar's.
    let item = state.palette.as_ref().unwrap().selected_item().unwrap();
    assert_eq!(item.path.as_deref(), Some("Climbing 🧗"));
    assert_eq!(item.detail, "p");
    enter(&mut state);
    assert!(state.summary(climbing()).unwrap().state.pinned.is_some());

    // Mute durations are commands of their own: no picker.
    palette_open(&mut state, ">mute 8");
    assert_eq!(selected_title(&state), "Mute for 8 hours");
    enter(&mut state);
    assert!(state.popup.is_none());
    let now = sending::wall_clock().as_millis();
    let until = state
        .summary(climbing())
        .unwrap()
        .state
        .muted_until
        .unwrap();
    assert!(until.as_millis() > now + 7 * 3_600_000);
}

#[test]
fn hidden_conversations_can_be_found_and_opened() {
    let mut state = loaded_state();
    if let Some(alice) = state.conversations.iter_mut().find(|c| c.id == alice()) {
        alice.state.hidden = true;
    }
    palette_open(&mut state, "@alice");
    let item = state.palette.as_ref().unwrap().selected_item().unwrap();
    assert_eq!(item.kind, ItemKind::Conversation(alice()));
    assert_eq!(item.detail, "1 unread · hidden");
    enter(&mut state);
    // Opened where it's listed.
    assert_eq!(open_id(&state), Some(alice()));
    assert_eq!(state.list.view, SidebarView::Archive);
}

#[test]
fn hiding_inactive_conversations_in_bulk() {
    let mut state = loaded_state();
    let now = sending::wall_clock().as_millis();
    let day = 24 * 3_600_000;
    for summary in &mut state.conversations {
        let age = if summary.id == alice() {
            40 * day
        } else if summary.id == bob() {
            400 * day // pinned: kept
        } else {
            60_000
        };
        summary.last_activity = Some(Timestamp::from_millis(now - age));
    }
    palette_open(&mut state, ">inactive month");
    assert_eq!(
        selected_title(&state),
        "Hide conversations inactive for 1 month"
    );
    let effects = enter(&mut state);
    let hidden = ConversationState {
        hidden: true,
        ..state.summary(alice()).unwrap().state.clone()
    };
    assert_eq!(
        effects,
        vec![Effect::SaveConversationState(alice(), Box::new(hidden))]
    );
    assert!(!state.summary(bob()).unwrap().state.hidden);
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("Hid 1 conversation inactive for 1 month")
    );
}

#[test]
fn moving_through_results() {
    let mut state = loaded_state();
    palette_open(&mut state, ">");
    let count = state.palette.as_ref().unwrap().matches.len();
    let at = |state: &State| state.palette.as_ref().unwrap().selected;
    update(&mut state, key(KeyCode::Down, KeyModifiers::NONE));
    update(&mut state, ctrl('n'));
    assert_eq!(at(&state), 2);
    update(&mut state, ctrl('p'));
    assert_eq!(at(&state), 1);
    update(&mut state, key(KeyCode::Up, KeyModifiers::NONE));
    update(&mut state, key(KeyCode::Up, KeyModifiers::NONE));
    assert_eq!(at(&state), count - 1, "wraps around");
    update(&mut state, key(KeyCode::PageDown, KeyModifiers::NONE));
    assert_eq!(at(&state), count - 1, "pages stop at the end");
}

#[test]
fn the_query_is_edited_with_the_input_keys() {
    let mut state = loaded_state();
    palette_open(&mut state, ">hide the");
    update(&mut state, ctrl('w'));
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "hide ");
    // No new lines in a query.
    update(&mut state, key(KeyCode::Enter, KeyModifiers::ALT));
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "hide ");
    update(
        &mut state,
        AppEvent::Terminal(Event::Paste("in\nactive".into())),
    );
    assert_eq!(
        state.palette.as_ref().unwrap().input.text(),
        "hide in active"
    );
    // Ctrl+Q still quits.
    update(&mut state, ctrl('q'));
    assert!(state.quit);
}

#[test]
fn keybinding_help() {
    let mut state = loaded_state();
    update(&mut state, key(KeyCode::F(1), KeyModifiers::NONE));
    assert_eq!(level(&state), Level::Keys);
    assert_eq!(breadcrumb(&state), "Keys");
    typed(&mut state, "next conv");
    let item = state.palette.as_ref().unwrap().selected_item().unwrap();
    assert_eq!(item.title, "Next conversation");
    assert_eq!(item.path.as_deref(), Some("Everywhere"));
    assert_eq!(item.detail, "alt+j, alt+↓");
    // A reference: choosing closes.
    assert_eq!(enter(&mut state), vec![]);
    assert!(state.palette.is_none());

    // `?` outside the input opens it too; in the input it's typed.
    state.focus = Focus::Conversations;
    update(&mut state, key(KeyCode::Char('?'), KeyModifiers::SHIFT));
    assert_eq!(level(&state), Level::Keys);
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
    state.focus = Focus::Input;
    update(&mut state, key(KeyCode::Char('?'), KeyModifiers::SHIFT));
    assert!(state.palette.is_none());
    assert_eq!(state.open.as_ref().unwrap().input.text(), "?");

    // "Show keybindings" from the palette switches to the list.
    update(&mut state, key(KeyCode::Backspace, KeyModifiers::NONE));
    palette_open(&mut state, ">show keyb");
    enter(&mut state);
    assert_eq!(level(&state), Level::Keys);
    // Back up from there is the root.
    press(&mut state, KeyCode::Backspace);
    assert_eq!(level(&state), Level::Root);
}

#[test]
fn mouse_picks_a_result_or_closes() {
    let mut state = loaded_state();
    palette_open(&mut state, "@");
    state.geometry.palette = Some(PaletteGeometry {
        area: Rect::new(10, 2, 60, 16),
        list: Rect::new(11, 5, 58, 12),
        offset: 0,
    });
    let click = |column, row| {
        AppEvent::Terminal(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }))
    };
    // Second result row: Climbing (already open, so nothing to load).
    update(&mut state, click(20, 6));
    assert!(state.palette.is_none());
    assert_eq!(open_id(&state), Some(climbing()));

    // A click on a category opens it.
    update(&mut state, ctrl('p'));
    update(&mut state, click(20, 7));
    assert_eq!(level(&state), Level::Settings);
    // A click on a header does nothing; on an on/off setting, flips it.
    update(&mut state, click(20, 5));
    assert_eq!(level(&state), Level::Settings);
    assert_eq!(selected_title(&state), "Colours");
    update(&mut state, click(20, 10));
    assert_eq!(selected_title(&state), "Reduce motion");
    assert!(state.config.reduce_motion);
    // A click on a disabled setting does nothing either.
    update(&mut state, click(20, 16));
    assert_eq!(selected_title(&state), "Reduce motion");
    assert!(state.config.messages.bubble_padding);
    update(&mut state, click(2, 20));
    assert!(state.palette.is_none(), "a click outside closes");
}

fn saved(path: &'static str, value: ConfigValue) -> Effect {
    Effect::SaveSetting(SettingEdit { path, value })
}

#[test]
fn the_layout_switches_from_the_palette_and_is_saved() {
    let mut state = loaded_state();
    state.layout = MessageLayout::Bubbles;
    state.config.messages.layout = MessageLayout::Bubbles;
    palette_open(&mut state, ":layout");
    enter(&mut state);
    assert_eq!(breadcrumb(&state), "Settings › Message layout");
    typed(&mut state, "irc");
    assert_eq!(selected_title(&state), "IRC");
    let effects = enter(&mut state);
    assert_eq!(state.layout, MessageLayout::Irc);
    assert_eq!(state.config.messages.layout, MessageLayout::Irc);
    assert_eq!(
        effects,
        vec![saved(key::LAYOUT, ConfigValue::Text("irc".into()))]
    );

    // Choosing a setting value returns to Settings with that setting selected.
    assert_eq!(level(&state), Level::Settings);
    assert_eq!(
        state
            .palette
            .as_ref()
            .unwrap()
            .selected_item()
            .unwrap()
            .detail,
        "IRC"
    );
    enter(&mut state);
    let current: Vec<(String, Option<bool>)> = state
        .palette
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|item| (item.title.clone(), item.current))
        .collect();
    assert_eq!(
        current,
        vec![
            ("bubbles".to_owned(), Some(false)),
            ("IRC".to_owned(), Some(true)),
        ]
    );
    // It opens on the value in use (D59).
    assert_eq!(selected_title(&state), "IRC");
    press(&mut state, KeyCode::Up);
    let effects = enter(&mut state);
    assert_eq!(state.layout, MessageLayout::Bubbles);
    assert_eq!(
        effects,
        vec![saved(key::LAYOUT, ConfigValue::Text("bubbles".into()))]
    );
}

#[test]
fn settings_from_the_palette_apply_and_are_saved() {
    let mut state = loaded_state();
    palette_open(&mut state, ":mouse");
    assert_eq!(selected(&state), Some(ItemKind::Switch(Setting::Mouse)));
    assert_eq!(
        enter(&mut state),
        vec![saved(key::MOUSE, ConfigValue::Bool(false))]
    );
    assert!(!state.config.mouse.enabled);
    press(&mut state, KeyCode::Esc);

    palette_open(&mut state, ":allow");
    let effects = enter(&mut state);
    // Climbing isn't allowed, so the next conversation opens first.
    assert_eq!(
        effects.last(),
        Some(&saved(key::ALLOWLIST, ConfigValue::Bool(true)))
    );
    assert!(state.list.allowlist);
    press(&mut state, KeyCode::Esc);

    palette_open(&mut state, ":emoji");
    enter(&mut state);
    let effects = pick(&mut state, "compat");
    assert_eq!(
        effects,
        vec![saved(key::EMOJI, ConfigValue::Text("compatible".into()))]
    );
    assert_eq!(state.env.emoji.mode, EmojiMode::Compatible);
    assert!(!state.env.emoji.auto);
    assert!(state.env.repaint);
    assert_eq!(level(&state), Level::Settings);

    // `--emoji` decides for this run; the choice is only saved.
    state.env.emoji.from_cli = true;
    enter(&mut state);
    assert_eq!(
        state.palette.as_ref().unwrap().items[0].detail,
        "--emoji decides for now"
    );
    let effects = pick(&mut state, "full");
    assert_eq!(
        effects,
        vec![saved(key::EMOJI, ConfigValue::Text("full".into()))]
    );
    assert_eq!(state.env.emoji.mode, EmojiMode::Compatible);
    assert_eq!(state.config.ui.emoji, EmojiChoice::Full);
}

#[test]
fn themes_are_a_category() {
    let mut state = loaded_state();
    update(&mut state, ctrl('p'));
    let themes = state.palette.as_ref().unwrap().items[1].clone();
    assert_eq!(themes.detail, "faro-dark", "the theme in use");
    pick(&mut state, "themes");
    assert_eq!(breadcrumb(&state), "Themes");
    // faro's own first, then OpenCode's (dark, then light), labelled.
    let titles = titles(&state);
    assert_eq!(
        titles[..5],
        ["faro-dark", "faro-dusk", "faro-light", "system", "aura"]
    );
    assert!(titles.contains(&"github-light".to_owned()));
    let items = &state.palette.as_ref().unwrap().items;
    assert_eq!(items[0].current, Some(true));
    assert_eq!(
        (items[0].detail.as_str(), items[4].detail.as_str()),
        ("", "OpenCode")
    );
    let effects = pick(&mut state, "dusk");
    assert_eq!(level(&state), Level::Themes);
    assert_eq!(state.config.theme, "faro-dusk");
    assert_eq!(
        effects,
        vec![saved(key::THEME, ConfigValue::Text("faro-dusk".into()))]
    );
    assert_eq!(
        state
            .palette
            .as_ref()
            .unwrap()
            .selected_item()
            .unwrap()
            .current,
        Some(true)
    );
    press(&mut state, KeyCode::Esc);
    assert!(state.palette.is_none());

    // The root shows the new one; the list starts on it and previews.
    update(&mut state, ctrl('p'));
    assert_eq!(state.palette.as_ref().unwrap().items[1].detail, "faro-dusk");
    pick(&mut state, "themes");
    assert_eq!(selected_title(&state), "faro-dusk");
    press(&mut state, KeyCode::Down);
    assert_eq!(state.theme_name(), "faro-light");
    // Themes are listed once: not in the settings (D60).
    press(&mut state, KeyCode::Esc);
    palette_open(&mut state, ":theme");
    assert_eq!(kinds(&state), vec![]);
}

#[test]
fn moving_through_themes_previews_them() {
    let mut state = loaded_state();
    palette_open(&mut state, "themes");
    enter(&mut state);
    // Opening the list starts on the theme in use: nothing changes yet.
    assert_eq!(selected_title(&state), "faro-dark");
    assert_eq!(state.theme_name(), "faro-dark");
    press(&mut state, KeyCode::Down);
    assert_eq!(state.theme_name(), "faro-dusk", "previewed");
    assert_eq!(state.config.theme, "faro-dark", "not chosen yet");
    typed(&mut state, "nord");
    assert_eq!(state.theme_name(), "nord", "the best match is previewed");
    // Esc puts the theme in use back, unsaved.
    press(&mut state, KeyCode::Esc);
    assert!(state.palette.is_none());
    assert_eq!(state.theme_name(), "faro-dark");

    // Going back up stops the preview too.
    palette_open(&mut state, "themes");
    enter(&mut state);
    press(&mut state, KeyCode::Down);
    update(&mut state, ctrl('u'));
    press(&mut state, KeyCode::Backspace);
    assert_eq!(level(&state), Level::Root);
    assert_eq!(state.theme_name(), "faro-dark");

    // Enter keeps it and saves it, staying in the Themes list.
    pick(&mut state, "themes");
    let effects = pick(&mut state, "tokyonight");
    assert_eq!(level(&state), Level::Themes);
    assert_eq!(state.config.theme, "tokyonight");
    assert_eq!(state.theme_name(), "tokyonight");
    assert_eq!(
        effects,
        vec![saved(key::THEME, ConfigValue::Text("tokyonight".into()))]
    );
    press(&mut state, KeyCode::Esc);
    // Opening the list again starts on it.
    palette_open(&mut state, "themes");
    enter(&mut state);
    assert_eq!(selected_title(&state), "tokyonight");
}

#[test]
fn moving_through_a_visual_setting_previews_its_values() {
    let mut state = loaded_state();
    // Bubble settings are only enabled with the bubbles layout (D99).
    state.layout = MessageLayout::Bubbles;
    state.config.messages.layout = MessageLayout::Bubbles;
    assert_eq!(state.config.messages.bubble_style, BubbleStyle::Auto);
    palette_open(&mut state, ":bubble");
    enter(&mut state);
    assert_eq!(breadcrumb(&state), "Settings › Bubble style");
    // It starts on the value in use: nothing changes yet.
    assert_eq!(selected_title(&state), "auto");
    assert_eq!(state.bubble_style(), BubbleStyle::Auto);
    press(&mut state, KeyCode::Down);
    assert_eq!(state.bubble_style(), BubbleStyle::Rounded, "previewed");
    assert_eq!(
        state.config.messages.bubble_style,
        BubbleStyle::Auto,
        "not chosen yet"
    );
    // Esc puts the value in use back, unsaved.
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.bubble_style(), BubbleStyle::Auto);
    // So does going back up to the settings list.
    palette_open(&mut state, ":bubble");
    enter(&mut state);
    typed(&mut state, "bar");
    assert_eq!(state.bubble_style(), BubbleStyle::Bar);
    update(&mut state, ctrl('u'));
    press(&mut state, KeyCode::Backspace);
    assert_eq!(breadcrumb(&state), "Settings");
    assert_eq!(state.bubble_style(), BubbleStyle::Auto);
    // Enter keeps it, saves it and returns to the settings list.
    enter(&mut state);
    let effects = pick(&mut state, "bar");
    assert_eq!(level(&state), Level::Settings);
    assert_eq!(
        selected(&state),
        Some(ItemKind::Level(Level::Setting(Setting::BubbleStyle)))
    );
    assert_eq!(
        state
            .palette
            .as_ref()
            .unwrap()
            .selected_item()
            .unwrap()
            .detail,
        "bar"
    );
    assert_eq!(state.config.messages.bubble_style, BubbleStyle::Bar);
    assert_eq!(state.bubble_style(), BubbleStyle::Bar);
    assert_eq!(
        effects,
        vec![saved(key::BUBBLE_STYLE, ConfigValue::Text("bar".into()))]
    );
    press(&mut state, KeyCode::Esc);
    assert!(state.palette.is_none());

    // The layout and the colours preview the same way.
    state.layout = MessageLayout::Irc;
    state.config.messages.layout = MessageLayout::Irc;
    palette_open(&mut state, ":layout");
    enter(&mut state);
    assert_eq!(state.layout, MessageLayout::Irc, "the fixtures' layout");
    assert_eq!(state.message_layout(), MessageLayout::Irc);
    typed(&mut state, "bubbles");
    assert_eq!(state.message_layout(), MessageLayout::Bubbles);
    assert_eq!(state.layout, MessageLayout::Irc, "not chosen yet");
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.message_layout(), MessageLayout::Irc);
    palette_open(&mut state, ":colours");
    enter(&mut state);
    typed(&mut state, "16");
    assert_eq!(state.colors(), ColorDepth::Ansi16);
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.colors(), state.env.colors);

    // Skins preview live and save on Enter.
    assert_eq!(state.skin(), faro_core::config::Skin::Auto);
    palette_open(&mut state, ":skin");
    enter(&mut state);
    typed(&mut state, "festive");
    assert_eq!(state.skin(), faro_core::config::Skin::Festive);
    assert_eq!(
        state.config.ui.skin,
        faro_core::config::Skin::Auto,
        "not chosen yet"
    );
    press(&mut state, KeyCode::Esc);
    assert_eq!(state.skin(), faro_core::config::Skin::Auto);
    palette_open(&mut state, ":skin");
    enter(&mut state);
    let effects = pick(&mut state, "spooky");
    assert_eq!(state.config.ui.skin, faro_core::config::Skin::Spooky);
    assert_eq!(state.skin(), faro_core::config::Skin::Spooky);
    assert_eq!(
        effects,
        vec![saved(key::SKIN, ConfigValue::Text("spooky".into()))]
    );
}

#[test]
fn emoji_values_are_not_previewed() {
    let mut state = loaded_state();
    palette_open(&mut state, ":emoji");
    enter(&mut state);
    typed(&mut state, "compatible");
    assert_eq!(selected_title(&state), "compatible");
    assert_eq!(state.palette.as_ref().unwrap().preview, None);
}

#[test]
fn send_a_file_browses_folders_and_stages_the_chosen_file() {
    use crate::app::state::FileEntry;
    use std::path::PathBuf;

    let mut state = loaded_state();
    palette_open(&mut state, ">");
    let effects = pick(&mut state, "send a file");
    assert_eq!(level(&state), Level::AttachFile);
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "~/");
    assert_eq!(effects, vec![Effect::ListFiles("~/".into())]);

    update(
        &mut state,
        AppEvent::FilesListed {
            query: "~/".into(),
            entries: vec![
                FileEntry {
                    name: "Downloads".into(),
                    path: PathBuf::from("/home/user/Downloads"),
                    dir_query: "~/Downloads/".into(),
                    is_dir: true,
                    size: 0,
                },
                FileEntry {
                    name: "notes.txt".into(),
                    path: PathBuf::from("/home/user/notes.txt"),
                    dir_query: "~/notes.txt/".into(),
                    is_dir: false,
                    size: 1024,
                },
            ],
        },
    );
    assert_eq!(titles(&state), vec!["Downloads/", "notes.txt"]);

    // Enter (or Right) on a folder enters it and requests its entries.
    let effects = enter(&mut state);
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "~/Downloads/");
    assert_eq!(effects, vec![Effect::ListFiles("~/Downloads/".into())]);

    update(
        &mut state,
        AppEvent::FilesListed {
            query: "~/Downloads/".into(),
            entries: vec![
                FileEntry {
                    name: "photo.jpg".into(),
                    path: PathBuf::from("/home/user/Downloads/photo.jpg"),
                    dir_query: "~/Downloads/photo.jpg/".into(),
                    is_dir: false,
                    size: 4096,
                },
                FileEntry {
                    name: "report.pdf".into(),
                    path: PathBuf::from("/home/user/Downloads/report.pdf"),
                    dir_query: "~/Downloads/report.pdf/".into(),
                    is_dir: false,
                    size: 2048,
                },
            ],
        },
    );
    // Typing filters only by the filename prefix after the last '/'.
    typed(&mut state, "rep");
    assert_eq!(
        state.palette.as_ref().unwrap().input.text(),
        "~/Downloads/rep"
    );
    assert_eq!(titles(&state), vec!["report.pdf"]);

    let effects = enter(&mut state);
    assert!(state.palette.is_none());
    assert_eq!(
        effects,
        vec![Effect::StageFile(PathBuf::from(
            "/home/user/Downloads/report.pdf"
        ))]
    );
}

#[test]
fn left_and_right_cycle_setting_values_in_place_at_settings_level() {
    use faro_core::config::{DesktopNotifications, NotificationPrivacy};

    let mut state = loaded_state();
    palette_open(&mut state, ":");
    assert_eq!(level(&state), Level::Settings);
    assert_eq!(selected_title(&state), "Colours");

    // Cycle Colours forward: Auto -> Truecolor -> Colors256 -> Colors16 -> Auto.
    let effects = update(&mut state, key(KeyCode::Right, KeyModifiers::NONE));
    assert_eq!(level(&state), Level::Settings);
    assert_eq!(state.config.ui.colors, ColorChoice::Truecolor);
    assert_eq!(
        effects,
        vec![saved(key::COLORS, ConfigValue::Text("truecolor".into()))]
    );
    assert_eq!(
        state
            .palette
            .as_ref()
            .unwrap()
            .selected_item()
            .unwrap()
            .detail,
        "truecolor"
    );

    // Cycle Colours backward: Truecolor -> Auto, then wrap to Colors16.
    update(&mut state, key(KeyCode::Left, KeyModifiers::NONE));
    assert_eq!(state.config.ui.colors, ColorChoice::Auto);
    update(&mut state, key(KeyCode::Left, KeyModifiers::NONE));
    assert_eq!(state.config.ui.colors, ColorChoice::Colors16);
    assert_eq!(
        state
            .palette
            .as_ref()
            .unwrap()
            .selected_item()
            .unwrap()
            .detail,
        "16 (system theme)"
    );

    // Move down to Bell (a switch) and cycle with Right and Left.
    for _ in 0..8 {
        press(&mut state, KeyCode::Down);
    }
    assert_eq!(selected_title(&state), "Bell");
    assert!(state.config.notifications.bell);
    let effects = update(&mut state, key(KeyCode::Right, KeyModifiers::NONE));
    assert!(!state.config.notifications.bell);
    assert_eq!(effects, vec![saved(key::BELL, ConfigValue::Bool(false))]);
    let effects = update(&mut state, key(KeyCode::Left, KeyModifiers::NONE));
    assert!(state.config.notifications.bell);
    assert_eq!(effects, vec![saved(key::BELL, ConfigValue::Bool(true))]);

    // Move down to Desktop notifications and cycle: Auto -> Osc -> Native -> Off -> Auto.
    press(&mut state, KeyCode::Down);
    press(&mut state, KeyCode::Down);
    assert_eq!(selected_title(&state), "Desktop notifications");
    assert_eq!(
        state.config.notifications.desktop,
        DesktopNotifications::Auto
    );
    let effects = update(&mut state, key(KeyCode::Right, KeyModifiers::NONE));
    assert_eq!(
        state.config.notifications.desktop,
        DesktopNotifications::Osc
    );
    assert_eq!(
        effects,
        vec![saved(key::DESKTOP, ConfigValue::Text("osc".into()))]
    );
    update(&mut state, key(KeyCode::Right, KeyModifiers::NONE));
    assert_eq!(
        state.config.notifications.desktop,
        DesktopNotifications::Native
    );
    update(&mut state, key(KeyCode::Right, KeyModifiers::NONE));
    assert_eq!(
        state.config.notifications.desktop,
        DesktopNotifications::Off
    );
    update(&mut state, key(KeyCode::Right, KeyModifiers::NONE));
    assert_eq!(
        state.config.notifications.desktop,
        DesktopNotifications::Auto
    );

    // Move down to Notification privacy and cycle backward: Sender -> None -> Preview.
    press(&mut state, KeyCode::Down);
    assert_eq!(selected_title(&state), "Notification privacy");
    assert_eq!(
        state.config.notifications.privacy,
        NotificationPrivacy::Sender
    );
    let effects = update(&mut state, key(KeyCode::Left, KeyModifiers::NONE));
    assert_eq!(
        state.config.notifications.privacy,
        NotificationPrivacy::None
    );
    assert_eq!(
        effects,
        vec![saved(key::PRIVACY, ConfigValue::Text("none".into()))]
    );
    update(&mut state, key(KeyCode::Left, KeyModifiers::NONE));
    assert_eq!(
        state.config.notifications.privacy,
        NotificationPrivacy::Preview
    );

    // Backspace on an empty query still goes back to Root.
    press(&mut state, KeyCode::Backspace);
    assert_eq!(level(&state), Level::Root);
}

#[test]
fn search_messages_in_open_conversation() {
    use faro_core::store::SearchHit;

    let mut state = loaded_state();
    // Ctrl+F opens Search scoped to the open conversation.
    update(&mut state, ctrl('f'));
    assert_eq!(level(&state), Level::Search(Some(climbing())));
    assert_eq!(breadcrumb(&state), "Search");
    press(&mut state, KeyCode::Esc);

    // `/` in Messages focus opens Search; in Input focus it types `/`.
    state.focus = Focus::Messages;
    update(&mut state, key(KeyCode::Char('/'), KeyModifiers::NONE));
    assert_eq!(level(&state), Level::Search(Some(climbing())));
    press(&mut state, KeyCode::Esc);
    state.focus = Focus::Input;
    update(&mut state, key(KeyCode::Char('/'), KeyModifiers::NONE));
    assert!(state.palette.is_none());
    assert_eq!(state.open.as_ref().unwrap().input.text(), "/");
    press(&mut state, KeyCode::Backspace);

    // `/` prefix at the root jumps into Search and triggers Effect::SearchMessages.
    update(&mut state, ctrl('p'));
    let effects = update(&mut state, key(KeyCode::Char('/'), KeyModifiers::NONE));
    assert_eq!(level(&state), Level::Search(Some(climbing())));
    assert_eq!(effects, vec![]);

    let effects = update(&mut state, key(KeyCode::Char('c'), KeyModifiers::NONE));
    assert_eq!(
        effects,
        vec![Effect::SearchMessages {
            conversation: Some(climbing()),
            query: "c".into(),
        }]
    );

    let in_memory_message = state.open.as_ref().unwrap().messages[0].clone();
    let in_memory_msg = in_memory_message.reference();
    update(
        &mut state,
        AppEvent::SearchResults {
            conversation: Some(climbing()),
            query: "c".into(),
            hits: vec![SearchHit {
                conversation: climbing(),
                message: in_memory_message,
                matched_transcript: None,
            }],
        },
    );
    // First search hit is selected automatically (after the scope-toggle row).
    assert_eq!(
        selected(&state),
        Some(ItemKind::SearchHit {
            conversation: climbing(),
            message: in_memory_msg,
        })
    );
    // Jumping to an already-loaded message selects it directly without I/O.
    let effects = enter(&mut state);
    assert!(state.palette.is_none());
    assert_eq!(effects, vec![]);
    assert_eq!(state.focus, Focus::Messages);
    assert_eq!(
        state.open.as_ref().unwrap().selected.map(|s| s.message),
        Some(in_memory_msg)
    );
}

#[test]
fn search_messages_across_all_conversations_loads_around() {
    use faro_core::store::SearchHit;

    let mut state = loaded_state();
    let around_msg = text(alice(), ALICE, 500, "coffee tomorrow");
    let older_msg = around_msg.reference();

    update(&mut state, ctrl('f'));
    typed(&mut state, "coffee");
    // Step up to the "Search all conversations" row and press Enter.
    press(&mut state, KeyCode::Up);
    let effects = enter(&mut state);
    assert_eq!(level(&state), Level::Search(None));
    assert_eq!(
        effects,
        vec![Effect::SearchMessages {
            conversation: None,
            query: "coffee".into(),
        }]
    );
    update(
        &mut state,
        AppEvent::SearchResults {
            conversation: None,
            query: "coffee".into(),
            hits: vec![SearchHit {
                conversation: alice(),
                message: around_msg.clone(),
                matched_transcript: Some("coffee tomorrow".into()),
            }],
        },
    );
    let effects = enter(&mut state);
    assert!(state.palette.is_none());
    assert!(effects.contains(&Effect::LoadMessagesAround {
        conversation: alice(),
        target: older_msg,
    }));

    update(
        &mut state,
        AppEvent::MessagesAroundLoaded {
            conversation: alice(),
            target: older_msg,
            messages: vec![around_msg],
        },
    );
    assert_eq!(open_id(&state), Some(alice()));
    assert_eq!(state.focus, Focus::Messages);
    let open = state.open.as_ref().unwrap();
    assert!(open.has_older);
    assert_eq!(open.selected.map(|s| s.message), Some(older_msg));
}

#[test]
fn saved_search_queries_pin_unpin_run_by_key_and_show_filenames() {
    use faro_core::domain::AttachmentRef;
    use faro_core::store::SearchHit;

    let mut state = loaded_state();
    update(&mut state, ctrl('f'));
    assert_eq!(level(&state), Level::Search(Some(climbing())));

    let query = "from:alice has:image before:2026-10 is:unread";
    typed(&mut state, query);

    // Pin the typed query with Ctrl+S.
    let effects = update(&mut state, ctrl('s'));
    assert_eq!(state.saved_searches, vec![query.to_owned()]);
    assert_eq!(
        effects,
        vec![Effect::SaveSavedSearches(vec![query.to_owned()])]
    );
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("Pinned search query \"from:alice has:image before:2026-10 is:unread\" (alt+1)")
    );

    // Clear input: saved queries appear under "Saved queries" with Alt+1 key hint.
    update(&mut state, ctrl('u'));
    assert_eq!(
        selected(&state),
        Some(ItemKind::SavedQuery(query.to_owned()))
    );
    let item = state.palette.as_ref().unwrap().selected_item().unwrap();
    assert_eq!(item.detail, "alt+1 · ctrl+s unpin");

    // Pressing Enter on the saved query populates the input and runs the search.
    let effects = enter(&mut state);
    assert_eq!(state.palette.as_ref().unwrap().input.text(), query);
    assert_eq!(
        effects,
        vec![Effect::SearchMessages {
            conversation: Some(climbing()),
            query: query.to_owned(),
        }]
    );

    // Clear input and trigger via Alt+1 shortcut directly.
    update(&mut state, ctrl('u'));
    let effects = update(&mut state, key(KeyCode::Char('1'), KeyModifiers::ALT));
    assert_eq!(state.palette.as_ref().unwrap().input.text(), query);
    assert_eq!(
        effects,
        vec![Effect::SearchMessages {
            conversation: Some(climbing()),
            query: query.to_owned(),
        }]
    );

    // Attachment filename appears in SearchHit snippet when body is empty.
    let mut file_msg = text(climbing(), ALICE, 900, "");
    file_msg.body = None;
    file_msg.attachments = vec![AttachmentRef {
        file_name: Some("invoice.pdf".to_owned()),
        ..AttachmentRef::remote("att-inv", "application/pdf")
    }];
    update(
        &mut state,
        AppEvent::SearchResults {
            conversation: Some(climbing()),
            query: query.to_owned(),
            hits: vec![SearchHit {
                conversation: climbing(),
                message: file_msg,
                matched_transcript: None,
            }],
        },
    );
    assert_eq!(selected_title(&state), "invoice.pdf");

    // Pressing Ctrl+S while the pinned query is active unpins it.
    let effects = update(&mut state, ctrl('s'));
    assert_eq!(state.saved_searches, Vec::<String>::new());
    assert_eq!(effects, vec![Effect::SaveSavedSearches(vec![])]);
}

/// A search result's window that arrives after the user moved on (another
/// chat, or none) is dropped: it used to reopen the result's chat and lose
/// what leaving the current one does (its draft saved, audio stopped).
#[test]
fn a_late_search_window_doesnt_pull_the_user_back() {
    use faro_core::store::SearchHit;

    let mut state = loaded_state();
    let found = text(alice(), ALICE, 500, "coffee tomorrow");
    update(&mut state, ctrl('f'));
    typed(&mut state, "coffee");
    press(&mut state, KeyCode::Up);
    enter(&mut state);
    update(
        &mut state,
        AppEvent::SearchResults {
            conversation: None,
            query: "coffee".into(),
            hits: vec![SearchHit {
                conversation: alice(),
                message: found.clone(),
                matched_transcript: None,
            }],
        },
    );
    enter(&mut state);
    assert_eq!(open_id(&state), Some(alice()), "opened at once");

    // Before the window arrives: back to Climbing, and start a draft there.
    update(&mut state, key(KeyCode::Char('k'), KeyModifiers::ALT));
    assert_eq!(open_id(&state), Some(climbing()));
    state.focus = Focus::Input;
    typed(&mut state, "half a thought");

    let effects = update(
        &mut state,
        AppEvent::MessagesAroundLoaded {
            conversation: alice(),
            target: found.reference(),
            messages: vec![found],
        },
    );
    assert_eq!(effects, vec![]);
    assert_eq!(
        open_id(&state),
        Some(climbing()),
        "still where the user went"
    );
    assert_eq!(state.open.as_ref().unwrap().input.text(), "half a thought");

    // Closed meanwhile: nothing opens.
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
    let open_before = open_id(&state);
    update(
        &mut state,
        AppEvent::MessagesAroundLoaded {
            conversation: alice(),
            target: text(alice(), ALICE, 500, "").reference(),
            messages: vec![],
        },
    );
    assert_eq!(open_id(&state), open_before);
}

#[test]
fn jump_to_unread_selects_unread_marker_or_notifies() {
    let mut state = loaded_state();
    let target = state.open.as_ref().unwrap().messages[1].reference();
    state.open.as_mut().unwrap().unread_marker = Some(target);
    state.focus = Focus::Messages;

    let effects = update(&mut state, key(KeyCode::Char('u'), KeyModifiers::NONE));
    assert_eq!(effects, vec![]);
    assert_eq!(state.focus, Focus::Messages);
    assert_eq!(
        state.open.as_ref().unwrap().selected.map(|s| s.message),
        Some(target)
    );

    // When there is no unread marker, show an info notice.
    state.open.as_mut().unwrap().unread_marker = None;
    update(&mut state, key(KeyCode::Char('u'), KeyModifiers::NONE));
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("No unread marker in this conversation")
    );
}

#[test]
fn bubble_settings_are_dimmed_and_skipped_in_the_irc_layout() {
    let mut state = loaded_state();
    assert_eq!(state.message_layout(), MessageLayout::Irc);
    update(&mut state, ctrl('p'));
    typed(&mut state, ":padding");
    // Still found, with the reason, but nothing acts on it.
    assert_eq!(titles(&state), vec!["Bubbles", "Bubble padding"]);
    let palette = state.palette.as_ref().unwrap();
    let item = &palette.items[palette.matches[1].item];
    assert!(item.disabled);
    assert_eq!(item.detail, "bubbles layout only");
    assert_eq!(selected(&state), None);
    enter(&mut state);
    assert!(state.config.messages.bubble_padding);

    // In the bubbles layout they're ordinary settings.
    let mut state = loaded_state();
    state.layout = MessageLayout::Bubbles;
    state.config.messages.layout = MessageLayout::Bubbles;
    update(&mut state, ctrl('p'));
    typed(&mut state, ":padding");
    assert_eq!(selected_title(&state), "Bubble padding");
    enter(&mut state);
    assert!(!state.config.messages.bubble_padding);
}

#[test]
fn ctrl_r_puts_a_setting_back_to_its_default_and_writes_it() {
    use faro_core::config::TimestampFormat;
    let mut state = loaded_state();
    // The fixtures use absolute times; the default is relative (D99).
    assert_eq!(state.config.messages.timestamps, TimestampFormat::Absolute);
    palette_open(&mut state, ":timestamps");
    assert_eq!(selected_title(&state), "Timestamps");
    let changed = |state: &State| {
        state
            .palette
            .as_ref()
            .unwrap()
            .selected_item()
            .unwrap()
            .changed
    };
    assert!(changed(&state), "marked as changed");

    let effects = update(&mut state, ctrl('r'));
    assert_eq!(state.config.messages.timestamps, TimestampFormat::Relative);
    // Written out explicitly, not commented out.
    assert_eq!(
        effects,
        vec![saved(key::TIMESTAMPS, ConfigValue::Text("relative".into()))]
    );
    assert!(state.palette.is_some(), "the palette stays open");
    assert_eq!(selected_title(&state), "Timestamps");
    assert!(!changed(&state));
    let text = &state.notice.as_ref().unwrap().text;
    assert!(text.contains("back to its default"), "{text}");

    // Again: nothing to do.
    assert_eq!(update(&mut state, ctrl('r')), vec![]);
    let text = &state.notice.as_ref().unwrap().text;
    assert!(text.contains("already at its default"), "{text}");

    // Elsewhere in the palette Ctrl+R does nothing.
    update(&mut state, ctrl('u'));
    typed(&mut state, "@bo");
    assert_eq!(update(&mut state, ctrl('r')), vec![]);
}

/// The owner's case (D137): a forgotten mosh client attached to faro's tmux
/// session kept `auto` on half-blocks, and the note blamed "mosh" while the
/// owner was on SSH. The note names the client and how to detach it, and
/// the row says why in a few words.
#[test]
fn auto_images_name_the_tmux_client_in_the_way() {
    use crate::app::palette;
    use crate::app::state::{GraphicsBlocker, GraphicsSupport};
    use faro_core::config::InlineImages;

    let mut state = loaded_state();
    let level = Level::Setting(Setting::InlineImages);
    state.env.colors = ColorDepth::Truecolor;
    state.env.graphics = GraphicsSupport::HalfblocksOnly;
    state.env.graphics_blocker = Some(GraphicsBlocker::MoshClient("/dev/ttys022".to_owned()));
    let note = palette::note(&state, level).unwrap();
    assert!(
        note.contains("tmux client /dev/ttys022 is connected through mosh"),
        "{note}"
    );
    assert!(
        note.contains("tmux detach-client -t /dev/ttys022"),
        "{note}"
    );

    state.env.graphics_blocker = Some(GraphicsBlocker::OtherClient {
        tty: "/dev/ttys022".to_owned(),
        term: "xterm-256color".to_owned(),
    });
    let note = palette::note(&state, level).unwrap();
    assert!(note.contains("another terminal (xterm-256color)"), "{note}");

    palette_open(&mut state, ":Inline images");
    enter(&mut state);
    assert_eq!(
        titles(&state).first().map(String::as_str),
        Some("auto (halfblocks: another terminal is attached)")
    );

    state.env.graphics = GraphicsSupport::Direct;
    state.env.graphics_blocker = None;
    state.env.image_protocol = Some(InlineImages::Kitty);
    state.palette = None;
    palette_open(&mut state, ":Inline images");
    enter(&mut state);
    assert_eq!(
        titles(&state).first().map(String::as_str),
        Some("auto (kitty)")
    );
}

/// A row of the list shown: its detail and whether it's dimmed.
fn row(state: &State, title: &str) -> (String, bool) {
    let palette = state.palette.as_ref().unwrap();
    let item = palette.items.iter().find(|i| i.title == title).unwrap();
    (item.detail.clone(), item.disabled)
}

#[test]
fn message_previews_are_opt_in_and_unlock_their_switches() {
    let mut state = loaded_state();
    assert!(
        !state.config.conversations.previews,
        "off by default (D154)"
    );
    palette_open(&mut state, ":");
    assert_eq!(row(&state, "Message previews"), ("off".to_owned(), false));
    for title in ["Time in the list", "Typing and drafts"] {
        assert_eq!(
            row(&state, title),
            ("needs message previews".to_owned(), true)
        );
    }
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));

    palette_open(&mut state, ":message previews");
    let effects = enter(&mut state);
    assert_eq!(effects, vec![saved(key::PREVIEWS, ConfigValue::Bool(true))]);
    assert!(state.config.conversations.previews);
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));

    palette_open(&mut state, ":");
    assert_eq!(row(&state, "Time in the list"), ("on".to_owned(), false));
    assert_eq!(row(&state, "Typing and drafts"), ("on".to_owned(), false));
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
    palette_open(&mut state, ":time in the list");
    let effects = enter(&mut state);
    assert_eq!(
        effects,
        vec![saved(key::PREVIEW_TIME, ConfigValue::Bool(false))]
    );
    assert!(!state.config.conversations.preview_time);
}

#[test]
fn transcription_settings_follow_the_mode() {
    use faro_core::config::TranscribeMode;

    let mut state = loaded_state();
    palette_open(&mut state, ":");
    for title in ["Auto-transcribe", "Model", "Endpoint", "Language"] {
        assert_eq!(
            row(&state, title),
            ("transcription is off".to_owned(), true)
        );
    }
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));

    state.config.voice.transcribe = TranscribeMode::Local;
    palette_open(&mut state, ":");
    assert_eq!(row(&state, "Model"), ("small".to_owned(), false));
    assert!(!row(&state, "Model").1 && !row(&state, "Command").1);
    assert!(!row(&state, "Auto-transcribe").1 && !row(&state, "Language").1);
    assert_eq!(row(&state, "Endpoint"), ("remote only".to_owned(), true));
    assert_eq!(
        row(&state, "Auto-transcribe notes up to"),
        ("when transcribing automatically".to_owned(), true)
    );
    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));

    state.config.voice.transcribe = TranscribeMode::Remote;
    state.config.voice.auto_transcribe = true;
    palette_open(&mut state, ":");
    assert_eq!(row(&state, "Model"), ("local only".to_owned(), true));
    assert!(!row(&state, "Endpoint").1 && !row(&state, "Remote model").1);
    assert!(!row(&state, "Auto-transcribe notes up to").1);
}

#[test]
fn a_custom_model_is_typed_and_saved() {
    use crate::app::palette;
    use faro_core::config::TranscribeMode;

    let mut state = loaded_state();
    state.config.voice.transcribe = TranscribeMode::Local;
    palette_open(&mut state, ":Model");
    enter(&mut state);
    assert_eq!(level(&state), Level::Setting(Setting::TranscribeModel));
    assert_eq!(
        titles(&state),
        vec!["tiny", "base", "small", "medium", "turbo", "Custom…"]
    );
    assert_eq!(selected_title(&state), "small", "opens on the one in use");
    pick(&mut state, "Custom");
    assert_eq!(level(&state), Level::SettingText(Setting::TranscribeModel));
    // The query starts from the value in use, and every item stays.
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "small");
    update(&mut state, ctrl('u'));
    typed(&mut state, "~/models/ggml-large-v3.bin");
    assert_eq!(titles(&state), vec!["Save as model"]);
    let effects = enter(&mut state);
    assert_eq!(
        state.config.voice.transcribe_model,
        "~/models/ggml-large-v3.bin"
    );
    assert!(effects.contains(&saved(
        key::VOICE_TRANSCRIBE_MODEL,
        ConfigValue::Text("~/models/ggml-large-v3.bin".to_owned())
    )));
    assert_eq!(level(&state), Level::Settings);
    assert_eq!(selected_title(&state), "Model");
    assert_eq!(
        palette::value_title(&state, Setting::TranscribeModel),
        "~/models/ggml-large-v3.bin"
    );
    // A typed value no preset matches marks Custom… as the one in use.
    enter(&mut state);
    assert_eq!(selected_title(&state), "Custom…");

    // Empty changes nothing.
    pick(&mut state, "");
    update(&mut state, ctrl('u'));
    let effects = enter(&mut state);
    assert_eq!(effects, vec![]);
    assert_eq!(
        state.config.voice.transcribe_model,
        "~/models/ggml-large-v3.bin"
    );
}

#[test]
fn a_new_endpoint_brings_a_model_it_offers() {
    use crate::app::palette::{self, SettingChoice};
    use faro_core::config::TranscribeMode;

    let mut state = loaded_state();
    state.config.voice.transcribe = TranscribeMode::Remote;
    let groq = palette::TRANSCRIBE_ENDPOINTS[1].0;
    let effects =
        crate::app::update::settings::choose(&mut state, SettingChoice::TranscribeEndpoint(groq));
    assert_eq!(state.config.voice.transcribe_url, groq);
    assert_eq!(
        state.config.voice.transcribe_remote_model,
        "whisper-large-v3-turbo"
    );
    assert!(effects.contains(&saved(
        key::VOICE_TRANSCRIBE_REMOTE_MODEL,
        ConfigValue::Text("whisper-large-v3-turbo".to_owned())
    )));
    // A model the endpoint offers stays.
    crate::app::update::settings::choose(
        &mut state,
        SettingChoice::TranscribeRemoteModel("whisper-large-v3"),
    );
    crate::app::update::settings::set_text(&mut state, Setting::TranscribeEndpoint, groq);
    assert_eq!(
        state.config.voice.transcribe_remote_model,
        "whisper-large-v3"
    );
    // A typed endpoint keeps the model; one that isn't a URL is refused.
    crate::app::update::settings::set_text(
        &mut state,
        Setting::TranscribeEndpoint,
        "http://localhost:8000/v1/audio/transcriptions",
    );
    assert_eq!(
        state.config.voice.transcribe_remote_model,
        "whisper-large-v3"
    );
    assert_eq!(
        palette::value_title(&state, Setting::TranscribeEndpoint),
        "http://localhost:8000/v1/audio/transcriptions"
    );
    assert_eq!(
        crate::app::update::settings::set_text(
            &mut state,
            Setting::TranscribeEndpoint,
            "localhost"
        ),
        vec![]
    );
    assert!(state.config.voice.transcribe_url.starts_with("http://"));
}

#[test]
fn a_missing_local_command_is_named_with_how_to_install_it() {
    use crate::app::palette;
    use faro_core::config::TranscribeMode;

    let mut state = loaded_state();
    state.config.voice.transcribe = TranscribeMode::Local;
    // Opening the settings looks for the command.
    let effects = palette_open_settings(&mut state);
    assert!(effects.contains(&Effect::CheckCommand("whisper".to_owned())));
    update(
        &mut state,
        AppEvent::CommandChecked {
            program: "whisper".to_owned(),
            found: false,
        },
    );
    assert_eq!(state.transcriber_missing(), Some("whisper"));
    assert_eq!(row(&state, "Transcription").0, "local · whisper not found");
    let note = palette::note(&state, Level::Setting(Setting::Transcribe)).unwrap();
    assert!(note.contains("brew install openai-whisper"), "{note}");

    // A command that's there, or another mode, says nothing.
    update(
        &mut state,
        AppEvent::CommandChecked {
            program: "whisper".to_owned(),
            found: true,
        },
    );
    assert_eq!(row(&state, "Transcription").0, "local");
    state.transcriber = Some(("whisper".to_owned(), false));
    state.config.voice.transcribe = TranscribeMode::Remote;
    assert_eq!(state.transcriber_missing(), None);
}

/// Open the palette at Settings (`:` then nothing typed) and return what
/// that asked for.
fn palette_open_settings(state: &mut State) -> Vec<Effect> {
    update(state, ctrl('p'));
    pick(state, "Settings")
}

#[test]
fn the_sidebar_width_has_presets_a_preview_and_a_custom_value() {
    let mut state = loaded_state();
    palette_open(&mut state, ":sidebar width");
    enter(&mut state);
    assert_eq!(level(&state), Level::Setting(Setting::SidebarWidth));
    assert_eq!(
        titles(&state),
        vec![
            "24 (narrow)",
            "30 (default)",
            "40 (wide)",
            "50 (wider)",
            "Custom…"
        ]
    );
    assert_eq!(
        selected_title(&state),
        "30 (default)",
        "opens on the one in use"
    );
    // Moving to a width draws it before it's chosen (D59).
    press(&mut state, KeyCode::Down);
    assert_eq!(state.sidebar_width(), 40);
    assert_eq!(state.config.ui.sidebar_width, 30);
    let effects = enter(&mut state);
    assert_eq!(
        effects,
        vec![saved(key::SIDEBAR_WIDTH, ConfigValue::Uint(40))]
    );
    assert_eq!(state.config.ui.sidebar_width, 40);

    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
    palette_open(&mut state, ":sidebar width");
    enter(&mut state);
    pick(&mut state, "Custom");
    assert_eq!(level(&state), Level::SettingText(Setting::SidebarWidth));
    // The query starts from the width in use.
    assert_eq!(state.palette.as_ref().unwrap().input.text(), "40");
    update(&mut state, ctrl('u'));
    let effects = pick(&mut state, "36");
    assert_eq!(
        effects,
        vec![saved(key::SIDEBAR_WIDTH, ConfigValue::Uint(36))]
    );
    assert_eq!(state.config.ui.sidebar_width, 36);

    update(&mut state, key(KeyCode::Esc, KeyModifiers::NONE));
    palette_open(&mut state, ":sidebar width");
    enter(&mut state);
    pick(&mut state, "Custom");
    update(&mut state, ctrl('u'));
    assert_eq!(pick(&mut state, "wide"), vec![]);
    assert_eq!(state.config.ui.sidebar_width, 36, "nothing changed");
}

#[test]
fn avatars_default_to_auto_and_preview_while_moving() {
    use faro_core::config::{Avatars, Config};

    let defaults = Config::default().conversations;
    assert_eq!(
        defaults.avatars,
        Avatars::Auto,
        "the owner's exception to D155 (D162)"
    );
    assert!(defaults.previews, "D162");
    let mut state = loaded_state();
    assert_eq!(
        state.config.conversations.avatars,
        Avatars::Off,
        "the fixture's"
    );
    palette_open(&mut state, ":avatars");
    enter(&mut state);
    assert_eq!(titles(&state), vec!["auto", "off", "initials", "pictures"]);
    press(&mut state, KeyCode::Down);
    let effects = enter(&mut state);
    assert_eq!(
        effects,
        vec![saved(key::AVATARS, ConfigValue::Text("initials".into()))]
    );
    assert_eq!(state.config.conversations.avatars, Avatars::Initials);
}

#[test]
fn lock_screen_sets_session_passphrase_masks_ui_and_unlocks() {
    let mut state = loaded_state();
    assert!(!state.is_locked());
    assert!(state.seeing_open());

    // Alt+L without a vault passphrase opens the SetPassphrase prompt.
    update(&mut state, key(KeyCode::Char('l'), KeyModifiers::ALT));
    assert!(state.has_lock_overlay());
    assert!(!state.is_locked());
    assert!(!state.seeing_open());

    // First entry + mismatched confirmation shows an error and resets.
    typed(&mut state, "correct horse");
    enter(&mut state);
    typed(&mut state, "wrong horse");
    enter(&mut state);
    assert!(state.has_lock_overlay());
    assert!(!state.is_locked());

    // Matching confirmation locks the session immediately.
    typed(&mut state, "correct horse");
    enter(&mut state);
    typed(&mut state, "correct horse");
    enter(&mut state);
    assert!(state.is_locked());
    assert_eq!(
        state.window_title(faro_core::domain::Timestamp::from_millis(
            crate::fixtures::NOW_MS
        )),
        Some("faro (locked)".to_owned())
    );

    // Wrong passphrase stays locked; correct passphrase unlocks.
    typed(&mut state, "nope");
    enter(&mut state);
    assert!(state.is_locked());
    typed(&mut state, "correct horse");
    enter(&mut state);
    assert!(!state.is_locked());
    assert!(!state.has_lock_overlay());

    // Auto-lock setting in the palette saves to config.
    palette_open(&mut state, ":auto-lock");
    enter(&mut state);
    assert_eq!(level(&state), Level::Setting(Setting::AutoLock));
    press(&mut state, KeyCode::Down);
    press(&mut state, KeyCode::Down);
    let effects = enter(&mut state);
    assert_eq!(
        effects,
        vec![saved(key::AUTO_LOCK_MINS, ConfigValue::Uint(5))]
    );
    assert_eq!(state.config.security.auto_lock_mins, 5);
}

#[test]
fn linked_devices_list_confirm_and_unlink() {
    use faro_core::domain::{ConnectionState, LinkedDevice};

    let mut state = loaded_state();
    state.connection = ConnectionState::Connected;

    palette_open(&mut state, ">linked devices");
    assert_eq!(selected_title(&state), "Linked devices…");
    let effects = enter(&mut state);
    assert_eq!(level(&state), Level::Devices);
    assert_eq!(breadcrumb(&state), "Commands › Linked devices");
    assert!(state.devices.is_none());
    assert_eq!(effects, vec![Effect::Backend(Command::ListDevices)]);

    let devices = vec![
        LinkedDevice {
            id: 1,
            name: Some("Primary phone".to_owned()),
            created_at: Timestamp::from_millis(1_700_000_000_000),
            last_seen: Timestamp::from_millis(1_710_000_000_000),
            is_current: false,
        },
        LinkedDevice {
            id: 2,
            name: Some("faro (workstation)".to_owned()),
            created_at: Timestamp::from_millis(1_705_000_000_000),
            last_seen: Timestamp::from_millis(1_710_000_000_000),
            is_current: true,
        },
    ];
    let effects = update(&mut state, AppEvent::DevicesListed(Ok(devices)));
    assert_eq!(effects, vec![]);
    assert_eq!(state.devices.as_ref().map(Vec::len), Some(2));
    assert_eq!(titles(&state), vec!["Primary phone", "faro (workstation)"]);
    assert_eq!(
        selected(&state),
        Some(ItemKind::Device(2)),
        "selects the current device by default"
    );
    let current_detail = row(&state, "faro (workstation)").0;
    assert!(current_detail.starts_with("this device · last seen "));

    // Selecting a non-current device keeps the palette open and explains why it can't be unlinked here.
    press(&mut state, KeyCode::Up);
    assert_eq!(selected(&state), Some(ItemKind::Device(1)));
    let effects = enter(&mut state);
    assert_eq!(effects, vec![]);
    assert!(state.palette.is_some());
    assert!(state.popup.is_none());
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("Primary phone can only be unlinked from Signal on your phone")
    );

    // Selecting this device closes the palette and opens a confirmation popup naming the device.
    press(&mut state, KeyCode::Down);
    assert_eq!(selected(&state), Some(ItemKind::Device(2)));
    let effects = enter(&mut state);
    assert_eq!(effects, vec![]);
    assert!(state.palette.is_none());
    assert_eq!(
        state.popup,
        Some(Popup::ConfirmUnlinkDevice {
            id: 2,
            name: "faro (workstation)".to_owned(),
        })
    );

    // Cancelling with 'n' closes the popup without unlinking.
    let effects = update(&mut state, key(KeyCode::Char('n'), KeyModifiers::NONE));
    assert_eq!(effects, vec![]);
    assert!(state.popup.is_none());

    // Re-open confirmation and confirm with 'y'.
    state.popup = Some(Popup::ConfirmUnlinkDevice {
        id: 2,
        name: "faro (workstation)".to_owned(),
    });
    let effects = update(&mut state, key(KeyCode::Char('y'), KeyModifiers::NONE));
    assert!(state.popup.is_none());
    assert_eq!(
        effects,
        vec![Effect::Backend(Command::UnlinkDevice {
            id: 2,
            name: "faro (workstation)".to_owned(),
        })]
    );

    // Completion marks connection as Unlinked, removes the device, and notifies.
    let effects = update(
        &mut state,
        AppEvent::DeviceUnlinked {
            id: 2,
            name: "faro (workstation)".to_owned(),
            result: Ok(()),
        },
    );
    assert_eq!(effects, vec![]);
    assert_eq!(state.connection, ConnectionState::Unlinked);
    assert_eq!(state.devices.as_ref().map(Vec::len), Some(1));
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("Unlinked faro (workstation) — quit and run `faro link` to link again")
    );
    assert_eq!(
        state.notice.as_ref().map(|n| n.level),
        Some(crate::app::state::NoticeLevel::Error)
    );
}

#[test]
fn sending_while_unlinked_keeps_draft_and_command_error_does_not_flip_connection() {
    let mut state = loaded_state();
    state.connection = ConnectionState::Connected;

    // A BackendEvent::Error(Unlinked) alone must NOT flip global connection
    // state (HTTP 403 on an RPC maps to Unauthorized in libsignal-service).
    let _ = update(
        &mut state,
        AppEvent::Backend(BackendEvent::Error(
            faro_core::backend::BackendError::Unlinked,
        )),
    );
    assert_eq!(state.connection, ConnectionState::Connected);

    // Only Connection(Unlinked) flips global state and blocks sends cleanly.
    let _ = update(
        &mut state,
        AppEvent::Backend(BackendEvent::Connection(ConnectionState::Unlinked)),
    );
    assert_eq!(state.connection, ConnectionState::Unlinked);
    state.open.as_mut().unwrap().input.insert_str("keep me");
    let before = state.open.as_ref().unwrap().messages.len();
    let effects = update(&mut state, key(KeyCode::Enter, KeyModifiers::NONE));
    assert!(effects.is_empty(), "send should be blocked while unlinked");
    assert_eq!(state.open.as_ref().unwrap().input.text(), "keep me");
    assert_eq!(state.open.as_ref().unwrap().messages.len(), before);
    assert!(
        state
            .notice
            .as_ref()
            .is_some_and(|n| n.text.contains("faro link"))
    );
}

#[test]
fn doctor_palette_and_report_explain_graphics_fallback_config_conflicts_and_keymap_clashes() {
    let mut state = loaded_state();
    state.env.over_ssh = true;
    state.env.emoji.mosh = true;
    state.env.emoji.mode = EmojiMode::Compatible;
    state.env.emoji.from_cli = true;
    state.env.graphics = crate::app::state::GraphicsSupport::HalfblocksOnly;
    state.env.graphics_blocker = Some(crate::app::state::GraphicsBlocker::MoshClient(
        "/dev/pts/4".to_owned(),
    ));
    state.env.tmux_clients = vec!["/dev/pts/4".to_owned()];

    let raw_toml = r#"
theme = "nonexistent-theme"
[ui]
emoji = "full"
[messages]
layout = "irc"
bubble_style = "rounded"
[security]
auto_lock_mins = 5
[keybindings.messages]
"r" = "message.react"
"ctrl+r" = "message.copy"
"CTRL+r" = "message.react"
[keybindings.input]
"ctrl+l" = "message.reply"
"#;
    let parsed = faro_core::config::parse(raw_toml, &faro_core::config::Config::default());
    let _ = crate::app::update::configure(&mut state, parsed.config, parsed.problems);

    palette_open(&mut state, ">doctor");
    assert_eq!(
        selected_title(&state),
        "Doctor: terminal, graphics & config report…"
    );
    let effects = enter(&mut state);
    assert_eq!(effects, vec![]);
    assert_eq!(level(&state), Level::Doctor);
    assert_eq!(breadcrumb(&state), "Commands › Doctor");
    assert_eq!(
        selected_title(&state),
        "Copy full diagnostic report to clipboard"
    );

    let all_titles = titles(&state);
    for expected in [
        "Graphics blocker: tmux client /dev/pts/4 is on mosh",
        "Problem: theme: there's no theme called \"nonexistent-theme\"",
        "Conflict: messages.bubble_style = rounded has no effect (bubbles layout only)",
        "Conflict: ui.emoji = full overridden by --emoji / FARO_EMOJI",
        "Conflict: security.auto_lock_mins = 5 needs a passphrase",
        "Clash: keybindings.messages \"ctrl+r\" bound twice (\"message.copy\" overwritten by \"message.react\")",
        "Clash: keybindings.input \"ctrl+l\" (message.reply) shadows global \"app.redraw\"",
        "Unbound: message.reply in messages has no key (\"r\" was reassigned)",
    ] {
        assert!(
            all_titles.iter().any(|t| t.contains(expected)),
            "missing {expected:?} in {all_titles:?}"
        );
    }

    let effects = enter(&mut state);
    let expected_report = crate::app::doctor::report(&state);
    assert_eq!(effects, vec![Effect::Copy(expected_report.clone())]);
    assert!(
        expected_report.contains("[Terminal & session]")
            && expected_report.contains("[Graphics & media]")
            && expected_report.contains("[Config & keymap]"),
        "{expected_report}"
    );
    assert_eq!(
        state.notice.as_ref().map(|n| n.text.as_str()),
        Some("Copied doctor report to clipboard")
    );
    assert_eq!(level(&state), Level::Doctor);
}

#[test]
fn read_receipts_toggles_in_palette_and_counts_in_doctor() {
    let mut state = loaded_state();
    assert!(state.config.messages.read_receipts);
    palette_open(&mut state, ":read receipts");
    assert_eq!(
        selected(&state),
        Some(ItemKind::Switch(Setting::ReadReceipts))
    );

    let effects = enter(&mut state);
    assert!(!state.config.messages.read_receipts);
    assert_eq!(
        effects,
        vec![Effect::SaveSetting(faro_core::config::SettingEdit {
            path: faro_core::config::key::READ_RECEIPTS,
            value: faro_core::config::ConfigValue::Bool(false),
        })]
    );
    let item = state.palette.as_ref().unwrap().selected_item().unwrap();
    assert!(item.changed);
    assert_eq!(item.detail, "off");

    let mut clean = State::new(ME, fixtures::contacts(), fixtures::groups());
    clean.config.messages.read_receipts = false;
    let report = crate::app::doctor::report(&clean);
    assert!(report.contains("(1 modified)"), "{report}");

    // Ctrl+R resets back to the default (`true`).
    let effects = update(&mut state, ctrl('r'));
    assert!(state.config.messages.read_receipts);
    assert_eq!(
        effects,
        vec![Effect::SaveSetting(faro_core::config::SettingEdit {
            path: faro_core::config::key::READ_RECEIPTS,
            value: faro_core::config::ConfigValue::Bool(true),
        })]
    );
}
