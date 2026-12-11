//! Right sidebar: about the open conversation (DESIGN.md §7.1). Toggled with Alt+I.

use faro_core::domain::{
    AttachmentRef, ConversationId, VerificationState, format_byte_size, format_safety_number,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use faro_core::store::{ConversationState, NotifyLevel};

use super::messages::{to_jiff, zoned};
use super::text::{sanitize, truncate};
use super::{View, skin};
use crate::app::state::{Section, State};
use crate::app::update::selection::message_links;

/// Maximum number of recent files/media or links shown in the info sidebar.
const MAX_INFO_ITEMS: usize = 5;

#[expect(
    clippy::too_many_lines,
    reason = "sequential section list for the info sidebar"
)]
pub fn render(frame: &mut Frame<'_>, area: Rect, state: &State, view: &View<'_>) {
    let theme = view.theme;
    let active_skin = state.active_skin(view.now, view.tz);
    let block = Block::bordered()
        .border_type(skin::border_type(active_skin))
        .border_style(theme.border(false))
        .title(Span::styled(" Info ", theme.muted()));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    skin::decorate_border(
        frame.buffer_mut(),
        area,
        active_skin,
        theme,
        state.colors(),
        false,
        view.logo_time,
    );
    let Some(open) = &state.open else {
        return;
    };
    let room = usize::from(inner.width.saturating_sub(1));
    let fit = |text: String| truncate(&sanitize(&text), room).into_owned();
    let label = |text: &'static str| Line::from(Span::styled(format!(" {text}"), theme.muted()));
    let value =
        |text: String, style: Style| Line::from(Span::styled(format!(" {}", fit(text)), style));
    let plain = Style::new().fg(theme.text);

    let mut lines = vec![value(
        state.conversation_title(open.id),
        Style::new().fg(theme.primary).add_modifier(Modifier::BOLD),
    )];
    let summary = state.summary(open.id);
    match open.id {
        ConversationId::Direct(peer) => {
            lines.push(value("Direct message".to_owned(), theme.muted()));
            if let Some(phone) = summary.and_then(|s| s.phone.as_ref()) {
                lines.push(Line::default());
                lines.push(label("Phone"));
                lines.push(value(phone.expose().to_owned(), plain));
            }
            if peer != state.me
                && let Some(record) = state.identities.get(&peer)
                && let Some(sn) = record.safety_number.as_deref()
            {
                lines.push(Line::default());
                lines.push(label("Safety number"));
                let (status_text, status_style) = safety_status(record, theme);
                lines.push(value(status_text.to_owned(), status_style));
                for row in format_safety_number(sn) {
                    lines.push(value(row, plain));
                }
            }
        }
        ConversationId::Group(group) => {
            let members = state.groups.get(&group).map_or(0, |g| g.members.len());
            lines.push(value(format!("Group · {members} members"), theme.muted()));
            if let Some(group) = state.groups.get(&group) {
                lines.push(Line::default());
                lines.push(label("Members"));
                for member in &group.members {
                    let key_changed = *member != state.me
                        && state.identities.get(member).is_some_and(|i| i.key_changed);
                    let mut name = state.person_name(*member);
                    let style = if key_changed {
                        name.push_str(" ⚠");
                        Style::new().fg(theme.warning)
                    } else {
                        theme.sender(*member).remove_modifier(Modifier::BOLD)
                    };
                    lines.push(value(name, style));
                }
            }
        }
    }
    lines.push(Line::default());
    lines.push(label("Notifications"));
    let conversation_state = summary.map(|s| &s.state);
    lines.push(value(notifications(conversation_state, view), plain));
    if let Some(secs) = summary.and_then(|s| s.disappearing_timer) {
        lines.push(Line::default());
        lines.push(label("Disappearing messages"));
        lines.push(value(
            format!("◷ {}", faro_core::domain::format_disappearing_timer(secs)),
            plain,
        ));
    }
    if let Some(place) = summary.and_then(|s| section_place(state, s)) {
        lines.push(Line::default());
        lines.push(label("List"));
        lines.push(value(place.to_owned(), plain));
    }

    let media_items: Vec<String> = open
        .messages
        .iter()
        .rev()
        .filter(|m| !m.deleted)
        .flat_map(|m| m.attachments.iter().map(format_media_item))
        .take(MAX_INFO_ITEMS)
        .collect();
    if !media_items.is_empty() {
        lines.push(Line::default());
        lines.push(label("Files & media"));
        for item in media_items {
            lines.push(value(item, plain));
        }
    }

    let mut recent_links = collect_recent_links(&open.messages);
    if !recent_links.is_empty() {
        lines.push(Line::default());
        lines.push(label("Links"));
        for url in recent_links.drain(..) {
            lines.push(value(url, Style::new().fg(theme.accent)));
        }
    }

    frame.render_widget(Paragraph::new(lines), inner);
}

