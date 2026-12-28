//! Field notes share input and lettering. Each subject lays out its own drawing.
use super::*;
use crate::font;
use crate::widgets::glance::home_parts::{band, ink_on};
mod making;
mod outdoors;
mod practice;
pub use making::*;
pub use outdoors::*;
pub use practice::*;

fn room(card: &GlanceCard, t: &Theme) -> Rect {
    let mut r = card.content(t);
    if !card.state().is_live() {
        r.height = (r.height - t.spacing.s6).max(0.);
    }
    r
}
fn line(t: &Theme) -> f32 {
    font::line_height(t.type_scale.label)
}
fn strong(c: &mut Canvas<'_>, r: Rect, s: &str, t: &Theme, align: f32) {
    let a = t.type_scale;
    let weight = FontWeight::SemiBold;
    let size = [a.display * 1.5, a.display, a.heading, a.copy_lg, a.copy]
        .into_iter()
        .find(|v| {
            font::line_height(*v) <= r.height && font::measure_text(s, *v, weight).width <= r.width
        })
        .unwrap_or(a.label);
    text(c, r, s, (size, weight), t.palette.text, align);
}
fn button(c: &mut Canvas<'_>, r: Rect, label: &str, t: &Theme) {
    c.fill_rounded_rect(
        r,
        CornerRadii::all(t.radii.control()),
        t.palette.surface_sunken,
    );
    text(
        c,
        r,
        label,
        (t.type_scale.copy, FontWeight::SemiBold),
        t.palette.text,
        0.5,
    );
}
fn relative(r: Rect, p: Point) -> Point {
    Point::new(
        r.x + p.x.clamp(0., 1.) * r.width,
        r.y + p.y.clamp(0., 1.) * r.height,
    )
}

// A single adjustable item keeps even a long feed to one Tab stop. Defer changes
// until release so a thumb starting a vertical page scroll doesn't select a zone.
#[derive(Default)]
struct Browse {
    track: Rect,
    drag: Option<(Point, Point)>,
    threshold: f32,
    phase: f32,
}
impl Browse {
    fn bind(
        &mut self,
        controls: &mut Controls,
        name: &str,
        r: Rect,
        range: (usize, usize),
        spoken: String,
        t: &Theme,
    ) {
        let (index, count) = range;
        if count < 2 {
            return;
        }
        self.threshold = t.spacing.s5;
        // The phone treats a square slider as a two-axis pad. Keep this
        // horizontal control wide so vertical drags always go to the page.
        let r = bottom(r, r.height.min(r.width * 0.79));
        controls.add(
            0,
            r,
            name,
            Deed::Turn([index as f64, 0., (count - 1) as f64, 1.], spoken),
            true,
        );
        // Let the phone's gesture recognizer decide when a press becomes a scroll.
        controls.grip(Rect::ZERO);
    }
    fn choice(
        &mut self,
        a: Act,
        r: Rect,
        index: usize,
        count: usize,
        tap: impl FnOnce(Point) -> Option<usize>,
    ) -> Option<usize> {
        let last = count.checked_sub(1)?;
        let next = match a {
            Act::Drag(_, p) => {
                let start = self.drag.map_or(p, |d| d.0);
                self.drag = Some((start, p));
                return None;
            }
            Act::Drop(_) => {
                let (a, b) = self.drag.take()?;
                let dx = b.x - a.x;
                if (b.y - a.y).abs() > self.threshold.max(dx.abs()) {
                    return None;
                }
                if dx.abs() >= self.threshold {
                    if dx < 0. {
                        (index + 1) % count
                    } else if index == 0 {
                        last
                    } else {
                        index - 1
                    }
                } else if r.contains_half_open(b) {
                    tap(b)?
                } else {
                    return None;
                }
            }
            Act::Undo(_) => {
                self.drag = None;
                return None;
            }
            Act::Step(_, by) => (index as f64 + by) as usize,
            Act::End(_, end) => {
                if end {
                    last
                } else {
                    0
                }
            }
            Act::Set(_, at) => at.round() as usize,
            _ => return None,
        }
        .min(last);
        (next != index).then_some(next)
    }
}
fn dots(c: &mut Canvas<'_>, r: Rect, i: usize, n: usize, t: &Theme) {
    if n < 2 {
        return;
    }
    let step = (r.width / n as f32).min(t.spacing.s3);
    let y = r.center().y;
    if step < t.spacing.s1 {
        let x = r.x + r.width * i as f32 / (n - 1) as f32;
        c.draw_line(
            Point::new(r.x, y),
            Point::new(r.right(), y),
            t.border_width(),
            t.palette.muted,
        );
        c.fill_circle(Point::new(x, y), t.spacing.s1, t.palette.text);
        return;
    }
    for j in 0..n {
        let x = r.center().x + (j as f32 - (n - 1) as f32 * 0.5) * step;
        c.fill_circle(
            Point::new(x, y),
            if i == j { t.spacing.s1 } else { t.spacing.s0_5 },
            if i == j {
                t.palette.text
            } else {
                t.palette.muted
            },
        );
    }
}

