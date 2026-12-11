//! Visual skins for pane chrome, timeline rules, sidebar headers and the input
//! box.
//!
//! Keeps every ornament strictly single-cell (`·`, `•`, `*`, `─`, `═`, `━` and
//! standard box-drawing) so terminal width alignment holds across kitty, Blink,
//! tmux and mosh, and falls back cleanly to the theme's semantic colours on
//! 16-colour / `system` terminals.

use faro_core::config::ActiveSkin;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::BorderType;

use crate::theme::{ColorDepth, Rgb, Theme, indexed_rgb, luminance, nearest_256};

/// Backgrounds brighter than this count as light (matches `logo::art`).
const LIGHT: f64 = 0.4;

/// Box border style for a resolved skin.
#[must_use]
pub const fn border_type(skin: ActiveSkin) -> BorderType {
    match skin {
        ActiveSkin::Default | ActiveSkin::Festive | ActiveSkin::Sakura => BorderType::Rounded,
        ActiveSkin::Spooky => BorderType::Double,
        ActiveSkin::Storm => BorderType::Thick,
    }
}

/// Prefix drawn before sidebar section titles (`" ─ Pinned"`, etc.).
/// Always 3 cells wide (`" <1-cell> "`) so every terminal aligns identically.
#[must_use]
pub const fn section_prefix(skin: ActiveSkin) -> &'static str {
    match skin {
        ActiveSkin::Default => " ─ ",
        ActiveSkin::Festive => " * ",
        ActiveSkin::Spooky => " ═ ",
        ActiveSkin::Storm => " ━ ",
        ActiveSkin::Sakura => " · ",
    }
}

/// Colour style for sidebar section headers under `skin`.
#[must_use]
pub fn section_style(skin: ActiveSkin, theme: &Theme) -> Style {
    match skin {
        ActiveSkin::Default => theme.muted(),
        ActiveSkin::Festive | ActiveSkin::Sakura => Style::new().fg(theme.primary),
        ActiveSkin::Spooky => Style::new().fg(theme.accent),
        ActiveSkin::Storm => Style::new().fg(theme.secondary),
    }
}

/// A themed horizontal divider for date headers (`Today`) and unread markers
/// (`new messages`).
#[must_use]
pub fn rule_line(
    label: &str,
    width: usize,
    style: Style,
    skin: ActiveSkin,
    theme: &Theme,
    depth: ColorDepth,
    unread: bool,
) -> Line<'static> {
    let padded = format!(" {label} ");
    let side = width.saturating_sub(super::text::width(&padded));
    let left = side / 2;
    let right = side - left;
    if skin == ActiveSkin::Default {
        return Line::from(Span::styled(
            format!("{}{padded}{}", "─".repeat(left), "─".repeat(right)),
            style,
        ));
    }

    let palette = BorderPalette::new(theme, depth);
    let mut spans = Vec::new();
    push_rule_side(&mut spans, left, style, skin, palette, unread, false);
    spans.push(Span::styled(padded, style));
    push_rule_side(&mut spans, right, style, skin, palette, unread, true);
    Line::from(spans)
}

