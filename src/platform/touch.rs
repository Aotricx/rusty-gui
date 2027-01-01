//! Fingers, on every system. A window passes on where they are, and this turns it into what the
//! widgets know: presses, scrolling with its momentum, held fingers, and the handles, magnifier and
//! menu of selected text. [`Surface`] is what it needs to know about the window. See "Touch" in
//! `mobile/ABI.md` for phones.
use crate::{
    input::{CursorIcon, PointerInfo, PointerKind, marks::Marks},
    platform::{Haptic, haptic},
    *,
};
use std::{cell::Cell, collections::VecDeque};

/// The window that the fingers are on.
pub(crate) trait Surface {
    /// Hands `event` to the widgets and says whether one took it.
    fn send(&mut self, event: &Event, info: PointerInfo) -> bool;
    /// The layout the person sees.
    fn shown(&self) -> Option<&LayoutNode>;
    /// The layout after everything that has happened.
    fn layout(&mut self) -> LayoutNode;
    fn cursor(&self) -> CursorIcon;
    /// Where typing goes.
    fn caret(&self) -> Option<Rect>;
    /// Whether the field that is typed in has no text.
    fn is_empty_field(&mut self) -> bool;
    /// Whether a held finger at `p` means a misspelled word, which has a menu of its own.
    fn is_misspelled_at(&self, _: Point) -> bool {
        false
    }
    fn width(&self) -> f32;
    /// Whether the person wants less motion.
    fn reduced(&self) -> bool;
    /// The least a finger needs on each side.
    fn target(&self) -> f32;
    fn repaint(&mut self);
    /// Whether the gesture that goes back leaves something.
    fn can_go_back(&self) -> bool {
        false
    }
    fn go_back(&mut self, _: BackPhase) {}
}

/// The fingers on a window while one of them does something.
pub(crate) struct Hand<'a, S> {
    pub touch: &'a mut Touch,
    pub on: &'a mut S,
}

/// Whose scrolling and text selection to follow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchFeel {
    /// Lists bounce at their ends, and a held finger moves the caret under a magnifier.
    Ios,
    /// Lists stretch at their ends, and a held finger selects a word.
    Android,
}

impl Default for TouchFeel {
    fn default() -> Self {
        if cfg!(target_os = "android") {
            Self::Android
        } else {
            Self::Ios
        }
    }
}

const OUTSIDE: Point = Point { x: -1., y: -1. };
/// How long a quick tap stays visible as a press.
const FLASH: f64 = 60.;
/// A browser lets an app copy, open a page or choose a file only while it handles the tap.
const AT_ONCE: bool = cfg!(target_arch = "wasm32");
const DOUBLE: f64 = 300.;
/// How far from the edge a finger comes in to go back.
const EDGE: f32 = 24.;
/// Half the square around a handle that takes the finger.
const GRAB: f32 = 22.;

thread_local! {
    static LAYERED: Cell<bool> = const { Cell::new(false) };
}
/// Whether the touch being dispatched has a recognizer already, so a host inside must not run its own.
pub(crate) fn layered() -> bool {
    LAYERED.get()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Idle,
    /// Down, and not yet clear what for.
    Pending,
    /// Scrolls.
    Pan,
    /// The widget follows the finger, as it follows a mouse with its button held.
    Direct,
    /// A widget took the raw touches.
    Claimed,
    /// A widget took the held finger and is carried along.
    Held,
    /// Places the caret.
    Caret,
    /// Grows the selection from the word that was held.
    Word,
    /// Drags one end of the selection.
    Handle,
    /// Pulls the page aside to go back.
    Back,
    Multi,
    /// Whatever it was is over. Waits until every finger is gone.
    Done,
}

#[derive(Clone, Copy, Debug)]
struct Finger {
    id: u64,
    start: Point,
    at: Point,
}

/// Content that goes on by itself.
#[derive(Clone, Copy, Debug)]
struct Fling {
    /// Direction, of length 1.
    way: Point,
    speed: f32,
    elapsed: f32,
    gone: f32,
}

/// What is under a finger.
#[derive(Clone, Debug, Default)]
pub(crate) struct Under {
    /// The scrolling areas from the inside out, and whether each is longer than it shows.
    pub scrolls: Vec<(Rect, bool, bool)>,
    editor: bool,
    slider: Option<Rect>,
    /// A part that is held, see [`LayoutNode::with_grip`].
    grip: bool,
    /// A view that one finger turns and two move, see [`LayoutNode::with_view_gestures`].
    pub view: bool,
    /// A tap here asks for the keyboard.
    types: bool,
    /// The words of a link.
    link: bool,
    /// A small control that may show only a picture, with its name.
    named: Option<(Rect, String)>,
    /// Content that moves in both directions at once, as a page or picture.
    free: bool,
}

/// What a finger came down on, to find it again when a list has moved before the finger lifts.
#[derive(Clone, Debug)]
struct Landed {
    id: WidgetId,
    /// What the widget calls it for good, see [`Semantics::with_identifier`].
    key: Option<String>,
    role: WidgetRole,
    name: String,
    bounds: Rect,
    /// Whether no other control had its id, as the rows of one widget often do.
    alone: bool,
}

/// All controls, those behind before those in front.
fn controls<'a>(node: &'a LayoutNode, all: &mut Vec<&'a LayoutNode>) {
    if node.interactive {
        all.push(node);
    }
    for child in &node.children {
        controls(child, all);
    }
}
/// Whether a menu or a list of choices is open over `node`.
pub(crate) fn has_list(node: &LayoutNode) -> bool {
    let role = node.semantics.as_ref().and_then(|s| s.role);
    (node.role == WidgetRole::Overlay
        && matches!(role, Some(AccessRole::Menu | AccessRole::ListBox)))
        || node.children.iter().any(has_list)
}
fn key_of(node: &LayoutNode) -> Option<&str> {
    node.semantics.as_ref()?.identifier.as_deref()
}
fn name_of(node: &LayoutNode) -> &str {
    let own = node.semantics.as_ref().and_then(|s| s.name.as_deref());
    own.unwrap_or(&node.label)
}

impl Landed {
    fn on(layout: &LayoutNode, p: Point) -> Option<Self> {
        let node = crate::runtime::hit(layout, p)?;
        let mut all = vec![];
        controls(layout, &mut all);
        Some(Self {
            id: node.id,
            key: key_of(node).map(str::to_owned),
            role: node.role,
            name: name_of(node).to_owned(),
            bounds: node.bounds,
            alone: all.iter().filter(|n| n.id == node.id).count() == 1,
        })
    }
    /// The same control now, wherever it is, or nothing when it is gone.
    fn find<'a>(&self, layout: &'a LayoutNode) -> Option<&'a LayoutNode> {
        let mut all = vec![];
        controls(layout, &mut all);
        let pick = |same: &dyn Fn(&LayoutNode) -> bool| {
            let mut found = all.iter().copied().filter(|n| same(n));
            let first = found.next()?;
            let more = found.next().is_some();
            // Of several that are called the same only the one that stayed is sure.
            let still = || {
                all.iter()
                    .copied()
                    .find(|n| same(n) && n.bounds == self.bounds)
            };
            if more { still() } else { Some(first) }
        };
        if self.key.is_some() {
            return pick(&|n| n.id == self.id && key_of(n) == self.key.as_deref());
        }
        let named = |n: &LayoutNode| n.role == self.role && name_of(n) == self.name;
        let stays = |n: &LayoutNode| n.bounds == self.bounds;
        pick(&|n| n.id == self.id && named(n))
            // Rows without a key are numbered, and the one that moved has another number now. When
            // its own number is gone, a control of that name elsewhere is not the one that was meant.
            .or_else(|| {
                let numbered = self.alone && all.iter().any(|n| n.id == self.id);
                pick(&|n| numbered && !self.name.is_empty() && named(n))
            })
            // It says something else now.
            .or_else(|| pick(&|n| n.id == self.id && (self.alone || stays(n))))
            .or_else(|| pick(&|n| named(n) && stays(n)))
    }
}

