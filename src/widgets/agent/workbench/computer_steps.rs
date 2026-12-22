//! [`ComputerSteps`]: what an agent did on a screen, step by step.
use super::super::common::{Chrome, Doc, Metrics, Model, Shell, Stop, metrics, model_widget};
use super::{
    MAX_TEXT, announce, bounded, button_width, count, image_generation::shrink, one_line,
    target_gap, width_of,
};
use crate::{
    AccessRole, Canvas, CornerRadii, Event, EventResponse, FontWeight, IconName, Key, Point, Rect,
    Semantics, Theme, UiContext, Widget, font,
    scene::ImageData,
    widgets::{AgentPointer, ButtonVariant, PointerStyle},
};
use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

/// Most steps kept; the oldest go first.
const MAX_STEPS: usize = 500;
/// Time one step stays on the stage while playing.
const DWELL_MS: f32 = 1600.;
/// When the pointer has arrived and presses.
const PRESS_MS: f32 = 320.;
/// Longer edge of a thumbnail in pixels.
const THUMB: u32 = 240;

const STATUS: u64 = 1;
const STOP: u64 = 2;
const PREVIOUS: u64 = 3;
const PLAY: u64 = 4;
const NEXT: u64 = 5;
const LIVE: u64 = 6;
const STAGE: u64 = 7;
const STEP: u64 = 1000;

/// What an agent did in one [`ComputerStep`].
#[derive(Clone, Debug, PartialEq)]
pub enum StepAction {
    /// Looked at the screen without touching it.
    Look,
    /// Opened an address or an app.
    Open(String),
    /// Clicked something, named by what it says.
    Click(String),
    /// Typed this text.
    Type(String),
    /// Typed something that must not be shown, such as a password.
    TypeHidden,
    /// Pressed a key or a shortcut.
    Press(String),
    /// Scrolled; positive `y` is down and positive `x` is right.
    Scroll(Point),
}

impl StepAction {
    /// `clicked “Save”`
    fn sentence(&self) -> String {
        let quoted = |verb: &str, what: &str| {
            let what = one_line(what);
            if what.is_empty() {
                verb.to_owned()
            } else {
                format!("{verb} “{what}”")
            }
        };
        match self {
            Self::Look => "looked at the screen".into(),
            Self::Open(what) => format!("opened {}", one_line(what)),
            Self::Click(what) => quoted("clicked", what),
            Self::Type(what) => quoted("typed", what),
            Self::TypeHidden => "typed hidden text".into(),
            Self::Press(what) => format!("pressed {}", one_line(what)),
            Self::Scroll(by) if by.y < 0. => "scrolled up".into(),
            Self::Scroll(by) if by.y > 0. => "scrolled down".into(),
            Self::Scroll(by) if by.x < 0. => "scrolled left".into(),
            Self::Scroll(_) => "scrolled right".into(),
        }
    }
    fn icon(&self) -> IconName {
        match self {
            Self::Look => IconName::Laptop,
            Self::Open(_) => IconName::ExternalLink,
            Self::Click(_) => IconName::Circle,
            Self::Type(_) | Self::TypeHidden => IconName::Edit,
            Self::Press(_) => IconName::Reply,
            Self::Scroll(by) if by.y < 0. => IconName::ArrowUp,
            Self::Scroll(_) => IconName::ArrowDown,
        }
    }
}

/// One thing an agent did, with the screen as it was at that moment.
#[derive(Clone, Debug, PartialEq)]
pub struct ComputerStep {
    action: StepAction,
    image: Option<Arc<ImageData>>,
    thumb: Option<Arc<ImageData>>,
    at: Option<Point>,
    note: String,
    failed: Option<String>,
}

