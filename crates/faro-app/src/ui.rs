//! Views (DESIGN.md §7.1): pure functions from `State` to a frame. No I/O here.

use faro_core::config::{ActiveSkin, SIDEBAR_WIDTH_MAX};
use jiff::tz::TimeZone;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::widgets::Block;

use crate::app::state::{Focus, Geometry, State};
use crate::theme::Theme;

mod bubbles;
mod conversation;
mod emoji;
mod footer;
mod info;
pub mod lock;
pub mod logo;
mod messages;
mod palette;
mod popup;
pub mod shortcodes;
mod sidebar;
pub(crate) mod skin;
#[cfg(test)]
mod tests;
pub mod text;

/// Everything rendering needs besides the state.
pub struct View<'a> {
    pub theme: &'a Theme,
    /// For message times and date separators.
    pub tz: &'a TimeZone,
    /// For "Today"/"Yesterday".
    pub now: jiff::Timestamp,
    /// Seconds into the logo's animation (D61); `None` draws it still.
    pub logo_time: Option<f64>,
    /// Inline image protocol and cache of decoded slices (D78).
    pub images: &'a dyn crate::app::image_cache::ImageCache,
}

impl View<'_> {
    /// `now` as a domain timestamp (for mute ends).
    pub fn now_timestamp(&self) -> faro_core::domain::Timestamp {
        faro_core::domain::Timestamp::from_millis(
            u64::try_from(self.now.as_millisecond()).unwrap_or(0),
        )
    }
}

const RIGHT_WIDTH: u16 = 28;
/// The chat keeps at least this many columns beside the sidebars (D156).
const CENTER_MIN: u16 = 40;
/// Below these terminal widths the sidebars hide themselves (DESIGN.md §7.1).
const LEFT_MIN_TERMINAL: u16 = 70;
const RIGHT_MIN_TERMINAL: u16 = 110;

/// Draw everything and report where things ended up (for mouse hits, page
/// sizes and the normalised scroll position; see `Geometry`).
pub fn render(frame: &mut Frame<'_>, state: &State, view: &View<'_>) -> Geometry {
    emoji::set_mode(state.env.emoji.mode);
    let active_skin = state.active_skin(view.now, view.tz);
    let skinned_theme;
    let view = if active_skin == ActiveSkin::Default {
        view
    } else {
        skinned_theme = view.theme.clone().with_skin(active_skin, state.colors());
        &View {
            theme: &skinned_theme,
            ..*view
        }
    };
    let mut geometry = Geometry::default();
    let area = frame.area();
    frame.render_widget(Block::new().style(view.theme.base()), area);
    if let Some(screen) = &state.lock.screen {
        lock::render(frame, area, screen, state, view);
        emoji::finish(frame.buffer_mut());
        return geometry;
    }
    let [main, footer] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
    let panes = Panes::split(main, state);
    geometry.sidebar_border = panes.left;
    geometry.sidebar_max = panes.left_max;
    let sidebar_pics = panes
        .left
        .and_then(|left| sidebar::render(frame, left, state, view, &mut geometry));
    let (chat_images, input_popups) =
        conversation::render(frame, panes.center, state, view, &mut geometry);
    if let Some(right) = panes.right {
        info::render(frame, right, state, view);
    }
    footer::render(frame, footer, state, view, &geometry);
    let (popup_rect, viewer_image) = popup::render(frame, state, view, &mut geometry);
    let palette_rect = palette::render(frame, state, view, &mut geometry);

    let mut base_occluders = input_popups;
    base_occluders.extend(popup_rect);
    base_occluders.extend(palette_rect);
    if let Some(pics) = &sidebar_pics {
        sidebar::draw_pictures(frame, state, view, &mut geometry, pics, &base_occluders);
    }
    for image in &chat_images {
        draw_deferred_image(frame, state, view, image, &base_occluders);
    }
    if let Some(image) = &viewer_image {
        let popup_occluders: Vec<Rect> = palette_rect.into_iter().collect();
        draw_deferred_image(frame, state, view, image, &popup_occluders);
    }

    emoji::finish(frame.buffer_mut());
    geometry
}

/// A decoded inline image ready to composite after floating overlays have drawn
/// so it can clip around any higher-Z rectangles.
pub(super) struct DeferredImage {
    pub clip_area: Rect,
    pub x: u16,
    pub y: i16,
    pub key: crate::app::image_cache::ImageKey,
}

