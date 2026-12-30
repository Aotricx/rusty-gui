//! The glance cards: every subject in its three sizes, and the small one again without a
//! current reading. Each team of widgets has a file with its own samples.
use GlanceState::Live;
use rusty_gui::{AccessAction, prelude::*};

#[path = "glance/board.rs"]
pub mod board;
#[path = "glance/body.rs"]
pub mod body;
#[path = "glance/daily.rs"]
pub mod daily;
#[path = "glance/field.rs"]
pub mod field;
#[path = "glance/free.rs"]
pub mod free;
#[path = "glance/home.rs"]
pub mod home;
#[path = "glance/music.rs"]
pub mod music;
#[path = "glance/play.rs"]
pub mod play;
#[path = "glance/science.rs"]
pub mod science;
#[path = "glance/time.rs"]
pub mod time;
#[path = "glance/travel.rs"]
pub mod travel;
#[path = "glance/updates.rs"]
pub mod updates;
#[path = "glance/watch.rs"]
pub mod watch;
#[path = "glance/work.rs"]
pub mod work;
#[path = "glance/worlds.rs"]
pub mod worlds;

/// A name, and what makes its card in one size and state.
pub type Make = fn(GlanceSize, GlanceState) -> Box<dyn Widget>;

/// The sizes of one subject side by side, or below each other where there is less room.
pub struct Board {
    wide: Row,
    tall: Column,
    is_wide: bool,
}
impl Board {
    const WIDE: f32 = 700.;
    /// From here on the sizes stand side by side.
    const APART: f32 = 640.;

