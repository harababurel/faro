//! The centre pane: messages, a typing line, and the input box as a distinct
//! panel with its own background (OpenCode style, DESIGN.md §7.1).

use ratatui::Frame;
use ratatui::layout::{Alignment, Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Padding, Paragraph};
use unicode_segmentation::UnicodeSegmentation as _;
use unicode_width::UnicodeWidthStr as _;

use super::text::{edit_breaks, one_line, sanitize, truncate};
use super::{View, bubbles, focused, logo, messages, skin};
use crate::app::input::Input;
use crate::app::keymap::Action;
use crate::app::state::{Focus, Geometry, OpenConversation, PastePhase, StagedAttachment, State};
use faro_core::config::ActiveSkin;
use faro_core::domain::MessageRef;

/// The input box grows with its text up to this many lines.
const INPUT_MAX_LINES: usize = 6;

pub(super) fn render(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &State,
    view: &View<'_>,
    geometry: &mut Geometry,
) -> (Vec<super::DeferredImage>, Vec<Rect>) {
    let theme = view.theme;
    let active_skin = state.active_skin(view.now, view.tz);
    let messages_focused = focused(state, geometry, Focus::Messages);
    let input_focused = focused(state, geometry, Focus::Input);
    let Some(open) = &state.open else {
        let block = Block::bordered()
            .border_type(skin::border_type(active_skin))
            .border_style(theme.border(messages_focused));
        let mut inner = block.inner(area);
        frame.render_widget(block, area);
        skin::decorate_border(
            frame.buffer_mut(),
            area,
            active_skin,
            theme,
            state.colors(),
            messages_focused,
            view.logo_time,
        );
        if let Some(strip) = state.since_you_left {
            render_since_you_left(frame, &mut inner, strip, view);
        }
        logo::render(frame, inner, state, view, geometry);
        return (Vec::new(), Vec::new());
    };

    let block = Block::bordered()
        .border_type(skin::border_type(active_skin))
        .border_style(theme.border(messages_focused))
        .title(conversation_title_line(state, open, area.width, theme));
    let mut inner = block.inner(area);
    frame.render_widget(block, area);
    skin::decorate_border(
        frame.buffer_mut(),
        area,
        active_skin,
        theme,
        state.colors(),
        messages_focused,
        view.logo_time,
    );
    if let Some(strip) = state.since_you_left {
        render_since_you_left(frame, &mut inner, strip, view);
    }

    let input_width = usize::from(inner.width.saturating_sub(4));
    let input_layout = layout_input(&open.input, input_width);
    let restricted = state.is_restricted(open.id);
    let key_changed = !state.changed_identities(open.id).is_empty();
    let long_draft = open.input.text().len() > faro_core::domain::LONG_TEXT_THRESHOLD;
    let reply_rows = u16::from(key_changed)
        + u16::from(restricted)
        + u16::from(open.editing.is_some())
        + u16::from(open.reply_to.is_some())
        + u16::from(open.staged_attachment.is_some() || state.pasting_in(open.id).is_some())
        + u16::from(long_draft);
    let input_height = u16::try_from(input_layout.lines.len().clamp(1, INPUT_MAX_LINES))
        .unwrap_or(1)
        + 2
        + reply_rows;
    let [history, typing, input] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(1),
        Constraint::Length(input_height),
    ])
    .areas(inner);

    geometry.history = Some(history);
    geometry.input = Some(input);
    let deferred = render_history(
        frame,
        history,
        state,
        open,
        view,
        geometry,
        messages_focused,
    );
    render_typing(frame, typing, state, open, view);
    render_input(
        frame,
        input,
        state,
        open,
        &input_layout,
        view,
        input_focused,
    );
    let mut input_popups = Vec::new();
    if input_focused && state.popup.is_none() && state.palette.is_none() {
        input_popups.extend(render_slash_popup(frame, inner, input.y, state, open, view));
        input_popups.extend(render_mention_popup(
            frame, inner, input.y, state, open, view,
        ));
        input_popups.extend(render_shortcode_popup(
            frame, inner, input.y, state, open, view,
        ));
    }
    (deferred, input_popups)
}

fn conversation_title_line(
    state: &State,
    open: &OpenConversation,
    area_width: u16,
    theme: &crate::theme::Theme,
) -> Line<'static> {
    let timer = state
        .summary(open.id)
        .and_then(|s| s.disappearing_timer)
        .map(faro_core::domain::format_disappearing_timer);
    let timer_cols = timer.as_ref().map_or(0, |t| super::text::width(t) + 5);
    let title = state.conversation_title(open.id);
    let title = truncate(
        &sanitize(&title),
        usize::from(area_width.saturating_sub(4)).saturating_sub(timer_cols),
    )
    .into_owned();
    match timer {
        Some(timer) => Line::from(vec![
            Span::styled(
                format!(" {title}"),
                Style::new().fg(theme.primary).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!(" · ◷ {timer} "), theme.muted()),
        ]),
        None => Line::from(Span::styled(
            format!(" {title} "),
            Style::new().fg(theme.primary).add_modifier(Modifier::BOLD),
        )),
    }
}

