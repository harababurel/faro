//! The logo's pictures (D61), ported from the naming-phase prototype
//! (`tools/logos.py`, D12). A scene is a grid of cells holding half-block
//! pixels (two per cell, one above the other) over braille dots (2×4 per
//! cell); `Scene::picture` turns it into cells. The big lighthouse and the
//! wordmark use the logo's own colours (it's the brand), mapped to the
//! nearest xterm colour at 256 colours; the small lighthouse uses the
//! theme's, so it works with any palette, the terminal's own included.
//!
//! Only `▀ ▄ █`, braille and spaces are drawn: one cell wide in every
//! terminal, tmux and mosh measure (`tests::only_single_cell_symbols`).

use faro_core::config::ActiveSkin;
use ratatui::style::Color;

use crate::theme::{ColorDepth, Rgb, Theme, indexed_rgb, luminance, nearest_256};

/// One cell of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Glyph {
    pub symbol: char,
    pub fg: Color,
    /// `None`: the pane's own background shows.
    pub bg: Option<Color>,
}

/// A picture `width` × `height` cells, row by row; `None` is blank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u16,
    pub height: u16,
    cells: Vec<Option<Glyph>>,
}

impl Picture {
    /// The cell at column `x`, row `y`.
    pub fn get(&self, x: u16, y: u16) -> Option<Glyph> {
        if x >= self.width {
            return None;
        }
        let index = usize::from(y) * usize::from(self.width) + usize::from(x);
        self.cells.get(index).copied().flatten()
    }

    /// Every cell drawn, with its position.
    pub fn glyphs(&self) -> impl Iterator<Item = (u16, u16, Glyph)> + '_ {
        (0..self.height).flat_map(move |y| {
            (0..self.width).filter_map(move |x| self.get(x, y).map(|g| (x, y, g)))
        })
    }
}

/// The big lighthouse, in cells.
pub const LIGHTHOUSE_WIDTH: u16 = 40;
pub const LIGHTHOUSE_HEIGHT: u16 = 13;
/// The small lighthouse, in cells.
pub const SMALL_WIDTH: u16 = 9;
pub const SMALL_HEIGHT: u16 = 8;

/// The wordmark's size at `scale` (each font pixel `scale` × `scale` half-
/// block pixels, letters `scale` apart).
pub const fn wordmark_size(scale: u16) -> (u16, u16) {
    (
        LETTERS * GLYPH_WIDTH * scale + (LETTERS - 1) * scale,
        (GLYPH_HEIGHT * scale).div_ceil(2),
    )
}

/// The letters of "faro", drawn with `FONT`.
const LETTERS: u16 = 4;
const GLYPH_WIDTH: u16 = 5;
const GLYPH_HEIGHT: u16 = 7;
/// F, A, R and O from the prototype's 5×7 font.
const FONT: [[&str; GLYPH_HEIGHT as usize]; LETTERS as usize] = [
    [
        "#####", "#....", "#....", "####.", "#....", "#....", "#....",
    ],
    [
        ".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#",
    ],
    [
        "####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#",
    ],
    [
        ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
    ],
];

/// Braille dot bits by row and column within a cell.
const BRAILLE: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];

/// Backgrounds brighter than this count as light.
const LIGHT: f64 = 0.4;

/// How the logo's colours are drawn on a theme: its background (light
/// glows fade towards it), the terminal's colours, and the active skin.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Art {
    background: Rgb,
    light: bool,
    depth: ColorDepth,
    skin: ActiveSkin,
}

/// The logo's colours on a dark and on a light background. On a light one
/// the stars would vanish (they're skipped), and the white stripes, the
/// lamp and the pale start of the wordmark's gradient are darkened.
struct Colours {
    white: Rgb,
    lamp: Rgb,
    word: [Rgb; 3],
    stars: bool,
}

const ON_DARK: Colours = Colours {
    white: (235, 235, 240),
    lamp: (255, 240, 170),
    word: [(255, 235, 170), (235, 90, 80), (120, 150, 230)],
    stars: true,
};
const ON_LIGHT: Colours = Colours {
    white: (172, 176, 188),
    lamp: (236, 160, 40),
    word: [(226, 146, 36), (210, 60, 55), (70, 100, 200)],
    stars: false,
};

const FESTIVE_DARK: Colours = Colours {
    white: (242, 246, 252),
    lamp: (255, 225, 130),
    word: [(230, 75, 75), (255, 210, 105), (85, 195, 120)],
    stars: true,
};
const FESTIVE_LIGHT: Colours = Colours {
    white: (182, 192, 208),
    lamp: (230, 145, 30),
    word: [(195, 48, 48), (200, 135, 20), (42, 138, 72)],
    stars: false,
};

const SPOOKY_DARK: Colours = Colours {
    white: (92, 82, 115),
    lamp: (140, 255, 135),
    word: [(250, 140, 50), (165, 95, 235), (125, 235, 130)],
    stars: true,
};
const SPOOKY_LIGHT: Colours = Colours {
    white: (108, 96, 132),
    lamp: (55, 165, 65),
    word: [(205, 85, 15), (120, 55, 180), (45, 140, 55)],
    stars: false,
};

const STORM_DARK: Colours = Colours {
    white: (175, 185, 202),
    lamp: (215, 245, 255),
    word: [(160, 185, 215), (75, 145, 225), (140, 235, 255)],
    stars: false,
};
const STORM_LIGHT: Colours = Colours {
    white: (125, 135, 152),
    lamp: (35, 115, 175),
    word: [(85, 105, 135), (40, 95, 175), (25, 135, 175)],
    stars: false,
};

