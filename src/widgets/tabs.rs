//! Page-level `Tabs` (underline & pill variants) and closable `DocumentTabs`.
use super::{
    caption_size, copy_size,
    icon::{IconName, square, symbol},
    label, usual_size,
};
use crate::{
    AccessAction, AccessRole, Animated, Canvas, Color, ComboBox, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayerStack, LayoutNode, MouseButton, Point, Rect,
    ScrollPhase, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font,
    overlay::popup_area,
    scene::ImageData,
    widget::{keyboard_action, pointer_action},
};

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
};

pub(super) fn navigate(
    key: Key,
    index: usize,
    count: usize,
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    let (first, step) = match key {
        Key::Home => (0, 1),
        Key::End => (count.checked_sub(1)?, count - 1),
        Key::ArrowRight => (index + 1, 1),
        Key::ArrowLeft if count > 0 => (index + count - 1, count - 1),
        _ => return None,
    };
    (0..count)
        .map(|i| (first + i * step) % count)
        .find(|&i| enabled(i))
}

pub(super) fn row_slot(r: Rect, index: usize, count: usize, gap: f32) -> Rect {
    if index >= count {
        return Rect::ZERO;
    }
    let pitch = (r.width + gap) / count as f32;
    Rect::new(r.x + index as f32 * pitch, r.y, pitch - gap, r.height)
}

// Interpolate in slots so resizing a strip never invalidates its destination.
pub(super) fn slide_at(index: usize) -> Animated<f32> {
    Animated::new(
        index as f32,
        crate::Pace::Normal,
        crate::Easing::EaseInOutCubic,
    )
}

pub(super) fn indicator_slot(
    mut target: Rect,
    gap: f32,
    slide: &Animated<f32>,
    index: usize,
    ctx: &UiContext<'_>,
) -> Rect {
    // Use the destination row's pitch, including a partially filled last row.
    let offset = super::button::sample(slide, index as f32, ctx.theme) - index as f32;
    target.x += (target.width + gap) * offset;
    target
}

pub(super) fn paint_track(c: &mut Canvas<'_>, r: Rect, radius: CornerRadii, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    c.fill_rounded_rect(r, radius, t.palette.surface_sunken);
    c.stroke_rounded_rect(r, radius, t.border_width(), t.palette.border);
}

// On a pale track the white selection needs a visible edge, even at rest.
pub(super) fn paint_thumb(c: &mut Canvas<'_>, rect: Rect, radii: CornerRadii, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    c.fill_rounded_rect(rect, radii, t.palette.surface_control);
    if t.mode == crate::ThemeMode::Light {
        c.stroke_rounded_rect(rect, radii, t.border_width(), t.palette.muted);
    }
}

pub(super) fn animate_slide(
    slide: &mut Animated<f32>,
    index: usize,
    event: &Event,
    ctx: &UiContext<'_>,
    response: EventResponse,
) -> EventResponse {
    let instant = matches!(event, Event::FocusLost)
        || response.handled && matches!(event, Event::KeyDown { .. });
    response.merge(super::button::animate(
        slide,
        index as f32,
        event,
        ctx,
        instant,
    ))
}

pub(super) fn target(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.control_heights.touch
    } else {
        ctx.theme.control_heights.xs
    }
}

pub(super) struct Caption<'a> {
    pub text: &'a str,
    pub icon: Option<IconName>,
    pub badge: Option<&'a str>,
}
impl Caption<'_> {
    fn metrics(&self, ctx: &UiContext<'_>) -> (f32, f32, f32) {
        let s = ctx.theme.spacing;
        let icon = self.icon.map_or(0., |_| s.s4 + s.s1);
        let text = font::measure_text(self.text, copy_size(ctx), FontWeight::Medium).width;
        let badge = self.badge.map_or(0., |b| {
            font::measure_text(b, ctx.theme.type_scale.label, FontWeight::Medium).width + s.s3
        });
        (icon, text, badge)
    }
    pub fn width(&self, ctx: &UiContext<'_>) -> f32 {
        let (icon, text, badge) = self.metrics(ctx);
        icon + text + badge + 2. * ctx.theme.spacing.s3
    }
    /// The width in which the words are whole: at the smallest size they get, and at their own.
    pub fn whole(&self, ctx: &UiContext<'_>) -> [f32; 2] {
        let (icon, text, badge) = self.metrics(ctx);
        let least = Self::least(ctx);
        let small = font::measure_text(self.text, least, FontWeight::Medium).width;
        [small, text].map(|text| (icon + text + badge).ceil() + 2. * ctx.theme.spacing.s1)
    }
    /// The smallest size the words get: that of a label, and of larger text the usual one.
    fn least(ctx: &UiContext<'_>) -> f32 {
        let full = copy_size(ctx);
        let label = ctx.theme.type_scale.label.min(full);
        usual_size(full, ctx.theme).map_or(label, |usual| usual.min(label))
    }
    /// The size of the words in `r`. Words that are too wide for it get smaller.
    fn size(&self, r: Rect, ctx: &UiContext<'_>) -> f32 {
        let (icon, text, badge) = self.metrics(ctx);
        let r = r.inset(Insets::symmetric(ctx.theme.spacing.s1, 0.));
        let room = (r.width - icon - badge).max(0.);
        let full = copy_size(ctx);
        let least = Self::least(ctx);
        let mut size = (full * (room / text.max(1.)).min(1.)).max(least);
        // Letters do not get narrower as evenly as their size, least of all in a browser.
        while size > least && font::measure_text(self.text, size, FontWeight::Medium).width > room {
            size = (size - 0.5).max(least);
        }
        size
    }
    /// The one size of the words of a row whose text is larger than usual, so that none looks less
    /// important than the one beside it.
    pub fn shared<'b>(
        parts: impl Iterator<Item = (Caption<'b>, Rect)>,
        ctx: &UiContext<'_>,
    ) -> Option<f32> {
        usual_size(copy_size(ctx), ctx.theme)?;
        parts.map(|(part, r)| part.size(r, ctx)).reduce(f32::min)
    }
    /// Draws the caption in `r`, in the size of its row when that has one.
    pub fn paint(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Color,
        row: Option<f32>,
        ctx: &UiContext<'_>,
    ) {
        let t = ctx.theme;
        let s = t.spacing;
        let (icon, text, badge) = self.metrics(ctx);
        let size = row.unwrap_or_else(|| self.size(r, ctx));
        let r = r.inset(Insets::symmetric(s.s1, 0.));
        let room = (r.width - icon - badge).max(0.);
        let text = match row {
            // Smaller words stand in the middle of their place too.
            Some(size) => font::measure_text(self.text, size, FontWeight::Medium)
                .width
                .ceil(),
            None => text,
        };
        let text = text.min(room);
        let x = r.x + 0.5 * (r.width - icon - text - badge).max(0.);
        c.push_clip(r);
        if let Some(name) = self.icon {
            symbol(
                c,
                square(Rect::new(x, r.y, s.s4, r.height), s.s4),
                name,
                ink,
                ctx,
            );
        }
        label(
            c,
            Rect::new(x + icon, r.y, text, r.height),
            self.text,
            size,
            ink,
            false,
        );
        if let Some(count) = self.badge {
            let h = s.s5.min(r.height);
            let pill = Rect::new(
                x + icon + text + s.s1,
                r.center().y - h * 0.5,
                badge - s.s1,
                h,
            );
            c.fill_rounded_rect(
                pill,
                CornerRadii::all(t.radii.pill).inner(s.s1),
                t.palette.press,
            );
            label(c, pill, count, t.type_scale.label, t.palette.text, true);
        }
        c.pop_clip();
    }
}