impl ComputerStep {
    /// A step without a picture yet.
    #[must_use]
    pub fn new(action: StepAction) -> Self {
        Self {
            action,
            image: None,
            thumb: None,
            at: None,
            note: String::new(),
            failed: None,
        }
    }
    /// The screenshot the agent acted on. A small copy for the film strip is made here.
    #[must_use]
    pub fn with_image(mut self, image: Arc<ImageData>) -> Self {
        self.thumb = shrink(&image, THUMB).or_else(|| Some(Arc::clone(&image)));
        self.image = Some(image);
        self
    }
    /// Where it happened, as fractions of the screenshot from its top left corner.
    #[must_use]
    pub fn at(mut self, x: f32, y: f32) -> Self {
        self.at =
            (x.is_finite() && y.is_finite()).then(|| Point::new(x.clamp(0., 1.), y.clamp(0., 1.)));
        self
    }
    /// Why the agent did it.
    #[must_use]
    pub fn with_note(mut self, note: impl AsRef<str>) -> Self {
        self.note = bounded(note.as_ref(), MAX_TEXT.min(2000));
        self
    }
    /// Marks the step as failed, with the reason.
    #[must_use]
    pub fn with_failed(mut self, reason: impl AsRef<str>) -> Self {
        self.failed = Some(bounded(reason.as_ref(), MAX_TEXT.min(2000)));
        self
    }
}

/// Something a [`ComputerSteps`] reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComputerStepsEvent {
    /// Stop the agent now.
    Stop,
    /// The person went to this step, counted from 0.
    Selected(usize),
}

/// The steps an agent took on a screen: the screenshot with the marked click, what it did in
/// words, and a film strip to walk or play through.
///
/// While the agent runs, the newest step is followed until the person looks back; a button then
/// leads to the newest one again. Left and Right walk the steps from anywhere in the widget.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut steps = ComputerSteps::new(vec![]).with_running(true);
/// steps.push(ComputerStep::new(StepAction::Open("example.com".into())));
/// steps.push(ComputerStep::new(StepAction::Click("Save".into())).at(0.8, 0.1));
/// if steps.take_event() == Some(ComputerStepsEvent::Stop) {
///     steps.set_running(false);
/// }
/// ```
#[derive(Debug)]
pub struct ComputerSteps {
    shell: Shell,
    title: String,
    steps: Vec<ComputerStep>,
    /// Steps dropped from the front, so numbers stay true.
    dropped: usize,
    current: usize,
    follow: bool,
    running: bool,
    playing: bool,
    /// Milliseconds the current step has been on the stage while playing.
    dwell: f32,
    pressed: bool,
    pointer: Rc<RefCell<AgentPointer>>,
    events: VecDeque<ComputerStepsEvent>,
}

impl ComputerSteps {
    /// Shows `steps`, starting at the newest.
    #[must_use]
    pub fn new(steps: Vec<ComputerStep>) -> Self {
        let mut this = Self {
            shell: Shell::new(),
            title: "Screen steps".into(),
            steps: Vec::new(),
            dropped: 0,
            current: 0,
            follow: true,
            running: false,
            playing: false,
            dwell: 0.,
            pressed: true,
            pointer: Rc::new(RefCell::new(arrow())),
            events: VecDeque::new(),
        };
        for step in steps {
            this.push(step);
        }
        this
    }
    /// Replaces the heading.
    #[must_use]
    pub fn with_title(mut self, title: impl AsRef<str>) -> Self {
        self.title = one_line(title.as_ref());
        self
    }
    /// Says whether the agent is still working.
    #[must_use]
    pub fn with_running(mut self, running: bool) -> Self {
        self.set_running(running);
        self
    }
    /// Says whether the agent is still working. The stop button is there while it is.
    pub fn set_running(&mut self, running: bool) {
        self.running = running;
    }
    /// Adds the newest step and shows it, unless the person is looking at an earlier one.
    pub fn push(&mut self, step: ComputerStep) {
        if self.steps.len() >= MAX_STEPS {
            self.steps.remove(0);
            self.dropped += 1;
            self.current = self.current.saturating_sub(1);
        }
        self.steps.push(step);
        if self.follow && !self.playing {
            self.show(self.steps.len() - 1);
        }
    }
    /// Shows step `index`, counted from 0.
    pub fn select(&mut self, index: usize) {
        let index = index
            .saturating_sub(self.dropped)
            .min(self.steps.len().saturating_sub(1));
        self.playing = false;
        self.follow = index + 1 == self.steps.len();
        self.show(index);
    }
    /// The step on the stage, counted from 0.
    #[must_use]
    pub fn current(&self) -> Option<usize> {
        (!self.steps.is_empty()).then_some(self.current + self.dropped)
    }
    /// Plays the steps from the one shown, or from the start when the last one is shown.
    pub fn play(&mut self) {
        if self.steps.len() < 2 {
            return;
        }
        if self.current + 1 == self.steps.len() {
            self.show(0);
        }
        self.dwell = 0.;
        self.playing = true;
        self.follow = false;
    }
    /// Stays on the step shown.
    pub fn pause(&mut self) {
        self.playing = false;
        self.follow = self.current + 1 == self.steps.len();
        // Nothing moves from here on, so the pointer is where it was going.
        self.show(self.current);
    }
    /// Whether the steps are being played.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }
    /// The next thing the person asked for.
    pub fn take_event(&mut self) -> Option<ComputerStepsEvent> {
        self.events.pop_front()
    }