const SAKURA_DARK: Colours = Colours {
    white: (245, 235, 238),
    lamp: (255, 210, 195),
    word: [(255, 175, 205), (255, 195, 155), (175, 155, 235)],
    stars: true,
};
const SAKURA_LIGHT: Colours = Colours {
    white: (185, 170, 178),
    lamp: (215, 105, 110),
    word: [(205, 75, 120), (205, 110, 65), (105, 85, 180)],
    stars: false,
};

const RED: Rgb = (210, 60, 60);
const ROOF: Rgb = (150, 40, 45);
const ROOF_EDGE: Rgb = (170, 45, 50);
const GALLERY: Rgb = (60, 60, 70);
const ROCK: Rgb = (95, 95, 105);
const WAVES: [Rgb; 2] = [(35, 95, 180), (60, 140, 225)];
const STAR: Rgb = (190, 190, 225);

const FESTIVE_SNOW_DARK: Rgb = (232, 242, 255);
const FESTIVE_SNOW_LIGHT: Rgb = (110, 145, 195);
const FESTIVE_WAVES: [Rgb; 2] = [(75, 135, 215), (150, 205, 245)];
const FAIRY_LIGHTS: [Rgb; 3] = [(235, 65, 65), (255, 215, 95), (80, 215, 120)];

const SPOOKY_ROOF: Rgb = (52, 44, 70);
const SPOOKY_ROOF_EDGE: Rgb = (68, 56, 92);
const SPOOKY_STONE: Rgb = (66, 58, 84);
const SPOOKY_ROCK: Rgb = (58, 50, 74);
const SPOOKY_WINDOW: Rgb = (255, 165, 55);
const SPOOKY_WAVES: [Rgb; 2] = [(85, 50, 135), (135, 80, 195)];
const SPOOKY_MOON_DARK: Rgb = (250, 232, 165);
const SPOOKY_MOON_LIGHT: Rgb = (195, 125, 25);
const SPOOKY_BAT_DARK: Rgb = (195, 130, 245);
const SPOOKY_BAT_LIGHT: Rgb = (80, 40, 115);

const STORM_RED: Rgb = (165, 45, 50);
const STORM_ROOF: Rgb = (115, 34, 42);
const STORM_ROOF_EDGE: Rgb = (130, 42, 50);
const STORM_ROCK: Rgb = (65, 72, 85);
const STORM_WAVES: [Rgb; 2] = [(30, 80, 155), (135, 195, 235)];
const STORM_RAIN_DARK: Rgb = (115, 155, 205);
const STORM_RAIN_LIGHT: Rgb = (75, 110, 155);
const STORM_BOLT_DARK: Rgb = (240, 250, 255);
const STORM_BOLT_LIGHT: Rgb = (45, 95, 225);

const SAKURA_RED: Rgb = (225, 105, 130);
const SAKURA_ROOF: Rgb = (185, 78, 105);
const SAKURA_ROOF_EDGE: Rgb = (205, 92, 118);
const SAKURA_ROCK: Rgb = (118, 105, 118);
const SAKURA_WAVES: [Rgb; 2] = [(90, 115, 195), (165, 145, 225)];
const SAKURA_PETALS_DARK: (Rgb, Rgb) = ((255, 185, 215), (240, 130, 170));
const SAKURA_PETALS_LIGHT: (Rgb, Rgb) = ((215, 90, 135), (175, 60, 105));

impl Art {
    /// `None` where the logo's colours can't be drawn: the terminal's own
    /// palette (the `system` theme, 16 colours), whose values faro can't see.
    pub fn with_skin(theme: &Theme, depth: ColorDepth, skin: ActiveSkin) -> Option<Self> {
        if theme.terminal_palette || depth == ColorDepth::Ansi16 {
            return None;
        }
        let background = rgb(theme.background)?;
        // A theme already rounded to 256 colours gets the logo rounded too,
        // whatever `depth` says.
        let depth = if matches!(theme.background, Color::Indexed(_)) {
            ColorDepth::Indexed256
        } else {
            depth
        };
        Some(Self {
            background,
            light: luminance(background) > LIGHT,
            depth,
            skin,
        })
    }