#[derive(Debug)]
pub(crate) struct Touch {
    pub feel: TouchFeel,
    /// A laptop with a touch screen: nothing is pulled past its end, and a menu is the one a mouse
    /// opens with its right button.
    desk: bool,
    pub clock: f64,
    fingers: Vec<Finger>,
    mode: Mode,
    /// When the current first finger came down.
    began: f64,
    /// When the press is shown, unless it turns into something else before.
    press: Option<f64>,
    pressed: bool,
    hold: Option<f64>,
    /// How long a finger rests before it holds.
    pub rest: f64,
    /// The touch only stopped what moved.
    caught: bool,
    count: u8,
    tap: Option<(f64, Point, u8)>,
    aim: Point,
    /// What is at `aim`. Nothing on the inside means that no control was there.
    landed: Option<Option<Landed>>,
    under: Under,
    /// It came in from the edge that goes back.
    edge_in: bool,
    axes: (bool, bool),
    samples: VecDeque<(f64, Point)>,
    /// Where scrolling is reported, which must not change while the content moves away.
    at: Point,
    /// Whether the content moved under this finger.
    moved: bool,
    fling: Option<Fling>,
    /// Speed of the content that this finger stopped.
    carried: Point,
    /// How far the fingers pulled past an end. Positive past the far one.
    pull: Point,
    /// How far that shows, and how fast it changes on its own.
    over: Point,
    over_speed: Point,
    edge: Option<Rect>,
    release: Option<f64>,
    pub hint: Option<(Rect, String)>,
    /// When what stayed after the finger goes: a name, or the handle of the caret.
    pub until: Option<f64>,
    pinch: Option<(f32, f32, Point)>,
    /// The selection of the last frame.
    pub marks: Option<Marks>,
    /// What the application wants its handles to look like.
    pub color: Option<Color>,
    /// Whether a finger made it. Then it has handles.
    pub marked: bool,
    /// Whether an open menu or a list of choices takes the place of the handles.
    pub listed: bool,
    pub menu: bool,
    pub loupe: Option<Point>,
    /// The last touch was a tap on a field.
    pub typed: bool,
    /// The last tap went into a field, and no keyboard was put away since.
    pub into: bool,
    /// From the finger to the caret it drags.
    grip: Point,
    /// The caret before a tap on the editor that has it.
    pub asked: Option<Marks>,
    /// How long scroll bars still show, on a host whose screen is touched.
    pub bars: Option<f32>,
}

impl Default for Touch {
    fn default() -> Self {
        Self {
            feel: TouchFeel::default(),
            desk: false,
            clock: 0.,
            fingers: vec![],
            mode: Mode::Idle,
            began: 0.,
            edge_in: false,
            press: None,
            pressed: false,
            hold: None,
            rest: 500.,
            caught: false,
            count: 1,
            tap: None,
            aim: OUTSIDE,
            landed: None,
            under: Under::default(),
            axes: (true, true),
            samples: VecDeque::new(),
            at: OUTSIDE,
            moved: false,
            fling: None,
            carried: Point::ZERO,
            pull: Point::ZERO,
            over: Point::ZERO,
            over_speed: Point::ZERO,
            edge: None,
            release: None,
            hint: None,
            until: None,
            pinch: None,
            marks: None,
            color: None,
            marked: false,
            listed: false,
            menu: false,
            loupe: None,
            typed: false,
            into: false,
            grip: Point::ZERO,
            asked: None,
            bars: None,
        }
    }
}

impl Over {
    /// What the coordinates of the content are multiplied by, and what is added then.
    pub fn map(&self) -> ((f32, f32), Point) {
        let (v, by) = (self.view, self.by);
        if !self.stretch {
            return ((1., 1.), by);
        }
        let (a, d) = (1. + by.x.abs(), 1. + by.y.abs());
        // From the end that is pulled, which stays where it is.
        let from = Point::new(
            if by.x > 0. { v.right() } else { v.x },
            if by.y > 0. { v.bottom() } else { v.y },
        );
        ((a, d), Point::new(from.x * (1. - a), from.y * (1. - d)))
    }
}

/// How the content of one scrolling area is drawn while it is pulled past its end.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Over {
    pub view: Rect,
    pub by: Point,
    pub stretch: bool,
}

fn length(p: Point) -> f32 {
    p.x.hypot(p.y)
}
fn sub(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}
fn add(a: Point, b: Point) -> Point {
    Point::new(a.x + b.x, a.y + b.y)
}
fn mul(a: Point, n: f32) -> Point {
    Point::new(a.x * n, a.y * n)
}

/// How far a pull of `x` shows in an area `dim` long: less and less, never as far as the area.
fn rubber(x: f32, dim: f32) -> f32 {
    let d = dim.max(1.);
    x.signum() * (1. - 1. / (x.abs() * 0.55 / d + 1.)) * d
}
/// The pull that shows as `x`.
fn unrubber(x: f32, dim: f32) -> f32 {
    let d = dim.max(1.);
    let shown = x.abs().min(d * 0.95);
    x.signum() * d / 0.55 * (shown / (d - shown))
}

/// Reference speed of the friction of Android, in dp per second.
const FRICTION: f32 = 0.015 * 9.80665 * 39.37 * 160. * 0.84 / 0.35;
const RATE: f32 = 2.358_201_8;

impl TouchFeel {
    fn slop(self) -> f32 {
        match self {
            Self::Ios => 10.,
            Self::Android => 8.,
        }
    }
    fn press_delay(self) -> f64 {
        match self {
            Self::Ios => 150.,
            Self::Android => 100.,
        }
    }
    /// How far content that was let go at `speed` has gone after `ms`, and whether it stands.
    fn travel(self, speed: f32, ms: f32) -> (f32, bool) {
        match self {
            // The normal deceleration of a scroll view: 0.998 for each millisecond.
            Self::Ios => {
                let left = 0.998f32.powf(ms);
                let end = speed * left < 8.;
                (speed / 1000. * (left - 1.) / 0.998f32.ln(), end)
            }
            Self::Android => {
                let pull = (speed / FRICTION).powf(1. / (RATE - 1.));
                let time = (RATE * 0.35 * pull * 1000.).max(1.);
                let whole = speed * time / 1000. / RATE;
                let part = (ms / time).min(1.);
                (whole * (1. - (1. - part).powf(RATE)), part >= 1.)
            }
        }
    }
    fn speed_after(self, speed: f32, ms: f32) -> f32 {
        let (a, end) = self.travel(speed, ms);
        if end {
            0.
        } else {
            (self.travel(speed, ms + 4.).0 - a) * 250.
        }
    }
}

/// How much of a pull past the end Android shows, by stretching what is there.
const STRETCH: f32 = 0.3;
/// Slower than this in points a second looks as if it stood. A tap then counts.
const STILL: f32 = 40.;

/// How long a scroll bar stays when nothing scrolls any more, and then takes to go, in ms.
const BARS_STAY: f32 = 600.;
const BARS_FADE: f32 = 240.;

impl Touch {
    /// The fingers on the window of a computer.
    pub fn of_a_desk() -> Self {
        Self {
            feel: TouchFeel::Android,
            desk: true,
            ..Self::default()
        }
    }
    /// Takes what a frame said about the selection.
    pub fn take_marks(&mut self, marks: Option<Marks>) {
        let t = self;
        if let (Some(before), Some(now)) = (t.asked.take(), marks) {
            // A tap where the caret already stands asks for the menu.
            if now.collapsed() && (now.head.x - before.head.x).abs() < 0.5 {
                t.menu = now.head.y == before.head.y && !t.menu;
            }
        }
        let ends = |m: Option<Marks>| m.map(|m| (m.anchor, m.head));
        if matches!(t.mode, Mode::Handle | Mode::Word | Mode::Caret)
            && t.moved
            && t.feel == TouchFeel::Android
            && ends(t.marks) != ends(marks)
        {
            haptic(Haptic::Selection);
        }
        if marks.is_none() {
            t.menu = false;
        }
        t.marks = marks;
        t.color = crate::input::marks::color();
    }