fn render_since_you_left(
    frame: &mut Frame<'_>,
    inner: &mut Rect,
    strip: crate::app::state::SinceYouLeft,
    view: &View<'_>,
) {
    if inner.height <= 2 || inner.width == 0 {
        return;
    }
    let row = Rect {
        height: 1,
        ..*inner
    };
    inner.y += 1;
    inner.height = inner.height.saturating_sub(1);
    let theme = view.theme;
    let bg = Style::new().bg(theme.background_element);
    frame.buffer_mut().set_style(row, bg);
    let text = format!(" {}", strip.text());
    let hint = "  esc dismiss ";
    let room = usize::from(row.width).saturating_sub(hint.width());
    let body = truncate(&text, room).into_owned();
    let pad = usize::from(row.width).saturating_sub(body.width() + hint.width());
    let text_style = if strip.has_unread() {
        bg.fg(theme.unread).add_modifier(Modifier::BOLD)
    } else {
        bg.patch(theme.muted())
    };
    let line = Line::from(vec![
        Span::styled(body, text_style),
        Span::styled(" ".repeat(pad), bg),
        Span::styled(hint, bg.patch(theme.muted())),
    ]);
    frame.render_widget(Paragraph::new(line), row);
}

fn render_history(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &State,
    open: &OpenConversation,
    view: &View<'_>,
    geometry: &mut Geometry,
    focused: bool,
) -> Vec<super::DeferredImage> {
    let outer = area;
    let area = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(2),
        ..area
    };
    geometry.at_top = true;
    let height = usize::from(area.height);
    if open.loading && open.messages.is_empty() {
        let p = Paragraph::new(Span::styled("Loading…", view.theme.muted()));
        frame.render_widget(p.alignment(Alignment::Center), area);
        return Vec::new();
    }
    if open.messages.is_empty() {
        let p = Paragraph::new(Span::styled("No messages yet", view.theme.muted()));
        frame.render_widget(p.alignment(Alignment::Center), area);
        return Vec::new();
    }
    let window = messages::window(state, open, view, usize::from(area.width), height);
    geometry.scroll = window.scroll;
    geometry.at_top = window.at_top;
    let mut lines = window.lines;
    let mut rows = window.rows;
    // Chat convention: the newest message sits just above the input.
    let blank = height.saturating_sub(lines.len());
    lines.splice(0..0, std::iter::repeat_n(Line::default(), blank));
    rows.splice(0..0, std::iter::repeat_n(None, blank));
    frame.render_widget(Paragraph::new(lines), area);
    let selected = open.selected.map(|s| s.message).filter(|_| focused);
    if let Some(selected) = selected {
        highlight(frame, outer, &rows, selected, view);
    }
    let image_clip = if window.scroll.is_some() {
        Rect {
            height: area.height.saturating_sub(1),
            ..area
        }
    } else {
        area
    };
    let blank_dy = i16::try_from(blank).unwrap_or(0);
    let mut deferred = Vec::new();
    for slot in &window.images {
        if let Some(image) = super::prepare_image_box(
            frame,
            view,
            geometry,
            image_clip,
            slot.x,
            slot.y.saturating_add(blank_dy),
            slot.width,
            slot.height,
            slot.path.as_deref(),
        ) {
            deferred.push(image);
        }
    }
    geometry.history_rows = rows;
    if window.scroll.is_some() {
        render_more_below(frame, area, open, view);
    }
    deferred
}

/// The selected message's rows: a tinted background and a bar in the left
/// margin.
fn highlight(
    frame: &mut Frame<'_>,
    area: Rect,
    rows: &[Option<MessageRef>],
    selected: MessageRef,
    view: &View<'_>,
) {
    let tint = view.theme.selected();
    let bar = Style::new().fg(view.theme.primary);
    for (i, row) in rows.iter().enumerate() {
        if *row != Some(selected) {
            continue;
        }
        let Ok(dy) = u16::try_from(i) else {
            break;
        };
        let line = Rect {
            y: area.y + dy,
            height: 1,
            ..area
        };
        blank_bubble_edges(frame, line, view);
        frame.buffer_mut().set_style(line, tint);
        if let Some(cell) = frame.buffer_mut().cell_mut((line.x, line.y)) {
            cell.set_symbol("▌").set_style(bar);
        }
    }
}

/// The tint replaces a selected bubble's fill, so its rounded edges would
/// float in the tinted row: blank them (edge cells are drawn on the pane's
/// background, unlike text inside the bubble).
fn blank_bubble_edges(frame: &mut Frame<'_>, line: Rect, view: &View<'_>) {
    let fills = [view.theme.bubble_own, view.theme.bubble_other];
    let buffer = frame.buffer_mut();
    for x in line.left()..line.right() {
        if let Some(cell) = buffer.cell_mut((x, line.y))
            && bubbles::is_edge(cell.symbol())
            && !fills.contains(&cell.bg)
        {
            cell.set_symbol(" ");
        }
    }
}