    fn colours(self) -> &'static Colours {
        match (self.skin, self.light) {
            (ActiveSkin::Default, false) => &ON_DARK,
            (ActiveSkin::Default, true) => &ON_LIGHT,
            (ActiveSkin::Festive, false) => &FESTIVE_DARK,
            (ActiveSkin::Festive, true) => &FESTIVE_LIGHT,
            (ActiveSkin::Spooky, false) => &SPOOKY_DARK,
            (ActiveSkin::Spooky, true) => &SPOOKY_LIGHT,
            (ActiveSkin::Storm, false) => &STORM_DARK,
            (ActiveSkin::Storm, true) => &STORM_LIGHT,
            (ActiveSkin::Sakura, false) => &SAKURA_DARK,
            (ActiveSkin::Sakura, true) => &SAKURA_LIGHT,
        }
    }

    /// `colour` as the terminal draws it.
    fn draw(self, (r, g, b): Rgb) -> Color {
        let colour = Color::Rgb(r, g, b);
        match self.depth {
            ColorDepth::Truecolor => colour,
            ColorDepth::Indexed256 | ColorDepth::Ansi16 => nearest_256(colour),
        }
    }

    /// `colour` at `k` of its strength over the background (glows).
    fn fade(self, colour: Rgb, k: f64) -> Rgb {
        lerp(self.background, colour, k)
    }

    /// The lighthouse `t` seconds into its animation: the beam turns, the
    /// lamp glows with it, the waves roll and the sky plays the skin's scene.
    pub fn lighthouse(self, t: f64) -> Picture {
        let colours = self.colours();
        let mut scene = Scene::new(LIGHTHOUSE_WIDTH, LIGHTHOUSE_HEIGHT);
        let cx = 20.0;
        self.draw_roof(&mut scene, cx, colours.white);
        let theta = t * 1.4;
        let flicker = if self.skin == ActiveSkin::Spooky {
            0.85 + 0.15 * (t * 9.0).sin()
        } else {
            1.0
        };
        let glow = (0.6 + 0.4 * theta.sin().max(0.0)) * flicker;
        for y in 4..=6 {
            for x in -1..=1 {
                let lamp = self.fade(colours.lamp, 0.55 + 0.45 * glow);
                scene.pixel(cx + f64::from(x), f64::from(y), lamp);
            }
        }
        self.draw_gallery_and_tower(&mut scene, cx, t, colours.white);
        self.draw_rock(&mut scene);
        self.beam(&mut scene, cx, theta);
        self.draw_sea(&mut scene, t);
        self.draw_sky(&mut scene, t);
        scene.picture(|c| self.draw(c))
    }

    fn draw_roof(self, scene: &mut Scene, cx: f64, white: Rgb) {
        let (roof, edge) = match self.skin {
            ActiveSkin::Default => (ROOF, ROOF_EDGE),
            ActiveSkin::Festive => (white, white),
            ActiveSkin::Spooky => (SPOOKY_ROOF, SPOOKY_ROOF_EDGE),
            ActiveSkin::Storm => (STORM_ROOF, STORM_ROOF_EDGE),
            ActiveSkin::Sakura => (SAKURA_ROOF, SAKURA_ROOF_EDGE),
        };
        scene.pixel(cx, 1.0, roof);
        for x in -1..=1 {
            scene.pixel(cx + f64::from(x), 2.0, roof);
        }
        for x in -2..=2 {
            scene.pixel(cx + f64::from(x), 3.0, edge);
        }
    }

    fn draw_gallery_and_tower(self, scene: &mut Scene, cx: f64, t: f64, white: Rgb) {
        let gallery = if self.skin == ActiveSkin::Festive {
            white
        } else {
            GALLERY
        };
        for x in -3..=3 {
            scene.pixel(cx + f64::from(x), 7.0, gallery);
        }
        let stripe_a = match self.skin {
            ActiveSkin::Default | ActiveSkin::Festive => RED,
            ActiveSkin::Spooky => SPOOKY_STONE,
            ActiveSkin::Storm => STORM_RED,
            ActiveSkin::Sakura => SAKURA_RED,
        };
        tower(scene, cx, stripe_a, white);
        match self.skin {
            ActiveSkin::Festive => {
                // Twinkling fairy lights draped below the gallery.
                for (i, (dx, base)) in [-2.0, 0.0, 2.0].into_iter().zip(FAIRY_LIGHTS).enumerate() {
                    let pulse = 0.55
                        + 0.45 * (t * 3.0 + f64::from(u32::try_from(i).unwrap_or(0)) * 2.1).sin();
                    scene.pixel(cx + dx, 8.0, dim(base, pulse));
                }
            }
            ActiveSkin::Spooky => {
                // Two glowing amber slit windows in the haunted tower.
                let pulse = 0.7 + 0.3 * (t * 2.2).sin();
                let window = dim(SPOOKY_WINDOW, pulse);
                scene.pixel(cx, 12.0, window);
                scene.pixel(cx, 17.0, window);
            }
            ActiveSkin::Default | ActiveSkin::Storm | ActiveSkin::Sakura => {}
        }
    }

    fn draw_rock(self, scene: &mut Scene) {
        let rock = match self.skin {
            ActiveSkin::Default | ActiveSkin::Festive => ROCK,
            ActiveSkin::Spooky => SPOOKY_ROCK,
            ActiveSkin::Storm => STORM_ROCK,
            ActiveSkin::Sakura => SAKURA_ROCK,
        };
        let snow_top = self.colours().white;
        for (y, half) in [(23, 7), (24, 9), (25, 11)] {
            for x in -half..=half {
                let x = 20 + x;
                let k = 0.6 + 0.4 * f64::from((x * 7 + y) % 3) / 2.0;
                let base = if self.skin == ActiveSkin::Festive && y == 23 {
                    snow_top
                } else {
                    rock
                };
                scene.pixel(f64::from(x), f64::from(y), dim(base, k));
            }
        }
    }

    fn draw_sea(self, scene: &mut Scene, t: f64) {
        match self.skin {
            ActiveSkin::Default => scene.waves(t, 44.0, &WAVES, 1.2, 0.18, 2.0),
            ActiveSkin::Festive => scene.waves(t, 44.0, &FESTIVE_WAVES, 1.0, 0.18, 1.6),
            ActiveSkin::Spooky => scene.waves(t, 44.0, &SPOOKY_WAVES, 1.3, 0.2, 1.8),
            ActiveSkin::Storm => scene.waves(t, 43.0, &STORM_WAVES, 2.1, 0.24, 3.6),
            ActiveSkin::Sakura => scene.waves(t, 44.0, &SAKURA_WAVES, 0.9, 0.16, 1.4),
        }
    }

    fn draw_sky(self, scene: &mut Scene, t: f64) {
        match self.skin {
            ActiveSkin::Default => {
                if self.colours().stars {
                    self.stars(scene, t);
                }
            }
            ActiveSkin::Festive => self.snowfall(scene, t),
            ActiveSkin::Spooky => {
                if self.colours().stars {
                    self.stars(scene, t);
                }
                self.moon(scene);
                self.bats(scene, t);
            }
            ActiveSkin::Storm => {
                self.rain(scene, t);
                self.lightning(scene, t);
            }
            ActiveSkin::Sakura => self.petals(scene, t),
        }
    }

    /// The beam: a fan of braille lines from the lamp, as long as the turn
    /// makes it (it points at the viewer, then away).
    fn beam(self, scene: &mut Scene, cx: f64, theta: f64) {
        let (bx, by) = (2.0 * cx + 1.0, 10.0);
        let length = theta.cos() * 38.0;
        if length.abs() <= 1.0 {
            return;
        }
        let lamp = self.colours().lamp;
        let strength = 0.45 + 0.55 * theta.sin().max(0.0);
        let spread = 2.0 + length.abs() / 7.0;
        let reach = floor(spread).unwrap_or(0);
        for s in -reach..=reach {
            let frac = f64::from(s.abs()) / (spread + 1.0);
            let near = self.fade(lamp, strength * (1.0 - 0.6 * frac));
            let far = self.fade(lamp, strength * 0.2);
            scene.line(
                (bx, by),
                (bx + length, by + f64::from(s)),
                (near, far),
                0.3 - frac * 0.1,
            );
        }
    }

    /// Fourteen stars in the sky, each twinkling at its own pace.
    fn stars(self, scene: &mut Scene, t: f64) {
        let mut random = SplitMix(7);
        for _ in 0..14 {
            let (x, y) = (random.uniform(0.0, 80.0), random.uniform(0.0, 22.0));
            let (phase, speed) = (random.uniform(0.0, 6.3), random.uniform(1.0, 3.0));
            let k = 0.25 + 0.75 * (0.5 + 0.5 * (t * speed + phase).sin());
            scene.dot(x, y, self.fade(STAR, k), 0.05);
        }
    }

    /// Gentle drifting braille snowfall across the sky (`festive` skin).
    fn snowfall(self, scene: &mut Scene, t: f64) {
        let snow = if self.light {
            FESTIVE_SNOW_LIGHT
        } else {
            FESTIVE_SNOW_DARK
        };
        let mut random = SplitMix(25);
        for _ in 0..28 {
            let x0 = random.uniform(0.0, 80.0);
            let y0 = random.uniform(0.0, 44.0);
            let speed = random.uniform(2.2, 4.8);
            let phase = random.uniform(0.0, 6.3);
            let bright = random.uniform(0.45, 1.0);
            let x = (x0 + (t * 0.9 + phase).sin() * 2.4).rem_euclid(80.0);
            let y = (y0 + t * speed).rem_euclid(44.0);
            scene.dot(x, y, self.fade(snow, bright), 0.14);
        }
    }

    /// Crescent moon in the upper-left sky (`spooky` skin).
    fn moon(self, scene: &mut Scene) {
        let moon = if self.light {
            SPOOKY_MOON_LIGHT
        } else {
            SPOOKY_MOON_DARK
        };
        let (mx, my, r_out) = (13.0_f64, 9.0_f64, 4.8_f64);
        let (cx, cy, r_in) = (15.4_f64, 7.8_f64, 4.4_f64);
        for dy in -5..=5 {
            for dx in -5..=5 {
                let (x, y) = (mx + f64::from(dx), my + f64::from(dy));
                let out_d2 = (x - mx).mul_add(x - mx, (y - my) * (y - my));
                let in_d2 = (x - cx).mul_add(x - cx, (y - cy) * (y - cy));
                if out_d2 <= r_out * r_out && in_d2 >= r_in * r_in {
                    scene.dot(x, y, moon, 0.35);
                }
            }
        }
    }

    /// Four small flapping braille bats crossing the night sky (`spooky` skin).
    fn bats(self, scene: &mut Scene, t: f64) {
        let bat = if self.light {
            SPOOKY_BAT_LIGHT
        } else {
            SPOOKY_BAT_DARK
        };
        let mut random = SplitMix(31);
        for _ in 0..4 {
            let x0 = random.uniform(0.0, 80.0);
            let y0 = random.uniform(5.0, 22.0);
            let speed = random.uniform(4.5, 7.5);
            let phase = random.uniform(0.0, 6.3);
            let x = (x0 - t * speed).rem_euclid(80.0);
            let y = y0 + (t * 1.4 + phase).sin() * 1.4;
            let wing = if (t * 8.0 + phase).sin() >= 0.0 {
                -1.0
            } else {
                1.0
            };
            scene.dot(x, y, bat, 0.36);
            scene.dot(x - 1.0, y + wing * 0.5, bat, 0.36);
            scene.dot(x - 2.0, y + wing, bat, 0.36);
            scene.dot(x + 1.0, y + wing * 0.5, bat, 0.36);
            scene.dot(x + 2.0, y + wing, bat, 0.36);
        }
    }

    /// Driving slanted braille rain streaks (`storm` skin).
    fn rain(self, scene: &mut Scene, t: f64) {
        let rain = if self.light {
            STORM_RAIN_LIGHT
        } else {
            STORM_RAIN_DARK
        };
        let mut random = SplitMix(99);
        for _ in 0..36 {
            let x0 = random.uniform(0.0, 80.0);
            let y0 = random.uniform(0.0, 44.0);
            let speed = random.uniform(16.0, 24.0);
            let bright = random.uniform(0.4, 0.9);
            let y = (y0 + t * speed).rem_euclid(44.0);
            let x = (x0 - t * speed * 0.35).rem_euclid(80.0);
            let colour = self.fade(rain, bright);
            scene.dot(x, y, colour, 0.14);
            scene.dot(
                (x - 1.0).rem_euclid(80.0),
                (y + 2.0).rem_euclid(44.0),
                colour,
                0.14,
            );
        }
    }

    /// Brief jagged lightning bolt every 4 seconds (`storm` skin).
    fn lightning(self, scene: &mut Scene, t: f64) {
        let cycle = t.rem_euclid(4.0);
        if !(1.6..1.88).contains(&cycle) {
            return;
        }
        let bolt = if self.light {
            STORM_BOLT_LIGHT
        } else {
            STORM_BOLT_DARK
        };
        let right_side = floor(t / 4.0).unwrap_or(0).rem_euclid(2) == 1;
        let x0 = if right_side { 64.0 } else { 14.0 };
        let pts = [
            (x0, 1.0),
            (x0 - 3.0, 10.0),
            (x0 + 1.0, 12.0),
            (x0 - 4.0, 24.0),
            (x0, 26.0),
            (x0 - 3.0, 36.0),
        ];
        for &[from, to] in pts.array_windows() {
            scene.line(from, to, (bolt, self.fade(bolt, 0.75)), 0.45);
        }
    }

    /// Gentle fluttering cherry-blossom petals (`sakura` skin).
    fn petals(self, scene: &mut Scene, t: f64) {
        let (light_pink, deep_pink) = if self.light {
            SAKURA_PETALS_LIGHT
        } else {
            SAKURA_PETALS_DARK
        };
        let mut random = SplitMix(42);
        for i in 0..24 {
            let x0 = random.uniform(0.0, 80.0);
            let y0 = random.uniform(0.0, 44.0);
            let vx = random.uniform(2.2, 3.8);
            let vy = random.uniform(1.6, 3.0);
            let phase = random.uniform(0.0, 6.3);
            let bright = random.uniform(0.55, 1.0);
            let x = (x0 + t * vx + (t * 1.1 + phase).sin() * 2.0).rem_euclid(80.0);
            let y = (y0 + t * vy + (t * 1.7 + phase).cos() * 0.9).rem_euclid(44.0);
            let petal = if i % 2 == 0 { light_pink } else { deep_pink };
            let colour = self.fade(petal, bright);
            scene.dot(x, y, colour, 0.16);
            scene.dot((x + 1.0).rem_euclid(80.0), y, colour, 0.16);
        }
    }

    /// Sparse braille atmosphere across the entire empty message pane (`width`
    /// × `height` cells) for non-default skins. Drawn behind the lighthouse,
    /// wordmark and key hints so the whole idle pane feels alive.
    pub fn ambient_sky(self, width: u16, height: u16, t: f64) -> Option<Picture> {
        if self.skin == ActiveSkin::Default || width < 12 || height < 6 {
            return None;
        }
        let mut scene = Scene::new(width, height);
        let dw = f64::from(width) * 2.0;
        let dh = f64::from(height) * 4.0;
        let area = usize::from(width) * usize::from(height);
        match self.skin {
            ActiveSkin::Default => return None,
            ActiveSkin::Festive => self.ambient_snow(&mut scene, dw, dh, area, t),
            ActiveSkin::Spooky => self.ambient_spooky(&mut scene, dw, dh, area, t),
            ActiveSkin::Storm => self.ambient_rain(&mut scene, dw, dh, area, t),
            ActiveSkin::Sakura => self.ambient_petals(&mut scene, dw, dh, area, t),
        }
        Some(scene.picture(|c| self.draw(c)))
    }

    fn ambient_snow(self, scene: &mut Scene, dw: f64, dh: f64, area: usize, t: f64) {
        let snow = if self.light {
            FESTIVE_SNOW_LIGHT
        } else {
            FESTIVE_SNOW_DARK
        };
        let count = (area / 32).clamp(20, 96);
        let mut random = SplitMix(1225);
        for _ in 0..count {
            let x0 = random.uniform(0.0, dw);
            let y0 = random.uniform(0.0, dh);
            let speed = random.uniform(2.0, 4.4);
            let phase = random.uniform(0.0, 6.3);
            let bright = random.uniform(0.25, 0.72);
            let x = (x0 + (t * 0.8 + phase).sin() * 2.8).rem_euclid(dw);
            let y = (y0 + t * speed).rem_euclid(dh);
            scene.dot(x, y, self.fade(snow, bright), 0.1);
        }
    }

    fn ambient_spooky(self, scene: &mut Scene, dw: f64, dh: f64, area: usize, t: f64) {
        let mut random = SplitMix(1031);
        let stars = (area / 55).clamp(16, 56);
        let star_colour = if self.light {
            SPOOKY_BAT_LIGHT
        } else {
            (185, 165, 225)
        };
        for _ in 0..stars {
            let x = random.uniform(0.0, dw);
            let y = random.uniform(0.0, dh);
            let phase = random.uniform(0.0, 6.3);
            let speed = random.uniform(0.8, 2.2);
            let k = 0.15 + 0.45 * (0.5 + 0.5 * (t * speed + phase).sin());
            scene.dot(x, y, self.fade(star_colour, k), 0.08);
        }
        // Spectral wisps drifting slowly upward across the pane.
        let wisps = (area / 140).clamp(8, 24);
        let eerie = self.colours().lamp;
        for i in 0..wisps {
            let x0 = random.uniform(0.0, dw);
            let y0 = random.uniform(0.0, dh);
            let speed = random.uniform(1.4, 2.8);
            let phase = random.uniform(0.0, 6.3);
            let base = if i % 3 == 0 { SPOOKY_WINDOW } else { eerie };
            let k = 0.3 + 0.45 * (0.5 + 0.5 * (t * 2.4 + phase).sin());
            let x = (x0 + (t * 0.7 + phase).sin() * 2.2).rem_euclid(dw);
            let y = (y0 - t * speed).rem_euclid(dh);
            scene.dot(x, y, self.fade(base, k), 0.15);
        }
        // Distant flapping bats gliding across the wide pane.
        let bat = if self.light {
            SPOOKY_BAT_LIGHT
        } else {
            SPOOKY_BAT_DARK
        };
        for _ in 0..3 {
            let x0 = random.uniform(0.0, dw);
            let y0 = random.uniform(4.0, (dh * 0.6).max(8.0));
            let speed = random.uniform(4.0, 7.0);
            let phase = random.uniform(0.0, 6.3);
            let x = (x0 - t * speed).rem_euclid(dw);
            let y = y0 + (t * 1.2 + phase).sin() * 1.6;
            let wing = if (t * 7.5 + phase).sin() >= 0.0 {
                -1.0
            } else {
                1.0
            };
            let colour = self.fade(bat, 0.7);
            scene.dot(x, y, colour, 0.2);
            scene.dot((x - 1.5).rem_euclid(dw), y + wing, colour, 0.2);
            scene.dot((x + 1.5).rem_euclid(dw), y + wing, colour, 0.2);
        }
    }

    fn ambient_rain(self, scene: &mut Scene, dw: f64, dh: f64, area: usize, t: f64) {
        let rain = if self.light {
            STORM_RAIN_LIGHT
        } else {
            STORM_RAIN_DARK
        };
        let count = (area / 36).clamp(24, 88);
        let mut random = SplitMix(777);
        for _ in 0..count {
            let x0 = random.uniform(0.0, dw);
            let y0 = random.uniform(0.0, dh);
            let speed = random.uniform(15.0, 23.0);
            let bright = random.uniform(0.22, 0.55);
            let y = (y0 + t * speed).rem_euclid(dh);
            let x = (x0 - t * speed * 0.35).rem_euclid(dw);
            let colour = self.fade(rain, bright);
            scene.dot(x, y, colour, 0.1);
            scene.dot(
                (x - 1.0).rem_euclid(dw),
                (y + 2.0).rem_euclid(dh),
                colour,
                0.1,
            );
        }
    }

    fn ambient_petals(self, scene: &mut Scene, dw: f64, dh: f64, area: usize, t: f64) {
        let (light_pink, deep_pink) = if self.light {
            SAKURA_PETALS_LIGHT
        } else {
            SAKURA_PETALS_DARK
        };
        let count = (area / 40).clamp(18, 76);
        let mut random = SplitMix(404);
        for i in 0..count {
            let x0 = random.uniform(0.0, dw);
            let y0 = random.uniform(0.0, dh);
            let vx = random.uniform(2.0, 3.6);
            let vy = random.uniform(1.4, 2.8);
            let phase = random.uniform(0.0, 6.3);
            let bright = random.uniform(0.32, 0.78);
            let x = (x0 + t * vx + (t * 1.0 + phase).sin() * 2.2).rem_euclid(dw);
            let y = (y0 + t * vy + (t * 1.5 + phase).cos() * 1.0).rem_euclid(dh);
            let petal = if i % 2 == 0 { light_pink } else { deep_pink };
            let colour = self.fade(petal, bright);
            scene.dot(x, y, colour, 0.12);
            scene.dot((x + 1.0).rem_euclid(dw), y, colour, 0.12);
        }
    }

    /// "faro" in the block font at `scale`, in the logo's gradient.
    pub fn wordmark(self, scale: u16) -> Picture {
        let (width, height) = wordmark_size(scale);
        let stops = &self.colours().word;
        let mut scene = Scene::new(width, height);
        let pixel_height = f64::from(GLYPH_HEIGHT * scale);
        let last = f64::from(width.saturating_sub(1).max(1));
        let mut left = 0;
        for glyph in &FONT {
            for (gy, row) in (0..).zip(glyph) {
                for (gx, _) in (0..).zip(row.chars()).filter(|(_, c)| *c == '#') {
                    for sx in 0..scale {
                        for sy in 0..scale {
                            let x = f64::from(left + gx * scale + sx);
                            let y = f64::from(gy * scale + sy);
                            let colour = gradient(stops, x / last);
                            scene.pixel(x, y, dim(colour, 1.0 - 0.3 * y / pixel_height));
                        }
                    }
                }
            }
            left += GLYPH_WIDTH * scale + scale;
        }
        scene.picture(|c| self.draw(c))
    }
}

