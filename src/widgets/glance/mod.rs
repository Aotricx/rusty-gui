//! Cards that answer one question at a glance, each in a small, a medium and a large layout.
//!
//! [`GlanceCard`] is the frame they all sit in: the surface, the corners, the place of the
//! picture and the words, the look of an old or missing reading, and the way the parts move when
//! the size changes. Every value comes from the app as it is; nothing here makes one up.
use super::{draw_icon, line_label};
use crate::{font, prelude::*};

/// The size and state of a widget with a `card`.
macro_rules! glance_accessors {
    () => {
        /// Chooses one of the three layouts. Without this the rectangle decides.
        #[must_use]
        pub fn with_size(mut self, size: GlanceSize) -> Self {
            self.card.set_size(Some(size));
            self
        }
        /// Changes the layout. The same shapes move to their new places.
        pub fn set_size(&mut self, size: Option<GlanceSize>) {
            self.card.set_size(size);
        }
        /// Says whether the readings are current, old, or not there yet.
        #[must_use]
        pub fn with_state(mut self, state: GlanceState) -> Self {
            self.card.set_state(state);
            self
        }
        /// Changes how far the readings can be trusted.
        pub fn set_state(&mut self, state: GlanceState) {
            self.card.set_state(state);
        }
    };
}
mod activity_rings;
mod breathing;
mod days;
mod heart_rate;
mod medicines;
mod pulse;
pub(in crate::widgets) mod reading;
mod rowing_card;
mod scrub;
mod sleep;
mod steps;
mod vital;
mod water;
mod workout;
pub use activity_rings::{ActivityDay, ActivityGoal, ActivityRings, ActivityWords};
pub use breathing::{BreathEvent, BreathPattern, BreathPhase, BreathWords, BreathingGuide};
pub use heart_rate::{HeartRate, HeartWords, HeartZone};
pub use medicines::{DoseWords, DosesToday, MedicineDose};
pub use rowing_card::*;
pub use sleep::{SleepNight, SleepStage, SleepWords};
pub use steps::{StepsToday, StepsWords};
pub use vital::{VitalPlace, VitalPoint, VitalReading, VitalWords};
pub use water::{WaterAction, WaterDay, WaterWords};
pub use workout::{WorkoutAction, WorkoutCard, WorkoutMeasure, WorkoutSplit, WorkoutWords};

mod arrival;
mod compass;
mod departure;
mod flight;
pub(in crate::widgets) mod line;
mod mountain_hike;
mod navigation;
mod order_book;
mod speed_trip;
pub(in crate::widgets) mod street_map;
mod track;
mod train_ride;
mod weather;
pub use arrival::{ArrivalCard, ArrivalVehicle};
pub use compass::{CompassCard, CompassWords};
pub use departure::{DepartureCard, DepartureWords, LineDeparture};
pub use flight::FlightCard;
pub use mountain_hike::*;
pub use navigation::{Navigation, RouteStep, RouteTurn, draw_turn};
pub use order_book::*;
pub use speed_trip::SpeedTrip;
pub use street_map::{MapGround, MapStreet, StreetMap};
pub use track::{TrackCard, TrackPoint};
pub use train_ride::*;
pub use weather::{WeatherCard, WeatherWords};

mod board;
pub use board::{BoardCard, BoardChange, BoardPlace, BoardWords, GlanceBoard};

mod air_quality;
pub use air_quality::*;
mod car_charge;
pub use car_charge::*;
mod device_batteries;
pub use device_batteries::*;
mod door_lock;
pub use door_lock::*;
mod home_appliance;
pub use home_appliance::*;
mod home_energy;
pub use home_energy::*;
mod espresso_shot;
pub(in crate::widgets) mod home_parts;
pub use espresso_shot::*;
mod drum_pads;
pub(in crate::widgets) mod live_parts;
pub use drum_pads::*;
mod interval_training;
pub use interval_training::*;
mod plant_care;
pub use plant_care::*;
mod aquarium;
pub use aquarium::*;
mod chess_clock;
pub use chess_clock::*;
mod server_rack;
pub use server_rack::*;
mod release_launch;
pub use release_launch::*;
mod print_job;
pub use print_job::*;
mod robot_vacuum;
pub use robot_vacuum::*;
mod sailing_card;
pub use sailing_card::*;
mod sky_tonight;
pub use sky_tonight::*;
mod now_playing;
pub use now_playing::*;
mod room_light;
pub use room_light::*;
mod thermostat;
pub use thermostat::*;

