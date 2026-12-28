//! The shell owns the feed, stale state, event routing and the accessible group.
//! Each face owns its own layout, gestures and animation clock.
use super::*;

pub(super) trait Face {
    fn arrange(&mut self, ctx: &UiContext<'_>);
    fn act(&mut self, act: Act);
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>);
    fn summary(&self) -> String;
    fn refresh(&mut self) {}
    fn settle(&mut self) {}
    fn moving(&self) -> bool {
        false
    }
    fn interval(&self) -> Option<f32> {
        None
    }
    fn advance(&mut self, _dt: f32) -> bool {
        false
    }
    fn input(&mut self, _e: &Event, _ctx: &UiContext<'_>) -> bool {
        false
    }
}

// Keep the public types concrete. No common gesture or selection model.
macro_rules! face {
    ($name:ident,$item:ident,$state:ty,$doc:literal) => {
        #[doc=$doc]
        pub struct $name {
            id: WidgetId,
            card: GlanceCard,
            name: String,
            controls: Controls,
            readings: Vec<$item>,
            index: usize,
            change: Option<usize>,
            visible: Cell<bool>,
            area: Rect,
            picture: Rect,
            duration: f32,
            state: $state,
        }
        impl $name {
            /// Starts with the first entry. An empty feed shows a dash.
            pub fn new(name: impl Into<String>, readings: impl IntoIterator<Item = $item>) -> Self {
                Self {
                    id: WidgetId::next(),
                    card: GlanceCard::new(),
                    name: crate::untrusted::display_text(&name.into()).into_owned(),
                    controls: Controls::default(),
                    readings: readings.into_iter().collect(),
                    index: 0,
                    change: None,
                    visible: Cell::new(true),
                    area: Rect::ZERO,
                    picture: Rect::ZERO,
                    duration: 0.,
                    state: Default::default(),
                }
            }
            glance_accessors!();
            /// Replace observations, preserving the index where possible.
            pub fn set_readings(&mut self, readings: impl IntoIterator<Item = $item>) {
                self.refresh();
                self.readings = readings.into_iter().collect();
                self.index = self.index.min(self.readings.len().saturating_sub(1));
                self.change = None;
            }
            /// Display a reading without sending a choice to the host.
            pub fn select(&mut self, index: usize) {
                self.refresh();
                self.index = index.min(self.readings.len().saturating_sub(1));
            }
            /// Index of the current observation.
            pub fn selected(&self) -> Option<usize> {
                (self.card.state().has_value() && self.index < self.readings.len())
                    .then_some(self.index)
            }
            /// The last observation chosen by a person.
            pub fn take_change(&mut self) -> Option<usize> {
                self.change.take()
            }
            fn small(&self) -> bool {
                self.card.size() == GlanceSize::Small
            }
            fn large(&self) -> bool {
                self.card.size() == GlanceSize::Large
            }
            fn live(&self) -> bool {
                self.card.state().is_live() && !self.readings.is_empty()
            }
            fn announce(&self) -> String {
                let reading = if self.selected().is_some() {
                    self.summary()
                } else {
                    "—".into()
                };
                spoken([
                    self.name.as_str(),
                    &reading,
                    self.card.state().words().unwrap_or_default(),
                ])
            }
        }
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.id
            }
            fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
                self.card.measure(c)
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                self.card.begin(r, ctx);
                let t = ctx.theme;
                self.area = r.inset(Insets::all(GlanceCard::margin(t)));
                self.duration = if t.motion.reduced {
                    0.
                } else {
                    t.motion.slow_ms
                };
                self.controls.start();
                if !self.live() || self.duration <= 0. {
                    self.settle();
                }
                if self.selected().is_some() {
                    self.arrange(ctx);
                    if !self.live() {
                        self.controls.deactivate();
                    }
                }
                let name = self.announce();
                LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
                    .with_semantics(
                        Semantics::new(AccessRole::Group)
                            .named(&name)
                            .live(crate::LivePoliteness::Polite),
                    )
                    .with_contrast(t.palette.muted, t.palette.surface, false)
                    .with_children(self.controls.nodes())
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                let shown = c.current_clip().intersection(&self.card.bounds()).is_some();
                self.visible.set(shown);
                if !shown {
                    return;
                }
                let t = ctx.theme;
                self.card.paint_card(c, t);
                c.push_clip(self.card.open_area(c.current_clip(), t));
                if self.selected().is_some() {
                    self.paint_face(c, ctx);
                } else {
                    title(c, self.area, &format!("{}  —", self.name), t, 0.5);
                }
                if let Some(words) = self.card.state().words() {
                    let band = bottom(self.area, t.spacing.s6);
                    c.fill_rounded_rect(
                        band,
                        CornerRadii::all(t.radii.md),
                        t.palette.surface_sunken,
                    );
                    note(c, band, words, t, 0.5);
                }
                if self.live() {
                    for key in self.controls.keys_for_paint() {
                        let look = self.controls.look(self.id, key, ctx);
                        let r = self.controls.rect(key);
                        let round = CornerRadii::all(t.radii.control());
                        if look.press || look.hover {
                            c.fill_rounded_rect(
                                r,
                                round,
                                t.palette
                                    .text
                                    .with_alpha(if look.press { 0.18 } else { 0.07 }),
                            );
                        }
                        if look.focus {
                            c.draw_focus_ring(
                                r,
                                round,
                                t.focus_width,
                                t.focus_offset,
                                t.palette.focus,
                            );
                        }
                    }
                }
                c.pop_clip();
            }
            fn wants_tick(&self) -> bool {
                self.visible.get()
                    && (self.card.is_moving() || self.live() && self.duration > 0. && self.moving())
            }
            fn tick_interval_ms(&self) -> Option<f32> {
                if self.wants_tick() && !self.card.is_moving() {
                    self.interval()
                } else {
                    None
                }
            }
            fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
                if ctx.theme.motion.reduced {
                    self.duration = 0.;
                    self.settle();
                }
                let mut response = if self.live() && self.input(e, ctx) {
                    EventResponse::HANDLED_REPAINT
                } else {
                    let (r, act) = self.controls.event(self.id, e, ctx);
                    if self.live() {
                        if let Some(a) = act {
                            self.act(a);
                        }
                    }
                    r
                };
                if let Event::Tick { dt_ms } = e {
                    if self.wants_tick() {
                        response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
                        if self.live() && self.moving() {
                            response.needs_repaint |= self.advance(dt_ms.max(0.));
                        }
                    }
                }
                response.request_tick |= self.wants_tick();
                response
            }
            card_access!();
        }
    };
}
pub(super) use face;