struct Page {
    headline: String,
    caption: String,
    detail: String,
    action: &'static str,
    icon: IconName,
}

trait Subject: Sized {
    const FLIP: bool = false;
    const KEEP_SIDE: bool = false;
    fn description(&self, p: &Page) -> String {
        spoken([p.headline.as_str(), &p.caption, &p.detail])
    }
    fn page(&self, all: &[Self], index: usize, back: bool) -> Page;
    fn picture(
        &self,
        all: &[Self],
        index: usize,
        back: bool,
        f: &mut Field<'_, '_>,
        ink: Tones<'_>,
        size: GlanceSize,
    );
}

// The small card is a single target. The wide layout keeps the action
// beside the picture, and the tall one leaves a full line for context.
macro_rules! notebook {
    ($name:ident,$item:ident,$doc:literal) => {
        face!($name, $item, bool, $doc);
        impl $name {
            fn page(&self) -> Page {
                self.readings[self.index].page(&self.readings, self.index, self.state)
            }
            fn panel(&self, t: &Theme) -> Panel {
                Panel::new(
                    self.card.content(t),
                    self.card.size(),
                    self.live() && ($item::FLIP || self.readings.len() > 1),
                    !self.card.state().is_live(),
                    t,
                )
            }
        }
        impl Face for $name {
            fn summary(&self) -> String {
                self.readings[self.index].description(&self.page())
            }
            fn refresh(&mut self) {
                if !$item::KEEP_SIDE {
                    self.state = false;
                }
            }
            fn arrange(&mut self, ctx: &UiContext<'_>) {
                let panel = self.panel(ctx.theme);
                self.picture = panel.art;

                if !panel.action.is_empty() {
                    self.controls
                        .add(0, panel.action, self.page().action, Deed::Press, true);
                }
            }
            fn act(&mut self, a: Act) {
                if matches!(a, Act::Press(0)) && self.live() {
                    if $item::FLIP {
                        self.state = !self.state;
                    } else {
                        self.index = (self.index + 1) % self.readings.len();
                        self.change = Some(self.index);
                    }
                }
            }
            fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                let t = ctx.theme;
                let panel = self.panel(t);
                if !self.picture.is_empty() {
                    c.push_clip(self.picture);
                    self.readings[self.index].picture(
                        &self.readings,
                        self.index,
                        self.state,
                        &mut field(c, self.picture),
                        Tones::new(t, &self.card),
                        self.card.size(),
                    );
                    c.pop_clip();
                }
                panel.letter(c, t, &self.name, self.page(), self.small(), self.large());
            }
        }
    };
}
use notebook;