mod alarm_card;
pub use alarm_card::*;
mod budget_card;
pub use budget_card::*;
mod countdown_card;
pub use countdown_card::*;
mod next_meeting;
pub use next_meeting::*;
mod score_card;
pub use score_card::*;
mod ticker_card;
pub use ticker_card::*;
pub(in crate::widgets) mod time_parts;
mod timer_card;
pub use timer_card::*;
mod world_hours;
pub use world_hours::*;

mod pour_over;
pub use pour_over::*;
mod spirit_level;
pub use spirit_level::*;
mod care_day;
pub use care_day::*;
mod barbell_load;
pub use barbell_load::*;
mod run_splits;
pub use run_splits::*;
mod music;
pub use music::*;
mod metronome;
pub use metronome::*;
mod pitch_tuner;
pub use pitch_tuner::*;
mod muscle_map;
pub use muscle_map::*;
mod bedtime_dial;
pub use bedtime_dial::*;
mod cycle_ring;
pub use cycle_ring::*;
pub(in crate::widgets) mod daily_parts;
mod mood_day;
pub use mood_day::*;
mod watch;
pub use watch::*;
mod pressure_log;
pub use pressure_log::*;

/// The three layouts of a glance card. Each one is a design of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GlanceSize {
    /// One number or shape and a word, about 160 by 160.
    Small,
    /// The glance and what belongs around it, about 340 by 160.
    #[default]
    Medium,
    /// The whole story with its controls, about 340 by 360.
    Large,
}
impl GlanceSize {
    /// All sizes from small to large.
    pub const ALL: [Self; 3] = [Self::Small, Self::Medium, Self::Large];
    /// The layout that fits a rectangle.
    #[must_use]
    pub fn for_rect(rect: Rect) -> Self {
        if rect.width < 260. {
            Self::Small
        } else if rect.height < 280. {
            Self::Medium
        } else {
            Self::Large
        }
    }
    /// The size the layout was drawn for.
    #[must_use]
    pub fn ideal_size(self) -> Size {
        match self {
            Self::Small => Size::new(160., 160.),
            Self::Medium => Size::new(340., 160.),
            Self::Large => Size::new(340., 360.),
        }
    }
}

/// How far a reading can be trusted. The words are the app's, such as "4 min ago".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum GlanceState {
    /// The reading is current.
    #[default]
    Live,
    /// The last reading is still shown, but it is old.
    Stale(String),
    /// The source is not connected. A last reading may still be shown.
    Offline(String),
    /// There has been no reading yet. Widgets show a dash, never a zero.
    Missing(String),
}
impl GlanceState {
    /// Whether the reading is current.
    #[must_use]
    pub fn is_live(&self) -> bool {
        *self == Self::Live
    }
    /// Whether there is a value to show at all.
    #[must_use]
    pub fn has_value(&self) -> bool {
        !matches!(self, Self::Missing(_))
    }
    /// What the app says about a reading that is not current.
    #[must_use]
    pub fn words(&self) -> Option<&str> {
        match self {
            Self::Live => None,
            Self::Stale(s) | Self::Offline(s) | Self::Missing(s) => Some(s),
        }
    }
    /// The symbol in front of [`Self::words`].
    #[must_use]
    pub fn icon(&self) -> Option<IconName> {
        match self {
            Self::Live => None,
            Self::Stale(_) => Some(IconName::Clock),
            Self::Offline(_) => Some(IconName::CrossCircle),
            Self::Missing(_) => Some(IconName::Info),
        }
    }
    /// The color a part of the picture takes in this state: itself while live, and gray with a
    /// trace of its hue or none at all after that.
    #[must_use]
    pub fn tint(&self, color: Color, theme: &Theme) -> Color {
        let keep = match self {
            Self::Live => return color,
            Self::Stale(_) => 0.3,
            Self::Offline(_) | Self::Missing(_) => 0.,
        };
        let mut gray = color.to_oklch();
        gray.c *= keep;
        let quiet = if self.has_value() { 0.25 } else { 0.55 };
        Color::from_oklch(gray)
            .mix(theme.palette.surface, quiet)
            .with_alpha(f32::from(color.a) / 255.)
    }
    /// The color of the main number: muted when the reading is not current.
    #[must_use]
    pub fn ink(&self, theme: &Theme) -> Color {
        if self.is_live() {
            theme.palette.text
        } else {
            theme.palette.muted
        }
    }
}

