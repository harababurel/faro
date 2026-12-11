//! Curated colour palettes for each visual skin (dark and light variants).
//!
//! When a non-default skin is active on a truecolor or 256-colour terminal,
//! [`Theme::with_skin`] switches to the skin's palette matching the base
//! theme's dark/light polarity, preserving every contrast rule in `tests.rs`.

use faro_core::config::ActiveSkin;
use ratatui::style::Color;

use super::colors::{ColorDepth, indexed_rgb, luminance};
use super::{Source, Theme};

/// Backgrounds brighter than this count as light (matches `logo::art`).
const LIGHT: f64 = 0.4;

impl Theme {
    /// Apply `skin`'s colour palette matching `self`'s dark/light polarity.
    ///
    /// Returns `self` unchanged for [`ActiveSkin::Default`], the `system`
    /// terminal palette, or 16-colour terminals.
    #[must_use]
    pub fn with_skin(self, skin: ActiveSkin, depth: ColorDepth) -> Self {
        if skin == ActiveSkin::Default || self.terminal_palette || depth == ColorDepth::Ansi16 {
            return self;
        }
        let light = bg_rgb(self.background).is_some_and(|bg| luminance(bg) > LIGHT);
        let depth = if matches!(self.background, Color::Indexed(_)) {
            ColorDepth::Indexed256
        } else {
            depth
        };
        let palette = match (skin, light) {
            (ActiveSkin::Default, _) => return self,
            (ActiveSkin::Festive, false) => festive_dark(),
            (ActiveSkin::Festive, true) => festive_light(),
            (ActiveSkin::Spooky, false) => spooky_dark(),
            (ActiveSkin::Spooky, true) => spooky_light(),
            (ActiveSkin::Storm, false) => storm_dark(),
            (ActiveSkin::Storm, true) => storm_light(),
            (ActiveSkin::Sakura, false) => sakura_dark(),
            (ActiveSkin::Sakura, true) => sakura_light(),
        };
        palette.for_depth(depth)
    }
}