fn push_rule_side(
    spans: &mut Vec<Span<'static>>,
    len: usize,
    base: Style,
    skin: ActiveSkin,
    palette: BorderPalette<'_>,
    unread: bool,
    mirror: bool,
) {
    let line_ch = match skin {
        ActiveSkin::Default | ActiveSkin::Festive | ActiveSkin::Sakura => '─',
        ActiveSkin::Spooky => '═',
        ActiveSkin::Storm => '━',
    };
    if skin == ActiveSkin::Storm {
        spans.push(Span::styled(line_ch.to_string().repeat(len), base));
        return;
    }

    let red = palette.colour((235, 85, 85), (185, 42, 46), palette.theme.error);
    let gold = palette.colour((250, 205, 95), (175, 110, 12), palette.theme.warning);
    let green = palette.colour((95, 205, 130), (35, 125, 65), palette.theme.success);
    let pumpkin = palette.colour((245, 145, 60), (185, 80, 12), palette.theme.warning);
    let violet = palette.colour((175, 120, 235), (110, 58, 170), palette.theme.accent);
    let petal = palette.colour((250, 175, 205), (190, 65, 112), palette.theme.primary);
    let rose = palette.colour((220, 125, 165), (155, 50, 95), palette.theme.accent);

    let mut run = String::new();
    let flush = |spans: &mut Vec<Span<'static>>, run: &mut String| {
        if !run.is_empty() {
            spans.push(Span::styled(std::mem::take(run), base));
        }
    };
    for pos in 0..len {
        let dist = if mirror { pos + 1 } else { len - pos };
        let ornament = match skin {
            ActiveSkin::Festive if dist % 6 == 3 => {
                let colour = if unread {
                    gold
                } else {
                    match (dist / 6) % 3 {
                        0 => gold,
                        1 => red,
                        _ => green,
                    }
                };
                Some(('*', colour))
            }
            ActiveSkin::Festive if dist % 6 == 0 => Some(('·', palette.theme.unread)),
            ActiveSkin::Spooky if dist % 7 == 3 => {
                let colour = if (dist / 7) % 2 == 0 { pumpkin } else { violet };
                Some(('·', colour))
            }
            ActiveSkin::Sakura if dist % 5 == 2 => {
                let colour = if (dist / 5) % 2 == 0 { petal } else { rose };
                Some(('·', colour))
            }
            ActiveSkin::Default
            | ActiveSkin::Festive
            | ActiveSkin::Spooky
            | ActiveSkin::Storm
            | ActiveSkin::Sakura => None,
        };
        if let Some((ch, colour)) = ornament {
            flush(spans, &mut run);
            spans.push(Span::styled(ch.to_string(), Style::new().fg(colour)));
        } else {
            run.push(line_ch);
        }
    }
    flush(spans, &mut run);
}

/// Apply subtle skin accents to an already-drawn bordered box (`area`).
///
/// Only touches corner glyphs and horizontal border cells (`─`, `═`, `━`), so
/// pane titles, bottom badges and inner text are never overwritten.
pub fn decorate_border(
    buf: &mut Buffer,
    area: Rect,
    skin: ActiveSkin,
    theme: &Theme,
    depth: ColorDepth,
    focused: bool,
    t: Option<f64>,
) {
    if skin == ActiveSkin::Default || area.width < 6 || area.height < 3 {
        return;
    }
    let palette = BorderPalette::new(theme, depth);
    match skin {
        ActiveSkin::Default => {}
        ActiveSkin::Festive => decorate_festive(buf, area, palette, focused, t),
        ActiveSkin::Spooky => decorate_spooky(buf, area, palette, focused),
        ActiveSkin::Storm => decorate_storm(buf, area, palette, focused),
        ActiveSkin::Sakura => decorate_sakura(buf, area, palette, focused),
    }
}

#[derive(Clone, Copy)]
struct BorderPalette<'a> {
    theme: &'a Theme,
    depth: ColorDepth,
    light: bool,
}

impl<'a> BorderPalette<'a> {
    fn new(theme: &'a Theme, depth: ColorDepth) -> Self {
        let light = bg_rgb(theme.background).is_some_and(|bg| luminance(bg) > LIGHT);
        let depth = if theme.terminal_palette || depth == ColorDepth::Ansi16 {
            ColorDepth::Ansi16
        } else if matches!(theme.background, Color::Indexed(_)) {
            ColorDepth::Indexed256
        } else {
            depth
        };
        Self {
            theme,
            depth,
            light,
        }
    }

    fn colour(self, dark_rgb: Rgb, light_rgb: Rgb, ansi_fallback: Color) -> Color {
        if self.depth == ColorDepth::Ansi16 {
            return ansi_fallback;
        }
        let (r, g, b) = if self.light { light_rgb } else { dark_rgb };
        let c = Color::Rgb(r, g, b);
        match self.depth {
            ColorDepth::Truecolor => c,
            ColorDepth::Indexed256 | ColorDepth::Ansi16 => nearest_256(c),
        }
    }
}