/// A color of [`theme_presets::data_color`](crate::theme_presets::data_color) deepened for the one
/// strong shape of a picture. It keeps 3:1 to the card.
#[must_use]
pub fn glance_color(theme: &Theme, index: usize) -> Color {
    let base = crate::theme_presets::data_color(theme, index);
    let mut deep = base.to_oklch();
    let (light, chroma) = match theme.mode {
        ThemeMode::Light => (0.9, 1.3),
        ThemeMode::Dark => (0.92, 1.2),
    };
    deep.l *= light;
    deep.c *= chroma;
    let deep = Color::from_oklch(deep.to_srgb_gamut());
    if deep.contrast_ratio(theme.palette.surface) >= 3. {
        deep
    } else {
        base
    }
}

/// A side of the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlanceEdge {
    /// The left side.
    Left,
    /// The right side.
    Right,
    /// The upper side.
    Top,
    /// The lower side.
    Bottom,
}

/// A soft fade from the picture into the card, so that words can stand beside it without a box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlanceFade {
    /// The side that disappears.
    pub edge: GlanceEdge,
    /// Up to this distance from the edge nothing of the picture is left.
    pub hidden: f32,
    /// From this distance on the picture is whole.
    pub clear: f32,
}
impl GlanceFade {
    /// Fades from `edge`: covered up to `hidden` pixels away from it, whole from `clear` on.
    #[must_use]
    pub fn new(edge: GlanceEdge, hidden: f32, clear: f32) -> Self {
        Self {
            edge,
            hidden: hidden.max(0.),
            clear: clear.max(hidden.max(0.)),
        }
    }
    /// Paints the fade over whatever `rect` shows, in the color the words stand on.
    pub fn paint(self, c: &mut Canvas<'_>, rect: Rect, onto: Color) {
        let side = |from: f32, size: f32| match self.edge {
            GlanceEdge::Left => Rect::new(rect.x + from, rect.y, size, rect.height),
            GlanceEdge::Right => Rect::new(rect.right() - from - size, rect.y, size, rect.height),
            GlanceEdge::Top => Rect::new(rect.x, rect.y + from, rect.width, size),
            GlanceEdge::Bottom => Rect::new(rect.x, rect.bottom() - from - size, rect.width, size),
        };
        let room = match self.edge {
            GlanceEdge::Left | GlanceEdge::Right => rect.width,
            GlanceEdge::Top | GlanceEdge::Bottom => rect.height,
        };
        let hidden = self.hidden.min(room).round();
        c.fill_rect(side(0., hidden), onto);
        let steps = (self.clear.min(room) - hidden).max(0.).ceil() as usize;
        for i in 0..steps {
            // Slow at both ends, so that neither shows as a line.
            let t = (i as f32 + 0.5) / (self.clear - hidden).max(1.);
            let left = 1. - t * t * (3. - 2. * t);
            c.fill_rect(
                side(hidden + i as f32, 1.),
                onto.with_alpha(left.clamp(0., 1.)),
            );
        }
    }
}

/// Where the parts of a card go. [`GlanceCard::places`] gives a good start for most subjects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlancePlaces {
    /// The picture, with a small even margin to the card.
    pub picture: Rect,
    /// The first line of words.
    pub title: Rect,
    /// The quieter line below it.
    pub detail: Rect,
    /// Room beside the title for a number or a control, only in [`GlanceSize::Large`].
    pub rest: Rect,
}