    fn show(&mut self, index: usize) {
        self.current = index;
        self.dwell = 0.;
        self.pressed = true;
        if let (Some(at), Ok(mut p)) = (
            self.steps.get(index).and_then(|s| s.at),
            self.pointer.try_borrow_mut(),
        ) {
            // A new one, so that no half-finished click stays on the picture.
            *p = arrow();
            p.set_position(at);
        }
    }
    fn go(&mut self, index: usize) {
        let before = self.current;
        self.select(index + self.dropped);
        if self.current != before {
            let now = self.current + self.dropped;
            self.events.push_back(ComputerStepsEvent::Selected(now));
        }
    }
    /// `Step 3 of 8, clicked “Save”.` with note and failure.
    fn caption(&self) -> String {
        let Some(s) = self.steps.get(self.current) else {
            return if self.running {
                "Waiting for the first step".into()
            } else {
                "No steps were recorded".into()
            };
        };
        let (n, of) = (
            self.current + self.dropped + 1,
            self.steps.len() + self.dropped,
        );
        let mut out = format!("Step {n} of {of}, {}", s.action.sentence());
        if let Some(why) = &s.failed {
            out.push_str(". Failed: ");
            out.push_str(why);
        }
        if !s.note.is_empty() {
            out.push_str(". ");
            out.push_str(&s.note);
        }
        out
    }

    /// The screen, as large as the width allows.
    fn stage(&self, d: &mut Doc, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let step = self.steps.get(self.current);
        let image = step.and_then(|s| s.image.clone());
        let place = step.and_then(|s| s.at);
        let radius = t.radii.md;
        let screen = image.as_ref().map_or_else(|| r, |i| contain(i, r));
        if screen.width < r.width - 1. {
            d.rect(r, radius, Some(t.palette.surface_sunken), None);
        }
        let pointer = Rc::clone(&self.pointer);
        d.draw(move |c, ctx| {
            let t = ctx.theme;
            let radii = CornerRadii::all(radius);
            match &image {
                Some(i) => c.draw_shared_image(i, screen, screen, radii, 1.),
                None => blank_screen(c, r, t),
            }
            if let Some(at) = place {
                if let Ok(mut p) = pointer.try_borrow_mut() {
                    c.push_clip(screen);
                    target(c, project(screen, at), t.spacing.s3, t);
                    p.layout(screen, ctx);
                    p.paint(c, ctx);
                    c.pop_clip();
                }
            }
            c.stroke_rounded_rect(screen, radii, t.border_width(), t.palette.border_strong);
        });
        let s = Semantics::new(AccessRole::Image).with_text_value(self.caption());
        d.stop(
            Stop::new(STAGE, r, "Screenshot")
                .passive(AccessRole::Image)
                .semantics(s),
        );
    }