fn bg_rgb(colour: Color) -> Option<Rgb> {
    match colour {
        Color::Rgb(r, g, b) => Some((r, g, b)),
        Color::Indexed(index) => indexed_rgb(index),
        Color::Reset
        | Color::Black
        | Color::Red
        | Color::Green
        | Color::Yellow
        | Color::Blue
        | Color::Magenta
        | Color::Cyan
        | Color::Gray
        | Color::DarkGray
        | Color::LightRed
        | Color::LightGreen
        | Color::LightYellow
        | Color::LightBlue
        | Color::LightMagenta
        | Color::LightCyan
        | Color::White => None,
    }
}

fn tint_corners(buf: &mut Buffer, area: Rect, colour: Color) {
    let corners = [
        (area.x, area.y),
        (area.right() - 1, area.y),
        (area.x, area.bottom() - 1),
        (area.right() - 1, area.bottom() - 1),
    ];
    for (x, y) in corners {
        if let Some(cell) = buf.cell_mut(Position::new(x, y)) {
            cell.set_fg(colour);
        }
    }
}

fn is_horizontal_border(symbol: &str) -> bool {
    matches!(symbol, "─" | "═" | "━")
}

fn decorate_festive(
    buf: &mut Buffer,
    area: Rect,
    palette: BorderPalette<'_>,
    focused: bool,
    t: Option<f64>,
) {
    let red = palette.colour((235, 80, 80), (190, 42, 42), palette.theme.error);
    let gold = palette.colour((250, 205, 95), (185, 120, 15), palette.theme.warning);
    let green = palette.colour((90, 200, 125), (38, 130, 68), palette.theme.success);
    let frost = palette.colour((165, 215, 250), (70, 120, 175), palette.theme.unread);

    tint_corners(buf, area, if focused { gold } else { frost });

    let phase = t.map_or(0usize, |secs| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "non-negative animation time modulo small phase count"
        )]
        {
            (secs.max(0.0) * 1.2) as usize
        }
    });

    // Top border: twinkling holiday fairy lights.
    let top = area.y;
    let start = area.x.saturating_add(2);
    let end = area.right().saturating_sub(2);
    let mut x = start;
    let mut idx = 0usize;
    while x < end {
        if let Some(cell) = buf.cell_mut(Position::new(x, top))
            && is_horizontal_border(cell.symbol())
        {
            let colour = match idx % 3 {
                0 => red,
                1 => gold,
                _ => green,
            };
            let bright = t.is_none() || (idx + phase).is_multiple_of(2);
            cell.set_char(if bright { '•' } else { '·' }).set_fg(colour);
        }
        x = x.saturating_add(5);
        idx += 1;
    }

    // Bottom border: subtle frosty snow flecks (skipping any title badges).
    let bottom = area.bottom() - 1;
    let mut bx = area.x.saturating_add(3);
    while bx < end {
        if let Some(cell) = buf.cell_mut(Position::new(bx, bottom))
            && is_horizontal_border(cell.symbol())
        {
            cell.set_char('·').set_fg(frost);
        }
        bx = bx.saturating_add(7);
    }
}

fn decorate_spooky(buf: &mut Buffer, area: Rect, palette: BorderPalette<'_>, focused: bool) {
    let pumpkin = palette.colour((245, 145, 55), (195, 85, 15), palette.theme.warning);
    let violet = palette.colour((170, 115, 235), (110, 65, 175), palette.theme.accent);
    let eerie = palette.colour((130, 235, 130), (55, 145, 65), palette.theme.success);

    tint_corners(buf, area, if focused { pumpkin } else { violet });

    let end = area.right().saturating_sub(2);
    for (row_idx, y) in [area.y, area.bottom() - 1].into_iter().enumerate() {
        let mut x = area.x.saturating_add(3);
        let mut idx = row_idx;
        while x < end {
            if let Some(cell) = buf.cell_mut(Position::new(x, y))
                && is_horizontal_border(cell.symbol())
            {
                let colour = match idx % 3 {
                    0 => pumpkin,
                    1 => eerie,
                    _ => violet,
                };
                cell.set_char('·').set_fg(colour);
            }
            x = x.saturating_add(8);
            idx += 1;
        }
    }
}

