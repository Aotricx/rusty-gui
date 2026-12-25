//! The twenty widgets, each with something to say.
use crate::kit::actor::{Actor, Play};
use rusty_gui::{
    ActivityCalendar, AnimatedNumber, CodeInput, CommandDial, CompareSlider, DateRange,
    DateRangePicker, DialItem, Gauge, GaugeZone, GlowFrame, GuidedTour, KanbanBoard, KanbanCard,
    KanbanColumn, LiveCaptions, NumberSize, RangeSlider, RecordButton, SimpleDate, SoundTrack,
    StarRating, Step, Stepper, TagInput, ToastStack, TourStep, Waveform, WaveformStyle,
    ZoneTone, prelude::*, scene::ImageData,
};
use std::{sync::Arc, time::Duration};

pub const WARM: &str = "#ff6a3d";
pub const PINK: &str = "#ff2e7e";

pub fn theme(light: bool) -> Theme {
    let mode = if light { ThemeMode::Light } else { ThemeMode::Dark };
    Theme::generate("Film", WARM, mode, CornerStyle::Soft, Density::Comfortable)
}
pub fn color(hex: &str) -> Color {
    Color::from_hex(hex).unwrap_or(Color::WHITE)
}
pub fn orb(state: OrbState, theme: &Theme) -> Actor<Orb> {
    let orb = Orb::new()
        .with_size(OrbSize::Fill)
        .with_caption(false)
        .with_rest_after(None)
        .with_tint(OrbTint::Blend(color(WARM), color(PINK)))
        .with_state(state);
    Actor::with_room(orb, theme, 300., 300., 4.)
}
fn day(year: i32, month: u8, day: u8) -> SimpleDate {
    SimpleDate { year, month, day }
}