/// The striped tower, wider towards the bottom and shaded on the right.
fn tower(scene: &mut Scene, cx: f64, stripe_a: Rgb, stripe_b: Rgb) {
    for y in 8..23 {
        let half = 2.0 + f64::from(y - 8) * 2.2 / 14.0;
        let stripe = if ((y - 8) / 3) % 2 == 0 {
            stripe_a
        } else {
            stripe_b
        };
        let (Some(from), Some(to)) = (round(cx - half), round(cx + half)) else {
            continue;
        };
        for x in from..=to {
            let shade = 1.0 - 0.35 * ((f64::from(x) - cx) / half.max(1.0)).max(0.0);
            scene.pixel(f64::from(x), f64::from(y), dim(stripe, shade));
        }
    }
}

/// What each row of the small lighthouse is drawn with.
#[derive(Debug, Clone, Copy)]
enum Part {
    Red,
    White,
    Lamp,
    Stone,
}

/// The small lighthouse: every cell one colour (no cell needs two, so the
/// terminal's default colours work too).
const SMALL: [(&str, Part); SMALL_HEIGHT as usize] = [
    ("   ▄█▄   ", Part::Red),
    ("   ███   ", Part::Lamp),
    ("  ▀▀▀▀▀  ", Part::Stone),
    ("   ███   ", Part::Red),
    ("   ███   ", Part::White),
    ("  █████  ", Part::Red),
    ("  █████  ", Part::White),
    ("▄▄▄▄▄▄▄▄▄", Part::Stone),
];