/// While scrolled up: a badge on the bottom row saying there's more below.
fn render_more_below(frame: &mut Frame<'_>, area: Rect, open: &OpenConversation, view: &View<'_>) {
    let text = match open.unseen {
        0 => " ↓ more below ".to_owned(),
        1 => " ↓ 1 new message ".to_owned(),
        n => format!(" ↓ {n} new messages "),
    };
    let width = u16::try_from(text.width())
        .unwrap_or(u16::MAX)
        .min(area.width);
    let Some(row) = area.height.checked_sub(1) else {
        return;
    };
    let badge = Rect {
        x: area.x + area.width - width,
        y: area.y + row,
        width,
        height: 1,
    };
    let style = if open.unseen > 0 {
        view.theme
            .inverse(view.theme.unread)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new()
            .fg(view.theme.text)
            .bg(view.theme.background_element)
    };
    frame.render_widget(Paragraph::new(Span::styled(text, style)), badge);
}

fn render_typing(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &State,
    open: &OpenConversation,
    view: &View<'_>,
) {
    let names: Vec<String> = state
        .typists(open.id)
        .iter()
        .map(|t| sanitize(&state.person_name(t.who)).into_owned())
        .collect();
    let text = match names.as_slice() {
        [] => return,
        [one] => format!("{one} is typing…"),
        [a, b] => format!("{a} and {b} are typing…"),
        [..] => "Several people are typing…".to_owned(),
    };
    let text = truncate(&text, usize::from(area.width.saturating_sub(2))).into_owned();
    let style = view.theme.muted().add_modifier(Modifier::ITALIC);
    frame.render_widget(
        Paragraph::new(Line::from(vec![Span::raw(" "), Span::styled(text, style)])),
        area,
    );
}

/// The `📎 name · size  esc remove` line above the input (D77); images also
/// show their size in pixels and the key that shows them (D91).
fn staged_bar(
    frame: &mut Frame<'_>,
    inner: &mut Rect,
    state: &State,
    staged: &StagedAttachment,
    view: &View<'_>,
) {
    let theme = view.theme;
    let compatible = state.env.emoji.mode == crate::app::state::EmojiMode::Compatible;
    let icon = match (&staged.voice, compatible) {
        (Some(_), true) => "[voice]",
        (Some(_), false) => "🎤",
        (None, true) => "[file]",
        (None, false) => "📎",
    };
    let name = match &staged.voice {
        Some(voice) => format!(
            "voice note {} {}",
            faro_core::audio::format_duration(voice.duration_secs),
            faro_core::audio::format_waveform(&voice.waveform)
        ),
        None => sanitize(&staged.name).into_owned(),
    };
    let size = faro_core::domain::format_byte_size(staged.size);
    let dims = match (staged.width, staged.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => format!(" · {w}×{h}"),
        _ => String::new(),
    };
    let details = format!("{dims} · {size}");
    let show = staged
        .content_type
        .starts_with("image/")
        .then(|| state.keymap.hint(&[Action::ViewStagedImage], Focus::Input))
        .flatten()
        .map(|key| format!("  {key} view ·"))
        .unwrap_or_default();
    let hint = format!("{show}  esc remove");
    // The name gives way first: the size and pixels always show.
    let room =
        usize::from(inner.width).saturating_sub(hint.width() + icon.width() + 1 + details.width());
    let text = format!("{icon} {}{details}", truncate(&name, room));
    let line = Line::from(vec![
        Span::styled(text, Style::new().fg(theme.accent)),
        Span::styled(hint, theme.muted()),
    ]);
    frame.render_widget(
        Paragraph::new(line),
        Rect {
            height: 1,
            ..*inner
        },
    );
    inner.y += 1;
    inner.height = inner.height.saturating_sub(1);
}

/// Live in-progress clipboard attachment bar above the input while an image is
/// being checked, waiting for terminal permission, transferring, or converting.
fn pasting_bar(
    frame: &mut Frame<'_>,
    inner: &mut Rect,
    state: &State,
    phase: PastePhase,
    view: &View<'_>,
) {
    let theme = view.theme;
    let icon = if state.env.emoji.mode == crate::app::state::EmojiMode::Compatible {
        "[file]"
    } else {
        "📎"
    };
    let status = match phase {
        PastePhase::Checking => "Reading clipboard…".to_owned(),
        PastePhase::WaitingForPrompt(terminal) => {
            format!("Waiting for {} — allow clipboard prompt", terminal.label())
        }
        PastePhase::Receiving { bytes: 0 } => "Pasting image…".to_owned(),
        PastePhase::Receiving { bytes } => {
            format!(
                "Pasting image · {}",
                faro_core::domain::format_byte_size(bytes)
            )
        }
        PastePhase::Processing => "Processing image…".to_owned(),
    };
    let hint = "  esc cancel";
    let room = usize::from(inner.width).saturating_sub(hint.width() + icon.width() + 1);
    let text = format!("{icon} {}", truncate(&status, room));
    let line = Line::from(vec![
        Span::styled(text, Style::new().fg(theme.accent)),
        Span::styled(hint, theme.muted()),
    ]);
    frame.render_widget(
        Paragraph::new(line),
        Rect {
            height: 1,
            ..*inner
        },
    );
    inner.y += 1;
    inner.height = inner.height.saturating_sub(1);
}