    /// Whether `event`, which came from elsewhere, means something to the fingers.
    pub fn minds(&self, event: &Event) -> bool {
        match event {
            Event::Tick { .. } => self.needs_tick(),
            Event::PointerDown { .. }
            | Event::MultiClick { .. }
            | Event::Scroll { .. }
            | Event::KeyDown { .. }
            | Event::TextInput(_)
            | Event::Ime(_)
            | Event::FocusLost => true,
            _ => false,
        }
    }
    /// Whether nothing is touched and nothing moves by itself.
    pub fn rests(&self) -> bool {
        self.mode == Mode::Idle && self.fling.is_none() && self.over == Point::ZERO
    }
    /// Whether a control or the selection has the finger, so that nothing around may scroll with it.
    pub fn holds(&self) -> bool {
        !self.fingers.is_empty()
            && match self.mode {
                Mode::Claimed | Mode::Held | Mode::Caret | Mode::Word | Mode::Handle => true,
                Mode::Direct => self.under.grip || self.under.view,
                // The browser asks before it is clear what the fingers want.
                Mode::Pending | Mode::Multi => self.under.view,
                _ => false,
            }
    }
    /// Something scrolls: its bar shows until a moment after.
    pub fn show_bars(&mut self) {
        if let Some(left) = &mut self.bars {
            *left = BARS_STAY + BARS_FADE;
        }
    }
    /// How visible scroll bars are now.
    pub fn bars(&self) -> Option<f32> {
        Some((self.bars? / BARS_FADE).min(1.))
    }
    pub fn needs_tick(&self) -> bool {
        self.fling.is_some()
            || self.bars.is_some_and(|left| left > 0.)
            || self.release.is_some()
            || self.until.is_some()
            || (self.fingers.is_empty() && self.over != Point::ZERO)
            || (self.mode == Mode::Pending && (self.press.is_some() || self.hold.is_some()))
            || (matches!(self.mode, Mode::Handle | Mode::Word) && self.rim() != 0.)
    }
    pub fn over(&self) -> Option<Over> {
        let view = self.edge.filter(|_| self.over != Point::ZERO)?;
        let stretch = self.feel == TouchFeel::Android;
        Some(Over {
            view,
            by: if stretch {
                Point::new(
                    self.over.x / view.width * STRETCH,
                    self.over.y / view.height * STRETCH,
                )
            } else {
                mul(self.over, -1.)
            },
            stretch,
        })
    }
    /// How fast the text scrolls because a handle is held at the rim of its area.
    fn rim(&self) -> f32 {
        // A word near an edge is taken as it is. Only a finger on its way wants more of the page.
        if !self.moved {
            return 0.;
        }
        let (Some((view, ..)), Some(f)) = (self.under.scrolls.first(), self.fingers.first()) else {
            return 0.;
        };
        let zone = (view.height * 0.2).min(48.);
        let near = (view.y + zone - f.at.y).max(0.) - (f.at.y - view.bottom() + zone).max(0.);
        -(near / zone).clamp(-1., 1.) * 600.
    }
    fn sample(&mut self, at: Point, time: f64) {
        self.samples.push_back((time, at));
        while self.samples.front().is_some_and(|s| time - s.0 > 100.) {
            self.samples.pop_front();
        }
    }
    /// Speed of the finger when it left, by the line that fits its last tenth of a second.
    fn speed(&self, time: f64) -> Point {
        let Some(last) = self.samples.back() else {
            return Point::ZERO;
        };
        if self.samples.len() < 2 || time - last.0 > 40. {
            return Point::ZERO;
        }
        let n = self.samples.len() as f64;
        let mean = |f: fn(&(f64, Point)) -> f64| self.samples.iter().map(f).sum::<f64>() / n;
        let (t, x, y) = (
            mean(|s| s.0),
            mean(|s| s.1.x.into()),
            mean(|s| s.1.y.into()),
        );
        let (mut var, mut sx, mut sy) = (0., 0., 0.);
        for (at, p) in &self.samples {
            var += (at - t).powi(2);
            sx += (at - t) * (f64::from(p.x) - x);
            sy += (at - t) * (f64::from(p.y) - y);
        }
        if var < 1e-3 {
            return Point::ZERO;
        }
        Point::new((sx / var * 1000.) as f32, (sy / var * 1000.) as f32)
    }
    /// The ends of the selection as handles: the middle of what the finger takes, and the caret.
    fn knobs(&self) -> Vec<(Point, Rect, bool)> {
        let Some(mut m) = self.marks.filter(|_| self.marked && !self.listed) else {
            return vec![];
        };
        // They go along with a page that is pulled.
        if let Some(over) = self.over().filter(|o| o.view.contains(m.head.center())) {
            let ((_, tall), by) = over.map();
            let to = |r: Rect| Rect::new(r.x + by.x, r.y * tall + by.y, r.width, r.height * tall);
            (m.anchor, m.head) = (to(m.anchor), to(m.head));
        }
        let shows = |r: Rect| {
            let c = r.center();
            c.x >= m.clip.x - 1.
                && c.x <= m.clip.right() + 1.
                && c.y > m.clip.y
                && c.y < m.clip.bottom()
        };
        let android = self.feel == TouchFeel::Android;
        if m.collapsed() {
            let on = android && m.editable && self.until.is_some() && shows(m.head);
            let at = Point::new(m.head.x, m.head.bottom() + 13.);
            return if on { vec![(at, m.head, true)] } else { vec![] };
        }
        let (first, last, head_last) = m.ordered();
        let place = |r: Rect, first: bool| match (android, first) {
            (true, true) => Point::new(r.x - 11., r.bottom() + 11.),
            (true, false) => Point::new(r.x + 11., r.bottom() + 11.),
            (false, true) => Point::new(r.x, r.y - 4.),
            (false, false) => Point::new(r.x, r.bottom() + 4.),
        };
        let mut all = vec![];
        for (r, start) in [(first, true), (last, false)] {
            if shows(r) {
                all.push((place(r, start), r, start != head_last));
            }
        }
        all
    }
    /// The handles that show. The caret that is carried has none.
    fn drawn(&self) -> Vec<(Point, Rect, bool)> {
        if self.mode == Mode::Caret {
            return vec![];
        }
        self.knobs()
    }
    /// Whether [`Self::paint`] draws anything.
    pub fn covers(&self) -> bool {
        !self.drawn().is_empty() || self.hint.is_some()
    }
    /// Draws what lies over the program: handles of the selection, and the name of a held control.
    pub fn paint(&self, c: &mut Canvas<'_>, size: Size, theme: &Theme) {
        let knobs = self.drawn();
        let color = self.color.unwrap_or(theme.palette.accent);
        let collapsed = self.marks.is_some_and(|m| m.collapsed());
        for (i, (at, r, _)) in knobs.iter().enumerate() {
            // An end that is the only one to show still knows its side by where it stands.
            let first = if knobs.len() == 2 {
                i == 0
            } else {
                at.x < r.x || at.y < r.y
            };
            match self.feel {
                TouchFeel::Ios => {
                    let line = Rect::new(r.x - 1., r.y, 2., r.height);
                    c.fill_rect(line, color);
                    c.fill_circle(*at, 6., color);
                }
                TouchFeel::Android => {
                    let (r, sharp) = (11., 0.);
                    let square = Rect::new(at.x - r, at.y - r, r * 2., r * 2.);
                    if collapsed {
                        c.fill_circle(*at, r, color);
                        let tip = Rect::new(at.x - 5., at.y - r - 2., 10., 10.);
                        c.fill_rounded_rect(tip, CornerRadii::all(5.), color);
                    } else {
                        let mut radii = CornerRadii::all(r);
                        if first {
                            radii.top_right = sharp;
                        } else {
                            radii.top_left = sharp;
                        }
                        c.fill_rounded_rect(square, radii, color);
                    }
                }
            }
        }
        if let Some((anchor, name)) = &self.hint {
            name_bubble(c, size, *anchor, name, theme);
        }
    }
}