// Leave the hit target intact. Reserve the same space on every tab so
// captions, hover fills and close buttons stay still when the selection moves.
fn tab_body(slot: Rect, ctx: &UiContext<'_>) -> Rect {
    let t = ctx.theme;
    slot.inset(Insets {
        bottom: t.focus_width + t.spacing.s0_5,
        ..Insets::ZERO
    })
}
fn underline(c: &mut Canvas<'_>, slot: Rect, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    c.fill_rounded_rect(
        Rect::new(
            slot.x,
            slot.bottom() - t.focus_width,
            slot.width,
            t.focus_width,
        ),
        CornerRadii::all(t.radii.pill),
        t.palette.accent_ink,
    );
}

pub(super) fn focus(c: &mut Canvas<'_>, r: Rect, radii: CornerRadii, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, t.palette.focus);
}

pub(super) const FOCUS: EventResponse = EventResponse {
    request_focus: true,
    ..EventResponse::HANDLED_REPAINT
};

/// Presentation of the active page.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TabsVariant {
    /// Accent rule below the active label.
    #[default]
    Underline,
    /// A filled capsule on a sunken surface.
    Pill,
}

/// One page in a tab strip.
#[derive(Debug, Clone)]
pub struct TabItem {
    /// Stable page identifier.
    pub id: String,
    /// Visible page name.
    pub label: String,
    /// Optional leading symbol.
    pub icon: Option<IconName>,
    /// Optional count or short status.
    pub badge: Option<String>,
}
impl TabItem {
    /// Creates a plain page.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            badge: None,
        }
    }
    /// Adds a leading symbol.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Adds a small trailing badge.
    #[must_use]
    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }
    fn caption(&self) -> Caption<'_> {
        Caption {
            text: &self.label,
            icon: self.icon,
            badge: self.badge.as_deref(),
        }
    }
}

/// The tab rectangles stay in content coordinates. Scrolling moves their shared
/// origin so hits, paint and accessibility use the same extent between layouts.
#[derive(Debug, Default)]
struct Sideways {
    offset: f32,
    limit: f32,
    edge: f32,
    fades: Option<Fades>,
    focused: Option<usize>,
    had_focus: bool,
}

impl Sideways {
    fn paint_edges(&self, c: &mut Canvas<'_>, r: Rect) {
        let Some(f) = &self.fades else { return };
        for (distance, x, image) in [
            (self.offset, r.x, &f.left),
            (self.limit - self.offset, r.right() - self.edge, &f.right),
        ] {
            if distance > 0. {
                let area = Rect::new(x, r.y, self.edge, r.height);
                c.draw_shared_image(image, area, area, CornerRadii::ZERO, 1.);
            }
        }
    }
}

/// Mutually exclusive page navigation with immediate keyboard selection.
#[derive(Debug)]
pub struct Tabs {
    columns: usize,
    /// Every tab as wide as its words, in as many rows as they need.
    natural: bool,
    sideways: Option<Sideways>,
    /// Where the tabs stand, unless they are equal parts of the width.
    slots: Option<Vec<Rect>>,
    id: WidgetId,
    items: Vec<TabItem>,
    ids: Vec<WidgetId>,
    variant: TabsVariant,
    active: usize,
    slide: Animated<f32>,
    changed: bool,
    bounds: Rect,
    gap: f32,
    hover: Option<usize>,
    down: Option<usize>,
    label: Option<String>,
}
impl Tabs {
    /// Selects the first page when present.
    #[must_use]
    pub fn new(items: Vec<TabItem>) -> Self {
        Self {
            id: WidgetId::next(),
            columns: usize::MAX,
            natural: false,
            sideways: None,
            slots: None,
            ids: items.iter().map(|_| WidgetId::next()).collect(),
            items,
            variant: TabsVariant::default(),
            active: 0,
            slide: slide_at(0),
            changed: false,
            bounds: Rect::ZERO,
            gap: 0.,
            hover: None,
            down: None,
            label: None,
        }
    }
    /// Wrap underline tabs at a fixed number of columns on narrow screens.
    #[must_use]
    pub fn with_columns(mut self, columns: usize) -> Self {
        self.columns = columns.max(1);
        self
    }
    /// Makes every underline tab as wide as its words and lines them up from the left, on as
    /// many rows as they need. A page keeps its left edge, and few tabs do not drift apart.
    #[must_use]
    pub fn with_natural_widths(mut self) -> Self {
        self.natural = true;
        self
    }

    /// Keep all tabs in one row, sized to their labels. Swipe or scroll the
    /// strip without changing pages. Selecting or focusing a tab reveals it.
    /// Takes precedence over wrapping and column counts for either variant.
    #[must_use]
    pub fn with_sideways_scroll(mut self) -> Self {
        self.sideways = Some(Sideways::default());
        self
    }

    fn current(&self) -> usize {
        self.sideways
            .as_ref()
            .and_then(|s| s.focused)
            .unwrap_or(self.active)
    }

    fn reveal(&mut self, i: usize) {
        let r = self.tab_bounds(i);
        if let Some(state) = &mut self.sideways {
            let edge = state.edge.min((self.bounds.width - r.width).max(0.) * 0.5);
            // Open a distant destination with its neighbors in view. When
            // stepping from one tab to the next only move the missing part.
            let dx = if r.x >= self.bounds.right() || r.right() <= self.bounds.x {
                r.center().x - self.bounds.center().x
            } else {
                (r.x - self.bounds.x - edge).min(0.)
                    + (r.right() + edge - self.bounds.right()).max(0.)
            };
            state.offset = (state.offset + dx).clamp(0., state.limit);
        }
    }