/// Prepare an inline image box inside `clip_area` at `(x, y)` relative to
/// `clip_area`, drawing its panel placeholder immediately (before overlays) and
/// recording missing cache keys in `geometry.images_wanted` (D78). Returns a
/// [`DeferredImage`] when the image is decoded and ready to composite after
/// overlays.
#[expect(
    clippy::too_many_arguments,
    reason = "preparing an image box needs the frame, view, geometry, clip rect and box coordinates"
)]
pub(super) fn prepare_image_box(
    frame: &mut Frame<'_>,
    view: &View<'_>,
    geometry: &mut Geometry,
    clip_area: Rect,
    x: u16,
    y: i16,
    width: u16,
    height: u16,
    path: Option<&std::path::Path>,
) -> Option<DeferredImage> {
    use crate::app::image_cache::{CachedImage, ImageKey, visible_rect};

    let vis = visible_rect(x, y, width, height, clip_area)?;
    let protocol = view.images.active_protocol()?;
    let Some(path) = path else {
        draw_image_placeholder(frame, vis, "downloading…", view);
        return None;
    };
    let key = ImageKey {
        path: path.to_owned(),
        width,
        height,
        protocol,
        shape: crate::app::image_cache::ImageShape::Whole,
    };
    match view.images.get(&key) {
        Some(CachedImage::Ready(_)) => {
            draw_image_placeholder(frame, vis, "", view);
            Some(DeferredImage {
                clip_area,
                x,
                y,
                key,
            })
        }
        Some(CachedImage::Failed) => {
            draw_image_placeholder(frame, vis, "image unavailable", view);
            None
        }
        None => {
            if !geometry.images_wanted.contains(&key) {
                geometry.images_wanted.push(key);
            }
            draw_image_placeholder(frame, vis, "loading image…", view);
            None
        }
    }
}

fn draw_deferred_image(
    frame: &mut Frame<'_>,
    state: &State,
    view: &View<'_>,
    deferred: &DeferredImage,
    occluders: &[Rect],
) {
    use crate::app::image_cache::CachedImage;

    if let Some(CachedImage::Ready(sliced)) = view.images.get(&deferred.key) {
        let x = i16::try_from(deferred.x).unwrap_or(i16::MAX);
        sliced.draw_occluded(
            x,
            deferred.y,
            deferred.clip_area,
            occluders,
            frame.buffer_mut(),
            state.colors(),
        );
    }
}

fn draw_image_placeholder(frame: &mut Frame<'_>, vis: Rect, label: &str, view: &View<'_>) {
    use ratatui::text::{Line, Span};
    use text::{truncate, width};

    let buf = frame.buffer_mut();
    let panel = view.theme.panel();
    for py in vis.top()..vis.bottom() {
        for px in vis.left()..vis.right() {
            if let Some(cell) = buf.cell_mut((px, py)) {
                cell.set_symbol(" ").set_style(panel);
            }
        }
    }
    if !label.is_empty() && vis.height > 0 && vis.width >= 4 {
        let mid_y = vis.y + vis.height / 2;
        let text = truncate(label, usize::from(vis.width.saturating_sub(2)));
        let text_w = u16::try_from(width(&text)).unwrap_or(0);
        let text_x = vis.x + vis.width.saturating_sub(text_w) / 2;
        let line = Line::from(Span::styled(
            text.into_owned(),
            panel.patch(view.theme.muted()),
        ));
        buf.set_line(
            text_x,
            mid_y,
            &line,
            vis.width.saturating_sub(text_x - vis.x),
        );
    }
}

/// `emoji::finish` for tests outside `ui` that build buffers by hand.
#[cfg(any(test, feature = "test-support"))]
pub fn finish_for_tests(buffer: &mut ratatui::buffer::Buffer) {
    emoji::finish(buffer);
}

/// Whether `pane` has focus. Sidebar focus falls back to the input while the
/// sidebar is hidden (the reducer catches up after the frame). Call after the
/// sidebar has been drawn.
fn focused(state: &State, geometry: &Geometry, pane: Focus) -> bool {
    let focus = match state.focus {
        Focus::Conversations if geometry.sidebar.is_none() => Focus::Input,
        Focus::Conversations | Focus::Messages | Focus::Input => state.focus,
    };
    focus == pane
}

struct Panes {
    left: Option<Rect>,
    /// The widest the left sidebar can be here (D156).
    left_max: u16,
    center: Rect,
    right: Option<Rect>,
}

impl Panes {
    fn split(area: Rect, state: &State) -> Self {
        let left = state.panels.left && area.width >= LEFT_MIN_TERMINAL;
        let right = state.panels.right && area.width >= RIGHT_MIN_TERMINAL;
        let right_width = if right { RIGHT_WIDTH } else { 0 };
        // The chosen width, unless the chat would get too narrow (D156).
        let left_max = area
            .width
            .saturating_sub(CENTER_MIN + right_width)
            .min(SIDEBAR_WIDTH_MAX);
        let left_width = state.sidebar_width().min(left_max);
        let [l, center, r] = Layout::horizontal([
            Constraint::Length(if left { left_width } else { 0 }),
            Constraint::Fill(1),
            Constraint::Length(right_width),
        ])
        .areas(area);
        Self {
            left: left.then_some(l),
            left_max,
            center,
            right: right.then_some(r),
        }
    }
}