/// Everybody but the orb, in the order they are met.
pub struct Cast {
    pub number: Actor<AnimatedNumber>,
    pub wave: Actor<Waveform>,
    pub record: Actor<RecordButton>,
    pub gauge: Actor<Gauge>,
    pub track: Actor<SoundTrack>,
    pub compare: Actor<CompareSlider>,
    pub code: Actor<CodeInput>,
    pub tags: Actor<TagInput>,
    pub stars: Actor<StarRating>,
    pub range: Actor<RangeSlider>,
    pub steps: Actor<Stepper>,
    pub dates: Actor<DateRangePicker>,
    pub dial: Actor<CommandDial<Card>>,
    pub year: Actor<ActivityCalendar>,
    pub glow: Actor<GlowFrame<Card>>,
    pub board: Actor<KanbanBoard>,
    pub toasts: Actor<ToastStack<Blank>>,
    pub tour: Actor<GuidedTour<Column>>,
    pub captions: Actor<LiveCaptions>,
}
pub const NAMES: [&str; 19] = [
    "AnimatedNumber",
    "Waveform",
    "RecordButton",
    "Gauge",
    "SoundTrack",
    "CompareSlider",
    "CodeInput",
    "TagInput",
    "StarRating",
    "RangeSlider",
    "Stepper",
    "DateRangePicker",
    "CommandDial",
    "ActivityCalendar",
    "GlowFrame",
    "KanbanBoard",
    "ToastStack",
    "GuidedTour",
    "LiveCaptions",
];
impl Cast {
    pub fn all(&mut self) -> [&mut dyn Play; 19] {
        [
            &mut self.number,
            &mut self.wave,
            &mut self.record,
            &mut self.gauge,
            &mut self.track,
            &mut self.compare,
            &mut self.code,
            &mut self.tags,
            &mut self.stars,
            &mut self.range,
            &mut self.steps,
            &mut self.dates,
            &mut self.dial,
            &mut self.year,
            &mut self.glow,
            &mut self.board,
            &mut self.toasts,
            &mut self.tour,
            &mut self.captions,
        ]
    }
    pub fn new(peaks: Vec<f32>, seconds: f32, words: LiveCaptions) -> Self {
        let t = &theme(false);
        Self {
            number: Actor::new(
                AnimatedNumber::new(0.).with_size(NumberSize::Hero).with_weight(FontWeight::SemiBold),
                t,
                90.,
                64.,
            ),
            wave: Actor::new(
                Waveform::new().with_style(WaveformStyle::Mirrored).with_height(72.),
                t,
                330.,
                72.,
            )
            .on_card(18., 22.),
            record: Actor::new(RecordButton::new(), t, 170., 128.).on_card(22., 28.),
            gauge: Actor::new(
                Gauge::new(0., 100., 0.)
                    .with_label("Sound")
                    .with_zones([
                        GaugeZone::new(45., "Quiet", ZoneTone::Good),
                        GaugeZone::new(80., "Lively", ZoneTone::Warning),
                        GaugeZone::new(100., "Loud", ZoneTone::Danger),
                    ]),
                t,
                220.,
                200.,
            )
            .on_card(18., 28.),
            track: Actor::new(
                SoundTrack::new(peaks, Duration::from_secs_f32(seconds)).with_label("This film"),
                t,
                360.,
                52.,
            )
            .on_card(18., 24.),
            compare: Actor::new(
                compare(),
                t,
                420.,
                262.,
            ),
            code: Actor::new(CodeInput::new(6).with_groups_of(3), t, 330., 52.).on_card(24., 24.),
            tags: Actor::with_room(
                TagInput::new(["native", "calm"]).with_label("Tags").with_placeholder("Add a tag"),
                t,
                330.,
                40.,
                40.,
            )
            .on_card(18., 22.),
            stars: Actor::new(StarRating::new(0.).with_label("Rating"), t, 150., 30.)
                .on_card(22., 24.),
            range: Actor::new(prices(), t, 330., 120.).on_card(20., 24.),
            steps: Actor::new(
                Stepper::new(["Script", "Sound", "Cut", "Ship"].map(Step::new)).with_current(0),
                t,
                380.,
                56.,
            )
            .on_card(20., 24.),
            dates: Actor::new(
                DateRangePicker::new()
                    .with_today(day(2027, 1, 4))
                    .with_range(DateRange::new(day(2027, 1, 4), day(2027, 1, 4))),
                t,
                300.,
                320.,
            )
            .on_card(18., 24.),
            dial: Actor::with_room(
                CommandDial::new(
                    Card::new().with_title("Appearance").with_subtitle("Light"),
                    [
                        DialItem::new("dark", "Dark", IconName::Moon),
                        DialItem::new("copy", "Copy", IconName::Copy),
                        DialItem::new("star", "Favorite", IconName::Star),
                        DialItem::new("edit", "Edit", IconName::Edit),
                        DialItem::new("info", "Details", IconName::Info),
                        DialItem::new("archive", "Archive", IconName::Archive),
                    ],
                ),
                t,
                280.,
                96.,
                130.,
            ),
            year: Actor::new(year(), t, 560., 140.).on_card(20., 24.),
            glow: Actor::new(
                GlowFrame::new(
                    Card::new()
                        .with_title("Mixing the sound")
                        .with_subtitle("Voice, music and effects"),
                )
                .with_status("Working"),
                t,
                320.,
                92.,
            ),
            board: Actor::new(board(), t, 540., 236.).on_card(14., 24.),
            toasts: Actor::new(ToastStack::new(Blank::new()), t, 340., 230.),
            tour: Actor::new(tour(), t, 360., 270.).on_card(16., 24.),
            captions: Actor::new(words.with_lines(2), t, 330., 72.).on_card(18., 22.),
        }
    }
}

/// The window behind the messages, with nothing in it.
pub struct Blank {
    id: WidgetId,
    bounds: Rect,
}
impl Blank {
    fn new() -> Self {
        Self { id: WidgetId::next(), bounds: Rect::ZERO }
    }
}
impl Widget for Blank {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, "Blank", WidgetRole::Surface, r)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, round) = (ctx.theme, CornerRadii::all(24.));
        c.fill_rounded_rect(self.bounds, round, t.palette.surface_sunken);
        c.stroke_rounded_rect(self.bounds, round, 1., t.palette.border_subtle);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