struct Panel {
    art: Rect,
    words: Rect,
    action: Rect,
}
impl Panel {
    fn new(mut r: Rect, size: GlanceSize, live: bool, old: bool, t: &Theme) -> Self {
        let s = t.spacing;
        let line = font::line_height(t.type_scale.label).ceil();
        if old {
            r.height -= s.s6;
        }
        let mut art = r;
        let mut words;
        let mut action = Rect::ZERO;
        let button = t.control_heights.touch.max(line);
        match size {
            GlanceSize::Small => {
                if live {
                    action = r;
                }
                words = bottom(r, (line * 2. + s.s2).min(r.height));
                art.height = (words.y - r.y).max(0.);
            }
            GlanceSize::Medium => {
                words = left(r, r.width * 0.48);
                art = right(r, r.width - words.width - s.s2);
                if live {
                    action = bottom(words, button);
                    words.height -= button + s.s1_5;
                }
            }
            GlanceSize::Large => {
                if live {
                    action = bottom(r, button);
                    r.height -= button + s.s2;
                }
                // Keep the subject above the illustration and the reading near the action.
                art.y += line;
                words = bottom(r, (line * 3. + s.s6.max(line + s.s1)).min(r.height));
                art.height = (words.y - art.y - s.s1).max(0.);
            }
        }
        Self { art, words, action }
    }
    fn letter(&self, c: &mut Canvas<'_>, t: &Theme, name: &str, p: Page, small: bool, big: bool) {
        let mut r = self.words;
        let s = t.spacing;
        let line = font::line_height(t.type_scale.label).ceil();
        if !self.action.is_empty() {
            let a = self.action;
            let d = s.s5;
            let icon = Rect::new(a.right() - d, r.y + (r.height - line - d) * 0.5, d, d);
            if small {
                draw_icon(c, icon, p.icon, t.input_border_width(), t.palette.text);
            } else {
                c.fill_rounded_rect(
                    a,
                    CornerRadii::all(t.radii.control()),
                    t.palette.surface_sunken,
                );
                let inner = a.inset(Insets::symmetric(s.s2, 0.));
                let room = inner.width - d - s.s1;
                let show_icon =
                    font::measure_text(p.action, t.type_scale.label, FontWeight::SemiBold).width
                        <= room;
                let label = if show_icon { left(inner, room) } else { inner };
                text(
                    c,
                    label,
                    p.action,
                    (t.type_scale.label, FontWeight::SemiBold),
                    t.palette.text,
                    0.,
                );
                if show_icon {
                    draw_icon(
                        c,
                        Rect::new(inner.right() - d, inner.center().y - d * 0.5, d, d),
                        p.icon,
                        t.input_border_width(),
                        t.palette.text,
                    );
                }
            }
        }
        if big {
            note(
                c,
                Rect::new(r.x, self.art.y - line, r.width, line),
                name,
                t,
                0.,
            );
        } else if !small && r.height >= line * 3. + s.s1 {
            note(c, top(r, line), name, t, 0.);
            r.y += line;
            r.height -= line;
        }
        if big && r.height >= 3. * line {
            let width = |words: &str| {
                font::measure_text(words, t.type_scale.label, FontWeight::Medium).width
            };
            let mut detail = p.detail.as_str();
            if width(detail) > r.width && r.height >= 4. * line {
                // Keep a number and its unit together when a detail wraps.
                if let Some((first, last)) = detail
                    .match_indices(" · ")
                    .map(|(i, sep)| (&detail[..i], &detail[i + sep.len()..]))
                    .min_by_key(|(a, b)| a.len().abs_diff(b.len()))
                    .filter(|(a, b)| width(a) <= r.width && width(b) <= r.width)
                {
                    note(c, bottom(r, line), last, t, 0.);
                    r.height -= line;
                    detail = first;
                }
            }
            note(c, bottom(r, line), detail, t, 0.);
            r.height -= line;
        }
        if r.height >= 2. * line {
            note(c, bottom(r, line), &p.caption, t, 0.);
            r.height -= line;
        }
        if small && !self.action.is_empty() {
            r.width -= s.s5 + s.s1;
        }
        let weight = FontWeight::SemiBold;
        let fonts = t.type_scale;
        let best = if small { fonts.heading } else { fonts.display };
        let font = [best, fonts.heading, fonts.copy_lg, fonts.copy]
            .into_iter()
            .find(|v| {
                font::line_height(*v) <= r.height
                    && font::measure_text(&p.headline, *v, weight).width <= r.width
            })
            .unwrap_or(fonts.label);
        text(c, r, &p.headline, (font, weight), t.palette.text, 0.);
    }
}