    /// Thumbnails around the current step.
    fn strip(&self, d: &mut Doc, x: f32, y: f32, w: f32, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let gap = target_gap(ctx).max(s.s2);
        let least = s.s8 * 2.5;
        let n = self.steps.len();
        let fit = (((w + gap) / (least + gap)).floor() as usize).clamp(1, 9);
        let tw = if n >= fit {
            (w - gap * (fit - 1) as f32) / fit as f32
        } else {
            least + s.s4
        };
        let th = (tw * 0.625).round();
        let label = font::line_height(t.type_scale.label);
        // The current one stays in the middle where there are steps on both sides.
        let from = self
            .current
            .saturating_sub(fit / 2)
            .min(n.saturating_sub(fit));
        for (k, step) in self.steps.iter().enumerate().skip(from).take(fit) {
            let on = k == self.current;
            // The number of the step, which stays when old ones are dropped.
            let key = STEP + (k + self.dropped) as u64;
            let left = x + (k - from) as f32 * (tw + gap);
            let r = Rect::new(left, y, tw, th);
            let hot = self.shell.nav.hover == Some(key);
            let image = step.thumb.clone();
            let at = step.at;
            let radius = t.radii.sm;
            let edge = if hot { p.text } else { p.border_strong };
            let line = t.border_width();
            d.rect(r, radius, Some(p.surface_sunken), None);
            d.draw(move |c, ctx| {
                let t = ctx.theme;
                let radii = CornerRadii::all(radius);
                let screen = image.as_ref().map_or(r, |i| contain(i, r));
                match &image {
                    Some(i) => c.draw_shared_image(i, screen, r, radii, 1.),
                    None => blank_screen(c, r, t),
                }
                if let Some(at) = at {
                    c.push_clip(r);
                    let at = project(screen, at);
                    c.fill_circle(at, t.spacing.s1 + t.focus_width, t.palette.surface);
                    c.fill_circle(at, t.spacing.s1, t.palette.accent);
                    c.pop_clip();
                }
                c.stroke_rounded_rect(r, radii, line, edge);
                if on {
                    // Outside the picture, so that it shows on a screenshot of any color.
                    let w = t.focus_width;
                    let ring = r.inflate(w * 1.5);
                    let radii = CornerRadii::all(radius + w * 1.5);
                    c.stroke_rounded_rect(ring, radii, w, t.palette.accent_ink);
                }
            });
            let number = (k + self.dropped + 1).to_string();
            let under = Rect::new(r.x, r.bottom() + s.s1_5, r.width, label);
            let side = t.type_scale.label;
            let icon = Rect::new(under.x, under.center().y - side * 0.5, side, side);
            let ink = if on { p.text } else { p.muted };
            let (glyph, glyph_ink) = if step.failed.is_some() {
                (IconName::AlertCircle, p.danger)
            } else {
                (step.action.icon(), ink)
            };
            d.icon(icon, glyph, glyph_ink);
            let text = Rect::new(
                icon.right() + s.s1,
                under.y,
                under.right() - icon.right() - s.s1,
                label,
            );
            if on {
                d.strong(text, &number, side, ink);
            } else {
                d.text(text, &number, side, ink);
            }
            let mut name = format!("Step {number}, {}", step.action.sentence());
            if step.failed.is_some() {
                name.push_str(", failed");
            }
            let hit = Rect::new(r.x, r.y, tw, th + s.s1_5 + label);
            d.stop(
                Stop::new(key, hit, name)
                    .semantics(Semantics::new(AccessRole::Button).pressed(on))
                    .arrow(),
            );
        }
        th + s.s1_5 + label
    }