fn bg_rgb(colour: Color) -> Option<(u8, u8, u8)> {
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

/// Deep winter midnight-blue with warm hearth-gold, holly green and crimson.
fn festive_dark() -> Theme {
    Theme {
        name: "faro-festive".to_owned(),
        source: Source::Faro,
        background: Color::Rgb(0x0c, 0x16, 0x26),
        background_panel: Color::Rgb(0x13, 0x22, 0x38),
        background_element: Color::Rgb(0x1d, 0x32, 0x50),
        text: Color::Rgb(0xeb, 0xf2, 0xfc),
        text_muted: Color::Rgb(0x95, 0xad, 0xcc),
        primary: Color::Rgb(0xf7, 0xc8, 0x62),
        secondary: Color::Rgb(0x74, 0xda, 0x99),
        accent: Color::Rgb(0xf2, 0x79, 0x79),
        border: Color::Rgb(0x2f, 0x48, 0x6b),
        border_active: Color::Rgb(0xf7, 0xc8, 0x62),
        success: Color::Rgb(0x74, 0xda, 0x99),
        warning: Color::Rgb(0xf7, 0xbe, 0x59),
        error: Color::Rgb(0xf2, 0x74, 0x74),
        unread: Color::Rgb(0x78, 0xd8, 0xf8),
        bubble_own: Color::Rgb(0x19, 0x35, 0x54),
        bubble_other: Color::Rgb(0x14, 0x26, 0x40),
        senders: [
            Color::Rgb(0xf2, 0x88, 0x88),
            Color::Rgb(0x82, 0xde, 0x9c),
            Color::Rgb(0xf5, 0xcc, 0x72),
            Color::Rgb(0x86, 0xc2, 0xf8),
            Color::Rgb(0xd8, 0x9c, 0xf2),
            Color::Rgb(0x72, 0xdc, 0xd4),
            Color::Rgb(0xf5, 0xab, 0x76),
            Color::Rgb(0xb2, 0xc4, 0xfc),
        ],
        terminal_palette: false,
    }
}

/// Crisp frosted sky-blue with warm gold, holly green and berry crimson.
fn festive_light() -> Theme {
    Theme {
        name: "faro-festive-light".to_owned(),
        source: Source::Faro,
        background: Color::Rgb(0xf2, 0xf6, 0xfc),
        background_panel: Color::Rgb(0xe7, 0xef, 0xf8),
        background_element: Color::Rgb(0xd8, 0xe4, 0xf2),
        text: Color::Rgb(0x16, 0x22, 0x34),
        text_muted: Color::Rgb(0x4b, 0x5d, 0x75),
        primary: Color::Rgb(0x8f, 0x56, 0x04),
        secondary: Color::Rgb(0x1d, 0x6c, 0x3d),
        accent: Color::Rgb(0xb3, 0x2c, 0x35),
        border: Color::Rgb(0xb2, 0xc3, 0xd9),
        border_active: Color::Rgb(0x96, 0x5b, 0x06),
        success: Color::Rgb(0x1d, 0x6c, 0x3d),
        warning: Color::Rgb(0x94, 0x50, 0x06),
        error: Color::Rgb(0xb5, 0x2e, 0x34),
        unread: Color::Rgb(0x0c, 0x67, 0x8e),
        bubble_own: Color::Rgb(0xf4, 0xe7, 0xcc),
        bubble_other: Color::Rgb(0xe3, 0xec, 0xf6),
        senders: [
            Color::Rgb(0xa8, 0x2e, 0x36),
            Color::Rgb(0x1d, 0x6c, 0x3d),
            Color::Rgb(0x87, 0x58, 0x00),
            Color::Rgb(0x22, 0x58, 0xa3),
            Color::Rgb(0x7c, 0x36, 0x99),
            Color::Rgb(0x0d, 0x6e, 0x6e),
            Color::Rgb(0xa3, 0x48, 0x16),
            Color::Rgb(0x3f, 0x4f, 0xa8),
        ],
        terminal_palette: false,
    }
}

/// Midnight obsidian-violet with pumpkin amber and spectral green.
fn spooky_dark() -> Theme {
    Theme {
        name: "faro-spooky".to_owned(),
        source: Source::Faro,
        background: Color::Rgb(0x12, 0x0e, 0x1c),
        background_panel: Color::Rgb(0x1c, 0x16, 0x2b),
        background_element: Color::Rgb(0x28, 0x1f, 0x3d),
        text: Color::Rgb(0xee, 0xe8, 0xf7),
        text_muted: Color::Rgb(0xa3, 0x97, 0xbd),
        primary: Color::Rgb(0xf5, 0x98, 0x45),
        secondary: Color::Rgb(0x82, 0xe3, 0x86),
        accent: Color::Rgb(0xc6, 0x92, 0xf7),
        border: Color::Rgb(0x41, 0x35, 0x5e),
        border_active: Color::Rgb(0xf5, 0x98, 0x45),
        success: Color::Rgb(0x82, 0xe3, 0x86),
        warning: Color::Rgb(0xf5, 0xa6, 0x49),
        error: Color::Rgb(0xf0, 0x71, 0x78),
        unread: Color::Rgb(0x87, 0xe8, 0x8a),
        bubble_own: Color::Rgb(0x36, 0x23, 0x1c),
        bubble_other: Color::Rgb(0x21, 0x1a, 0x33),
        senders: [
            Color::Rgb(0xf5, 0x8e, 0x76),
            Color::Rgb(0x88, 0xe2, 0x8c),
            Color::Rgb(0xf5, 0xb8, 0x64),
            Color::Rgb(0x8a, 0xb6, 0xf5),
            Color::Rgb(0xd0, 0x94, 0xf7),
            Color::Rgb(0x74, 0xdc, 0xc2),
            Color::Rgb(0xf7, 0x9c, 0x5c),
            Color::Rgb(0xb2, 0xb4, 0xfc),
        ],
        terminal_palette: false,
    }
}

/// Aged parchment with burnt pumpkin, cauldron moss and royal violet.
fn spooky_light() -> Theme {
    Theme {
        name: "faro-spooky-light".to_owned(),
        source: Source::Faro,
        background: Color::Rgb(0xf6, 0xf1, 0xea),
        background_panel: Color::Rgb(0xed, 0xe5, 0xda),
        background_element: Color::Rgb(0xe0, 0xd6, 0xc8),
        text: Color::Rgb(0x23, 0x1b, 0x2d),
        text_muted: Color::Rgb(0x5d, 0x50, 0x6b),
        primary: Color::Rgb(0xa3, 0x48, 0x08),
        secondary: Color::Rgb(0x22, 0x6b, 0x36),
        accent: Color::Rgb(0x6e, 0x36, 0xa6),
        border: Color::Rgb(0xc2, 0xb5, 0xa5),
        border_active: Color::Rgb(0xa3, 0x48, 0x08),
        success: Color::Rgb(0x22, 0x6b, 0x36),
        warning: Color::Rgb(0x9c, 0x4d, 0x06),
        error: Color::Rgb(0xb3, 0x30, 0x34),
        unread: Color::Rgb(0x1d, 0x6b, 0x42),
        bubble_own: Color::Rgb(0xf2, 0xdf, 0xca),
        bubble_other: Color::Rgb(0xe8, 0xe1, 0xec),
        senders: [
            Color::Rgb(0xa8, 0x36, 0x36),
            Color::Rgb(0x22, 0x6b, 0x36),
            Color::Rgb(0x8c, 0x58, 0x00),
            Color::Rgb(0x2a, 0x5a, 0xa3),
            Color::Rgb(0x74, 0x36, 0xa3),
            Color::Rgb(0x0f, 0x6e, 0x68),
            Color::Rgb(0xa6, 0x48, 0x12),
            Color::Rgb(0x47, 0x4f, 0xa8),
        ],
        terminal_palette: false,
    }
}

/// Deep tempest slate-navy with electric cyan and cold steel blue.
fn storm_dark() -> Theme {
    Theme {
        name: "faro-storm".to_owned(),
        source: Source::Faro,
        background: Color::Rgb(0x0d, 0x15, 0x1d),
        background_panel: Color::Rgb(0x15, 0x20, 0x2b),
        background_element: Color::Rgb(0x20, 0x30, 0x40),
        text: Color::Rgb(0xe5, 0xee, 0xf7),
        text_muted: Color::Rgb(0x8c, 0xa2, 0xb8),
        primary: Color::Rgb(0x68, 0xd6, 0xf7),
        secondary: Color::Rgb(0x82, 0xb4, 0xf5),
        accent: Color::Rgb(0xa8, 0xc8, 0xff),
        border: Color::Rgb(0x32, 0x47, 0x5c),
        border_active: Color::Rgb(0x68, 0xd6, 0xf7),
        success: Color::Rgb(0x78, 0xd8, 0xa8),
        warning: Color::Rgb(0xf0, 0xb8, 0x66),
        error: Color::Rgb(0xef, 0x76, 0x7a),
        unread: Color::Rgb(0x7a, 0xe0, 0xff),
        bubble_own: Color::Rgb(0x15, 0x33, 0x44),
        bubble_other: Color::Rgb(0x19, 0x26, 0x34),
        senders: [
            Color::Rgb(0xef, 0x8a, 0x8e),
            Color::Rgb(0x7c, 0xd8, 0xa4),
            Color::Rgb(0xec, 0xc4, 0x76),
            Color::Rgb(0x7c, 0xb8, 0xf7),
            Color::Rgb(0xc6, 0x9c, 0xf5),
            Color::Rgb(0x6c, 0xdc, 0xe0),
            Color::Rgb(0xf0, 0xa8, 0x78),
            Color::Rgb(0xa8, 0xbe, 0xfc),
        ],
        terminal_palette: false,
    }
}

/// Cool overcast mist with deep ocean cyan and storm slate.
fn storm_light() -> Theme {
    Theme {
        name: "faro-storm-light".to_owned(),
        source: Source::Faro,
        background: Color::Rgb(0xef, 0xf4, 0xf9),
        background_panel: Color::Rgb(0xe4, 0xec, 0xf4),
        background_element: Color::Rgb(0xd5, 0xe0, 0xeb),
        text: Color::Rgb(0x17, 0x23, 0x2f),
        text_muted: Color::Rgb(0x4b, 0x5d, 0x70),
        primary: Color::Rgb(0x0c, 0x65, 0x8a),
        secondary: Color::Rgb(0x24, 0x56, 0x9c),
        accent: Color::Rgb(0x49, 0x4e, 0xa6),
        border: Color::Rgb(0xb2, 0xc2, 0xd4),
        border_active: Color::Rgb(0x0c, 0x65, 0x8a),
        success: Color::Rgb(0x1f, 0x6e, 0x48),
        warning: Color::Rgb(0x94, 0x54, 0x08),
        error: Color::Rgb(0xb3, 0x32, 0x38),
        unread: Color::Rgb(0x0b, 0x66, 0x8a),
        bubble_own: Color::Rgb(0xd5, 0xea, 0xf5),
        bubble_other: Color::Rgb(0xe0, 0xe9, 0xf2),
        senders: [
            Color::Rgb(0xa6, 0x34, 0x3c),
            Color::Rgb(0x1f, 0x6e, 0x48),
            Color::Rgb(0x85, 0x59, 0x00),
            Color::Rgb(0x22, 0x56, 0xa0),
            Color::Rgb(0x6e, 0x3b, 0x9e),
            Color::Rgb(0x0b, 0x6d, 0x75),
            Color::Rgb(0x9e, 0x4b, 0x1a),
            Color::Rgb(0x3f, 0x4e, 0xa6),
        ],
        terminal_palette: false,
    }
}

/// Warm twilight plum-rose with sakura pink, lavender and soft peach.
fn sakura_dark() -> Theme {
    Theme {
        name: "faro-sakura".to_owned(),
        source: Source::Faro,
        background: Color::Rgb(0x19, 0x11, 0x19),
        background_panel: Color::Rgb(0x24, 0x19, 0x25),
        background_element: Color::Rgb(0x34, 0x24, 0x36),
        text: Color::Rgb(0xf7, 0xec, 0xf2),
        text_muted: Color::Rgb(0xb3, 0x98, 0xac),
        primary: Color::Rgb(0xf7, 0xa1, 0xc4),
        secondary: Color::Rgb(0xb6, 0xa0, 0xf7),
        accent: Color::Rgb(0xf7, 0xbc, 0x96),
        border: Color::Rgb(0x50, 0x3a, 0x50),
        border_active: Color::Rgb(0xf7, 0xa1, 0xc4),
        success: Color::Rgb(0x88, 0xdc, 0xa2),
        warning: Color::Rgb(0xf7, 0xbc, 0x74),
        error: Color::Rgb(0xf2, 0x79, 0x86),
        unread: Color::Rgb(0xff, 0xa2, 0xc8),
        bubble_own: Color::Rgb(0x3b, 0x22, 0x33),
        bubble_other: Color::Rgb(0x29, 0x1c, 0x2b),
        senders: [
            Color::Rgb(0xf7, 0x96, 0xb0),
            Color::Rgb(0x8e, 0xdc, 0x9e),
            Color::Rgb(0xf5, 0xc4, 0x7c),
            Color::Rgb(0x8e, 0xb8, 0xf7),
            Color::Rgb(0xd6, 0x9c, 0xf7),
            Color::Rgb(0x7c, 0xdc, 0xd0),
            Color::Rgb(0xf7, 0xaa, 0x84),
            Color::Rgb(0xb8, 0xb8, 0xfc),
        ],
        terminal_palette: false,
    }
}

/// Soft blossom cream with deep cherry-rose and twilight violet.
fn sakura_light() -> Theme {
    Theme {
        name: "faro-sakura-light".to_owned(),
        source: Source::Faro,
        background: Color::Rgb(0xfb, 0xf4, 0xf6),
        background_panel: Color::Rgb(0xf4, 0xe8, 0xec),
        background_element: Color::Rgb(0xe8, 0xd7, 0xdd),
        text: Color::Rgb(0x2a, 0x1c, 0x25),
        text_muted: Color::Rgb(0x69, 0x4f, 0x5e),
        primary: Color::Rgb(0xa6, 0x2e, 0x5c),
        secondary: Color::Rgb(0x59, 0x41, 0xa6),
        accent: Color::Rgb(0x9e, 0x48, 0x24),
        border: Color::Rgb(0xd1, 0xb8, 0xc2),
        border_active: Color::Rgb(0xa6, 0x2e, 0x5c),
        success: Color::Rgb(0x24, 0x6e, 0x3e),
        warning: Color::Rgb(0x96, 0x4e, 0x0a),
        error: Color::Rgb(0xb5, 0x2d, 0x3c),
        unread: Color::Rgb(0x9c, 0x28, 0x58),
        bubble_own: Color::Rgb(0xf5, 0xda, 0xe4),
        bubble_other: Color::Rgb(0xee, 0xe1, 0xe6),
        senders: [
            Color::Rgb(0xa8, 0x30, 0x50),
            Color::Rgb(0x24, 0x6e, 0x3e),
            Color::Rgb(0x8a, 0x56, 0x04),
            Color::Rgb(0x2c, 0x58, 0xa3),
            Color::Rgb(0x74, 0x38, 0x9e),
            Color::Rgb(0x10, 0x6e, 0x6b),
            Color::Rgb(0xa3, 0x48, 0x1c),
            Color::Rgb(0x4b, 0x4f, 0xa6),
        ],
        terminal_palette: false,
    }
}