/// The small lighthouse in `theme`'s colours: red and white are its error
/// and text colours, the lamp its warning colour, stone its border colour.
pub fn small(theme: &Theme) -> Picture {
    small_skinned(theme, ActiveSkin::Default)
}

/// The small lighthouse tinted for `skin` using only `theme`'s semantic roles.
pub fn small_skinned(theme: &Theme, skin: ActiveSkin) -> Picture {
    let mut cells = Vec::with_capacity(usize::from(SMALL_WIDTH * SMALL_HEIGHT));
    for (row, part) in SMALL {
        let fg = match (skin, part) {
            (ActiveSkin::Default | ActiveSkin::Festive, Part::Red) => theme.error,
            (
                ActiveSkin::Default | ActiveSkin::Festive | ActiveSkin::Storm | ActiveSkin::Sakura,
                Part::White,
            ) => theme.text,
            (ActiveSkin::Default | ActiveSkin::Festive, Part::Lamp) => theme.warning,
            (
                ActiveSkin::Default | ActiveSkin::Spooky | ActiveSkin::Storm | ActiveSkin::Sakura,
                Part::Stone,
            ) => theme.border,
            (ActiveSkin::Festive, Part::Stone) | (ActiveSkin::Spooky, Part::Lamp) => theme.success,
            (ActiveSkin::Spooky | ActiveSkin::Storm, Part::Red) => theme.secondary,
            (ActiveSkin::Spooky, Part::White) => theme.text_muted,
            (ActiveSkin::Storm | ActiveSkin::Sakura, Part::Lamp) => theme.accent,
            (ActiveSkin::Sakura, Part::Red) => theme.primary,
        };
        cells.extend(row.chars().map(|symbol| {
            (symbol != ' ').then_some(Glyph {
                symbol,
                fg,
                bg: None,
            })
        }));
    }
    Picture {
        width: SMALL_WIDTH,
        height: SMALL_HEIGHT,
        cells,
    }
}