fn section_place(
    state: &State,
    summary: &faro_core::store::ConversationSummary,
) -> Option<&'static str> {
    match state.section(summary) {
        Section::Pinned => Some("Pinned"),
        Section::Recent => None,
        Section::Request => Some("Message request"),
        Section::Archived => Some("Archived"),
        Section::Hidden => Some("Hidden until a message"),
        Section::NotAllowed => Some("Not on the allowlist"),
        Section::Blocked => Some("Blocked"),
    }
}

fn safety_status(
    record: &faro_core::domain::IdentityRecord,
    theme: &crate::theme::Theme,
) -> (&'static str, Style) {
    if record.key_changed {
        ("⚠ Changed — verify", Style::new().fg(theme.warning))
    } else {
        match record.verified {
            VerificationState::Verified => ("✓ Verified", Style::new().fg(theme.success)),
            VerificationState::Unverified => ("⚠ Unverified", Style::new().fg(theme.warning)),
            VerificationState::Default => ("Not verified", theme.muted()),
        }
    }
}

fn collect_recent_links(messages: &[faro_core::domain::Message]) -> Vec<String> {
    let mut recent_links: Vec<String> = Vec::new();
    for message in messages.iter().rev().filter(|m| !m.deleted) {
        for url in message_links(message) {
            if !recent_links.contains(&url) {
                recent_links.push(url);
                if recent_links.len() >= MAX_INFO_ITEMS {
                    return recent_links;
                }
            }
        }
    }
    recent_links
}

fn format_media_item(att: &AttachmentRef) -> String {
    if att.is_voice_note() {
        if let Some(secs) = att.duration_secs {
            return format!("voice note · {}", faro_core::audio::format_duration(secs));
        }
        if let Some(size) = att.size {
            return format!("voice note · {}", format_byte_size(size));
        }
        return "voice note".to_owned();
    }
    let name = att
        .file_name
        .as_deref()
        .unwrap_or(att.content_type.as_str());
    match att.size {
        Some(size) => format!("{name} · {}", format_byte_size(size)),
        None => name.to_owned(),
    }
}

/// "On", "Mentions only", "Muted", or "Muted until Thu 19:00".
fn notifications(state: Option<&ConversationState>, view: &View<'_>) -> String {
    if state.is_some_and(|s| s.blocked) {
        return "Silenced (blocked)".to_owned();
    }
    if state.is_some_and(|s| s.request) {
        return "Silenced (request)".to_owned();
    }
    let Some(until) = state
        .filter(|s| s.muted_at(view.now_timestamp()))
        .and_then(|s| s.muted_until)
    else {
        return match state.map(|s| s.notify) {
            Some(NotifyLevel::Mentions) => "Mentions only".to_owned(),
            Some(NotifyLevel::All) | None => "On".to_owned(),
        };
    };
    match to_jiff(until).filter(|_| until != ConversationState::MUTED_FOREVER) {
        Some(until) => format!("Muted until {}", zoned(until, view).strftime("%a %H:%M")),
        None => "Muted".to_owned(),
    }
}