/// Indicator above the input when the draft exceeds Signal's 2 KiB inline body
/// limit and will be sent with a `text/x-signal-plain` attachment.
fn long_draft_bar(
    frame: &mut Frame<'_>,
    inner: &mut Rect,
    state: &State,
    open: &OpenConversation,
    view: &View<'_>,
) {
    let theme = view.theme;
    let icon = if state.env.emoji.mode == crate::app::state::EmojiMode::Compatible {
        "[text]"
    } else {
        "📄"
    };
    let text = open.input.text();
    let lines = text.lines().count().max(1);
    let line_label = if lines == 1 {
        "1 line".to_owned()
    } else {
        format!("{lines} lines")
    };
    let size = faro_core::domain::format_byte_size(u64::try_from(text.len()).unwrap_or(u64::MAX));
    let label = format!("{icon} Long message · {line_label} · {size}");
    let line = Line::from(Span::styled(
        truncate(&label, usize::from(inner.width)).into_owned(),
        Style::new().fg(theme.accent),
    ));
    frame.render_widget(
        Paragraph::new(line),
        Rect {
            height: 1,
            ..*inner
        },
    );
    inner.y += 1;
    inner.height = inner.height.saturating_sub(1);
}

fn input_block(
    open: &OpenConversation,
    theme: &crate::theme::Theme,
    active_skin: ActiveSkin,
    focused: bool,
) -> Block<'static> {
    let mut block = Block::bordered()
        .border_type(skin::border_type(active_skin))
        .border_style(theme.border(focused))
        .style(theme.panel())
        .padding(Padding::horizontal(1));
    if !open.input.active_styles().is_empty() {
        let badges: Vec<&str> = open
            .input
            .active_styles()
            .iter()
            .map(|s| match s {
                faro_core::domain::TextStyle::Bold => "bold",
                faro_core::domain::TextStyle::Italic => "italic",
                faro_core::domain::TextStyle::Strikethrough => "strike",
                faro_core::domain::TextStyle::Monospace => "mono",
                faro_core::domain::TextStyle::Spoiler => "spoiler",
            })
            .collect();
        block = block.title_bottom(
            Line::from(Span::styled(
                format!(" {} ", badges.join(" · ")),
                Style::new().fg(theme.secondary),
            ))
            .alignment(Alignment::Right),
        );
    }
    block
}

/// The "Replying to …" bar above the input.
fn reply_bar(
    frame: &mut Frame<'_>,
    inner: &mut Rect,
    state: &State,
    quote: &faro_core::domain::Quote,
    view: &View<'_>,
) {
    let theme = view.theme;
    let who = sanitize(&state.person_name(quote.target.sender)).into_owned();
    let preview = quote.preview.as_ref().map_or_else(
        || "…".to_owned(),
        |p| one_line(&faro_core::domain::mask_spoilers(p)),
    );
    let text = format!("↳ Replying to {who}: {preview}");
    let hint = "  esc cancel";
    let room = usize::from(inner.width).saturating_sub(hint.width());
    let line = Line::from(vec![
        Span::styled(
            truncate(&text, room).into_owned(),
            theme.muted().add_modifier(Modifier::ITALIC),
        ),
        Span::styled(hint, theme.muted()),
    ]);
    frame.render_widget(
        Paragraph::new(line),
        Rect {
            height: 1,
            ..*inner
        },
    );
    inner.y += 1;
    inner.height = inner.height.saturating_sub(1);
}

fn render_input(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &State,
    open: &OpenConversation,
    layout: &InputLayout,
    view: &View<'_>,
    focused: bool,
) {
    let theme = view.theme;
    let active_skin = state.active_skin(view.now, view.tz);
    let block = input_block(open, theme, active_skin, focused);
    let mut inner = block.inner(area);
    frame.render_widget(block, area);
    skin::decorate_border(
        frame.buffer_mut(),
        area,
        active_skin,
        theme,
        state.colors(),
        focused,
        view.logo_time,
    );

    if let Some(&who) = state.changed_identities(open.id).first() {
        let name = sanitize(&state.person_name(who)).into_owned();
        let text = format!("⚠ Safety number with {name} changed — verify before sending");
        let line = Line::from(Span::styled(
            truncate(&text, usize::from(inner.width)).into_owned(),
            Style::new().fg(theme.warning).add_modifier(Modifier::BOLD),
        ));
        frame.render_widget(Paragraph::new(line), Rect { height: 1, ..inner });
        inner.y += 1;
        inner.height = inner.height.saturating_sub(1);
    }

    render_restriction_banner(frame, &mut inner, state, open, view);

    if open.editing.is_some() {
        let text = "✎ Editing message";
        let hint = "  esc cancel";
        let room = usize::from(inner.width).saturating_sub(hint.width());
        let line = Line::from(vec![
            Span::styled(
                truncate(text, room).into_owned(),
                Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
            ),
            Span::styled(hint, theme.muted()),
        ]);
        frame.render_widget(Paragraph::new(line), Rect { height: 1, ..inner });
        inner.y += 1;
        inner.height = inner.height.saturating_sub(1);
    }

    if let Some(quote) = &open.reply_to {
        reply_bar(frame, &mut inner, state, quote, view);
    }

    if let Some(phase) = state.pasting_in(open.id) {
        pasting_bar(frame, &mut inner, state, phase, view);
    } else if let Some(staged) = &open.staged_attachment {
        staged_bar(frame, &mut inner, state, staged, view);
    }

    if open.input.text().len() > faro_core::domain::LONG_TEXT_THRESHOLD {
        long_draft_bar(frame, &mut inner, state, open, view);
    }

    if let Some(recording) = state
        .recording
        .as_ref()
        .filter(|r| r.conversation == open.id)
    {
        recording_line(frame, inner, recording, view);
        return;
    }

    if open.input.is_empty() {
        let name = sanitize(&state.conversation_title(open.id)).into_owned();
        let hint = truncate(&format!("Message {name}…"), usize::from(inner.width)).into_owned();
        frame.render_widget(Paragraph::new(Span::styled(hint, theme.muted())), inner);
        if focused {
            frame.set_cursor_position(Position::new(inner.x, inner.y));
        }
        return;
    }
    // Keep the cursor's line in view.
    let visible = usize::from(inner.height).max(1);
    let (row, column) = layout.cursor;
    let skip = (row + 1).saturating_sub(visible);
    let shown: Vec<Line<'static>> = layout
        .lines
        .iter()
        .zip(&layout.line_starts)
        .skip(skip)
        .take(visible)
        .map(|(l, &start)| style_input_line(l, start, open.input.styles(), theme))
        .collect();
    let cursor_row = row - skip;
    let cursor_col = column;
    frame.render_widget(Paragraph::new(shown), inner);
    // A space hanging at a break (D153) puts the cursor one cell past the
    // text, in the box's right padding.
    let x = inner.x + u16::try_from(cursor_col).unwrap_or(0).min(inner.width);
    let y = inner.y + u16::try_from(cursor_row).unwrap_or(0);
    if focused {
        frame.set_cursor_position(Position::new(x, y));
    }
}

