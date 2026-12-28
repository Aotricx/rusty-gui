//! Seam-free `SegmentedControl` with padded track and concentric inner thumb radius.

use super::{
    icon::IconName,
    row_gap,
    tabs::{
        Caption, FOCUS, animate_slide, focus, navigate, paint_thumb, paint_track, row_slot,
        slide_at, target,
    },
};
use crate::{
    AccessAction, AccessRole, Animated, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size, UiContext,
    Widget, WidgetId, WidgetRole,
    widget::{keyboard_action, pointer_action},
};

/// An individual choice on a segmented track.
#[derive(Debug, Clone)]
pub struct SegmentOption {
    /// Stable value returned by selection.
    pub value: String,
    /// Visible name.
    pub label: String,
    /// Optional leading symbol.
    pub icon: Option<IconName>,
    /// Skip this option for pointer and keyboard input.
    pub disabled: bool,
}
impl SegmentOption {
    /// Creates an enabled option.
    #[must_use]
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            icon: None,
            disabled: false,
        }
    }
    /// Adds an icon.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Sets availability.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    fn caption(&self) -> Caption<'_> {
        Caption {
            text: &self.label,
            icon: self.icon,
            badge: None,
        }
    }
}

/// A single raised selection on a shared, outlined track.
#[derive(Debug)]
pub struct SegmentedControl {
    id: WidgetId,
    label: Option<String>,
    options: Vec<SegmentOption>,
    ids: Vec<WidgetId>,
    active: Option<usize>,
    slide: Animated<f32>,
    hover: Option<usize>,
    drag: bool,
    changed: bool,
    bounds: Rect,
    slots: Vec<Rect>,
}
impl SegmentedControl {
    /// Selects the first available option.
    ///
    /// # Panics
    /// A segmented track requires two to eight options. On a phone, eight stand in two rows of four.
    #[must_use]
    pub fn new(options: Vec<SegmentOption>) -> Self {
        assert!(
            (2..=8).contains(&options.len()),
            "expected two to eight segments"
        );
        let active = options.iter().position(|a| !a.disabled);
        Self {
            id: WidgetId::next(),
            label: None,
            active,
            slide: slide_at(active.unwrap_or_default()),
            ids: options.iter().map(|_| WidgetId::next()).collect(),
            options,
            hover: None,
            drag: false,
            changed: false,
            bounds: Rect::ZERO,
            slots: Vec::new(),
        }
    }
    /// Says what is chosen here, for a screen reader. The words stand nowhere on the control.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Selects an enabled initial value if present.
    #[must_use]
    pub fn with_selected(mut self, value: &str) -> Self {
        if let Some(i) = self
            .options
            .iter()
            .position(|a| !a.disabled && a.value == value)
        {
            self.active = Some(i);
            self.slide = slide_at(i);
        }
        self
    }
    /// Begins with nothing chosen, for a question that nobody has answered yet. An arrow key or
    /// Space then takes the first option.
    #[must_use]
    pub fn without_selection(mut self) -> Self {
        self.active = None;
        self
    }
    /// Current value, or none before the first choice and if the whole group is disabled.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.active.map(|i| self.options[i].value.as_str())
    }
    /// Consumes the selection change flag.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Full pointer target including the vertical track padding.
    #[must_use]
    pub fn segment_bounds(&self, i: usize) -> Rect {
        self.slots.get(i).copied().unwrap_or_default()
    }
    /// What each segment needs, with its words at the smallest or at their own size.
    fn needs(&self, own: bool, ctx: &UiContext<'_>) -> Vec<f32> {
        let whole = |o: &SegmentOption| o.caption().whole(ctx)[usize::from(own)];
        let edges = 2. * Self::pad(ctx);
        let options = self.options.iter();
        options
            .map(|o| (whole(o) + edges).max(target(ctx)))
            .collect()
    }
    /// Two rows where four or more words would be cut in one.
    fn rows(&self, width: f32, ctx: &UiContext<'_>) -> usize {
        let count = self.options.len();
        let needs = self.needs(false, ctx).iter().sum::<f32>();
        let tight = needs + row_gap(ctx) * (count - 1) as f32 > width;
        if tight && count >= 4 { 2 } else { 1 }
    }
    fn height(rows: usize, ctx: &UiContext<'_>) -> f32 {
        rows as f32 * ctx.control_height() + 2. * Self::pad(ctx)
    }
    /// All are as wide as each other. Where a word would be cut, each is as wide as it needs.
    fn share(&self, r: Rect, ctx: &UiContext<'_>) -> Vec<Rect> {
        let (count, gap) = (self.options.len(), row_gap(ctx));
        let (small, own) = (self.needs(false, ctx), self.needs(true, ctx));
        let rows = self.rows(r.width, ctx);
        if rows == 2 && r.height + 0.5 >= Self::height(rows, ctx) {
            let across = count.div_ceil(rows);
            let high = r.height / rows as f32;
            let row = |i: usize| Rect::new(r.x, r.y + high * (i / across) as f32, r.width, high);
            let grid: Vec<_> = (0..count)
                .map(|i| row_slot(row(i), i % across, across, gap))
                .collect();
            if own.iter().zip(&grid).all(|(w, slot)| *w <= slot.width) {
                return grid;
            }
            let mut slots = Self::line(row(0), &small[..across], &own[..across], ctx);
            slots.extend(Self::line(
                row(across),
                &small[across..],
                &own[across..],
                ctx,
            ));
            return slots;
        }
        Self::line(r, &small, &own, ctx)
    }
    /// The segments of one row, from what their words need at the smallest and at their own size.
    fn line(r: Rect, small: &[f32], own: &[f32], ctx: &UiContext<'_>) -> Vec<Rect> {
        let (count, gap, least) = (own.len(), row_gap(ctx), target(ctx));
        let even: Vec<_> = (0..count).map(|i| row_slot(r, i, count, gap)).collect();
        let room = r.width - gap * (count - 1) as f32;
        let above = room - least * count as f32;
        if above <= 0. || own.iter().zip(&even).all(|(w, slot)| *w <= slot.width) {
            return even;
        }
        let sum = |all: &[f32]| all.iter().sum::<f32>();
        let (tight, whole) = (sum(small), sum(own));
        // Between the sizes at which the words are whole, all of them shrink alike.
        let part = |from: f32, to: f32, k: f32| from + (to - from) * k;
        let wide = |(small, own): (f32, f32)| {
            if room >= whole {
                own + (room - whole) / count as f32
            } else if room >= tight {
                part(small, own, (room - tight) / (whole - tight))
            } else {
                part(least, small, above / (tight - least * count as f32))
            }
        };
        let mut x = r.x;
        small
            .iter()
            .zip(own)
            .map(|(small, own)| {
                let slot = Rect::new(x, r.y, wide((*small, *own)), r.height);
                x += slot.width + gap;
                slot
            })
            .collect()
    }
    /// Where the raised part is on its way to the chosen segment.
    fn thumb(&self, i: usize, ctx: &UiContext<'_>) -> Rect {
        let at = super::button::sample(&self.slide, i as f32, ctx.theme).max(0.);
        let (a, b) = (
            self.segment_bounds(at.floor() as usize),
            self.segment_bounds((at.ceil() as usize).min(self.options.len() - 1)),
        );
        let goal = self.segment_bounds(i);
        if a.y != goal.y || b.y != goal.y {
            // From one row to the other it does not cross the words between.
            return goal;
        }
        let k = at.fract();
        Rect::new(
            a.x + (b.x - a.x) * k,
            a.y,
            a.width + (b.width - a.width) * k,
            a.height,
        )
    }
    fn pad(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s1_5 * 0.5
    }
    /// Outer track corners.
    #[must_use]
    pub fn track_radii(&self, ctx: &UiContext<'_>) -> CornerRadii {
        CornerRadii::all(ctx.theme.radii.control() + Self::pad(ctx))
    }
    /// Corners concentric with the track.
    #[must_use]
    pub fn thumb_radii(&self, ctx: &UiContext<'_>) -> CornerRadii {
        self.track_radii(ctx).inner(Self::pad(ctx))
    }
    fn hit(&self, pos: Point) -> Option<usize> {
        (0..self.options.len())
            .find(|&i| !self.options[i].disabled && self.segment_bounds(i).contains_half_open(pos))
    }
    fn select(&mut self, i: usize) {
        self.changed |= self.active != Some(i);
        if self.active.is_none() {
            self.slide = slide_at(i);
        }
        self.active = Some(i);
    }
    fn colors(&self, i: usize, ctx: &UiContext<'_>) -> (Color, Color) {
        let p = &ctx.theme.palette;
        if self.active == Some(i) {
            return (
                if self.drag { p.accent_ink } else { p.text },
                p.surface_control,
            );
        }
        if self.hover == Some(i) {
            return (p.text, p.hover);
        }
        (
            if self.options[i].disabled {
                p.muted
            } else {
                p.text
            },
            p.surface_sunken,
        )
    }
}
impl Widget for SegmentedControl {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self.ids.iter().position(|&id| id == target) {
            if self.options[i].disabled {
                return EventResponse::IGNORED;
            }
            return match action {
                AccessAction::Press => pointer_action(self, self.segment_bounds(i).center(), ctx),
                AccessAction::Focus => FOCUS,
                _ => EventResponse::IGNORED,
            };
        }
        let response = keyboard_action(self, target, action, ctx);
        // Unhandled, the host would click the middle of the track and change the choice.
        if target == self.id && matches!(action, AccessAction::Press) && !response.handled {
            return FOCUS;
        }
        response
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = self
            .options
            .iter()
            .map(|a| a.caption().width(ctx))
            .fold(target(ctx), f32::max);
        let count = self.options.len() as f32;
        let width = width * count + row_gap(ctx) * (count - 1.);
        let rows = self.rows(width.min(c.max_width), ctx);
        c.constrain(Size::new(width, Self::height(rows, ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.slots = self.share(r, ctx);
        let nodes = self
            .options
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let (ink, bg) = self.colors(i, ctx);
                LayoutNode::new(
                    self.ids[i],
                    &item.label,
                    WidgetRole::Control,
                    self.segment_bounds(i),
                )
                .with_semantics(
                    Semantics::new(AccessRole::Radio)
                        .named(item.label.clone())
                        .checked(self.active == Some(i))
                        .selected(self.active == Some(i))
                        .disabled(item.disabled),
                )
                .with_interactive(!item.disabled)
                .with_contrast(ink, bg, false)
            })
            .collect();
        let mut group = Semantics::new(AccessRole::RadioGroup);
        if let Some(label) = &self.label {
            group = group.named(label);
        }
        LayoutNode::new(self.id, "Segments", WidgetRole::Control, r)
            .with_semantics(group)
            .with_interactive(self.options.iter().any(|o| !o.disabled))
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let radius = self.track_radii(ctx);
        if ctx.is_focus_visible(self.id) {
            focus(c, self.bounds, radius, ctx);
            if let Some(i) = self.active {
                // The keyboard is on the chosen segment, as arrow keys move it.
                c.mark_focus(self.segment_bounds(i));
            }
        }
        paint_track(c, self.bounds, radius, ctx);
        let pad = Insets::all(Self::pad(ctx));
        if let Some(i) = self.hover.filter(|&i| Some(i) != self.active) {
            c.fill_rounded_rect(
                self.segment_bounds(i).inset(pad),
                self.thumb_radii(ctx),
                ctx.theme.palette.hover,
            );
        }
        if let Some(i) = self.active {
            paint_thumb(c, self.thumb(i, ctx).inset(pad), self.thumb_radii(ctx), ctx);
        }
        let place = |i| self.segment_bounds(i).inset(pad);
        let captions = self.options.iter().map(SegmentOption::caption).enumerate();
        let row = Caption::shared(captions.map(|(i, words)| (words, place(i))), ctx);
        for (i, item) in self.options.iter().enumerate() {
            item.caption()
                .paint(c, place(i), self.colors(i, ctx).0, row, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.interact(e, ctx);
        animate_slide(
            &mut self.slide,
            self.active.unwrap_or_default(),
            e,
            ctx,
            response,
        )
    }
}
impl SegmentedControl {
    fn interact(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(pos);
                self.drag = self.hover.is_some();
                if let Some(i) = self.hover {
                    self.select(i);
                    return FOCUS;
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id) && !self.bounds.contains(pos),
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerMove(p) => {
                let old = self.hover;
                self.hover = self.hit(p);
                if !self.drag {
                    return EventResponse {
                        needs_repaint: old != self.hover,
                        ..EventResponse::IGNORED
                    };
                }
                if let Some(i) = self.hover {
                    self.select(i);
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.drag => {
                self.drag = false;
                self.hover = self.hit(pos);
                if let Some(i) = self.hover {
                    self.select(i);
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let enabled = |n: usize| !self.options[n].disabled;
                let next = match (self.active, key) {
                    (Some(j), _) => navigate(key, j, self.options.len(), enabled),
                    (None, Key::ArrowLeft | Key::ArrowUp | Key::End) => {
                        (0..self.options.len()).rev().find(|&n| enabled(n))
                    }
                    (
                        None,
                        Key::ArrowRight
                        | Key::ArrowDown
                        | Key::Home
                        | Key::Enter
                        | Key::Character(' '),
                    ) => (0..self.options.len()).find(|&n| enabled(n)),
                    _ => None,
                };
                let Some(i) = next else {
                    return EventResponse::IGNORED;
                };
                self.select(i);
            }
            Event::FocusLost => {
                self.drag = false;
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