    /// The buttons below the thumbnails. Returns the height used.
    fn controls(
        &self,
        d: &mut Doc,
        x: f32,
        y: f32,
        w: f32,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let t = ctx.theme;
        let p = &t.palette;
        let gap = target_gap(ctx);
        let n = self.steps.len();
        let last = self.current + 1 >= n;
        let at = |i: usize| Rect::new(x + i as f32 * (m.row + gap), y, m.row, m.row);
        d.stop(
            Stop::new(PREVIOUS, at(0), "Previous step")
                .chrome(Chrome::Icon(IconName::ChevronLeft))
                .disabled(self.current == 0),
        );
        let play = at(1);
        let name = match (self.playing, last) {
            (true, _) => "Pause",
            (false, true) => "Play from the start",
            (false, false) => "Play",
        };
        let stop = Stop::new(PLAY, play, name).disabled(n < 2);
        if self.playing {
            // Two bars; the icon set has no pause.
            d.stop(
                stop.chrome(Chrome::Button(ButtonVariant::Ghost))
                    .labelled(""),
            );
            let ink = p.text;
            let (bw, bh) = (t.spacing.s1, t.spacing.s3);
            d.draw(move |c, _| {
                let o = play.center();
                let radii = CornerRadii::all(bw * 0.25);
                for dx in [-bw * 1.25, bw * 0.25] {
                    let bar = Rect::new(o.x + dx, o.y - bh * 0.5, bw, bh);
                    c.fill_rounded_rect(bar, radii, ink);
                }
            });
        } else {
            d.stop(stop.chrome(Chrome::Icon(IconName::Play)));
        }
        d.stop(
            Stop::new(NEXT, at(2), "Next step")
                .chrome(Chrome::Icon(IconName::ChevronRight))
                .disabled(last),
        );
        let place = format!(
            "{} of {}",
            self.current + self.dropped + 1,
            n + self.dropped
        );
        let px = at(2).right() + t.spacing.s2;
        let room = (x + w - px).max(0.);
        let place_w = width_of(&place, m.copy, FontWeight::Medium).min(room);
        d.text(Rect::new(px, y, place_w, m.row), &place, m.copy, p.muted);
        let mut height = m.row;
        if self.running && !last {
            let text = "Newest";
            let bw = button_width(text, m, ctx);
            // A narrow window has no room beside the count, so the button gets its own row.
            let r = if place_w + gap.max(t.spacing.s2) + bw <= room {
                Rect::new(x + w - bw, y, bw, m.row)
            } else {
                height += gap.max(t.spacing.s2) + m.row;
                Rect::new(x, y + height - m.row, w, m.row)
            };
            d.stop(
                Stop::new(LIVE, r, "Show the newest step")
                    .labelled(text)
                    .chrome(Chrome::Button(ButtonVariant::Secondary)),
            );
        }
        height
    }
}

/// The pointer that shows where the agent acted.
fn arrow() -> AgentPointer {
    let mut pointer = AgentPointer::new("");
    pointer.set_style(PointerStyle::Arrow);
    pointer
}

/// `image` as large as fits in `r`, centered.
fn contain(image: &ImageData, r: Rect) -> Rect {
    let (w, h) = (image.width().max(1) as f32, image.height().max(1) as f32);
    let k = (r.width / w).min(r.height / h);
    let (w, h) = (w * k, h * k);
    Rect::new(r.center().x - w * 0.5, r.center().y - h * 0.5, w, h)
}
fn project(screen: Rect, p: Point) -> Point {
    Point::new(
        screen.x + p.x * screen.width,
        screen.y + p.y * screen.height,
    )
}
/// Ring around the place of an action, readable on any screenshot.
fn target(c: &mut Canvas<'_>, at: Point, radius: f32, t: &Theme) {
    let p = &t.palette;
    let w = t.focus_width;
    for (r, line, ink) in [(radius + w, w * 2., p.surface), (radius, w, p.accent)] {
        let ring = Rect::new(at.x - r, at.y - r, r * 2., r * 2.);
        c.stroke_rounded_rect(ring, CornerRadii::all(r), line, ink);
    }
}
/// A drawn window for a step whose screenshot is missing.
fn blank_screen(c: &mut Canvas<'_>, r: Rect, t: &Theme) {
    let p = &t.palette;
    let k = (r.width / 24.).min(t.spacing.s4);
    let ink = p.border;
    let window = r.inflate(-k * 1.5);
    let radii = CornerRadii::all(k * 0.5);
    c.fill_rounded_rect(window, radii, p.surface);
    c.stroke_rounded_rect(window, radii, t.border_width(), ink);
    let bar = window.y + k * 1.5;
    c.fill_rect(
        Rect::new(window.x, bar, window.width, t.border_width()),
        ink,
    );
    for i in 0..3 {
        let at = Point::new(window.x + k * (0.9 + i as f32 * 0.9), window.y + k * 0.75);
        c.fill_circle(at, k * 0.25, ink);
    }
    for (i, share) in [0.5, 0.8, 0.65, 0.3].into_iter().enumerate() {
        let y = bar + k * (1. + i as f32 * 1.2);
        if y + k * 1.5 < window.bottom() {
            let line = Rect::new(window.x + k, y, (window.width - k * 2.) * share, k * 0.5);
            c.fill_rounded_rect(line, CornerRadii::all(k * 0.25), p.border_subtle);
        }
    }
}