/// The name of a control over the finger that holds it.
fn name_bubble(c: &mut Canvas<'_>, size: Size, anchor: Rect, name: &str, t: &Theme) {
    let p = &t.palette;
    let font = t.type_scale.copy;
    let room = (size.width - 2. * (t.spacing.s2 + t.spacing.s3)).max(1.);
    let wide = font::measure_text(name, font, FontWeight::Medium).width;
    let line = font::line_height(font);
    let (w, h) = (wide.min(room) + 2. * t.spacing.s3, line + 2. * t.spacing.s2);
    let right = (size.width - w - t.spacing.s2).max(t.spacing.s2);
    let x = (anchor.center().x - w * 0.5).clamp(t.spacing.s2, right);
    let above = anchor.y - h - t.spacing.s4;
    let y = if above > t.spacing.s6 {
        above
    } else {
        anchor.bottom() + t.spacing.s4
    };
    let r = Rect::new(x, y, w, h);
    let radii = CornerRadii::all(t.radii.md);
    c.draw_elevation_shadow(r, radii, 2, t.mode);
    c.fill_rounded_rect(r, radii, p.surface_raised);
    c.stroke_rounded_rect(r, radii, 1., p.border_subtle);
    let row = Rect::new(r.x + t.spacing.s3, r.y + t.spacing.s2, wide.min(room), line);
    crate::widgets::line_label(c, row, name, font, FontWeight::Medium, p.text, false);
}

/// Collects what lies under `pos`, the topmost first. `cut` says that an area around hides it.
fn look(node: &LayoutNode, pos: Point, cut: bool, up: &mut Vec<LayoutBrief>) -> bool {
    if node.passive {
        return false;
    }
    let inside = node.bounds.contains_half_open(pos);
    let scrolls = node.clip_policy == ClipPolicy::ScrollViewport;
    let mut cut = cut && node.role != WidgetRole::Overlay;
    let shown = inside && !cut;
    cut |= scrolls && !inside;
    let found = node.children.iter().rev().any(|c| look(c, pos, cut, up)) || shown;
    if found {
        let held = node.children.iter().fold(None, |all: Option<Rect>, c| {
            let b = c.bounds;
            Some(all.map_or(b, |a| {
                let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                Rect::new(
                    x,
                    y,
                    a.right().max(b.right()) - x,
                    a.bottom().max(b.bottom()) - y,
                )
            }))
        });
        let role = node.semantics.as_ref().and_then(|s| s.role);
        up.push(LayoutBrief {
            bounds: node.bounds,
            role: role.unwrap_or_else(|| AccessRole::from_widget_role(node.role)),
            interactive: node.interactive && inside,
            grip: node.grip.is_some_and(|g| g.contains_half_open(pos)),
            view: node.view_gestures,
            longer: held.filter(|_| scrolls).map(|h| {
                let b = node.bounds;
                (
                    h.x < b.x - 0.5 || h.right() > b.right() + 0.5,
                    h.y < b.y - 0.5 || h.bottom() > b.bottom() + 0.5,
                )
            }),
            name: if node.interactive {
                let own = node.semantics.as_ref().and_then(|s| s.name.clone());
                own.unwrap_or_else(|| node.label.clone())
            } else {
                String::new()
            },
        });
    }
    found
}
struct LayoutBrief {
    bounds: Rect,
    role: AccessRole,
    interactive: bool,
    grip: bool,
    view: bool,
    longer: Option<(bool, bool)>,
    name: String,
}