/// The box while a voice note is recorded (D184): the time, the last
/// moments' loudness and the keys.
fn recording_line(
    frame: &mut Frame<'_>,
    area: Rect,
    recording: &crate::app::state::Recording,
    view: &View<'_>,
) {
    use crate::app::state::RecordingPhase;
    let theme = view.theme;
    let time = faro_core::audio::format_duration(recording.elapsed_ms / 1000);
    let (marker, label, hint) = match recording.phase {
        RecordingPhase::Starting => ("○", "starting the microphone…".to_owned(), "esc cancel"),
        RecordingPhase::Recording => ("●", time, "enter stop · esc discard"),
        RecordingPhase::Saving => ("●", format!("{time} saving…"), ""),
    };
    let meter: String = (0..crate::app::update::recording::METER_BARS)
        .map(|slot| {
            let from_end = crate::app::update::recording::METER_BARS - slot;
            recording
                .levels
                .len()
                .checked_sub(from_end)
                .and_then(|i| recording.levels.get(i))
                .map_or('▁', |&level| {
                    faro_core::audio::WAVEFORM_GLYPHS
                        .get(usize::from(level))
                        .copied()
                        .unwrap_or('█')
                })
        })
        .collect();
    let live = recording.phase == RecordingPhase::Recording;
    let marker_style = if live {
        Style::new().fg(theme.error).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme.warning).add_modifier(Modifier::BOLD)
    };
    let lead = format!("{marker} {label} ");
    let room = usize::from(area.width);
    let mut spans = vec![
        Span::styled(format!("{marker} "), marker_style),
        Span::styled(format!("{label} "), Style::new().fg(theme.text)),
    ];
    // The meter matters more than the keys: it shows the microphone works.
    let used = lead.width();
    let with_meter = used + meter.width();
    if room >= with_meter {
        spans.push(Span::styled(meter, Style::new().fg(theme.accent)));
        if room - with_meter >= 2 + hint.width() {
            spans.push(Span::styled(format!("  {hint}"), theme.muted()));
        }
    } else if room >= used + hint.width() {
        spans.push(Span::styled(hint, theme.muted()));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_restriction_banner(
    frame: &mut Frame<'_>,
    inner: &mut Rect,
    state: &State,
    open: &OpenConversation,
    view: &View<'_>,
) {
    let theme = view.theme;
    let Some(summary) = state.summary(open.id) else {
        return;
    };
    let (text, hint) = if summary.state.blocked {
        (
            "⊘ Conversation is blocked — unblock to send",
            "  space menu",
        )
    } else if summary.state.request {
        (
            "? Message request",
            " y accept · D delete · b block · ! spam",
        )
    } else {
        return;
    };
    let room = usize::from(inner.width).saturating_sub(hint.width());
    let line = Line::from(vec![
        Span::styled(
            truncate(text, room).into_owned(),
            Style::new().fg(theme.warning).add_modifier(Modifier::BOLD),
        ),
        Span::styled(hint, theme.muted()),
    ]);
    frame.render_widget(
        Paragraph::new(line),
        Rect {
            height: 1,
            ..*inner
        },
    );
    inner.y += 1;
    inner.height = inner.height.saturating_sub(1);
}

/// Inline `@` mention completion popup anchored just above the input box.
fn render_mention_popup(
    frame: &mut Frame<'_>,
    pane_inner: Rect,
    input_top_y: u16,
    state: &State,
    open: &OpenConversation,
    view: &View<'_>,
) -> Option<Rect> {
    let candidates = state.mention_candidates();
    if candidates.is_empty() {
        return None;
    }
    let avail_h = input_top_y.saturating_sub(pane_inner.y);
    if avail_h < 3 {
        return None;
    }
    let max_rows = usize::from(avail_h.saturating_sub(2)).min(6);
    let visible_count = candidates.len().min(max_rows);
    let selected = open
        .mention_selected
        .min(candidates.len().saturating_sub(1));
    let offset = if selected >= visible_count {
        selected + 1 - visible_count
    } else {
        0
    };
    let widest = candidates
        .iter()
        .map(|(_, name)| sanitize(name).width() + 5)
        .max()
        .unwrap_or(16);
    let max_width = usize::from(pane_inner.width.saturating_sub(2));
    let box_width = u16::try_from((widest + 2).clamp(18, max_width.max(18)))
        .unwrap_or(24)
        .min(pane_inner.width);
    let box_height = u16::try_from(visible_count + 2).unwrap_or(3).min(avail_h);
    let rect = Rect {
        x: pane_inner.x + 1,
        y: input_top_y.saturating_sub(box_height),
        width: box_width,
        height: box_height,
    };
    let theme = view.theme;
    let active_skin = state.active_skin(view.now, view.tz);
    let block = Block::bordered()
        .border_type(skin::border_type(active_skin))
        .border_style(theme.border(true))
        .style(theme.panel())
        .title(Span::styled(
            " @mention ",
            Style::new().fg(theme.primary).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);
    let row_width = usize::from(inner.width);
    let lines: Vec<Line<'static>> = candidates
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible_count)
        .map(|(i, (_, name))| {
            let chosen = i == selected;
            let marker = if chosen { " › @" } else { "   @" };
            let clean = sanitize(name);
            let label = truncate(&clean, row_width.saturating_sub(4)).into_owned();
            let pad = row_width.saturating_sub(4 + label.width());
            let style = if chosen {
                theme.selected().fg(theme.text).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme.text)
            };
            Line::from(vec![
                Span::styled(marker, style.fg(theme.primary)),
                Span::styled(label, style),
                Span::styled(" ".repeat(pad), style),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
    Some(rect)
}

/// Inline `:shortcode:` emoji completion popup anchored just above the input box.
fn render_shortcode_popup(
    frame: &mut Frame<'_>,
    pane_inner: Rect,
    input_top_y: u16,
    state: &State,
    open: &OpenConversation,
    view: &View<'_>,
) -> Option<Rect> {
    let candidates = state.shortcode_candidates();
    if candidates.is_empty() {
        return None;
    }
    let avail_h = input_top_y.saturating_sub(pane_inner.y);
    if avail_h < 3 {
        return None;
    }
    let max_rows = usize::from(avail_h.saturating_sub(2)).min(8);
    let visible_count = candidates.len().min(max_rows);
    let selected = open
        .shortcode_selected
        .min(candidates.len().saturating_sub(1));
    let offset = if selected >= visible_count {
        selected + 1 - visible_count
    } else {
        0
    };
    let widest = candidates
        .iter()
        .map(|(code, emoji)| 3 + sanitize(emoji).width() + 3 + code.width() + 1)
        .max()
        .unwrap_or(18);
    let max_width = usize::from(pane_inner.width.saturating_sub(2));
    let box_width = u16::try_from((widest + 2).clamp(20, max_width.max(20)))
        .unwrap_or(24)
        .min(pane_inner.width);
    let box_height = u16::try_from(visible_count + 2).unwrap_or(3).min(avail_h);
    let rect = Rect {
        x: pane_inner.x + 1,
        y: input_top_y.saturating_sub(box_height),
        width: box_width,
        height: box_height,
    };
    let theme = view.theme;
    let active_skin = state.active_skin(view.now, view.tz);
    let block = Block::bordered()
        .border_type(skin::border_type(active_skin))
        .border_style(theme.border(true))
        .style(theme.panel())
        .title(Span::styled(
            " :emoji: ",
            Style::new().fg(theme.primary).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);
    let row_width = usize::from(inner.width);
    let lines: Vec<Line<'static>> = candidates
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible_count)
        .map(|(i, &(code, emoji))| {
            let chosen = i == selected;
            let marker = if chosen { " › " } else { "   " };
            let clean_emoji = sanitize(emoji).into_owned();
            let emoji_w = clean_emoji.width();
            let label = format!(" :{code}:");
            let label = truncate(&label, row_width.saturating_sub(3 + emoji_w)).into_owned();
            let pad = row_width.saturating_sub(3 + emoji_w + label.width());
            let style = if chosen {
                theme.selected().fg(theme.text).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme.text)
            };
            let code_style = if chosen {
                style
            } else {
                style.patch(theme.muted())
            };
            Line::from(vec![
                Span::styled(marker, style.fg(theme.primary)),
                Span::styled(clean_emoji, style),
                Span::styled(label, code_style),
                Span::styled(" ".repeat(pad), style),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
    Some(rect)
}

/// Inline `/command` completion popup anchored just above the input box.
fn render_slash_popup(
    frame: &mut Frame<'_>,
    pane_inner: Rect,
    input_top_y: u16,
    state: &State,
    open: &OpenConversation,
    view: &View<'_>,
) -> Option<Rect> {
    let candidates = state.slash_candidates();
    if candidates.is_empty() {
        return None;
    }
    let avail_h = input_top_y.saturating_sub(pane_inner.y);
    if avail_h < 3 {
        return None;
    }
    let max_rows = usize::from(avail_h.saturating_sub(2)).min(8);
    let visible_count = candidates.len().min(max_rows);
    let selected = open.slash_selected.min(candidates.len().saturating_sub(1));
    let offset = if selected >= visible_count {
        selected + 1 - visible_count
    } else {
        0
    };
    let widest = candidates
        .iter()
        .map(|c| {
            let cmd_w = sanitize(&c.command).width();
            let desc_w = if c.description.is_empty() {
                0
            } else {
                2 + sanitize(&c.description).width()
            };
            3 + cmd_w + desc_w + 1
        })
        .max()
        .unwrap_or(24);
    let max_width = usize::from(pane_inner.width.saturating_sub(2));
    let box_width = u16::try_from((widest + 2).clamp(24, max_width.max(24)))
        .unwrap_or(32)
        .min(pane_inner.width);
    let box_height = u16::try_from(visible_count + 2).unwrap_or(3).min(avail_h);
    let rect = Rect {
        x: pane_inner.x + 1,
        y: input_top_y.saturating_sub(box_height),
        width: box_width,
        height: box_height,
    };
    let theme = view.theme;
    let active_skin = state.active_skin(view.now, view.tz);
    let block = Block::bordered()
        .border_type(skin::border_type(active_skin))
        .border_style(theme.border(true))
        .style(theme.panel())
        .title(Span::styled(
            " /command ",
            Style::new().fg(theme.primary).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);
    let row_width = usize::from(inner.width);
    let lines: Vec<Line<'static>> = candidates
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible_count)
        .map(|(i, candidate)| {
            let chosen = i == selected;
            let marker = if chosen { " › " } else { "   " };
            let clean_cmd = sanitize(&candidate.command);
            let cmd = truncate(&clean_cmd, row_width.saturating_sub(3)).into_owned();
            let cmd_w = cmd.width();
            let desc_room = row_width.saturating_sub(3 + cmd_w);
            let desc = if candidate.description.is_empty() || desc_room <= 2 {
                String::new()
            } else {
                let clean_desc = sanitize(&candidate.description);
                format!("  {}", truncate(&clean_desc, desc_room.saturating_sub(2)))
            };
            let pad = row_width.saturating_sub(3 + cmd_w + desc.width());
            let style = if chosen {
                theme.selected().fg(theme.text).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme.text)
            };
            let desc_style = if chosen {
                style
            } else {
                style.patch(theme.muted())
            };
            Line::from(vec![
                Span::styled(marker, style.fg(theme.primary)),
                Span::styled(cmd, style),
                Span::styled(desc, desc_style),
                Span::styled(" ".repeat(pad), style),
            ])
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
    Some(rect)
}

/// The input wrapped to the box, and where the cursor lands.
struct InputLayout {
    lines: Vec<String>,
    /// Start byte offset in `input.text()` for each line in `lines`.
    line_starts: Vec<usize>,
    /// Row and display column of the cursor.
    cursor: (usize, usize),
}

fn style_input_line(
    line: &str,
    line_start: usize,
    styles: &[faro_core::domain::StyleSpan],
    theme: &crate::theme::Theme,
) -> Line<'static> {
    if line.is_empty() || styles.is_empty() {
        return Line::from(Span::styled(line.to_owned(), Style::new().fg(theme.text)));
    }
    let line_end = line_start + line.len();
    let local_styles: Vec<faro_core::domain::StyleSpan> = styles
        .iter()
        .filter_map(|s| {
            let s_end = s.start.saturating_add(s.len);
            let start = s.start.max(line_start);
            let end = s_end.min(line_end);
            (start < end).then_some(faro_core::domain::StyleSpan {
                start: start - line_start,
                len: end - start,
                style: s.style,
            })
        })
        .collect();
    if local_styles.is_empty() {
        return Line::from(Span::styled(line.to_owned(), Style::new().fg(theme.text)));
    }
    let body = faro_core::domain::MessageBody::with_styles(line, local_styles);
    let spans: Vec<Span<'static>> = faro_core::domain::styled_parts(&body, &[])
        .into_iter()
        .map(|segment| {
            let (text, flags) = match segment {
                faro_core::domain::StyledSegment::Text(t, flags) => (t.to_owned(), flags),
                faro_core::domain::StyledSegment::Mention(_, flags) => (String::new(), flags),
            };
            let fg = if flags.monospace {
                theme.secondary
            } else if flags.spoiler {
                theme.text_muted
            } else {
                theme.text
            };
            let mut style = Style::new().fg(fg);
            if flags.bold {
                style = style.add_modifier(Modifier::BOLD);
            }
            if flags.italic {
                style = style.add_modifier(Modifier::ITALIC);
            }
            if flags.strikethrough {
                style = style.add_modifier(Modifier::CROSSED_OUT);
            }
            if flags.spoiler {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            Span::styled(text, style)
        })
        .collect();
    Line::from(spans)
}

/// Wrap input on words, as messages are (`text::edit_breaks`, D153), keeping
/// every character (including trailing spaces) so the cursor can sit after any
/// of them. A cursor at the end of a full line moves to an extra empty line.
fn layout_input(input: &Input, width: usize) -> InputLayout {
    let width = width.max(1);
    // `Input` holds no control characters besides `\n` (see `insert_str`), so
    // byte offsets match the cursor.
    let text = input.text();
    let mut breaks = Vec::new();
    let mut start = 0;
    for paragraph in text.split('\n') {
        breaks.extend(edit_breaks(paragraph, width).into_iter().map(|b| start + b));
        start += paragraph.len() + 1;
    }
    let mut breaks = breaks.into_iter().peekable();
    let mut lines = vec![String::new()];
    let mut line_starts = vec![0];
    let mut used = 0;
    let mut cursor = None;
    for (at, g) in text.grapheme_indices(true) {
        if g == "\n" {
            if at == input.cursor() {
                cursor = Some((lines.len() - 1, used));
            }
            lines.push(String::new());
            line_starts.push(at + g.len());
            used = 0;
            continue;
        }
        let mut wraps = false;
        while breaks.next_if(|&b| b <= at).is_some() {
            wraps = true;
        }
        if wraps {
            lines.push(String::new());
            line_starts.push(at);
            used = 0;
        }
        if at == input.cursor() {
            cursor = Some((lines.len() - 1, used));
        }
        if let Some(line) = lines.last_mut() {
            line.push_str(g);
        }
        used += g.width();
    }
    let cursor = cursor.unwrap_or_else(|| {
        if used >= width {
            lines.push(String::new());
            line_starts.push(text.len());
            (lines.len() - 1, 0)
        } else {
            (lines.len() - 1, used)
        }
    });
    InputLayout {
        lines,
        line_starts,
        cursor,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, width: usize) -> Vec<String> {
        layout_input(&Input::new(text), width).lines
    }

    #[test]
    fn input_wraps_and_keeps_trailing_spaces() {
        assert_eq!(lines("", 5), vec![""]);
        assert_eq!(lines("hello ", 10), vec!["hello "]);
        assert_eq!(lines("abcdefg", 3), vec!["abc", "def", "g"]);
        assert_eq!(lines("abc", 3), vec!["abc", ""]);
        assert_eq!(lines("a\nb", 5), vec!["a", "b"]);
    }

    #[test]
    fn input_wraps_whole_words() {
        assert_eq!(lines("hello world", 8), vec!["hello ", "world"]);
        assert_eq!(
            lines("aaa bbb\nccc ddd", 4),
            vec!["aaa ", "bbb", "ccc ", "ddd"]
        );
        // The space at the break hangs one cell past the edge…
        assert_eq!(lines("hello world", 5), vec!["hello ", "world", ""]);
        // …and further spaces go on to the next line, so none is lost.
        assert_eq!(lines("a    b", 3), vec!["a   ", " b"]);
        // Only a word wider than the box is split.
        assert_eq!(lines("hi abcdefghi", 4), vec!["hi ", "abcd", "efgh", "i"]);
        // Breaks after punctuation, between emoji and between ideographs.
        assert_eq!(lines("one/two/three", 9), vec!["one/two/", "three"]);
        assert_eq!(lines("ok 🧗🧗", 5), vec!["ok 🧗", "🧗"]);
        assert_eq!(lines("日本語です", 6), vec!["日本語", "です"]);
        // A link stays whole when it fits on a line.
        assert_eq!(
            lines("see https://example.org/x ok", 22),
            vec!["see ", "https://example.org/x ", "ok"]
        );
    }

    #[test]
    fn cursor_follows_a_word_to_the_next_line() {
        let mut input = Input::new("hello world");
        assert_eq!(layout_input(&input, 8).cursor, (1, 5), "at the end");
        input.home();
        for _ in 0..6 {
            input.right();
        }
        assert_eq!(layout_input(&input, 8).cursor, (1, 0), "before `world`");
        input.left();
        assert_eq!(
            layout_input(&input, 5).cursor,
            (0, 5),
            "on the hanging space"
        );
        let input = Input::new("hello ");
        assert_eq!(
            layout_input(&input, 5).cursor,
            (1, 0),
            "after the hanging space"
        );
    }

    #[test]
    fn cursor_lands_where_the_text_is_edited() {
        let mut input = Input::new("abcdefg");
        assert_eq!(layout_input(&input, 3).cursor, (2, 1));
        input.home();
        assert_eq!(layout_input(&input, 3).cursor, (0, 0));
        for _ in 0..4 {
            input.right();
        }
        assert_eq!(layout_input(&input, 3).cursor, (1, 1));
        let mut input = Input::new("ab\n🧗x");
        input.left();
        assert_eq!(
            layout_input(&input, 10).cursor,
            (1, 2),
            "after a wide emoji"
        );
        input.up();
        assert_eq!(layout_input(&input, 10).cursor, (0, 2));
    }
}