impl Model for ComputerSteps {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "ComputerSteps"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(&self.title)
            .described(count(self.steps.len() + self.dropped, "step", "steps"))
    }
    fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 18.
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;

        let line = font::line_height(m.copy);
        let bw = if self.running {
            button_width("Stop", &m, ctx) + m.icon + s.s1_5
        } else {
            -s.s3
        };
        let head = line + font::line_height(m.label);
        let head_h = head.max(if self.running { m.row } else { 0. });
        let top = y + (head_h - head) * 0.5;
        let text_w = (iw - bw - s.s3).max(1.);
        d.strong(Rect::new(x, top, text_w, line), &self.title, m.copy, p.text);
        let state = match (self.running, self.playing, self.steps.len() + self.dropped) {
            (true, _, 0) => "Working, no steps yet".to_owned(),
            (true, _, n) => format!("Working, {}", count(n, "step", "steps")),
            (false, true, n) => format!("Playing {}", count(n, "step", "steps")),
            (false, _, n) => count(n, "step", "steps"),
        };
        let status = Rect::new(x, top + line, text_w, font::line_height(m.label));
        d.text(status, &state, m.label, p.muted);
        // The caption below announces every step, so this says only whether the agent works.
        let says = match (self.running, self.playing) {
            (true, _) => "Working",
            (false, true) => "Playing",
            (false, false) => "Not working",
        };
        announce(&mut d, STATUS, status, says);
        if self.running {
            let r = Rect::new(x + iw - bw, y + (head_h - m.row) * 0.5, bw, m.row);
            d.stop(
                Stop::new(STOP, r, "Stop the agent")
                    .labelled("")
                    .chrome(Chrome::Button(ButtonVariant::Danger)),
            );
            let inner = r.x + (bw - (bw - s.s3 * 2.)) * 0.5;
            let icon = Rect::new(inner, r.center().y - m.icon * 0.5, m.icon, m.icon);
            d.icon(icon, IconName::Stop, p.danger);
            let tx = icon.right() + s.s1_5;
            let label = Rect::new(tx, r.y, r.right() - tx, r.height);
            d.text(label, "Stop", m.copy, p.text);
        }
        y += head_h + s.s3;

        // A screen's usual shape, but never taller than a window can show.
        let image = self.steps.get(self.current).and_then(|s| s.image.as_ref());
        let shape = image.map_or(0.625, |i| {
            i.height().max(1) as f32 / i.width().max(1) as f32
        });
        let stage_h = (iw * shape).clamp(s.s8 * 3., s.s8 * 16.).round();
        self.stage(&mut d, Rect::new(x, y, iw, stage_h), ctx);
        y += stage_h + s.s3;

        // What happened, in words.
        let from = y;
        if let Some(step) = self.steps.get(self.current) {
            let mut text = step.action.sentence();
            if let Some(first) = text.get(..1).map(str::to_uppercase) {
                text.replace_range(..1, &first);
            }
            let icon = Rect::new(x, y + (line - m.icon) * 0.5, m.icon, m.icon);
            d.icon(icon, step.action.icon(), p.text);
            let tx = icon.right() + s.s2;
            let tw = (x + iw - tx).max(1.);
            y += d.para(tx, y, tw, &text, m.copy, p.text);
            if let Some(why) = &step.failed {
                let text = if why.is_empty() {
                    "Failed".to_owned()
                } else {
                    format!("Failed: {why}")
                };
                let icon = Rect::new(x, y + (line - m.icon) * 0.5, m.icon, m.icon);
                d.icon(icon, IconName::AlertCircle, p.danger);
                y += d.para(tx, y, tw, &text, m.copy, p.danger);
            }
            if !step.note.is_empty() {
                y += d.para(tx, y, tw, &step.note, m.copy, p.muted);
            }
        } else {
            let text = if self.running {
                "The first step appears here."
            } else {
                "No steps were recorded."
            };
            y += d.para(x, y, iw, text, m.copy, p.muted);
        }
        // Keep the strip in place while the captions of the steps have one line or two.
        if self.steps.iter().any(|s| !s.note.is_empty()) {
            y = y.max(from + line * 2.);
        }
        let said = Rect::new(x, from, iw, y - from);
        d.stop(
            Stop::new(STAGE + 1, said, self.caption())
                .passive(AccessRole::Status)
                .semantics(if self.playing {
                    Semantics::new(AccessRole::StaticText)
                } else {
                    Semantics::new(AccessRole::Status).live(crate::LivePoliteness::Polite)
                }),
        );
        if !self.steps.is_empty() {
            y += s.s3;
            y += self.strip(&mut d, x, y, iw, ctx) + s.s2;
            y += self.controls(&mut d, x, y, iw, &m, ctx);
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, modifiers, .. } = e else {
            return None;
        };
        if modifiers.alt || modifiers.ctrl || modifiers.meta || self.steps.is_empty() {
            return None;
        }
        if !ctx.is_focused(self.shell.id) {
            return None;
        }
        let at = self.shell.nav.focus_key(ctx, self.shell.id);
        let last = self.steps.len() - 1;
        let to = match key {
            Key::ArrowRight => (self.current + 1).min(last),
            Key::ArrowLeft => self.current.saturating_sub(1),
            Key::Home => 0,
            Key::End => last,
            _ => return None,
        };
        self.go(to);
        if at.is_some_and(|k| k >= STEP) {
            self.shell.nav.focus_on(STEP + (to + self.dropped) as u64);
        }
        Some(EventResponse::HANDLED_REPAINT)
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            STOP => self.events.push_back(ComputerStepsEvent::Stop),
            PREVIOUS => self.go(self.current.saturating_sub(1)),
            NEXT => self.go(self.current + 1),
            LIVE => self.go(self.steps.len().saturating_sub(1)),
            PLAY if self.playing => self.pause(),
            PLAY => self.play(),
            _ => {
                if let Some(i) = key.checked_sub(STEP) {
                    self.go((i as usize).saturating_sub(self.dropped));
                }
            }
        }
        EventResponse::HANDLED_REPAINT
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        if !self.playing || !dt_ms.is_finite() || dt_ms <= 0. {
            return EventResponse::IGNORED;
        }
        let mut moved = false;
        if let Ok(mut p) = self.pointer.try_borrow_mut() {
            moved = p.handle_event(&Event::Tick { dt_ms }, ctx).needs_repaint;
        }
        self.dwell += dt_ms;
        let step = self.steps.get(self.current);
        let clicks = step.is_some_and(|s| matches!(s.action, StepAction::Click(_)));
        if self.dwell >= PRESS_MS && !self.pressed {
            self.pressed = true;
            if clicks && !ctx.theme.motion.reduced {
                if let Ok(mut p) = self.pointer.try_borrow_mut() {
                    let _ = p.click(ctx.theme);
                    moved = true;
                }
            }
        }
        let mut turned = false;
        if self.dwell >= DWELL_MS {
            if self.current + 1 < self.steps.len() {
                self.current += 1;
                // Long frames must not skip steps, short ones must not lose time.
                self.dwell = (self.dwell - DWELL_MS).min(DWELL_MS * 0.5);
                self.pressed = false;
                let at = self.steps[self.current].at;
                if let (Some(at), Ok(mut p)) = (at, self.pointer.try_borrow_mut()) {
                    let _ = p.move_to(at, ctx.theme);
                }
            } else {
                self.pause();
            }
            turned = true;
        }
        EventResponse {
            needs_repaint: moved || turned,
            request_tick: self.playing,
            ..EventResponse::IGNORED
        }
    }
    fn animating(&self, _ctx: &UiContext<'_>) -> bool {
        self.playing
    }
}
model_widget!(ComputerSteps);