/// The frame of a glance card. A widget keeps one, asks it for places during layout and paints
/// between [`Self::paint_card`] and its own words.
///
/// The card remembers where each part was. When the size changes, the same parts move to their
/// new places in the time of a slow transition, and stand there at once with reduced motion.
#[derive(Clone, Debug)]
pub struct GlanceCard {
    fixed: Option<GlanceSize>,
    size: GlanceSize,
    state: GlanceState,
    bounds: Rect,
    frame: Animated<Size>,
    arrival: Animated<f32>,
    parts: Vec<Option<Animated<Rect>>>,
    /// The parts that came with this size.
    new: Vec<usize>,
    shown: bool,
}
impl Default for GlanceCard {
    fn default() -> Self {
        Self::new()
    }
}
impl GlanceCard {
    /// A card that picks the layout from the rectangle it gets.
    #[must_use]
    pub fn new() -> Self {
        let still = |v| Animated::new(v, Pace::Slow, Easing::EaseOutCubic);
        Self {
            fixed: None,
            size: GlanceSize::default(),
            state: GlanceState::Live,
            bounds: Rect::ZERO,
            frame: Animated::new(Size::ZERO, Pace::Slow, Easing::EaseOutCubic),
            arrival: still(1.),
            parts: Vec::new(),
            new: Vec::new(),
            shown: false,
        }
    }
    /// Chooses one layout, or lets the rectangle choose with `None`.
    pub fn set_size(&mut self, size: Option<GlanceSize>) {
        self.fixed = size;
    }
    /// The layout in use.
    #[must_use]
    pub fn size(&self) -> GlanceSize {
        self.size
    }
    /// Says how far the readings can be trusted.
    pub fn set_state(&mut self, state: GlanceState) {
        self.state = state;
    }
    /// How far the readings can be trusted.
    #[must_use]
    pub fn state(&self) -> &GlanceState {
        &self.state
    }
    /// The rectangle of the last layout.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
    /// The size to ask for: the ideal of the chosen layout, or of the largest that fits.
    #[must_use]
    pub fn measure(&self, room: Constraints) -> Size {
        let size = self.fixed.unwrap_or_else(|| {
            let fits = |s: &GlanceSize| {
                let ideal = s.ideal_size();
                ideal.width <= room.max_width.max(320.) && ideal.height <= room.max_height
            };
            let found = GlanceSize::ALL.into_iter().rev().find(fits);
            let found = found.unwrap_or(GlanceSize::Small);
            // A phone is a little narrower than the ideal and still wants the wide layout.
            if room.max_width < 260. {
                GlanceSize::Small
            } else {
                found
            }
        });
        let ideal = size.ideal_size();
        let width = if size == GlanceSize::Small || room.max_width >= ideal.width {
            ideal.width
        } else {
            room.max_width
        };
        room.constrain(Size::new(width, ideal.height))
    }
    /// Takes the rectangle of this layout pass and returns the layout to use. Call it before
    /// [`Self::part`].
    pub fn begin(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> GlanceSize {
        let motion = &ctx.theme.motion;
        let size = self.fixed.unwrap_or_else(|| GlanceSize::for_rect(bounds));
        if !self.shown {
            self.frame.snap_to(bounds.size());
        } else if size != self.size {
            // The surface grows from what both sizes cover. It never paints outside its bounds.
            let old = self.frame.value();
            self.frame.snap_to(Size::new(
                old.width.min(bounds.width),
                old.height.min(bounds.height),
            ));
            self.frame.set_target(bounds.size(), motion);
            self.arrival.snap_to(0.);
            self.arrival.set_target(1., motion);
            self.new.clear();
        } else if self.is_moving() {
            self.frame.set_target(bounds.size(), motion);
        } else {
            self.frame.snap_to(bounds.size());
        }
        self.shown = true;
        self.size = size;
        self.bounds = bounds;
        size
    }
    /// Gives the part number `key` its place and returns where to draw it now. The place itself
    /// is where it can be pressed from the first moment. A part that this layout does not have is
    /// left out or gets an empty place, and appears with [`Self::arrival`] when it comes back.
    pub fn part(&mut self, key: usize, place: Rect, ctx: &UiContext<'_>) -> Rect {
        if self.parts.len() <= key {
            self.parts.resize(key + 1, None);
        }
        // An empty place says that this layout does not have it. As a target it would send the
        // part to the corner of the window, and bring it back from there.
        if place.is_empty() {
            self.parts[key] = None;
            return Rect::new(place.x, place.y, 0., 0.);
        }
        let place = Rect::new(
            place.x - self.bounds.x,
            place.y - self.bounds.y,
            place.width,
            place.height,
        );
        let moving = self.arrival.active();
        if let Some(slot) = self.parts.get_mut(key) {
            match slot {
                Some(at) if moving => at.set_target(place, &ctx.theme.motion),
                Some(at) => at.snap_to(place),
                None => {
                    *slot = Some(Animated::new(place, Pace::Slow, Easing::EaseOutCubic));
                    if moving {
                        self.new.push(key);
                    }
                }
            }
        }
        self.drawn(key)
    }
    /// Where part `key` is drawn at this moment.
    #[must_use]
    pub fn drawn(&self, key: usize) -> Rect {
        let at = self.parts.get(key).copied().flatten();
        let at = at.map_or(Rect::ZERO, |a| a.value());
        Rect::new(
            at.x + self.bounds.x,
            at.y + self.bounds.y,
            at.width,
            at.height,
        )
    }
    /// From 0 right after a change of size to 1 when everything is in its place. Words that only
    /// one layout has fade in with it.
    #[must_use]
    pub fn arrival(&self) -> f32 {
        self.arrival.value()
    }
    /// How strong part `key` is to be painted: [`Self::arrival`] when the size before did not
    /// have it, and 1 for a part that only moves.
    #[must_use]
    pub fn presence(&self, key: usize) -> f32 {
        if self.new.contains(&key) {
            self.arrival()
        } else {
            1.
        }
    }
    /// Whether the parts are still on their way, so that the widget wants ticks.
    #[must_use]
    pub fn is_moving(&self) -> bool {
        self.arrival.active() || self.frame.active()
    }
    /// Moves the parts on. Returns whether something changed.
    pub fn advance(&mut self, dt_ms: f32, motion: &Motion) -> bool {
        if !self.is_moving() {
            return false;
        }
        self.frame.advance(dt_ms, motion);
        self.arrival.advance(dt_ms, motion);
        for part in self.parts.iter_mut().flatten() {
            part.advance(dt_ms, motion);
        }
        true
    }
    /// The margin between the card and its picture.
    #[must_use]
    pub fn margin(theme: &Theme) -> f32 {
        theme.spacing.s2
    }
    /// The area for words: the bounds inside a comfortable padding.
    #[must_use]
    pub fn content(&self, theme: &Theme) -> Rect {
        self.bounds
            .inset(Insets::all(if self.size == GlanceSize::Small {
                theme.spacing.s3
            } else {
                theme.spacing.s4
            }))
    }
    /// Common places: words below the picture in Small and Large, and to its left in Medium.
    #[must_use]
    pub fn places(&self, theme: &Theme) -> GlancePlaces {
        let (s, a) = (theme.spacing, theme.type_scale);
        let area = self.bounds.inset(Insets::all(Self::margin(theme)));
        let words = self.content(theme);
        let small = self.size == GlanceSize::Small;
        let first = font::line_height(if small { a.copy_lg } else { a.heading });
        let second = font::line_height(if small { a.meta } else { a.copy });
        let height = first + s.s0_5 + second;
        if self.size == GlanceSize::Medium {
            let width = (words.width * 0.5).round();
            let y = words.bottom() - height;
            return GlancePlaces {
                picture: Rect::new(
                    area.x + (area.width * 0.42).round(),
                    area.y,
                    area.width - (area.width * 0.42).round(),
                    area.height,
                ),
                title: Rect::new(words.x, y, width, first),
                detail: Rect::new(words.x, y + first + s.s0_5, width, second),
                rest: Rect::new(words.x, words.y, width, (y - words.y - s.s2).max(0.)),
            };
        }
        let y = words.bottom() - height;
        let rest = if small {
            0.
        } else {
            (words.width * 0.34).round()
        };
        let width = words.width - if small { 0. } else { rest + s.s3 };
        GlancePlaces {
            picture: Rect::new(
                area.x,
                area.y,
                area.width,
                (y - area.y - if small { s.s1_5 } else { s.s3 }).max(0.),
            ),
            title: Rect::new(words.x, y, width, first),
            detail: Rect::new(words.x, y + first + s.s0_5, width, second),
            rest: Rect::new(words.right() - rest, y, rest, height),
        }
    }
    /// Paints the surface alone.
    pub fn paint_card(&self, c: &mut Canvas<'_>, theme: &Theme) {
        let r =
            Rect::from_origin_size(Point::new(self.bounds.x, self.bounds.y), self.frame.value());
        let corners = CornerRadii::all(theme.radii.xxl);
        if theme.mode == ThemeMode::Light {
            c.draw_elevation_shadow(r, corners, 1, theme.mode);
        }
        c.fill_rounded_rect(r, corners, theme.palette.surface);
        let edge = theme.palette.border_subtle;
        c.stroke_rounded_rect(r, corners, theme.border_width(), edge);
    }
    /// Where to paint after [`Self::paint_card`]. While the size changes this is the surface as it
    /// is now, a little inside its round corners, so that nothing is seen beside an edge that is
    /// still on its way. Otherwise it is `rest`, such as the clip that is there already.
    /// Push it as the clip, and pop that when the picture, the words and the controls are painted.
    #[must_use]
    pub fn open_area(&self, rest: Rect, theme: &Theme) -> Rect {
        if !self.is_moving() {
            return rest;
        }
        let at = Point::new(self.bounds.x, self.bounds.y);
        // A square corner this far in still lies on a round one.
        let inside = theme.radii.xxl * (1. - std::f32::consts::FRAC_1_SQRT_2);
        Rect::from_origin_size(at, self.frame.value()).inset(Insets::all(inside))
    }
    /// Paints `draw` cut to `rect` with corners that share their center with those of the card.
    /// `fades` lets sides melt into the card: `None`, `Some(fade)` or several.
    pub fn paint_picture(
        &self,
        c: &mut Canvas<'_>,
        rect: Rect,
        fades: impl IntoIterator<Item = GlanceFade>,
        theme: &Theme,
        draw: impl FnOnce(&mut Canvas<'_>, Rect),
    ) {
        // Whole device pixels: the picture and what covers its corners must end on the same line.
        let scale = c.scale_factor().max(1.);
        let snap = |v: f32| (v * scale).round() / scale;
        let (x, y) = (snap(rect.x), snap(rect.y));
        let rect = Rect::new(x, y, snap(rect.right()) - x, snap(rect.bottom()) - y);
        if rect.is_empty() {
            return;
        }
        let onto = theme.palette.surface;
        c.push_clip(rect);
        draw(c, rect);
        for fade in fades {
            fade.paint(c, rect, onto);
        }
        let radius = CornerRadii::all(theme.radii.xxl)
            .inner(Self::margin(theme))
            .top_left;
        super::scenes::round_off(c, rect, radius, onto);
        c.pop_clip();
    }
    /// Paints a line and a quieter one below it. When the reading is not current, the second line
    /// says so with a symbol and the app's words instead of `detail`.
    pub fn paint_words(
        &self,
        c: &mut Canvas<'_>,
        (first, second): (Rect, Rect),
        (title, detail): (&str, &str),
        theme: &Theme,
    ) {
        let (p, a) = (&theme.palette, theme.type_scale);
        let small = self.size == GlanceSize::Small;
        let (size, bold) = (
            if small { a.copy_lg } else { a.heading },
            FontWeight::SemiBold,
        );
        line_label(
            c,
            first,
            title,
            super::caption_size([(title, first.width)], size, bold, theme),
            bold,
            self.state.ink(theme),
            false,
        );
        self.paint_detail(
            c,
            second,
            detail,
            if small { a.meta } else { a.copy },
            p.muted,
            theme,
        );
    }
    /// The quieter line alone, in any size and color. It gives way to the state when the reading
    /// is not current.
    pub fn paint_detail(
        &self,
        c: &mut Canvas<'_>,
        mut row: Rect,
        detail: &str,
        size: f32,
        ink: Color,
        theme: &Theme,
    ) {
        let mut words = detail;
        if let (Some(state), Some(icon)) = (self.state.words(), self.state.icon()) {
            words = state;
            let side = size;
            draw_icon(
                c,
                Rect::new(row.x - side * 0.1, row.center().y - side * 0.5, side, side),
                icon,
                theme.input_border_width(),
                theme.palette.muted,
            );
            row.x += side + theme.spacing.s1;
            row.width -= side + theme.spacing.s1;
        }
        // Where it is narrow the words are smaller before they are cut.
        let wide = font::measure_text(words, size, FontWeight::Regular).width;
        let small = theme.type_scale.meta;
        let size = if super::usual_size(size, theme).is_some() {
            super::caption_size([(words, row.width)], size, FontWeight::Regular, theme)
        } else if wide > row.width {
            size.min(small)
        } else {
            size
        };
        line_label(c, row, words, size, FontWeight::Regular, ink, false);
    }
}

/// The first of these texts that fits, or the last one. A number that is cut in the middle says
/// something else, so a card says less before it cuts one.
fn that_fits(texts: Vec<String>, width: f32, size: f32, weight: FontWeight) -> String {
    let last = texts.len().saturating_sub(1);
    let fits = |text: &str| font::measure_text(text, size, weight).width <= width;
    let found = texts.iter().position(|text| fits(text)).unwrap_or(last);
    texts.into_iter().nth(found).unwrap_or_default()
}

/// Paints a round button of `strip` with a symbol: `strong` for the main action of the card.
fn paint_round(
    c: &mut Canvas<'_>,
    strip: &ActionStrip,
    (key, place, icon): (&str, Rect, IconName),
    strong: Option<Color>,
    ctx: &UiContext<'_>,
) {
    let t = ctx.theme;
    let p = &t.palette;
    let side = place.width.min(place.height).min(t.control_heights.lg);
    let r = Rect::new(
        place.center().x - side * 0.5,
        place.center().y - side * 0.5,
        side,
        side,
    );
    let round = CornerRadii::all(side * 0.5);
    let (held, over) = (strip.pressed() == key, strip.hovered() == key);
    let ink = if let Some(color) = strong {
        let deep = if held { 0.2 } else { 0.1 };
        let fill = if held || over {
            color.mix(p.text, deep)
        } else {
            color
        };
        c.fill_rounded_rect(r, round, fill);
        navigation::on_color(color, t)
    } else {
        c.fill_rounded_rect(r, round, p.surface_sunken);
        if held || over {
            c.fill_rounded_rect(r, round, if held { p.press } else { p.hover });
        }
        p.text
    };
    let size = t.spacing.s4;
    let at = Rect::new(
        r.center().x - size * 0.5,
        r.center().y - size * 0.5,
        size,
        size,
    );
    draw_icon(c, at, icon, t.input_border_width(), ink);
    if strip.keyboard && ctx.is_focused(strip.id()) && strip.focus == key {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
    }
}

/// The first of `sizes`, the largest first, in which `text` fits into `width`, or the last.
fn fitted<const N: usize>(text: &str, sizes: [f32; N], weight: FontWeight, width: f32) -> f32 {
    let fits = |size: &f32| font::measure_text(text, *size, weight).width <= width;
    let last = sizes.last().copied().unwrap_or_default();
    sizes.into_iter().find(fits).unwrap_or(last)
}

/// One line at the right end of `row`.
fn right_label(
    c: &mut Canvas<'_>,
    row: Rect,
    text: &str,
    (size, weight): (f32, FontWeight),
    ink: Color,
) {
    let wide = font::measure_text(text, size, weight).width.ceil() + 1.;
    let wide = wide.min(row.width);
    let row = Rect::new(row.right() - wide, row.y, wide, row.height);
    line_label(c, row, text, size, weight, ink, false);
}

/// The parts of a spoken description, without the empty ones.
fn spoken<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let parts: Vec<_> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    crate::untrusted::display_text(&parts.join(", ")).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_says_less_before_it_cuts_a_number() {
        let at = |width| {
            let texts = vec!["12h 22m".to_owned(), "12h".to_owned()];
            that_fits(texts, width, 12., FontWeight::Medium)
        };
        assert_eq!(at(200.), "12h 22m");
        assert_eq!(at(30.), "12h");
        assert_eq!(at(1.), "12h");
        assert_eq!(that_fits(vec![], 10., 12., FontWeight::Medium), "");
    }
}

mod science;
pub use science::*;
mod play;
pub use play::*;
mod updates;
pub use updates::*;