fn prices() -> RangeSlider {
    let offers = (0..34).map(|i| {
        let x = i as f32 / 33.;
        let hill = |at: f32, wide: f32| (-((x - at) / wide).powi(2)).exp();
        2. + 60. * hill(0.36, 0.14) + 34. * hill(0.68, 0.1) + (i * 7 % 5) as f32 * 1.6
    });
    RangeSlider::new(0., 500., 40., 460.)
        .with_step(5.)
        .with_label("Price")
        .with_format(|v| format!("${v:.0}"))
        .with_histogram(offers)
}
fn year() -> ActivityCalendar {
    let counts = (0..371_u32).map(|d| {
        let mixed = d.wrapping_mul(2_654_435_761) >> 24;
        let season = 6. + 5. * (d as f32 / 58.).sin();
        if mixed % 5 == 0 { 0 } else { (season * (mixed % 16) as f32 / 9.) as u32 }
    });
    ActivityCalendar::new(day(2026, 12, 24), counts).with_unit("take", "takes")
}
fn board() -> KanbanBoard {
    let card = KanbanCard::new;
    KanbanBoard::new([
        KanbanColumn::new("todo", "To do").with_cards([
            card("a", "Write the script").with_tag("Text", 2),
            card("b", "Find the light").with_tag("Picture", 1),
        ]),
        KanbanColumn::new("doing", "Doing").with_cards([
            card("c", "Tune the voice").with_tag("Sound", 3),
            card("d", "Cut on the beat").with_tag("Edit", 0),
        ]),
        KanbanColumn::new("done", "Done").with_cards([card("e", "Meet everyone").with_tag("Cast", 4)]),
    ])
}
fn tour() -> GuidedTour<Column> {
    let fill = || Sizing::new(Length::Fill, Length::Shrink);
    let window = Column::new()
        .with_gap(12.)
        .push_sized(SearchField::new().with_placeholder("Search widgets"), fill())
        .push_sized(
            Card::new().with_title("The orb").with_subtitle("Speaking, listening, thinking"),
            fill(),
        )
        .push_sized(
            Card::new().with_title("Its friends").with_subtitle("19 widgets"),
            fill(),
        );
    GuidedTour::new(
        window,
        [
            TourStep::new("Find anyone", "Type a name.").at("Search"),
            TourStep::new("You know this one", "It has talked all the time.").at("The orb"),
            TourStep::new("And these", "Take a step back to see them all.").at("Its friends"),
        ],
    )
}
/// The same real widgets on dark and on light, as two pictures to compare.
fn compare() -> CompareSlider {
    let picture = |light: bool| {
        let t = theme(light);
        let fill = || Sizing::new(Length::Fill, Length::Shrink);
        let app = Card::new().with_title("Good evening").with_subtitle("Three things for today");
        let app = Column::new()
            .with_gap(14.)
            .push_sized(app, fill())
            .push_sized(Slider::new(0., 100., 64.).with_label("Volume"), fill())
            .push_sized(
                Row::new()
                    .with_gap(10.)
                    .push(Button::new("Continue").with_variant(ButtonVariant::Primary))
                    .push(Button::new("Later").with_variant(ButtonVariant::Secondary))
                    .push(Switch::new("Sound").with_checked(true)),
                fill(),
            );
        let mut host = rusty_gui::platform::headless::HeadlessHost::new(app, t, 420, 262, 4., false)
            .with_padding(Insets::all(28.));
        let map = host.render();
        ImageData::new(map.width, map.height, map.data).map(Arc::new)
    };
    let empty = || Arc::new(ImageData::new(1, 1, vec![0; 4]).unwrap_or_else(|| unreachable!()));
    let mut c = CompareSlider::new(
        picture(true).unwrap_or_else(empty),
        picture(false).unwrap_or_else(empty),
    )
    .with_labels("Light", "Dark");
    c.set_position(0.);
    c
}