pub(super) fn top(r: Rect, h: f32) -> Rect {
    Rect::new(r.x, r.y, r.width, h)
}
pub(super) fn bottom(r: Rect, h: f32) -> Rect {
    Rect::new(r.x, r.bottom() - h, r.width, h)
}
pub(super) fn left(r: Rect, w: f32) -> Rect {
    Rect::new(r.x, r.y, w, r.height)
}
pub(super) fn right(r: Rect, w: f32) -> Rect {
    Rect::new(r.right() - w, r.y, w, r.height)
}
pub(super) fn row(r: Rect, i: usize, n: usize, gap: f32) -> Rect {
    let step = (r.height + gap) / n as f32;
    Rect::new(r.x, r.y + step * i as f32, r.width, step - gap)
}
pub(super) fn column(r: Rect, i: usize, n: usize, gap: f32) -> Rect {
    let step = (r.width + gap) / n as f32;
    Rect::new(r.x + step * i as f32, r.y, step - gap, r.height)
}
pub(super) fn note(c: &mut Canvas<'_>, r: Rect, s: &str, t: &Theme, a: f32) {
    text(
        c,
        t,
        r,
        s,
        (t.type_scale.label, FontWeight::Medium),
        t.palette.muted,
        a,
    );
}
pub(super) fn value(c: &mut Canvas<'_>, r: Rect, s: &str, t: &Theme, a: f32) {
    text(
        c,
        t,
        r,
        s,
        (t.type_scale.copy_lg, FontWeight::SemiBold),
        t.palette.text,
        a,
    );
}
pub(super) fn title(c: &mut Canvas<'_>, r: Rect, s: &str, t: &Theme, a: f32) {
    text(
        c,
        t,
        r,
        s,
        (t.type_scale.heading, FontWeight::SemiBold),
        t.palette.text,
        a,
    );
}
pub(super) fn tile(c: &mut Canvas<'_>, r: Rect, on: bool, t: &Theme) {
    let p = &t.palette;
    let round = CornerRadii::all(t.radii.md);
    c.fill_rounded_rect(r, round, p.surface_sunken);
    if on {
        c.stroke_rounded_rect(r, round, t.input_border_width(), p.accent);
    }
}
pub(super) fn scale(r: Rect) -> f32 {
    (r.width / 144.).min(r.height / 100.)
}
pub(super) fn point(r: Rect, x: f32, y: f32) -> Point {
    let k = scale(r);
    Point::new(r.center().x + x * k, r.center().y + (y - 50.) * k)
}
pub(super) fn target(r: Rect, p: Point, d: f32) -> Rect {
    let x = (p.x - d * 0.5).max(r.x).min(r.right() - d);
    let y = (p.y - d * 0.5).max(r.y).min(r.bottom() - d);
    Rect::new(x, y, d, d)
}

// Fit a narrower instrument on the common drafting grid, keeping its centre fixed.
// The same rectangle is used to locate the pointer on its moving parts.
pub(super) fn fit(r: Rect, span: f32) -> Rect {
    let width = r.width * 144. / span;
    Rect::new(r.center().x - width * 0.5, r.y, width, r.height)
}

// Keep the vector commands for one illustration. The recorder checks its clip,
// transform and layer on insertion. A pixmap always takes the direct path.
#[derive(Default)]
pub(super) struct Still(std::cell::RefCell<Option<Box<Recorded>>>);
struct Recorded {
    theme: Theme,
    area: Rect,
    scale: f32,
    state: std::mem::Discriminant<GlanceState>,
    index: usize,
    commands: crate::scene::SceneFragment,
}
impl Still {
    pub(super) fn paint(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        t: &Theme,
        card: &GlanceCard,
        index: usize,
        draw: impl FnOnce(&mut Canvas<'_>),
    ) {
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        let Some(mark) = c.begin_group() else {
            draw(c);
            return;
        };
        let scale = c.scale_factor();
        let state = std::mem::discriminant(card.state());
        if self.0.borrow().as_ref().is_some_and(|p| {
            p.index == index
                && p.area == r
                && p.scale == scale
                && p.state == state
                && p.theme == *t
                && c.insert_fragment(&p.commands)
        }) {
            return;
        }
        draw(c);
        if let Some(commands) = c.end_group(mark) {
            self.0.replace(Some(Box::new(Recorded {
                theme: t.clone(),
                area: r,
                scale,
                state,
                index,
                commands,
            })));
        }
    }
}