    fn position_strip(&mut self, resized: bool, ctx: &UiContext<'_>) {
        let Some(state) = &mut self.sideways else {
            return;
        };
        let right = self
            .slots
            .as_ref()
            .and_then(|v| v.last())
            .map_or(self.bounds.x, Rect::right);
        let old_limit = state.limit;
        state.limit = (right - self.bounds.right()).max(0.);
        state.offset = state.offset.min(state.limit);
        state.edge = ctx.theme.spacing.s8.min(self.bounds.width * 0.25);
        let palette = &ctx.theme.palette;
        let bg = if self.variant == TabsVariant::Pill {
            palette.surface_sunken
        } else {
            palette.bg
        };
        if state.limit > 0. && state.fades.as_ref().is_none_or(|f| f.ink != bg) {
            state.fades = Fades::new(bg);
        }
        let focused = ctx.is_focused(self.id);
        // A pointer press also gives focus. Keep the pressed tab under the
        // finger until release, even after browsing away from the active tab.
        let entered = focused && !state.had_focus && self.down.is_none();
        state.had_focus = focused;
        if !focused {
            state.focused = None;
        }
        if resized || entered || state.limit != old_limit {
            self.reveal(self.current());
        }
    }
    /// Places inside `width` by the width of the words, from the origin of `at`.
    fn flow(&self, at: Point, width: f32, ctx: &UiContext<'_>) -> Vec<Rect> {
        let (gap, h) = (super::option_gap(ctx), ctx.control_height());
        let (mut x, mut y) = (0., 0.);
        self.items
            .iter()
            .map(|item| {
                let w = item.caption().width(ctx).max(target(ctx)).min(width);
                if self.sideways.is_none() && x > 0. && x + w > width + 0.5 {
                    x = 0.;
                    y += h + gap;
                }
                let slot = Rect::new(at.x + x, at.y + y, w, h);
                x += w + gap;
                slot
            })
            .collect()
    }
    /// Places by the width of the words, or nothing when equal parts of the width hold them all.
    /// A long name gets more room before any name is cut, and then underlined tabs take more rows
    /// if `r` is high enough for them.
    fn fit(&self, r: Rect, ctx: &UiContext<'_>) -> Option<Vec<Rect>> {
        let (at, width) = (Point::new(r.x, r.y), r.width);
        let pill = self.variant == TabsVariant::Pill;
        if self.sideways.is_some() || (self.natural && !pill) {
            return Some(self.flow(at, width, ctx));
        }
        let count = self.items.len();
        if count < 2 || self.columns() < count {
            return None;
        }
        let gap = super::option_gap(ctx);
        let room = width - gap * (count - 1) as f32;
        let words = self.items.iter().map(|item| item.caption().width(ctx));
        let words: Vec<f32> = words.map(|w| w.max(target(ctx))).collect();
        let sum: f32 = words.iter().sum();
        if words.iter().all(|w| *w <= room / count as f32 + 0.5) {
            return None;
        }
        if sum > room + 0.5 && !pill {
            let rows = self.flow(at, width, ctx);
            if rows.iter().all(|slot| slot.bottom() <= r.bottom() + 0.5) {
                return Some(rows);
            }
        }
        let words = if sum <= room {
            let spare = (room - sum) / count as f32;
            words.into_iter().map(|w| w + spare).collect()
        } else {
            self.tight(room, ctx)
        };
        let mut x = at.x;
        let place = |w: f32| {
            let slot = Rect::new(x, at.y, w, ctx.control_height());
            x = slot.right() + gap;
            slot
        };
        Some(words.into_iter().map(place).collect())
    }
    /// Widths for one row that is too narrow for the names: less room around them, and all names
    /// smaller by the same factor.
    fn tight(&self, room: f32, ctx: &UiContext<'_>) -> Vec<f32> {
        let around = ctx.theme.spacing.s1 * 4. + 1.;
        let parts = self.items.iter().map(|item| {
            let (icon, text, badge) = item.caption().metrics(ctx);
            (icon + badge + around, text)
        });
        let parts: Vec<(f32, f32)> = parts.collect();
        let least = target(ctx);
        // A tab that would be too narrow to press keeps the least width, and the others share the
        // rest. That makes them smaller, so more of them may get there.
        let mut kept = vec![false; parts.len()];
        loop {
            let free = |f: fn(&(f32, f32)) -> f32| {
                let others = parts.iter().zip(&kept).filter(|(_, kept)| !**kept);
                others.map(|(p, _)| f(p)).sum::<f32>()
            };
            let held = least * kept.iter().filter(|kept| **kept).count() as f32;
            let factor = ((room - held - free(|p| p.0)) / free(|p| p.1).max(1.)).clamp(0., 1.);
            let wide = |p: &(f32, f32)| p.0 + p.1 * factor;
            let mut more = false;
            for (p, kept) in parts.iter().zip(&mut kept) {
                let small = !*kept && wide(p) < least;
                *kept |= small;
                more |= small;
            }
            if !more {
                let widths = parts.iter().zip(&kept);
                let widths = widths.map(|(p, kept)| if *kept { least } else { wide(p) });
                let widths: Vec<f32> = widths.collect();
                // Only a row without room for the least widths makes them smaller.
                let all: f32 = widths.iter().sum();
                return widths.into_iter().map(|w| w * room / all).collect();
            }
        }
    }
    /// The marker on its way between two tabs of different width.
    fn natural_marker(&self, ctx: &UiContext<'_>) -> Rect {
        let to = self.tab_bounds(self.active);
        let at = super::button::sample(&self.slide, self.active as f32, ctx.theme);
        let (a, b) = (
            self.tab_bounds(at.floor().max(0.) as usize),
            self.tab_bounds(at.ceil().max(0.) as usize),
        );
        // Between two rows there is no way along the line.
        if a.y != to.y || b.y != to.y || a.is_empty() || b.is_empty() {
            return to;
        }
        let f = at - at.floor();
        Rect::new(
            a.x + (b.x - a.x) * f,
            to.y,
            a.width + (b.width - a.width) * f,
            to.height,
        )
    }
    fn columns(&self) -> usize {
        if self.variant == TabsVariant::Pill {
            self.items.len().max(1)
        } else {
            self.columns.min(self.items.len()).max(1)
        }
    }
    /// Chooses the presentation.
    #[must_use]
    pub fn with_variant(mut self, v: TabsVariant) -> Self {
        self.variant = v;
        self
    }
    /// Sets the accessible name of the tab strip (`"Settings sections"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Chooses an initial page by ID.
    #[must_use]
    pub fn with_selected(mut self, id: &str) -> Self {
        self.set_selected(id);
        self
    }
    /// Turns to the page with this ID, as when a link in the app leads there. This is not a choice
    /// of the person, so [`Self::take_changed`] does not tell of it. Returns whether there is such
    /// a page.
    pub fn set_selected(&mut self, id: &str) -> bool {
        let place = self.items.iter().position(|item| item.id == id);
        if let Some(i) = place {
            self.active = i;
            self.slide = slide_at(i);
            if let Some(state) = &mut self.sideways {
                state.focused = None;
            }
            self.reveal(i);
        }
        place.is_some()
    }
    /// Current page identifier.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.items.get(self.active).map(|item| item.id.as_str())
    }
    /// Consumes the selection change flag.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Hit target of a page in the last layout.
    #[must_use]
    pub fn tab_bounds(&self, i: usize) -> Rect {
        if i >= self.items.len() {
            return Rect::ZERO;
        }
        if let Some(slots) = &self.slots {
            let mut r = slots[i];
            if let Some(state) = &self.sideways {
                r.x -= state.offset;
            }
            return r;
        }
        let cols = self.columns();
        let rows = self.items.len().div_ceil(cols);
        let row = i / cols;
        let pitch = (self.bounds.height + self.gap) / rows as f32;
        let band = Rect::new(
            self.bounds.x,
            self.bounds.y + row as f32 * pitch,
            self.bounds.width,
            pitch - self.gap,
        );
        row_slot(
            band,
            i % cols,
            cols.min(self.items.len() - row * cols),
            self.gap,
        )
    }
    fn hit(&self, p: Point) -> Option<usize> {
        if !self.bounds.contains_half_open(p) {
            return None;
        }
        (0..self.items.len()).find(|&i| self.tab_bounds(i).contains_half_open(p))
    }
    fn select(&mut self, i: usize) {
        self.changed |= self.active != i;
        self.active = i;
        if let Some(state) = &mut self.sideways {
            state.focused = None;
            self.slide.snap_to(i as f32);
            self.reveal(i);
        }
    }
    fn colors(&self, i: usize, ctx: &UiContext<'_>) -> (Color, Color) {
        let p = &ctx.theme.palette;
        let active = self.active == i;
        let pill = self.variant == TabsVariant::Pill;
        let bg = if self.hover == Some(i) && self.down == Some(i) {
            p.press
        } else if active && pill {
            p.surface_control
        } else if self.hover == Some(i) {
            p.hover
        } else if pill {
            p.surface_sunken
        } else {
            p.bg
        };
        (if active { p.accent_ink } else { p.muted }, bg)
    }
}
impl Widget for Tabs {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = self
            .items
            .iter()
            .map(|a| a.caption().width(ctx))
            .fold(target(ctx), f32::max);
        let count = self.columns();
        let equal = width * count as f32 + super::option_gap(ctx) * count.saturating_sub(1) as f32;
        if self.sideways.is_some() || self.natural || equal > c.max_width {
            if let Some(slots) = self.fit(Rect::new(0., 0., c.max_width, c.max_height), ctx) {
                let far = |f: fn(&Rect) -> f32| slots.iter().map(f).fold(0., f32::max);
                return c.constrain(Size::new(
                    far(Rect::right),
                    far(Rect::bottom).max(ctx.control_height()),
                ));
            }
        }
        let rows = self.items.len().div_ceil(count).max(1);
        c.constrain(Size::new(
            equal,
            ctx.control_height() * rows as f32
                + super::option_gap(ctx) * rows.saturating_sub(1) as f32,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let resized = self.bounds.width != r.width;
        self.bounds = r;
        self.gap = super::option_gap(ctx);
        self.slots = self.fit(r, ctx);
        // A strip that got more height than it asked for uses it, as with equal parts.
        if let Some(slots) = self.slots.as_mut().filter(|_| !self.natural) {
            let far = slots.iter().map(Rect::bottom).fold(0., f32::max) - r.y;
            let stretch = r.height / far.max(1.);
            for slot in slots {
                slot.y = r.y + (slot.y - r.y) * stretch;
                slot.height *= stretch;
            }
        }
        self.position_strip(resized, ctx);
        let nodes = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let (ink, bg) = self.colors(i, ctx);
                LayoutNode::new(
                    self.ids[i],
                    &item.label,
                    WidgetRole::Control,
                    self.tab_bounds(i),
                )
                .with_semantics(
                    Semantics::new(AccessRole::Tab)
                        .named(&item.label)
                        .selected(self.active == i),
                )
                .with_interactive(true)
                .with_contrast(ink, bg, false)
            })
            .collect();
        LayoutNode::new(self.id, "Tabs", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::TabList)
                    .named(self.label.as_deref().unwrap_or("Sections")),
            )
            .with_clip_policy(if self.sideways.as_ref().is_some_and(|s| s.limit > 0.) {
                crate::ClipPolicy::ScrollViewport
            } else {
                crate::ClipPolicy::Normal
            })
            .with_interactive(!self.items.is_empty())
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let pill = self.variant == TabsVariant::Pill;
        let radius = CornerRadii::all(if pill { t.radii.pill } else { t.radii.md });
        let pad = if pill { t.spacing.s1 } else { t.spacing.s0_5 };
        let content = |i| {
            let slot = self.tab_bounds(i);
            let body = if pill { slot } else { tab_body(slot, ctx) };
            body.inset(Insets::all(pad))
        };
        if ctx.is_focus_visible(self.id) {
            focus(c, self.bounds, radius, ctx);
            if !self.items.is_empty() {
                c.mark_focus(self.tab_bounds(self.current()));
            }
        }
        if pill {
            paint_track(c, self.bounds, radius, ctx);
        }
        if self.items.is_empty() {
            return;
        }
        if self.sideways.is_some() {
            c.push_clip(self.bounds);
        }
        let r = if self.slots.is_some() {
            self.natural_marker(ctx)
        } else {
            indicator_slot(
                self.tab_bounds(self.active),
                self.gap,
                &self.slide,
                self.active,
                ctx,
            )
        };
        if pill {
            paint_thumb(c, r.inset(Insets::all(pad)), radius.inner(pad), ctx);
        }
        if let Some(i) = self.hover {
            if !pill || i != self.active || self.down == Some(i) {
                let inner = content(i);
                c.fill_rounded_rect(inner, radius.inner(pad), self.colors(i, ctx).1);
            }
        }
        let captions = self.items.iter().map(TabItem::caption).enumerate();
        let row = Caption::shared(captions.map(|(i, words)| (words, content(i))), ctx);
        for (i, item) in self.items.iter().enumerate() {
            let inner = content(i);
            if self.sideways.is_some() && !inner.overlaps(&self.bounds, 0.) {
                continue;
            }
            item.caption()
                .paint(c, inner, self.colors(i, ctx).0, row, ctx);
        }
        if !pill {
            underline(c, r, ctx);
        }
        if let Some(state) = &self.sideways {
            state.paint_edges(c, self.bounds);
            c.pop_clip();
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        match self.ids.iter().position(|id| *id == target) {
            Some(i)
                if self.sideways.is_some()
                    && matches!(action, AccessAction::Focus | AccessAction::ScrollIntoView) =>
            {
                self.reveal(i);
                if matches!(action, AccessAction::Focus) {
                    if let Some(state) = &mut self.sideways {
                        state.focused = Some(i);
                    }
                    FOCUS
                } else {
                    EventResponse::HANDLED_REPAINT
                }
            }
            Some(i) if matches!(action, AccessAction::Press) => {
                self.reveal(i);
                pointer_action(self, self.tab_bounds(i).center(), ctx)
            }
            Some(_) => EventResponse::IGNORED,
            None => {
                let response = keyboard_action(self, target, action, ctx);
                // Unhandled, the host would click the middle of the strip and switch tabs.
                if target == self.id && matches!(action, AccessAction::Press) && !response.handled {
                    return FOCUS;
                }
                response
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let previous = self.active;
        let response = self.interact(e, ctx);
        // Never slide through captions or across the seam between rows.
        let columns = self.columns();
        if previous / columns != self.active / columns {
            self.slide.snap_to(self.active as f32);
            return response;
        }
        animate_slide(&mut self.slide, self.active, e, ctx, response)
    }
}
impl Tabs {
    fn interact(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if self.bounds.contains_half_open(pos) && self.sideways.is_some() => {
                let dx = if delta_x.abs() > delta_y.abs() {
                    delta_x
                } else if (!ctx.compact || modifiers.shift)
                    && !crate::pointer_info().kind.is_direct()
                {
                    delta_y
                } else {
                    return EventResponse::IGNORED;
                };
                if let Some(state) = &mut self.sideways {
                    let next = (state.offset + dx).clamp(0., state.limit);
                    if dx.is_finite() && next != state.offset {
                        state.offset = next;
                        self.hover = None;
                        self.down = None;
                        return EventResponse::HANDLED_REPAINT;
                    }
                }
                return EventResponse::IGNORED;
            }
            Event::FocusGained if self.sideways.is_some() && self.down.is_none() => {
                self.reveal(self.current());
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.down = self.hit(pos);
                self.hover = self.down;
                if self.down.is_some() {
                    return FOCUS;
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerMove(p) => {
                let old = self.hover;
                self.hover = self.hit(p);
                return EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.down.is_some() => {
                self.hover = self.hit(pos);
                if let Some(i) = self.down.take() {
                    if self.hover == Some(i) {
                        self.select(i);
                    }
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let Some(i) = navigate(key, self.current(), self.items.len(), |_| true) else {
                    return EventResponse::IGNORED;
                };
                self.select(i);
            }
            Event::FocusLost => {
                if let Some(state) = &mut self.sideways {
                    state.focused = None;
                    state.had_focus = false;
                }
                self.down = None;
                self.hover = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}

/// A closable document identified independently of its display title.
#[derive(Debug, Clone)]
pub struct DocumentTab {
    /// Stable document identifier.
    pub id: String,
    /// Visible title.
    pub title: String,
    /// Whether there are unsaved edits.
    pub dirty: bool,
}
impl DocumentTab {
    /// Creates a clean document.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            dirty: false,
        }
    }
    /// Marks unsaved edits for the status dot.
    #[must_use]
    pub fn with_dirty(mut self, dirty: bool) -> Self {
        self.dirty = dirty;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Select(usize),
    Close(usize),
    Search,
    Add,
}

// One shared texture per direction, stretched vertically. Rebuild only on ink changes.
#[derive(Debug)]
struct Fades {
    ink: Color,
    left: Arc<ImageData>,
    right: Arc<ImageData>,
}
impl Fades {
    fn new(ink: Color) -> Option<Self> {
        const N: u32 = 32;
        let ramp = |right: bool| {
            // A one-row ramp scales to the strip, avoiding a shadow around
            // the first or last individual label.
            let mut rgba = Vec::with_capacity((N * 4) as usize);
            for col in 0..N {
                let x = (if right { col } else { N - 1 - col }) as f32 / (N - 1) as f32;
                let alpha = x * x * x;
                rgba.extend_from_slice(&[ink.r, ink.g, ink.b, ink.with_alpha(alpha).a]);
            }
            ImageData::new(N, 1, rgba).map(Arc::new)
        };
        Some(Self {
            ink,
            left: ramp(false)?,
            right: ramp(true)?,
        })
    }
}

/// Open sessions with close targets and a trailing new-document action.
/// Scroll to reveal overflow. Down opens a searchable list of all open documents.
/// Delete closes the active tab and Ctrl/Cmd+T requests a new one. Paint this widget
/// last while [search is open](Self::is_open) and supply the host's viewport.
#[derive(Debug)]
pub struct DocumentTabs {
    id: WidgetId,
    plus: WidgetId,
    switcher: WidgetId,
    search: Option<Box<ComboBox>>,
    viewport: Option<Rect>,
    layers: Rc<RefCell<LayerStack>>,
    fades: Option<Fades>,
    gesture: Option<f32>,
    // Normal and unsaved title maxima at a given font size.
    title_widths: Cell<Option<(f32, f32, f32)>>,
    items: Vec<DocumentTab>,
    ids: Vec<(WidgetId, WidgetId)>,
    active: usize,
    first: usize,
    capacity: usize,
    bounds: Rect,
    side: f32,
    gap: f32,
    hover: Option<Action>,
    down: Option<(Action, MouseButton)>,
    closed: std::collections::VecDeque<String>,
    add: bool,
}
impl DocumentTabs {
    /// Creates a strip with the first document selected.
    #[must_use]
    pub fn new(items: Vec<DocumentTab>) -> Self {
        Self {
            id: WidgetId::next(),
            plus: WidgetId::next(),
            switcher: WidgetId::next(),
            search: None,
            viewport: None,
            layers: Rc::default(),
            fades: None,
            gesture: None,
            title_widths: Cell::new(None),
            ids: items
                .iter()
                .map(|_| (WidgetId::next(), WidgetId::next()))
                .collect(),
            items,
            active: 0,
            first: 0,
            capacity: 1,
            bounds: Rect::ZERO,
            side: 0.,
            gap: 0.,
            hover: None,
            down: None,
            closed: Default::default(),
            add: false,
        }
    }
    /// Registers tab search with the host's shared dismissal stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.search = None;
        self.layers = layers;
        self
    }
    /// Limits the searchable dropdown to the visible part of the host.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }
    /// Whether the tab search dropdown is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.search.is_some()
    }
    /// Dismisses the tab search without changing the selection or scroll position.
    pub fn close_search(&mut self) {
        self.search = None;
    }
    /// Selects an initial document by ID.
    #[must_use]
    pub fn with_selected(mut self, id: &str) -> Self {
        if let Some(i) = self.items.iter().position(|a| a.id == id) {
            self.active = i;
            // A single-slot first layout can have the default capacity, so
            // layout may not otherwise need to recalculate the visible range.
            self.reveal();
        }
        self
    }
    /// Current document identifier.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.items.get(self.active).map(|item| item.id.as_str())
    }
    /// All open documents in strip order.
    #[must_use]
    pub fn items(&self) -> &[DocumentTab] {
        &self.items
    }
    /// Opens and activates a new tab, or refreshes an existing one by ID.
    pub fn open(&mut self, item: DocumentTab) {
        self.search = None;
        self.title_widths.set(None);
        if let Some(i) = self.items.iter().position(|a| a.id == item.id) {
            self.items[i] = item;
            self.active = i;
        } else {
            self.active = self.items.len();
            self.items.push(item);
            self.ids.push((WidgetId::next(), WidgetId::next()));
        }
        self.down = None;
        self.hover = None;
        self.reveal();
    }
    /// Consumes a closed ID, oldest first. Closing only removes the tab from this strip.
    pub fn take_closed(&mut self) -> Option<String> {
        self.closed.pop_front()
    }
    /// Consumes the new-document request.
    pub fn take_add_requested(&mut self) -> bool {
        std::mem::take(&mut self.add)
    }
    fn title_insets(ctx: &UiContext<'_>) -> Insets {
        let s = ctx.theme.spacing;
        // Compact close targets already have a full touch gap. Keep both
        // title insets symmetric so wide system fonts still fit beside the dot.
        Insets {
            left: if ctx.compact { s.s1 } else { s.s3 },
            right: s.s1,
            ..Insets::ZERO
        }
    }
    fn preferred_slot(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let size = copy_size(ctx);
        let (_, clean, dirty) = self
            .title_widths
            .get()
            .filter(|&(cached, _, _)| cached == size)
            .unwrap_or_else(|| {
                let mut widths = [0_f32; 2];
                for doc in &self.items {
                    let w = &mut widths[usize::from(doc.dirty)];
                    *w = w.max(font::measure_text(&doc.title, size, FontWeight::Medium).width);
                }
                let value = (size, widths[0], widths[1]);
                self.title_widths.set(Some(value));
                value
            });
        let title = (clean.max(dirty + 2. * s.s1_5) + Self::title_insets(ctx).horizontal())
            .max(target(ctx));
        title + target(ctx) + 2. * super::option_gap(ctx)
    }
    fn reveal(&mut self) {
        self.first = self
            .first
            .min(self.active)
            .min(self.items.len().saturating_sub(self.capacity))
            .max((self.active + 1).saturating_sub(self.capacity));
    }
    fn visible(&self) -> std::ops::Range<usize> {
        if self.is_open() {
            return 0..0;
        }
        self.first..(self.first + self.capacity).min(self.items.len())
    }
    /// Target for the new-document action.
    #[must_use]
    pub fn add_bounds(&self) -> Rect {
        Rect::new(
            self.bounds.right() - self.side,
            self.bounds.y,
            self.side,
            self.bounds.height,
        )
    }
    /// Search button hit target. Empty when there are no documents or space is tight.
    #[must_use]
    pub fn search_bounds(&self) -> Rect {
        if self.items.is_empty() || self.bounds.width < 4. * self.side + 3. * self.gap {
            return Rect::ZERO;
        }
        let mut r = self.add_bounds();
        r.x -= self.side + self.gap;
        r
    }
    fn lane(&self) -> Rect {
        let search = self.search_bounds();
        let end = if search.is_empty() {
            self.add_bounds().x
        } else {
            search.x
        };
        Rect::new(
            self.bounds.x,
            self.bounds.y,
            (end - self.gap - self.bounds.x).max(0.),
            self.bounds.height,
        )
    }
    fn search_viewport(&self, ctx: &UiContext<'_>) -> Rect {
        let r = self.bounds;
        let s = ctx.theme.spacing;
        let menu = 6. * ctx.control_height() + 5. * super::option_gap(ctx) + 2. * s.s1 + s.s2;
        let view = self
            .viewport
            .or_else(|| popup_area().map(|w| Rect::new(r.x, w.y, r.width, w.height)))
            .unwrap_or(Rect::new(r.x, r.y, r.width, r.height + menu));
        let top = view.y.max(r.y - menu);
        Rect::new(
            view.x,
            top,
            view.width,
            (view.bottom().min(r.bottom() + menu) - top).max(0.),
        )
    }
    fn start_search(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        if self.items.is_empty() || self.lane().is_empty() {
            return EventResponse::IGNORED;
        }
        let mut field = ComboBox::new(self.items.iter().map(|d| d.title.clone()))
            .with_label("Search open tabs")
            .with_placeholder("Search tabs")
            .with_layers(self.layers.clone());
        field.set_viewport(self.search_viewport(ctx));
        field.layout(self.lane(), ctx);
        field.show(ctx);
        if field.is_open() {
            self.search = Some(Box::new(field));
            self.down = None;
            self.hover = None;
            self.gesture = None;
        }
        EventResponse {
            request_tick: self.is_open() && !ctx.theme.motion.reduced,
            ..FOCUS
        }
    }
    fn finish_search(&mut self, mut response: EventResponse) -> EventResponse {
        if let Some(field) = &self.search {
            if !field.is_open() {
                let chosen = field.selected();
                self.search = None;
                if let Some(i) = chosen {
                    self.activate(Action::Select(i));
                    response.request_focus = true;
                }
                response.needs_repaint = true;
            }
        }
        response
    }
    fn slot(&self, i: usize) -> Rect {
        if !self.visible().contains(&i) {
            return Rect::ZERO;
        }
        row_slot(self.lane(), i - self.first, self.visible().len(), self.gap)
    }
    /// Title hit target, excluding the close action.
    #[must_use]
    pub fn tab_bounds(&self, i: usize) -> Rect {
        let r = self.slot(i);
        Rect::new(r.x, r.y, (r.width - self.side - self.gap).max(0.), r.height)
    }
    /// Close hit target for a visible document.
    #[must_use]
    pub fn close_bounds(&self, i: usize) -> Rect {
        let r = self.slot(i);
        if r.is_empty() {
            return Rect::ZERO;
        }
        Rect::new(r.right() - self.side, r.y, self.side, r.height)
    }
    fn hit(&self, p: Point, button: MouseButton) -> Option<Action> {
        if self.search_bounds().contains_half_open(p) && button == MouseButton::Left {
            return Some(Action::Search);
        }
        if self.add_bounds().contains_half_open(p) && button == MouseButton::Left {
            return Some(Action::Add);
        }
        for i in self.visible() {
            if self.close_bounds(i).contains_half_open(p)
                || button == MouseButton::Middle && self.slot(i).contains_half_open(p)
            {
                return Some(Action::Close(i));
            }
            if self.tab_bounds(i).contains_half_open(p) {
                return Some(Action::Select(i));
            }
        }
        None
    }
    fn activate(&mut self, a: Action) {
        match a {
            Action::Select(i) => self.active = i,
            Action::Search => return,
            Action::Add => self.add = true,
            Action::Close(i) => {
                self.title_widths.set(None);
                self.closed.push_back(self.items.remove(i).id);
                self.ids.remove(i);
                if i < self.active || self.active == self.items.len() {
                    self.active = self.active.saturating_sub(1);
                }
                self.down = None;
                self.hover = None;
            }
        }
        self.reveal();
    }
}
impl Widget for DocumentTabs {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(
            self.preferred_slot(ctx) * self.items.len() as f32
                + target(ctx)
                + if self.items.is_empty() {
                    0.
                } else {
                    target(ctx) + super::option_gap(ctx)
                },
            ctx.control_height(),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.side = target(ctx);
        self.gap = super::option_gap(ctx);
        let lane = self.lane();
        let capacity = ((lane.width + self.gap) / self.preferred_slot(ctx))
            .floor()
            .max(1.) as usize;
        if self.capacity != capacity {
            self.capacity = capacity;
            self.reveal();
        }
        let p = &ctx.theme.palette;
        if self.items.len() > capacity && self.fades.as_ref().is_none_or(|f| f.ink != p.muted) {
            self.fades = Fades::new(p.muted);
        }
        let mut children = vec![];
        let viewport = self.search_viewport(ctx);
        if let Some(field) = &mut self.search {
            field.set_viewport(viewport);
            let child = super::card::child_ctx(ctx, self.id, field.id());
            let node = field.layout(lane, &child);
            if field.is_open() {
                children.push(node);
            } else {
                self.search = None;
            }
        }
        for i in self.visible() {
            let item = &self.items[i];
            let bg = if self.active == i {
                p.surface_control
            } else {
                p.bg
            };
            let title = if item.dirty {
                format!("{} (unsaved)", item.title)
            } else {
                item.title.clone()
            };
            children.push(
                LayoutNode::new(
                    self.ids[i].0,
                    title,
                    WidgetRole::Control,
                    self.tab_bounds(i),
                )
                .with_semantics(
                    Semantics::new(AccessRole::Tab)
                        .named(item.title.clone())
                        .selected(self.active == i),
                )
                .with_interactive(true)
                .with_contrast(p.text, bg, false),
            );
            children.push(
                LayoutNode::new(
                    self.ids[i].1,
                    format!("Close {}", item.title),
                    WidgetRole::Control,
                    self.close_bounds(i),
                )
                .with_interactive(true)
                .with_contrast(p.muted, bg, true),
            );
        }
        let search = self.search_bounds();
        if !search.is_empty() {
            children.push(
                LayoutNode::new(self.switcher, "Search tabs", WidgetRole::Control, search)
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named("Search tabs")
                            .expanded(self.is_open()),
                    )
                    .with_interactive(true)
                    .with_contrast(p.text, p.bg, true),
            );
        }
        children.push(
            LayoutNode::new(
                self.plus,
                "New document",
                WidgetRole::Control,
                self.add_bounds(),
            )
            .with_interactive(true)
            .with_contrast(p.text, p.bg, true),
        );
        LayoutNode::new(self.id, "Documents", WidgetRole::Control, r)
            .with_semantics(Semantics::new(AccessRole::TabList).named("Documents"))
            .with_interactive(true)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let radius = CornerRadii::all(t.radii.md);
        if !self.is_open() && ctx.is_focus_visible(self.id) {
            focus(c, self.bounds, radius, ctx);
        }
        let active = |a| self.down.map(|d| d.0) == Some(a) && self.hover == Some(a);
        let button = |c: &mut Canvas<'_>, a, r: Rect, icon, icon_size: f32, ink| {
            if self.hover == Some(a) {
                let pad = s.s1;
                c.fill_rounded_rect(
                    r.inset(Insets::all(pad)),
                    radius.inner(pad),
                    if active(a) { p.press } else { p.hover },
                );
            }
            symbol(c, square(r, icon_size), icon, ink, ctx);
        };
        let search = self.search_bounds();
        if !search.is_empty() {
            button(
                c,
                Action::Search,
                tab_body(search, ctx),
                if self.is_open() {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronDown
                },
                s.s4,
                p.text,
            );
        }
        button(
            c,
            Action::Add,
            tab_body(self.add_bounds(), ctx),
            IconName::Plus,
            s.s4,
            p.text,
        );
        if let Some(field) = &self.search {
            field.paint(c, &super::card::child_ctx(ctx, self.id, field.id()));
            return;
        }
        let visible = self.visible();
        let fill_pad = s.s0_5;
        let fill_radius = radius.inner(fill_pad);
        for i in self.visible() {
            let a = Action::Select(i);
            let r = self.slot(i);
            let pill = tab_body(r, ctx).inset(Insets::all(fill_pad));
            if self.active == i || self.hover == Some(a) {
                c.fill_rounded_rect(
                    pill,
                    fill_radius,
                    if active(a) {
                        p.press
                    } else if self.active == i {
                        p.surface_control
                    } else {
                        p.hover
                    },
                );
            }
            if i == self.active {
                underline(c, r, ctx);
            }
        }
        // Use the scrollable lane, independent of selection and of the
        // trailing search/add controls. Paint ink and close targets above it.
        if let Some(fades) = &self.fades {
            let lane = tab_body(self.lane(), ctx);
            let width = s.s6.min(lane.width * 0.5);
            let fade = |c: &mut Canvas<'_>, x, data: &Arc<ImageData>| {
                let area = Rect::new(x, lane.y, width, lane.height);
                c.draw_shared_image(data, area, area, CornerRadii::ZERO, 0.16);
            };
            if visible.start > 0 {
                fade(c, lane.x, &fades.left);
            }
            if visible.end < self.items.len() {
                fade(c, lane.right() - width, &fades.right);
            }
        }
        let area = |i| tab_body(self.tab_bounds(i), ctx).inset(Self::title_insets(ctx));
        // Of all documents, so that the letters stay the same while the tabs move.
        let room = area(visible.start).width;
        let titles = self.items.iter().map(|item| {
            let dot = if item.dirty { 2. * s.s1_5 } else { 0. };
            (item.title.as_str(), room - dot)
        });
        let size = caption_size(titles, copy_size(ctx), FontWeight::Medium, t);
        for i in visible {
            let item = &self.items[i];
            let title_area = area(i);
            if item.dirty {
                let text_w = font::measure_text(&item.title, size, FontWeight::Medium).width;
                let dot_r = s.s1_5 * 0.5;
                let dot_span = dot_r * 2. + s.s1_5;
                let group_w = (dot_span + text_w).min(title_area.width);
                let start_x = title_area.x + (title_area.width - group_w).max(0.) * 0.5;
                c.fill_circle(
                    Point::new(start_x + dot_r, title_area.center().y),
                    dot_r,
                    p.text,
                );
                let text_rect = Rect::new(
                    start_x + dot_span,
                    title_area.y,
                    (title_area.right() - (start_x + dot_span)).max(0.),
                    title_area.height,
                );
                label(c, text_rect, &item.title, size, p.text, false);
            } else {
                label(c, title_area, &item.title, size, p.text, true);
            }
            button(
                c,
                Action::Close(i),
                tab_body(self.close_bounds(i), ctx),
                IconName::Close,
                s.s3,
                p.muted,
            );
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let field = self.search.as_ref()?;
        field.ime_cursor_rect(&super::card::child_ctx(ctx, self.id, field.id()))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self
            .search
            .as_ref()
            .is_some_and(|f| self.layers.borrow().top_interactive() != Some(f.id()))
        {
            return EventResponse::IGNORED;
        }
        if target == self.switcher
            && !self.search_bounds().is_empty()
            && matches!(action, AccessAction::Press)
        {
            if self.is_open() {
                self.close_search();
                return FOCUS;
            }
            return self.start_search(ctx);
        }
        if let Some(field) = &mut self.search {
            let child = super::card::child_ctx(ctx, self.id, field.id());
            let response = field.handle_accessibility_action(target, action, &child);
            return self.finish_search(response);
        }
        if !matches!(action, AccessAction::Press) {
            return keyboard_action(self, target, action, ctx);
        }
        let pos = if target == self.plus {
            Some(self.add_bounds().center())
        } else {
            self.visible().find_map(|i| {
                if self.ids[i].0 == target {
                    Some(self.tab_bounds(i).center())
                } else if self.ids[i].1 == target {
                    Some(self.close_bounds(i).center())
                } else {
                    None
                }
            })
        };
        match pos {
            Some(p) => pointer_action(self, p, ctx),
            None => {
                let response = keyboard_action(self, target, action, ctx);
                // Unhandled, the host would click the middle of the strip and switch documents.
                if target == self.id && !response.handled {
                    return FOCUS;
                }
                response
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Some(field) = &mut self.search {
            if self.layers.borrow().top_interactive() != Some(field.id()) {
                return EventResponse::IGNORED;
            }
            let child = super::card::child_ctx(ctx, self.id, field.id());
            let response = field.handle_event(e, &child);
            let mut response = self.finish_search(response);
            if self.is_open() && matches!(e, Event::PointerDown { .. }) {
                response.request_focus = true;
            }
            return response;
        }
        match *e {
            Event::PointerDown {
                pos,
                button: button @ (MouseButton::Left | MouseButton::Middle),
                ..
            } => {
                self.hover = self.hit(pos, button);
                self.down = self.hover.map(|a| (a, button));
                if self.down.is_some() {
                    return FOCUS;
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerMove(p) => {
                let old = self.hover;
                self.hover = self.hit(p, self.down.map_or(MouseButton::Left, |d| d.1));
                return EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp { pos, button, .. } if self.down.is_some_and(|d| d.1 == button) => {
                self.hover = self.hit(pos, button);
                if let Some((a, _)) = self.down.take() {
                    if self.hover == Some(a) {
                        if a == Action::Search {
                            return self.start_search(ctx);
                        }
                        self.activate(a);
                    }
                }
            }
            Event::ScrollPhase { phase, .. } => {
                self.gesture = match phase {
                    ScrollPhase::Began | ScrollPhase::MomentumBegan => Some(0.),
                    _ => None,
                };
                return EventResponse::IGNORED;
            }
            Event::Scroll {
                pos,
                delta_y,
                delta_x,
                ..
            } if self.bounds.contains_half_open(pos) && self.capacity < self.items.len() => {
                let delta = if delta_x.abs() > delta_y.abs() {
                    delta_x
                } else if ctx.compact {
                    // A finger that goes up or down moves the page. A mouse wheel has only that way.
                    return EventResponse::IGNORED;
                } else {
                    delta_y
                };
                if delta == 0. || !delta.is_finite() {
                    return EventResponse::IGNORED;
                }
                let steps = if let Some(sum) = &mut self.gesture {
                    if sum.signum() != delta.signum() {
                        *sum = 0.;
                    }
                    *sum += delta;
                    let step = ctx.control_height();
                    let count = (*sum / step).trunc() as isize;
                    *sum %= step;
                    count
                } else {
                    delta.signum() as isize
                };
                let first = self
                    .first
                    .saturating_add_signed(steps)
                    .min(self.items.len() - self.capacity);
                if first == self.first {
                    return EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    };
                }
                self.first = first;
                self.down = None;
                self.hover = None;
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => match key {
                Key::ArrowDown if !self.items.is_empty() => {
                    return self.start_search(ctx);
                }
                Key::Delete if !self.items.is_empty() => self.activate(Action::Close(self.active)),
                Key::Character('t' | 'T') if modifiers.ctrl || modifiers.meta => {
                    self.activate(Action::Add)
                }
                _ => {
                    if let Some(i) = navigate(key, self.active, self.items.len(), |_| true) {
                        self.activate(Action::Select(i));
                    } else {
                        return EventResponse::IGNORED;
                    }
                }
            },
            Event::FocusLost => {
                self.down = None;
                self.hover = None;
                self.gesture = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
