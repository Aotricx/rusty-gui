//! The twenty widgets, each with something to say.
use crate::kit::actor::{Actor, Play};
use rusty_gui::{
    ActivityCalendar, AnimatedNumber, CodeInput, CommandDial, CompareSlider, DateRange,
    DateRangePicker, DialItem, Gauge, GaugeZone, GlowFrame, GuidedTour, KanbanBoard, KanbanCard,
    KanbanColumn, LiveCaptions, NumberSize, RangeSlider, RecordButton, SimpleDate, SoundTrack,
    StarRating, Step, Stepper, TagInput, ToastStack, TourStep, Waveform, WaveformStyle, ZoneTone,
    prelude::*,
    scene::ImageData,
    theme_presets::{BUILTIN_PRESETS, ThemeSelection},
};
use std::{sync::Arc, time::Duration};

/// One of the built-in themes, with letters large enough for a phone.
pub fn theme(id: &str, light: bool) -> Theme {
    let preset_index = BUILTIN_PRESETS.iter().position(|p| p.id == id).unwrap_or(0);
    let mut theme = ThemeSelection {
        preset_index,
        mode: if light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        corners: CornerStyle::Soft,
        density: Density::Comfortable,
        ..ThemeSelection::default()
    }
    .build_theme();
    let t = &mut theme.type_scale;
    (t.meta, t.label, t.copy, t.copy_lg, t.heading) = (14.5, 14.5, 17., 19., 24.);
    theme
}
pub fn color(hex: &str) -> Color {
    Color::from_hex(hex).unwrap_or(Color::WHITE)
}
/// The two colors of the orb while the room has this theme.
pub fn tint(id: &str) -> (Color, Color) {
    let (a, b) = match id {
        "iris" => ("#7a5cff", "#e36bff"),
        "honey" => ("#ff9d00", "#ffcf4d"),
        "ocean" => ("#2f7bff", "#35d6ff"),
        "record" => ("#ff4433", "#ff2e6e"),
        _ => ("#12d6bf", "#2f86ff"),
    };
    (color(a), color(b))
}
pub fn orb(theme: &Theme) -> Actor<Orb> {
    let orb = Orb::new()
        .with_size(OrbSize::Fill)
        .with_caption(false)
        .with_rest_after(None)
        .with_state(OrbState::Speaking);
    Actor::with_room(orb, theme, 300., 300., 4.)
}
pub fn wave() -> Waveform {
    Waveform::new()
        .with_style(WaveformStyle::Mirrored)
        .with_height(76.)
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
    /// Where a price is on the range slider.
    pub fn range_at(&mut self, price: f32) -> Point {
        let (a, b) = (
            self.range.place(0., 0.).x + 9.,
            self.range.place(1., 0.).x - 9.,
        );
        Point::new(
            a + (b - a) * price / 500.,
            self.range.part("RangeSliderHandle", 0).y,
        )
    }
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
    /// `slim` is for frames that are not wide: every widget lays itself out for less width.
    pub fn new(peaks: Vec<f32>, seconds: f32, words: LiveCaptions, slim: bool) -> Self {
        let by = |wide: f32, tall: f32| if slim { tall } else { wide };
        let t = &theme("lagoon", false);
        Self {
            number: Actor::new(
                AnimatedNumber::new(0.)
                    .with_size(NumberSize::Hero)
                    .with_weight(FontWeight::SemiBold),
                t,
                90.,
                64.,
            ),
            wave: Actor::new(wave(), t, by(320., 360.), 76.)
                .on_card(18., 24.)
                .airy(14.),
            record: Actor::new(RecordButton::new(), t, 156., 128.)
                .on_card(14., 28.)
                .airy(22.),
            gauge: Actor::new(
                Gauge::new(0., 100., 0.).with_label("Sound").with_zones([
                    GaugeZone::new(50., "Quiet", ZoneTone::Good),
                    GaugeZone::new(85., "Lively", ZoneTone::Good),
                    GaugeZone::new(100., "Loud", ZoneTone::Warning),
                ]),
                t,
                168.,
                160.,
            )
            .on_card(12., 28.)
            .airy(6.),
            track: Actor::new(
                SoundTrack::new(peaks, Duration::from_secs_f32(seconds)).with_label("This film"),
                t,
                360.,
                52.,
            )
            .on_card(18., 24.)
            .airy(16.),
            compare: Actor::new(compare(340., 256.), t, 340., 256.),
            code: Actor::new(CodeInput::new(4), t, 210., 52.).on_card(36., 28.),
            tags: Actor::new(
                TagInput::new(["calm"])
                    .with_label("Tags")
                    .with_placeholder("Add a tag"),
                t,
                300.,
                36.,
            )
            .on_card(16., 24.)
            .airy(26.),
            stars: Actor::new(StarRating::new(0.).with_label("Rating"), t, 150., 30.)
                .on_card(26., 24.)
                .airy(22.),
            range: Actor::new(prices(), t, 296., 128.)
                .on_card(18., 24.)
                .airy(16.),
            steps: Actor::new(
                Stepper::new(["Name", "Code", "Team"].map(Step::new)).with_current(1),
                t,
                262.,
                60.,
            )
            .on_card(14., 24.)
            .airy(16.),
            dates: Actor::new(
                DateRangePicker::new()
                    .with_today(day(2027, 1, 4))
                    .with_range(DateRange::new(day(2027, 1, 4), day(2027, 1, 4))),
                t,
                336.,
                330.,
            )
            .on_card(16., 24.),
            dial: Actor::with_room(
                CommandDial::new(
                    Card::new().with_title("Theme").with_subtitle("Lagoon"),
                    [
                        DialItem::new("iris", "Iris", IconName::Moon),
                        DialItem::new("ocean", "Ocean", IconName::Waveform),
                        DialItem::new("honey", "Honey", IconName::Sun),
                        DialItem::new("forest", "Forest", IconName::Branch),
                        DialItem::new("slate", "Slate", IconName::Laptop),
                        DialItem::new("sakura", "Sakura", IconName::Sparkles),
                    ],
                ),
                t,
                240.,
                104.,
                130.,
            ),
            year: Actor::new(year(), t, 372., 150.).on_card(18., 24.),
            glow: Actor::new(
                GlowFrame::new(
                    Card::new()
                        .with_title("Mixing the sound")
                        .with_subtitle("Voice, music and effects"),
                )
                .with_active(true)
                .with_status("Working"),
                t,
                372.,
                124.,
            ),
            board: Actor::new(board(), t, 432., 236.).on_card(8., 26.),
            toasts: Actor::new(ToastStack::new(Blank::new()), t, 380., 178.),
            tour: Actor::new(tour(), t, 330., 290.).on_card(14., 24.),
            captions: Actor::new(words.with_lines(1), t, 372., 40.)
                .on_card(24., 26.)
                .airy(26.),
        }
    }
}