/// Half-block pixels over braille dots (the prototype's `Scene`).
struct Scene {
    width: i32,
    height: i32,
    /// `width` × `2 * height`.
    pixels: Vec<Option<Rgb>>,
    /// `2 * width` × `4 * height`, each with a priority: where dots of two
    /// colours share a cell, the higher one's colour is used.
    dots: Vec<Option<(Rgb, f64)>>,
}

impl Scene {
    fn new(width: u16, height: u16) -> Self {
        let cells = usize::from(width) * usize::from(height);
        Self {
            width: i32::from(width),
            height: i32::from(height),
            pixels: vec![None; cells * 2],
            dots: vec![None; cells * 8],
        }
    }

    fn pixel(&mut self, x: f64, y: f64, colour: Rgb) {
        if let Some(pixel) =
            index(x, y, self.width, 2 * self.height).and_then(|i| self.pixels.get_mut(i))
        {
            *pixel = Some(colour);
        }
    }

    fn dot(&mut self, x: f64, y: f64, colour: Rgb, priority: f64) {
        if let Some(dot) =
            index(x, y, 2 * self.width, 4 * self.height).and_then(|i| self.dots.get_mut(i))
            && dot.is_none_or(|(_, old)| priority >= old)
        {
            *dot = Some((colour, priority));
        }
    }