    pub fn of(make: Make) -> Box<dyn Widget> {
        let old = GlanceState::Stale("12 min ago".into());
        let [small, medium, large] = GlanceSize::ALL.map(|s| shared(make(s, Live)));
        let old = shared(make(GlanceSize::Small, old));
        let gap = 20.;
        let [low, high] = [GlanceSize::Small, GlanceSize::Large].map(|s| s.ideal_size().height);
        let fill = |h| Sizing::new(Length::Fill, Length::Fixed(h));
        let pair = |h| {
            Row::new()
                .with_gap(gap)
                .push_sized(small.clone(), fill(h))
                .push_sized(old.clone(), fill(h))
        };
        // Both columns end on the same line.
        let half = (high - gap) * 0.5;
        let side = Column::new()
            .with_gap(gap)
            .push_sized(medium.clone(), fill(half))
            .push_sized(pair(half), fill(half));
        Box::new(Self {
            wide: Row::new()
                .with_gap(gap)
                .push_sized(large.clone(), fill(high))
                .push_sized(side, fill(high)),
            tall: Column::new()
                .with_gap(gap)
                .push_sized(pair(low), fill(low))
                .push_sized(medium, fill(low))
                .push_sized(large, fill(high)),
            is_wide: true,
        })
    }
    fn shown(&self) -> &dyn Widget {
        if self.is_wide { &self.wide } else { &self.tall }
    }
    fn shown_mut(&mut self) -> &mut dyn Widget {
        if self.is_wide {
            &mut self.wide
        } else {
            &mut self.tall
        }
    }
}
impl Widget for Board {
    fn id(&self) -> WidgetId {
        self.shown().id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = c.max_width.min(Self::WIDE);
        let room = Constraints::loose(Size::new(width, c.max_height));
        let size = if width < Self::APART {
            self.tall.measure(room, ctx)
        } else {
            self.wide.measure(room, ctx)
        };
        // It takes the whole width and stands in the middle of it.
        let whole = if c.max_width.is_finite() {
            c.max_width
        } else {
            size.width
        };
        c.constrain(Size::new(whole, size.height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.is_wide = r.width >= Self::APART;
        // A phone gives the cards its whole width.
        let width = match r.width {
            w if self.is_wide => w.min(Self::WIDE),
            w if w < 420. => w,
            _ => 340.,
        };
        let x = r.x + ((r.width - width) * 0.5).floor();
        self.shown_mut()
            .layout(Rect::new(x, r.y, width, r.height), ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.shown().paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.shown_mut().handle_event(e, ctx)
    }
    fn wants_tick(&self) -> bool {
        self.shown().wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.shown().tick_interval_ms()
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.shown_mut()
            .handle_accessibility_action(id, action, ctx)
    }
}

/// A route, a name and samples.
pub type Shelf = (&'static str, &'static str, Samples);

/// Whether this program holds a part. All of them do, except those that `GALLERY_PART` cut down
/// while they were compiled.
#[allow(dead_code)]
pub const fn holds(part: &str) -> bool {
    if !cfg!(target_arch = "wasm32") {
        return true;
    }
    let Some(own) = option_env!("GALLERY_PART") else {
        return true;
    };
    let (own, part) = (own.as_bytes(), part.as_bytes());
    let mut same = own.len() == part.len();
    let mut i = 0;
    while same && i < own.len() {
        same = own[i] == part[i];
        i += 1;
    }
    same
}
type Samples = &'static [(&'static str, Make)];
/// A shelf of the part `cards` or `feeds`, empty in a program that leaves that part out.
const fn card(samples: Samples) -> Samples {
    if holds("cards") { samples } else { &[] }
}
const fn feed(samples: Samples) -> Samples {
    if holds("feeds") { samples } else { &[] }
}
/// Whether this program has the shelf at this place.
#[allow(dead_code)]
fn has(shelf: usize) -> bool {
    !SHELVES[shelf].2.is_empty() || SHELVES[shelf].0 == "board" && holds("cards")
}

/// The shelves of the gallery section: the end of the route, such as `glance-body`, the name and
/// the samples.
#[allow(dead_code)]
pub const SHELVES: [Shelf; 15] = [
    ("travel", "Travel", card(travel::SAMPLES)),
    ("body", "Body", card(body::SAMPLES)),
    ("home", "Home", card(home::SAMPLES)),
    ("time", "Time", card(time::SAMPLES)),
    ("free", "Free time", card(free::SAMPLES)),
    ("work", "Work", card(work::SAMPLES)),
    ("daily", "Daily life", card(daily::SAMPLES)),
    ("watch", "Live views", feed(watch::SAMPLES)),
    ("science", "Science", feed(science::SAMPLES)),
    ("music", "Music", feed(music::SAMPLES)),
    ("play", "Games", feed(play::SAMPLES)),
    ("field", "Field notes", feed(field::SAMPLES)),
    ("worlds", "Little worlds", feed(worlds::SAMPLES)),
    ("updates", "Live reports", feed(updates::SAMPLES)),
    // Cards of all shelves on one board, see `board::Sample`.
    ("board", "Board", &[]),
];

/// Every sample of the gallery section, in the order of the shelves.
#[allow(dead_code)]
pub fn samples() -> Vec<(&'static str, Make)> {
    SHELVES.map(|(_, _, samples)| samples).concat()
}

/// Only the tabbed gallery can ask the browser for more shelves.
#[allow(dead_code)]
pub fn choice(shelf: usize, inline: bool) -> Tabs {
    let names = (0..SHELVES.len())
        .filter(|at| !inline || has(*at))
        .map(|at| TabItem::new(SHELVES[at].0, SHELVES[at].1));
    Tabs::new(names.collect())
        // Keep the strip at its measured height as the page scrolls above the viewport.
        .with_natural_widths()
        .with_sideways_scroll()
        .with_label("Glance cards")
        .with_selected(SHELVES[shelf].0)
}

/// Which shelf a route such as `glance-body` names.
#[allow(dead_code)]
pub fn shelf(route: &str) -> Option<usize> {
    let name = route.strip_prefix("glance-")?;
    let at = SHELVES.iter().position(|(id, ..)| *id == name)?;
    has(at).then_some(at)
}

/// Boards for [`super::sheet::run_wide`].
#[allow(dead_code)]
pub fn boards(
    samples: &[(&'static str, Make)],
) -> Vec<(&'static str, impl Fn() -> Box<dyn Widget>)> {
    samples
        .iter()
        .map(|&(name, make)| (name, move || Board::of(make)))
        .collect()
}