impl<S: Surface> Hand<'_, S> {
    fn fade_bars(&mut self, dt: f32) {
        let held = self.touch.mode == Mode::Pan && !self.touch.fingers.is_empty();
        if let Some(left) = self.touch.bars.as_mut().filter(|left| **left > 0. && !held) {
            *left = (*left - dt).max(0.);
            if *left < BARS_FADE {
                self.on.repaint();
            }
        }
    }

    /// Sends what a mouse would: 1 move, 2 press, 3 release, 4 scroll, 18 menu, 19 click number `b`,
    /// 22 pinch, as numbered in `mobile/ABI.md`.
    pub fn put(&mut self, kind: i32, p: Point, a: f32, b: f32) -> bool {
        self.put_with(kind, p, a, b, false)
    }
    fn put_with(&mut self, kind: i32, pos: Point, a: f32, b: f32, shift: bool) -> bool {
        let button = MouseButton::Left;
        let modifiers = Modifiers {
            shift,
            ..Modifiers::default()
        };
        self.give(&match kind {
            2 => Event::PointerDown {
                pos,
                button,
                modifiers,
            },
            3 => Event::PointerUp {
                pos,
                button,
                modifiers,
            },
            4 => Event::Scroll {
                pos,
                delta_x: a,
                delta_y: b,
                modifiers,
            },
            18 => Event::ContextMenu { pos },
            19 => Event::MultiClick {
                pos,
                button,
                count: b as u8,
                modifiers,
            },
            22 => Event::Magnify { pos, delta: a },
            _ => Event::PointerMove(pos),
        })
    }
    fn give(&mut self, event: &Event) -> bool {
        // Selecting works as with a mouse, which some widgets tell from a finger.
        let kind = match self.touch.mode {
            Mode::Handle | Mode::Word | Mode::Caret => PointerKind::Mouse,
            _ => PointerKind::Touch,
        };
        let info = PointerInfo::new(self.touch.clock.max(0.) as u64, kind);
        let info = match crate::input::pen() {
            Some(pressure) => info.with_pressure(pressure),
            None => info,
        };
        crate::input::marks::with_finger(|| self.on.send(event, info))
    }
    fn raw(&mut self, id: u64, phase: TouchPhase, pos: Point) -> bool {
        LAYERED.set(true);
        let taken = self.give(&Event::Touch { id, phase, pos });
        LAYERED.set(false);
        taken
    }
    fn phase(&mut self, phase: ScrollPhase) {
        let pos = self.touch.at;
        self.give(&Event::ScrollPhase { pos, phase });
    }

    pub fn under(&self, p: Point) -> Under {
        let mut out = Under::default();
        let Some(layout) = self.on.shown() else {
            return out;
        };
        let mut found = vec![];
        look(layout, p, false, &mut found);
        for n in &found {
            if let Some((x, y)) = n.longer {
                out.scrolls.push((n.bounds, x, y));
            }
        }
        use AccessRole::{
            ComboBox, Document, Image, Link, MultilineTextBox, SearchBox, Slider, Terminal, TextBox,
        };
        if let Some(n) = found.iter().find(|n| n.interactive) {
            out.editor = matches!(n.role, TextBox | MultilineTextBox | SearchBox);
            // A list that opens is pressed. One that is typed in has a caret.
            out.editor |= n.role == ComboBox
                && self
                    .on
                    .caret()
                    .is_some_and(|c| n.bounds.contains(c.center()));
            // A terminal is typed in too, though it is no field.
            out.types = out.editor
                || n.role == Terminal
                || self
                    .on
                    .caret()
                    .is_some_and(|c| n.bounds.contains(c.center()));
            out.link = n.role == Link;
            out.slider = (n.role == Slider).then_some(n.bounds);
            out.grip = n.grip;
            let b = n.bounds;
            if b.width <= 64. && b.height <= 64. && !n.name.trim().is_empty() && !out.editor {
                out.named = Some((b, n.name.clone()));
            }
        }
        out.view = !out.editor && found.iter().any(|n| n.view);
        out.free = found.iter().any(|n| matches!(n.role, Document | Image))
            || out.scrolls.first().is_some_and(|s| s.1 && s.2);
        out
    }

    /// Where a press at `p` goes: to the control whose 44 points around it hold the finger. A tablet
    /// has the layout of a desk and the same fingers.
    fn aimed(&self, p: Point) -> Point {
        let Some(layout) = self.on.shown() else {
            return p;
        };
        let min = self.on.target();
        crate::runtime::touch_target(layout, p, min).unwrap_or(p)
    }

    pub fn finger_down(&mut self, id: u64, p: Point, time: f64) {
        self.touch.typed = false;
        self.let_go();
        self.settle_hint();
        if self.touch.fingers.iter().any(|f| f.id == id) {
            return;
        }
        self.touch.fingers.push(Finger {
            id,
            start: p,
            at: p,
        });
        if self.touch.fingers.len() > 1 {
            // Two fingers seldom come down at once. The first may turn the view already.
            let turns = self.touch.mode == Mode::Direct
                && self.touch.under.view
                && !self.touch.under.grip
                && self.touch.under.slider.is_none();
            if (turns
                || matches!(
                    self.touch.mode,
                    Mode::Pending | Mode::Pan | Mode::Done | Mode::Claimed
                ))
                && self.touch.fingers.len() == 2
            {
                // Who took the first finger has no press to call off, and hears of fingers only.
                if self.touch.mode == Mode::Claimed {
                    self.raw(id, TouchPhase::Started, p);
                    return;
                }
                self.cancel_press();
                if self.touch.mode == Mode::Pan {
                    self.phase(ScrollPhase::Ended);
                }
                self.touch.mode = Mode::Multi;
                self.touch.pinch = self.spread();
                self.touch.at = self.touch.pinch.map_or(p, |s| s.2);
            }
            return;
        }
        let t = &mut self.touch;
        t.began = t.clock;
        t.samples.clear();
        t.sample(p, time);
        t.moved = false;
        t.pressed = false;
        t.carried = Point::ZERO;
        t.asked = None;
        if let Some(f) = t.fling.take() {
            let speed = t.feel.speed_after(f.speed, f.elapsed);
            t.carried = mul(f.way, speed);
            // A button beside the list that still moves takes the tap.
            let moving = std::mem::take(&mut t.under.scrolls);
            let here = self.under(p).scrolls;
            self.touch.caught =
                speed > STILL && here.iter().any(|a| moving.iter().any(|b| a.0 == b.0));
            self.phase(ScrollPhase::MomentumEnded);
        } else {
            t.caught = false;
        }
        let t = &mut self.touch;
        // A finger holds on to what springs back. The last bit of the way nobody sees.
        let shown = if t.feel == TouchFeel::Android {
            STRETCH
        } else {
            1.
        };
        if length(t.over) * shown < 4. && length(t.over_speed) * shown < STILL {
            (t.over, t.over_speed) = (Point::ZERO, Point::ZERO);
        }
        let over = t.over != Point::ZERO;
        if let Some(view) = t.edge.filter(|view| over && view.contains(p)) {
            t.over_speed = Point::ZERO;
            t.pull = Point::new(
                unrubber(t.over.x, view.width),
                unrubber(t.over.y, view.height),
            );
            t.axes = (t.over.x != 0., t.over.y != 0.);
            t.mode = Mode::Pan;
            self.phase(ScrollPhase::Began);
            return;
        }
        // The handles of the selection come before what is under them.
        let near = |k: &(Point, Rect, bool)| length(sub(k.0, p));
        let knob = t.knobs().into_iter().filter(|k| {
            let d = sub(k.0, p);
            d.x.abs() <= GRAB && d.y.abs() <= GRAB
        });
        if let Some((_, caret, head)) = knob.min_by(|a, b| near(a).total_cmp(&near(b))) {
            self.take_handle(p, caret, head);
            return;
        }
        let near_tap = |(at, pos, _): (f64, Point, u8)| {
            self.touch.clock - at <= DOUBLE && length(sub(pos, p)) <= 40.
        };
        let count = match self.touch.tap {
            Some(tap) if near_tap(tap) => (tap.2 + 1).min(3),
            _ => 1,
        };
        let under = self.under(p);
        let aim = self.aimed(p);
        let landed = self.on.shown().map(|l| Landed::on(l, aim));
        let t = &mut self.touch;
        (t.count, t.aim, t.at, t.landed) = (count, aim, p, landed);
        t.mode = Mode::Pending;
        let wait = if under.scrolls.is_empty() {
            0.
        } else {
            t.feel.press_delay()
        };
        // What is typed in waits for a tap: scrolling or two fingers must not bring the keyboard.
        t.press = (!under.editor && !under.types && !t.caught).then_some(t.clock + wait);
        t.hold = (!t.caught && under.slider.is_none()).then_some(t.clock + t.rest);
        t.under = under;
        // Android has a gesture of its own for this.
        let edge = t.feel == TouchFeel::Ios && p.x <= EDGE;
        self.touch.edge_in = edge && self.on.can_go_back();
        if self.raw(id, TouchPhase::Started, p) {
            self.touch.mode = Mode::Claimed;
            return;
        }
        if self.touch.under.grip && !self.touch.caught {
            self.touch.hold = None;
            self.follow(p);
            return;
        }
        if wait == 0. {
            self.due();
        }
    }

    /// Moves the aim along with what the finger came down on. Says no when that is gone or covered,
    /// so that nothing else takes the tap.
    fn aim_again(&mut self) -> bool {
        let Some(landed) = self.touch.landed.take() else {
            return true;
        };
        let (aim, pressed) = (self.touch.aim, self.touch.pressed);
        let layout = self.on.layout();
        let Some(mut landed) = landed else {
            self.touch.landed = Some(None);
            return pressed || crate::runtime::hit(&layout, aim).is_none();
        };
        let Some(now) = landed.find(&layout) else {
            self.touch.landed = Some(Some(landed));
            return false;
        };
        let (from, to) = (landed.bounds, now.bounds);
        let inside = |at: f32, long: f32| at.min(long - 0.5).max(0.);
        let p = if from == to {
            aim
        } else {
            Point::new(
                to.x + inside(aim.x - from.x, to.width),
                to.y + inside(aim.y - from.y, to.height),
            )
        };
        // A press may open something over the control. Its end still belongs to the control.
        let free = pressed || crate::runtime::hit(&layout, p).is_some_and(|n| std::ptr::eq(n, now));
        landed.bounds = to;
        self.touch.aim = p;
        self.touch.landed = Some(Some(landed));
        free
    }
    /// Where the finger that pressed lets go.
    fn aim_of_release(&mut self) -> Point {
        self.touch.pressed = true;
        let there = self.aim_again();
        self.touch.pressed = false;
        if there { self.touch.aim } else { OUTSIDE }
    }

    /// Shows the press, and the second or third click of a row.
    fn press_now(&mut self) {
        let (aim, count) = (self.touch.aim, self.touch.count);
        self.touch.press = None;
        self.touch.pressed = true;
        self.touch.marked = true;
        self.put(2, aim, 0., 0.);
        if count > 1 {
            self.put(19, aim, 0., f32::from(count));
        }
    }
    fn cancel_press(&mut self) {
        self.touch.press = None;
        self.touch.hold = None;
        if std::mem::take(&mut self.touch.pressed) {
            self.put(3, OUTSIDE, 0., 0.);
        }
        self.put(1, OUTSIDE, 0., 0.);
    }
    /// Ends the press of a quick tap that was still shown.
    fn let_go(&mut self) {
        if self.touch.release.take().is_some() {
            let at = self.aim_of_release();
            self.put(3, at, 0., 0.);
            self.put(1, OUTSIDE, 0., 0.);
        }
    }
    fn settle_hint(&mut self) {
        if self.touch.hint.take().is_some() {
            self.touch.until = None;
            self.on.repaint();
        }
    }
    /// One finger, from a window that tells the time of its events in ms.
    pub fn finger(&mut self, id: u64, phase: TouchPhase, p: Point, time: f64) {
        if !p.x.is_finite() || !p.y.is_finite() {
            return;
        }
        self.touch.clock = self.touch.clock.max(time);
        match phase {
            TouchPhase::Started => self.finger_down(id, p, time),
            TouchPhase::Moved => self.finger_moved(id, p, time),
            TouchPhase::Ended => self.finger_up(id, p, time, false),
            TouchPhase::Cancelled => self.finger_up(id, p, time, true),
        }
    }
    /// Lets every finger go nowhere, as when another window comes to the front.
    pub fn drop_all(&mut self) {
        while let Some(f) = self.touch.fingers.last().copied() {
            self.finger_up(f.id, f.at, self.touch.clock, true);
        }
        self.halt();
    }
    /// A mouse or the keyboard goes on where the finger was.
    pub fn interrupted(&mut self, by: &Event) {
        match by {
            Event::KeyDown { .. } | Event::TextInput(_) | Event::Ime(_) => {
                if self.touch.until.take().is_some() {
                    self.on.repaint();
                }
                self.touch.hint = None;
            }
            Event::PointerDown { .. } | Event::MultiClick { .. } => {
                self.halt();
                if std::mem::take(&mut self.touch.marked) {
                    self.on.repaint();
                }
            }
            Event::Scroll { .. } => self.halt(),
            Event::FocusLost => self.drop_all(),
            _ => {}
        }
    }
    pub fn halt(&mut self) {
        self.let_go();
        self.settle_hint();
        if self.touch.fling.take().is_some() {
            self.phase(ScrollPhase::MomentumEnded);
        }
        if self.touch.over != Point::ZERO {
            self.on.repaint();
        }
        self.touch.over = Point::ZERO;
        self.touch.over_speed = Point::ZERO;
        self.touch.pull = Point::ZERO;
        self.touch.menu = false;
    }

    pub fn finger_moved(&mut self, id: u64, p: Point, time: f64) {
        let Some(i) = self.touch.fingers.iter().position(|f| f.id == id) else {
            return;
        };
        let before = std::mem::replace(&mut self.touch.fingers[i].at, p);
        if before == p {
            return;
        }
        if self.touch.mode == Mode::Multi {
            self.pinched();
            return;
        }
        if self.touch.mode == Mode::Claimed {
            self.raw(id, TouchPhase::Moved, p);
            return;
        }
        if i > 0 {
            return;
        }
        self.touch.sample(p, time);
        let start = self.touch.fingers[0].start;
        match self.touch.mode {
            Mode::Pending => {
                if self.raw(id, TouchPhase::Moved, p) {
                    (self.touch.press, self.touch.hold) = (None, None);
                    if self.touch.pressed {
                        self.cancel_press();
                    }
                    self.touch.mode = Mode::Claimed;
                    return;
                }
                self.due();
                let far = sub(p, start);
                if self.touch.mode == Mode::Pending && length(far) > self.touch.feel.slop() {
                    self.raw(id, TouchPhase::Cancelled, p);
                    self.decide(start, p);
                }
            }
            Mode::Pan => {
                let (h, v) = self.touch.axes;
                let d = sub(before, p);
                self.pan(Point::new(
                    if h { d.x } else { 0. },
                    if v { d.y } else { 0. },
                ));
            }
            Mode::Direct => {
                self.put(1, p, 0., 0.);
            }
            Mode::Back => self.pull_page(p),
            Mode::Held => {
                self.touch.moved |= length(sub(p, start)) > self.touch.feel.slop();
                if self.touch.moved {
                    self.put(1, p, 0., 0.);
                }
            }
            Mode::Caret => {
                self.touch.moved = true;
                self.place_caret(p);
            }
            Mode::Word | Mode::Handle => {
                self.touch.moved |= length(sub(p, start)) > 2.;
                if self.touch.moved {
                    self.drag_end(p);
                }
            }
            _ => {}
        }
    }

    /// The finger went far enough to say what it wants.
    fn decide(&mut self, start: Point, p: Point) {
        let d = sub(p, start);
        let upright = d.y.abs() > d.x.abs();
        self.touch.hold = None;
        if self.touch.edge_in && d.x > 0. && !upright {
            self.cancel_press();
            self.touch.mode = Mode::Back;
            self.on.go_back(BackPhase::Began);
            self.pull_page(p);
            return;
        }
        let direct = if let Some(b) = self.touch.under.slider {
            let wide = b.width > b.height * 1.25;
            let tall = b.height > b.width * 1.25;
            (wide && !upright) || (tall && upright) || wide == tall
        } else if self.touch.under.view {
            true
        } else {
            self.put(1, start, 0., 0.);
            match self.on.cursor() {
                CursorIcon::ResizeEW => !upright,
                CursorIcon::ResizeNS => upright,
                CursorIcon::Crosshair | CursorIcon::Grabbing => true,
                _ => false,
            }
        };
        let text = self.touch.under.editor || self.on.cursor() == CursorIcon::Text;
        if direct {
            self.follow(p);
            return;
        }
        let t = &mut self.touch;
        t.axes = if t.under.free {
            (true, true)
        } else {
            (!upright, upright)
        };
        t.mode = Mode::Pan;
        t.at = start;
        // The way to here was the finger making up its mind, so the content does not jump.
        let slop = t.feel.slop();
        let rest = mul(d, -(1. - slop / length(d).max(slop)));
        let nudge = if length(rest) < 0.5 {
            mul(d, -0.05)
        } else {
            rest
        };
        let nudge = Point::new(
            if t.axes.0 { nudge.x } else { 0. },
            if t.axes.1 { nudge.y } else { 0. },
        );
        self.phase(ScrollPhase::Began);
        self.pan(nudge);
        if self.touch.moved || text || !self.touch.under.scrolls.is_empty() {
            self.cancel_press();
        } else {
            // Nothing here scrolls, so the finger can move what it holds.
            self.phase(ScrollPhase::Cancelled);
            self.follow(p);
        }
    }
    fn pull_page(&mut self, p: Point) {
        let start = self.touch.fingers.first().map_or(p.x, |f| f.start.x);
        let part = (p.x - start) / self.on.width().max(1.);
        self.on.go_back(BackPhase::Moved(part.clamp(0., 1.)));
    }
    fn follow(&mut self, p: Point) {
        self.touch.mode = Mode::Direct;
        if !self.touch.pressed {
            self.press_now();
        }
        self.put(1, p, 0., 0.);
    }

    /// Moves the content by `d`, and past its end when there is nothing left.
    fn pan(&mut self, d: Point) {
        let mut rest = d;
        for x in [true, false] {
            let t = &mut self.touch;
            let (pull, n) = if x {
                (&mut t.pull.x, &mut rest.x)
            } else {
                (&mut t.pull.y, &mut rest.y)
            };
            if *pull == 0. || *n == 0. {
                continue;
            }
            // Back to the end first, and only then on.
            let next = *pull + *n;
            if next.signum() == pull.signum() && next != 0. {
                *pull = next;
                *n = 0.;
            } else {
                *n = next;
                *pull = 0.;
            }
        }
        if rest.x != 0. || rest.y != 0. {
            let at = self.touch.at;
            if self.put(4, at, rest.x, rest.y) {
                self.touch.moved = true;
                self.touch.show_bars();
            } else if let Some(view) = self.pulls(rest) {
                self.touch.edge = Some(view);
                self.touch.moved = true;
                let pull = add(self.touch.pull, rest);
                // Along the axis the content is longer in.
                self.touch.pull = if rest.y.abs() >= rest.x.abs() {
                    Point::new(0., pull.y)
                } else {
                    Point::new(pull.x, 0.)
                };
            }
        }
        self.show_pull();
    }
    fn show_pull(&mut self) {
        let t = &mut self.touch;
        let view = t.edge.unwrap_or(Rect::ZERO);
        let over = Point::new(rubber(t.pull.x, view.width), rubber(t.pull.y, view.height));
        if over != t.over {
            t.over = over;
            self.on.repaint();
        }
    }
    /// The area that gives way when content can go no further in this direction.
    fn pulls(&self, d: Point) -> Option<Rect> {
        if self.touch.desk || self.on.reduced() {
            return None;
        }
        let upright = d.y.abs() >= d.x.abs();
        let long = |s: &&(Rect, bool, bool)| if upright { s.2 } else { s.1 };
        let scrolls = &self.touch.under.scrolls;
        let found = scrolls.iter().find(long);
        // A list that lays out only what shows does not look longer, but it moved.
        let first = scrolls.first().filter(|_| self.touch.moved);
        found.or(first).map(|s| s.0)
    }

    pub fn finger_up(&mut self, id: u64, p: Point, time: f64, taken: bool) {
        let Some(i) = self.touch.fingers.iter().position(|f| f.id == id) else {
            return;
        };
        let finger = self.touch.fingers.remove(i);
        let mode = self.touch.mode;
        if mode == Mode::Claimed {
            let phase = if taken {
                TouchPhase::Cancelled
            } else {
                TouchPhase::Ended
            };
            self.raw(id, phase, p);
        } else if mode == Mode::Multi {
            self.touch.pinch = None;
            self.phase(ScrollPhase::Ended);
            // The finger that stays goes on scrolling.
            if self.touch.fingers.len() == 1 {
                self.touch.samples.clear();
                self.touch.mode = Mode::Pan;
                self.touch.axes = (true, true);
                self.touch.under = self.under(self.touch.fingers[0].at);
                self.phase(ScrollPhase::Began);
                return;
            }
        } else if i > 0 {
            return;
        }
        match mode {
            Mode::Pending => {
                self.raw(id, TouchPhase::Cancelled, p);
                self.touch.hold = None;
                if taken || self.touch.caught {
                    self.cancel_press();
                } else {
                    self.tapped();
                }
            }
            Mode::Pan => self.released(time, taken),
            Mode::Back => {
                let speed = self.touch.speed(time).x;
                let far = (p.x - finger.start.x) / self.on.width().max(1.);
                let leave = !taken && (speed > 300. || (far > 0.4 && speed > -100.));
                let phase = if leave {
                    BackPhase::Done
                } else {
                    BackPhase::Cancelled
                };
                self.on.go_back(phase);
            }
            Mode::Direct => {
                self.put(3, if taken { OUTSIDE } else { p }, 0., 0.);
                self.put(1, OUTSIDE, 0., 0.);
            }
            Mode::Held => {
                // One that selects text by itself gets the menu for it.
                self.touch.menu = !self.touch.moved;
                self.on.repaint();
                if self.touch.moved || taken {
                    self.put(3, if taken { OUTSIDE } else { p }, 0., 0.);
                }
                self.put(1, OUTSIDE, 0., 0.);
            }
            Mode::Caret | Mode::Word | Mode::Handle => {
                if mode != Mode::Caret {
                    let at = add(finger.at, self.touch.grip);
                    self.put(3, at, 0., 0.);
                }
                self.put(1, OUTSIDE, 0., 0.);
                self.touch.loupe = None;
                self.touch.menu = true;
                if self.touch.desk && mode == Mode::Word && !self.touch.moved && !taken {
                    // Nobody else draws a menu for the word.
                    self.touch.mode = Mode::Done;
                    self.put(18, finger.at, 0., 0.);
                }
                self.on.repaint();
                self.show_caret_handle();
            }
            Mode::Done => {
                if self.touch.hint.is_some() {
                    self.touch.until = Some(self.touch.clock + 1200.);
                } else if self.touch.pressed {
                    let at = self.aim_of_release();
                    self.put(3, at, 0., 0.);
                    self.put(1, OUTSIDE, 0., 0.);
                }
            }
            _ => {}
        }
        self.touch.pressed = false;
        self.touch.press = None;
        self.touch.hold = None;
        self.touch.mode = if self.touch.fingers.is_empty() {
            Mode::Idle
        } else if mode == Mode::Claimed {
            // The fingers that stay belong to who took them.
            Mode::Claimed
        } else {
            Mode::Done
        };
    }
    fn show_caret_handle(&mut self) {
        // Without text there is no other place for it.
        if self.touch.feel == TouchFeel::Android && !self.on.is_empty_field() {
            self.touch.until = Some(self.touch.clock + 4000.);
            self.on.repaint();
        }
    }

    fn tapped(&mut self) {
        if !self.touch.pressed && !self.aim_again() {
            self.cancel_press();
            return;
        }
        let t = &mut self.touch;
        t.tap = Some((t.clock, t.aim, t.count));
        let (editor, count) = (t.under.editor, t.count);
        t.typed = t.under.types;
        let into = std::mem::replace(&mut t.into, editor);
        let had = t.menu;
        t.menu = false;
        let caret = t
            .marks
            .filter(|m| editor && into && count == 1 && t.marked && m.collapsed() && m.editable);
        let shown = t.pressed;
        if !shown {
            self.press_now();
        }
        self.touch.pressed = false;
        if editor || shown || AT_ONCE {
            let at = self.aim_of_release();
            self.put(3, at, 0., 0.);
            self.put(1, OUTSIDE, 0., 0.);
        } else {
            self.touch.release = Some(self.touch.clock + FLASH);
        }
        if editor {
            self.show_caret_handle();
        }
        let t = &mut self.touch;
        if count > 1 {
            t.menu = true;
            t.tap = t.tap.filter(|_| count < 3);
        } else if !had && t.feel == TouchFeel::Ios {
            t.asked = caret;
        }
    }

    /// The finger left while it scrolled.
    fn released(&mut self, time: f64, taken: bool) {
        let t = &mut self.touch;
        let mut speed = mul(t.speed(time), -1.);
        if taken {
            speed = Point::ZERO;
        }
        if !t.axes.0 {
            speed.x = 0.;
        }
        if !t.axes.1 {
            speed.y = 0.;
        }
        if t.over != Point::ZERO {
            // It springs back, first a little further when it was thrown.
            let give = |v: f32, over: f32| if over == 0. { 0. } else { v * 0.3 };
            t.over_speed = Point::new(give(speed.x, t.over.x), give(speed.y, t.over.y));
            t.pull = Point::ZERO;
            self.phase(ScrollPhase::Ended);
            return;
        }
        // Throwing again before it stands adds up.
        let same = speed.x * t.carried.x + speed.y * t.carried.y > 0.;
        if same && length(speed) > 300. {
            speed = add(speed, t.carried);
        }
        let fast = length(speed);
        let calm = t.desk && self.on.reduced();
        if fast < 50. || !t.moved || calm {
            self.phase(ScrollPhase::Ended);
            return;
        }
        let way = mul(speed, 1. / fast);
        t.fling = Some(Fling {
            way,
            speed: fast.min(8000.),
            elapsed: 0.,
            gone: 0.,
        });
        self.phase(ScrollPhase::MomentumBegan);
    }

    /// Advances what goes on by itself. Runs before the tick of the widgets.
    pub fn tick(&mut self, dt: f32) {
        self.touch.clock += f64::from(dt);
        if !self.touch.needs_tick() {
            return;
        }
        self.fade_bars(dt);
        self.due();
        if let Some(mut f) = self.touch.fling {
            f.elapsed += dt;
            let (gone, end) = self.touch.feel.travel(f.speed, f.elapsed);
            let step = mul(f.way, gone - f.gone);
            f.gone = gone;
            self.touch.fling = Some(f);
            let at = self.touch.at;
            let went = (step.x == 0. && step.y == 0.) || self.put(4, at, step.x, step.y);
            self.touch.show_bars();
            if !went {
                // Into the end: what is left of the speed bends it.
                if let Some(view) = self.pulls(f.way) {
                    let left = self.touch.feel.speed_after(f.speed, f.elapsed);
                    let soft = match self.touch.feel {
                        TouchFeel::Ios => 0.8,
                        TouchFeel::Android => 0.5,
                    };
                    self.touch.edge = Some(view);
                    self.touch.over_speed = mul(f.way, left.min(4000.) * soft);
                    self.touch.over = mul(f.way, 0.01);
                }
            }
            if end || !went {
                self.touch.fling = None;
                self.phase(ScrollPhase::MomentumEnded);
            }
        } else if self.touch.fingers.is_empty() && self.touch.over != Point::ZERO {
            // A spring that does not swing.
            let (x, vx) = spring(self.touch.over.x, self.touch.over_speed.x, dt);
            let (y, vy) = spring(self.touch.over.y, self.touch.over_speed.y, dt);
            self.touch.over = Point::new(x, y);
            self.touch.over_speed = Point::new(vx, vy);
            self.on.repaint();
        }
        if matches!(self.touch.mode, Mode::Handle | Mode::Word) {
            let speed = self.touch.rim();
            if let (true, Some(f)) = (speed != 0., self.touch.fingers.first().copied()) {
                self.touch.moved = true;
                let c = self.touch.under.scrolls[0].0.center();
                if self.put(4, c, 0., speed * dt / 1000.) {
                    self.drag_end(f.at);
                }
            }
        }
    }

    /// Does what the clock says is due.
    fn due(&mut self) {
        let now = self.touch.clock;
        if self.touch.release.is_some_and(|at| at <= now) {
            self.let_go();
        }
        if self.touch.until.is_some_and(|at| at <= now) {
            self.touch.until = None;
            self.touch.hint = None;
            self.on.repaint();
        }
        if self.touch.mode != Mode::Pending {
            return;
        }
        let is_due = |at: Option<f64>| at.is_some_and(|at| at <= now);
        if (is_due(self.touch.press) || is_due(self.touch.hold)) && !self.aim_again() {
            // The finger may still scroll, and does nothing else.
            self.cancel_press();
            self.touch.caught = true;
            return;
        }
        if self.touch.press.is_some_and(|at| at <= now) {
            self.press_now();
        }
        if self.touch.hold.is_some_and(|at| at <= now) {
            self.held();
        }
    }

    /// The finger stayed where it is.
    fn held(&mut self) {
        let p = self.touch.fingers.first().map_or(self.touch.aim, |f| f.at);
        let aim = self.touch.aim;
        let was = self.touch.pressed;
        let id = self.touch.fingers.first().map_or(0, |f| f.id);
        self.raw(id, TouchPhase::Cancelled, p);
        self.cancel_press();
        self.touch.mode = Mode::Done;
        self.put(1, aim, 0., 0.);
        // Text is selected in one way everywhere, also where a widget has its own for a held finger.
        let words = self.on.cursor() == CursorIcon::Text;
        if !words && self.give(&Event::LongPress { pos: aim }) {
            haptic(Haptic::Pickup);
            self.touch.marked = true;
            self.touch.moved = false;
            self.touch.mode = Mode::Held;
            return;
        }
        let link = self.touch.under.link && self.on.cursor() == CursorIcon::Pointer;
        let text = link || self.touch.under.editor || words;
        let editor = self.touch.under.editor;
        let misspelled = editor && self.on.is_misspelled_at(aim);
        if (!editor || misspelled) && self.put(18, aim, 0., 0.) {
            haptic(Haptic::Pickup);
            self.put(1, OUTSIDE, 0., 0.);
            return;
        }
        if text {
            self.touch.marked = true;
            self.touch.moved = false;
            self.touch.grip = Point::ZERO;
            if editor && self.touch.feel == TouchFeel::Ios {
                self.touch.mode = Mode::Caret;
                self.place_caret(p);
            } else {
                haptic(Haptic::Pickup);
                self.touch.mode = Mode::Word;
                // The words of a link are taken whole, and a near finger means them.
                let at = if link { aim } else { p };
                self.put(2, at, 0., 0.);
                self.put(19, at, 0., 2.);
            }
            return;
        }
        if let Some(hint) = self.touch.under.named.clone() {
            // Its name, as there is no pointer that could rest on it.
            self.touch.hint = Some(hint);
            self.on.repaint();
        } else if was {
            // Nobody wants more than the press, which counts when the finger leaves.
            self.put(2, aim, 0., 0.);
            self.touch.pressed = true;
        }
    }

    fn place_caret(&mut self, p: Point) {
        let at = add(p, self.touch.grip);
        self.put(2, at, 0., 0.);
        self.put(3, at, 0., 0.);
        self.touch.loupe = Some(p);
        self.on.repaint();
    }

    /// Puts the caret near `p`, which may lie outside of the field. Its text then comes along.
    pub fn steer_caret(&mut self, p: Point) {
        let Some(clip) = self.touch.marks.map(|m| m.clip) else {
            return;
        };
        let inside = Point::new(
            p.x.clamp(clip.x, (clip.right() - 1.).max(clip.x)),
            p.y.clamp(clip.y + 1., (clip.bottom() - 1.).max(clip.y + 1.)),
        );
        let beyond = (p.y - inside.y).clamp(-24., 24.);
        if beyond != 0. {
            self.put(4, clip.center(), 0., beyond);
        }
        self.put(2, inside, 0., 0.);
        self.put(3, inside, 0., 0.);
        self.on.repaint();
    }

    fn take_handle(&mut self, p: Point, caret: Rect, head: bool) {
        let Some(m) = self.touch.marks else {
            return;
        };
        self.touch.under = self.under(caret.center());
        self.touch.at = caret.center();
        self.touch.grip = sub(caret.center(), p);
        self.touch.until = None;
        if m.collapsed() {
            self.touch.mode = Mode::Caret;
            return;
        }
        self.touch.mode = Mode::Handle;
        let other = if head { m.anchor } else { m.head };
        let shown = other.center().y > m.clip.y && other.center().y < m.clip.bottom();
        if shown {
            // As a mouse would: from the end that stays to the one that moves.
            let x = other
                .x
                .clamp(m.clip.x, (m.clip.right() - 0.5).max(m.clip.x));
            self.put(2, Point::new(x, other.center().y), 0., 0.);
        } else if head {
            self.put_with(2, caret.center(), 0., 0., true);
        } else {
            self.touch.mode = Mode::Done;
            return;
        }
        self.put(1, caret.center(), 0., 0.);
    }
    fn drag_end(&mut self, p: Point) {
        let at = add(p, self.touch.grip);
        self.put(1, at, 0., 0.);
        self.touch.loupe = Some(at);
        self.on.repaint();
    }

    /// Distance, angle and middle of the first two fingers.
    fn spread(&self) -> Option<(f32, f32, Point)> {
        let (a, b) = (
            self.touch.fingers.first()?.at,
            self.touch.fingers.get(1)?.at,
        );
        let d = sub(b, a);
        Some((length(d).max(1.), d.y.atan2(d.x), mul(add(a, b), 0.5)))
    }
    fn pinched(&mut self) {
        let (Some(old), Some(new)) = (self.touch.pinch, self.spread()) else {
            return;
        };
        self.touch.pinch = Some(new);
        let pos = new.2;
        self.touch.at = pos;
        let delta = new.0 / old.0 - 1.;
        if delta != 0. {
            self.put(22, pos, delta, 0.);
        }
        let turn = {
            use std::f32::consts::{PI, TAU};
            (new.1 - old.1 + PI).rem_euclid(TAU) - PI
        };
        if turn != 0. {
            self.give(&Event::Rotate { pos, delta: turn });
        }
        let d = sub(old.2, new.2);
        if d.x != 0. || d.y != 0. {
            self.put(4, pos, d.x, d.y);
        }
    }
}

/// One step of a critically damped spring back to 0.
fn spring(x: f32, v: f32, dt: f32) -> (f32, f32) {
    const W: f32 = 12.;
    let t = dt / 1000.;
    let k = v + W * x;
    let left = (-W * t).exp();
    let (x, v) = ((x + k * t) * left, (v - W * k * t) * left);
    if x.abs() < 0.5 && v.abs() < 20. {
        (0., 0.)
    } else {
        (x, v)
    }
}