    /// A line of dots from `from` to `to`, its colour going from the first
    /// of `colours` to the second.
    fn line(&mut self, from: (f64, f64), to: (f64, f64), colours: (Rgb, Rgb), priority: f64) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let steps = floor(dx.abs().max(dy.abs())).unwrap_or(0) + 1;
        for k in 0..=steps {
            let t = f64::from(k) / f64::from(steps);
            let colour = lerp(colours.0, colours.1, t);
            self.dot(from.0 + dx * t, from.1 + dy * t, colour, priority);
        }
    }

    /// Rows of dots rolling along a sine, `base` dots from the top.
    fn waves(
        &mut self,
        t: f64,
        base: f64,
        colours: &[Rgb],
        amplitude: f64,
        frequency: f64,
        speed: f64,
    ) {
        let step = 3.0;
        for (j, colour) in (0..).zip(colours) {
            let j = f64::from(j);
            for x in 0..2 * self.width {
                let x = f64::from(x);
                let phase = x * frequency + t * speed * (1.0 + 0.3 * j) + j * 1.7;
                self.dot(x, base + j * step + amplitude * phase.sin(), *colour, 0.5);
            }
        }
    }

    /// The cells: two pixels make `█` (same colour) or `▀` (fg on top, bg
    /// below), one makes `▀` or `▄` over the pane's background; cells
    /// without pixels show their dots in braille.
    fn picture(&self, draw: impl Fn(Rgb) -> Color) -> Picture {
        let mut cells = Vec::with_capacity(self.pixels.len() / 2);
        for cy in 0..self.height {
            for cx in 0..self.width {
                cells.push(self.cell(cx, cy, &draw));
            }
        }
        Picture {
            width: u16::try_from(self.width).unwrap_or(0),
            height: u16::try_from(self.height).unwrap_or(0),
            cells,
        }
    }

    fn cell(&self, cx: i32, cy: i32, draw: &impl Fn(Rgb) -> Color) -> Option<Glyph> {
        let pixel = |y: i32| {
            index(f64::from(cx), f64::from(y), self.width, 2 * self.height)
                .and_then(|i| self.pixels.get(i).copied().flatten())
                .map(draw)
        };
        let glyph = |symbol, fg, bg| Some(Glyph { symbol, fg, bg });
        match (pixel(2 * cy), pixel(2 * cy + 1)) {
            (Some(top), Some(bottom)) if top == bottom => glyph('█', top, None),
            (Some(top), Some(bottom)) => glyph('▀', top, Some(bottom)),
            (Some(top), None) => glyph('▀', top, None),
            (None, Some(bottom)) => glyph('▄', bottom, None),
            (None, None) => self.braille(cx, cy).map(|(symbol, colour)| Glyph {
                symbol,
                fg: draw(colour),
                bg: None,
            }),
        }
    }

    /// The cell's dots as a braille character, in the colour of the one
    /// with the highest priority.
    fn braille(&self, cx: i32, cy: i32) -> Option<(char, Rgb)> {
        let mut code = 0u32;
        let mut best: Option<(Rgb, f64)> = None;
        for (dy, bits) in (0..).zip(BRAILLE) {
            for (dx, bit) in (0..).zip(bits) {
                let (x, y) = (f64::from(2 * cx + dx), f64::from(4 * cy + dy));
                let Some((colour, priority)) = index(x, y, 2 * self.width, 4 * self.height)
                    .and_then(|i| self.dots.get(i).copied().flatten())
                else {
                    continue;
                };
                code |= u32::from(bit);
                if best.is_none_or(|(_, top)| priority > top) {
                    best = Some((colour, priority));
                }
            }
        }
        let (colour, _) = best?;
        Some((char::from_u32(0x2800 + code)?, colour))
    }
}