fn decorate_storm(buf: &mut Buffer, area: Rect, palette: BorderPalette<'_>, focused: bool) {
    let cyan = palette.colour((120, 215, 248), (25, 115, 165), palette.theme.primary);
    let slate = palette.colour((105, 145, 190), (70, 100, 140), palette.theme.secondary);

    tint_corners(buf, area, if focused { cyan } else { slate });

    let end = area.right().saturating_sub(2);
    for y in [area.y, area.bottom() - 1] {
        let mut x = area.x.saturating_add(3);
        while x < end {
            if let Some(cell) = buf.cell_mut(Position::new(x, y))
                && is_horizontal_border(cell.symbol())
            {
                cell.set_char('·').set_fg(slate);
            }
            x = x.saturating_add(8);
        }
    }
}

fn decorate_sakura(buf: &mut Buffer, area: Rect, palette: BorderPalette<'_>, focused: bool) {
    let petal = palette.colour((252, 175, 208), (195, 70, 118), palette.theme.primary);
    let rose = palette.colour((225, 125, 168), (160, 52, 98), palette.theme.accent);

    tint_corners(buf, area, if focused { petal } else { rose });

    let end = area.right().saturating_sub(2);
    for (row_idx, y) in [area.y, area.bottom() - 1].into_iter().enumerate() {
        let mut x = area.x.saturating_add(2);
        let mut idx = row_idx;
        while x < end {
            if let Some(cell) = buf.cell_mut(Position::new(x, y))
                && is_horizontal_border(cell.symbol())
            {
                let colour = if idx.is_multiple_of(2) { petal } else { rose };
                cell.set_char('·').set_fg(colour);
            }
            x = x.saturating_add(6);
            idx += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::widgets::{Block, Widget as _};
    use unicode_width::UnicodeWidthStr as _;

    use super::*;

    #[test]
    fn default_skin_leaves_border_untouched() {
        let area = Rect::new(0, 0, 24, 5);
        let theme = Theme::faro_dark();
        let mut before = Buffer::empty(area);
        Block::bordered()
            .border_type(border_type(ActiveSkin::Default))
            .render(area, &mut before);
        let mut after = before.clone();
        decorate_border(
            &mut after,
            area,
            ActiveSkin::Default,
            &theme,
            ColorDepth::Truecolor,
            false,
            None,
        );
        assert_eq!(before, after);
    }

    #[test]
    fn every_skin_keeps_single_cell_border_glyphs_and_preserves_titles() {
        let area = Rect::new(0, 0, 32, 6);
        for theme in [Theme::faro_dark(), Theme::faro_light(), Theme::system()] {
            for depth in [
                ColorDepth::Truecolor,
                ColorDepth::Indexed256,
                ColorDepth::Ansi16,
            ] {
                for &skin in ActiveSkin::ALL {
                    let mut buf = Buffer::empty(area);
                    Block::bordered()
                        .border_type(border_type(skin))
                        .title(" Conversations ")
                        .render(area, &mut buf);
                    decorate_border(&mut buf, area, skin, &theme, depth, true, Some(1.5));
                    let top: String = (0..area.width)
                        .map(|x| buf.cell((x, 0)).unwrap().symbol().to_owned())
                        .collect();
                    assert!(top.contains(" Conversations "), "{skin:?}: {top}");
                    for y in 0..area.height {
                        for x in 0..area.width {
                            let sym = buf.cell((x, y)).unwrap().symbol();
                            assert_eq!(sym.width(), 1, "{skin:?} {sym:?} at {x},{y}");
                        }
                    }
                    assert_eq!(section_prefix(skin).width(), 3, "{skin:?}");
                }
            }
        }
    }

    #[test]
    fn themed_rule_lines_keep_exact_width_and_single_cell_glyphs() {
        let theme = Theme::faro_dark();
        for &skin in ActiveSkin::ALL {
            for width in [20, 41, 72] {
                for unread in [false, true] {
                    let line = rule_line(
                        "Today",
                        width,
                        theme.muted(),
                        skin,
                        &theme,
                        ColorDepth::Truecolor,
                        unread,
                    );
                    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
                    assert!(text.contains(" Today "), "{skin:?}: {text}");
                    assert_eq!(text.width(), width, "{skin:?} w={width}: {text}");
                }
            }
        }
    }
}