/// What the messages float over: the room itself.
pub struct Blank {
    id: WidgetId,
    bounds: Rect,
}
impl Blank {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
        }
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
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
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
        if mixed % 13 == 0 {
            0
        } else {
            1 + (season * (mixed % 16) as f32 / 9.) as u32
        }
    });
    ActivityCalendar::new(day(2026, 12, 24), counts).with_unit("take", "takes")
}
fn board() -> KanbanBoard {
    let card = KanbanCard::new;
    KanbanBoard::new([
        KanbanColumn::new("doing", "Doing").with_cards([
            card("a", "Tune the voice").with_tag("Sound", 3),
            card("b", "Cut on the beat").with_tag("Edit", 0),
        ]),
        KanbanColumn::new("done", "Done")
            .with_cards([card("c", "Write the script").with_tag("Text", 2)]),
    ])
}
fn tour() -> GuidedTour<Column> {
    let fill = || Sizing::new(Length::Fill, Length::Shrink);
    let window = Column::new()
        .with_gap(12.)
        .push_sized(
            SearchField::new().with_placeholder("Search widgets"),
            fill(),
        )
        .push_sized(
            Card::new()
                .with_title("The orb")
                .with_subtitle("Listens, thinks, speaks"),
            fill(),
        )
        .push_sized(
            Card::new()
                .with_title("Its friends")
                .with_subtitle("19 widgets"),
            fill(),
        );
    GuidedTour::new(
        window,
        [
            TourStep::new("The orb", "You know this one.").at("The orb"),
            TourStep::new("Its friends", "Now all of them at once.").at("Its friends"),
        ],
    )
}
/// The same real widgets on dark and on light, as two pictures to compare.
fn compare(w: f32, h: f32) -> CompareSlider {
    let picture = |light: bool| {
        let t = theme("lagoon", light);
        let fill = || Sizing::new(Length::Fill, Length::Shrink);
        let app = Card::new()
            .with_title("Good evening")
            .with_subtitle("Three things for today");
        let app = Column::new()
            .with_gap(14.)
            .push_sized(app, fill())
            .push_sized(Slider::new(0., 100., 64.).with_label("Volume"), fill())
            .push_sized(
                Row::new()
                    .with_gap(10.)
                    .push(Button::new("Continue").with_variant(ButtonVariant::Primary))
                    .push(Switch::new("Sound").with_checked(true)),
                fill(),
            );
        let mut host =
            rusty_gui::platform::headless::HeadlessHost::new(app, t, w as u32, h as u32, 4., false)
                .with_padding(Insets::all(22.));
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