/// The position in a `width` × `height` grid nearest to (`x`, `y`).
fn index(x: f64, y: f64, width: i32, height: i32) -> Option<usize> {
    let (x, y) = (round(x)?, round(y)?);
    ((0..width).contains(&x) && (0..height).contains(&y))
        .then(|| usize::try_from(y * width + x).ok())
        .flatten()
}

/// `value` rounded, if it's a sensible coordinate.
fn round(value: f64) -> Option<i32> {
    to_int(value.round())
}

/// `value` rounded down, if it's a sensible coordinate.
fn floor(value: f64) -> Option<i32> {
    to_int(value.floor())
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a whole number, range-checked first"
)]
fn to_int(whole: f64) -> Option<i32> {
    (whole.is_finite() && whole.abs() < 1e6).then_some(whole as i32)
}

/// A colour channel from a computed value.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0–255 first; the fraction is dropped as in the prototype"
)]
fn channel(value: f64) -> u8 {
    value.clamp(0.0, 255.0) as u8
}

/// `t` of the way from `a` to `b`.
fn lerp(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let mix = |a: u8, b: u8| channel(f64::from(a) + (f64::from(b) - f64::from(a)) * t);
    (mix(a.0, b.0), mix(a.1, b.1), mix(a.2, b.2))
}

/// `colour` darkened to `k` of its brightness (shading).
fn dim(colour: Rgb, k: f64) -> Rgb {
    lerp((0, 0, 0), colour, k)
}

/// The colour `t` of the way along `stops`.
fn gradient(stops: &[Rgb], t: f64) -> Rgb {
    let segments = stops.len().saturating_sub(1).max(1);
    let position = t.clamp(0.0, 1.0) * f64::from(u32::try_from(segments).unwrap_or(1));
    let i = floor(position)
        .and_then(|i| usize::try_from(i).ok())
        .unwrap_or(0)
        .min(segments - 1);
    let from = stops.get(i).copied().unwrap_or_default();
    let to = stops.get(i + 1).copied().unwrap_or(from);
    lerp(
        from,
        to,
        position - f64::from(u32::try_from(i).unwrap_or(0)),
    )
}

/// `colour` as red, green and blue, where it has fixed values.
fn rgb(colour: Color) -> Option<Rgb> {
    if let Color::Rgb(r, g, b) = colour {
        Some((r, g, b))
    } else if let Color::Indexed(index) = colour {
        indexed_rgb(index)
    } else {
        None
    }
}

/// A small deterministic random source (`SplitMix64`) for the stars: the
/// same sky every frame and every run.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Between `low` and `high`.
    fn uniform(&mut self, low: f64, high: f64) -> f64 {
        // The top 32 bits, as a fraction of 2^32.
        let fraction = f64::from(u32::try_from(self.next() >> 32).unwrap_or(0)) / 4_294_967_296.0;
        low + (high - low) * fraction
    }
}
