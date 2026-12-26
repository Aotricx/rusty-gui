//! The film, the pictures and the settings.
use super::{
    parts::{Ask, Place, Post, Shared, watch},
    sample, sound,
};
use rusty_gui::{
    AccessRole, Semantics, files::PickedFile, input::TextKind, media::Captions, platform::saved,
    prelude::*,
};

fn wide() -> Sizing {
    Sizing::new(Length::Fill, Length::Shrink)
}
fn page(all: Column) -> Scrollable<Container<Column>> {
    let safe = rusty_gui::overlay::safe_area();
    Scrollable::new(Container::new(all).with_padding(Insets {
        top: 0.,
        right: 16. + safe.right,
        bottom: 24.,
        left: 16. + safe.left,
    }))
}
fn quiet(text: &str) -> Text {
    Text::new(text).tone(Tone::Neutral).wrap(WrapMode::Word)
}

const WORDS: &str = "WEBVTT

00:00.500 --> 00:03.500
Morning at the lagoon.

00:04.000 --> 00:07.500
The boats are still asleep.

00:08.000 --> 00:11.500
Then the sun comes over the hill.
";

/// A film with captions, and a sound that goes on with the screen off.
pub fn watching(plays: bool) -> (Shared<MediaPlayer>, impl Widget) {
    let (film, tune) = if plays {
        let samples = sound::tune().repeat(8);
        let file = PickedFile::from_bytes("evening.wav", sound::wav(&samples));
        (
            MediaPlayer::open("A day at the lagoon", &sample::film()),
            MediaPlayer::open("Evening tune", &file),
        )
    } else {
        (
            MediaPlayer::new("A day at the lagoon", sample::Still::new(false, false)),
            MediaPlayer::new("Evening tune", sample::Still::new(true, false)),
        )
    };
    let film = film
        .with_captions("English", Captions::parse(WORDS))
        .with_full_screen();
    let film = Shared::new(film);
    let all = Column::new()
        .with_gap(16.)
        .push_sized(film.clone(), wide())
        .push_sized(
            quiet("The words on the picture come from a file with captions."),
            wide(),
        )
        .push_sized(tune.sound_only(), wide())
        .push_sized(
            quiet("This one plays on while the screen is off. Pause it from the lock screen."),
            wide(),
        );
    (film, Place::new("Watch", page(all)))
}

/// Somewhere with hills, a sun and water, different for every number.
pub struct Picture {
    id: WidgetId,
    n: usize,
    round: bool,
    bounds: Rect,
    open: Option<Post>,
    pressed: bool,
}
pub const PICTURES: [&str; 6] = [
    "First light",
    "Across the bay",
    "Noon",
    "The long hill",
    "Rain is coming",
    "Last boat home",
];
impl Picture {
    pub fn new(n: usize, open: Option<Post>) -> Self {
        Self {
            id: WidgetId::next(),
            n,
            round: open.is_some(),
            bounds: Rect::ZERO,
            open,
            pressed: false,
        }
    }
}
impl Widget for Picture {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        let w = if c.max_width.is_finite() {
            c.max_width
        } else {
            240.
        };
        c.constrain(Size::new(w, w * 0.75))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut r = r;
        if !self.round {
            // As large as it fits, in the middle, with its name below.
            let room = r.height - 48.;
            let w = (r.width - 2. * ctx.theme.spacing.s4).min(room / 0.75);
            let h = w * 0.75;
            r = Rect::new(r.center().x - w * 0.5, r.y + (room - h) * 0.5, w, h);
        }
        self.bounds = r;
        let role = if self.open.is_some() {
            WidgetRole::Control
        } else {
            WidgetRole::Surface
        };
        LayoutNode::new(self.id, PICTURES[self.n], role, r)
            .with_semantics(Semantics::new(AccessRole::Image).named(PICTURES[self.n]))
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.bounds;
        let color = |i: usize| rusty_gui::theme_presets::data_color(ctx.theme, (self.n + i) % 8);
        let radii = CornerRadii::all(ctx.theme.radii.lg);
        let base = ctx.theme.palette.surface_sunken;
        c.fill_rounded_rect(r, radii, base.mix(color(0), 0.35));
        // Corners stay round: the lowest strips begin where the corner does.
        let corner = radii.bottom_left;
        c.push_clip(r);
        let n = self.n as f32;
        let sun = Point::new(r.x + r.width * (0.2 + 0.12 * n), r.y + r.height * 0.32);
        c.fill_circle(sun, r.height * 0.1, color(2));
        for (i, (high, slope)) in [(0.55, 0.9), (0.68, 1.7)].into_iter().enumerate() {
            let ink = base.mix(color(1), 0.45 + 0.25 * i as f32);
            let steps = 96;
            for k in 0..steps {
                let part = k as f32 / steps as f32;
                let wave = (part * 6. * slope + n * 1.3 + i as f32).sin() * 0.07;
                let y = r.y + r.height * (high + wave);
                let x = r.x + r.width * part;
                let w = r.width / steps as f32 + 0.5;
                let floor = r.y + r.height * 0.86;
                c.fill_rect(Rect::new(x, y, w, floor - y), ink);
            }
        }
        let water = Rect::new(r.x, r.y + r.height * 0.85, r.width, r.height * 0.15);
        let round = CornerRadii {
            bottom_left: corner,
            bottom_right: corner,
            ..CornerRadii::ZERO
        };
        c.fill_rounded_rect(water, round, base.mix(color(0), 0.7));
        c.pop_clip();
        if self.pressed {
            c.fill_rounded_rect(r, radii, ctx.theme.palette.press);
        }
        if !self.round {
            let t = ctx.theme;
            let w = rusty_gui::font::measure_text(
                PICTURES[self.n],
                t.type_scale.copy_lg,
                FontWeight::Medium,
            )
            .width;
            let at = Point::new(r.center().x - w * 0.5, r.bottom() + t.spacing.s3);
            c.draw_text(
                PICTURES[self.n],
                at,
                t.type_scale.copy_lg,
                FontWeight::Medium,
                t.palette.text,
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let Some(post) = &self.open else {
            return EventResponse::IGNORED;
        };
        match *e {
            Event::PointerDown { pos, .. } if self.bounds.contains_half_open(pos) => {
                self.pressed = true;
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp { pos, .. } if std::mem::take(&mut self.pressed) => {
                if self.bounds.contains_half_open(pos) {
                    post.put(Ask::Picture(self.n));
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown {
                key: Key::Enter, ..
            } if ctx.is_focused(self.id) => {
                post.put(Ask::Picture(self.n));
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}

pub fn pictures(post: &Post) -> impl Widget + use<> {
    let mut grid = Grid::fitting(160.).with_gap(12.);
    for n in 0..PICTURES.len() {
        grid = grid.push(Picture::new(n, Some(post.clone())));
    }
    Place::new("Pictures", page(Column::new().push_sized(grid, wide())))
}

/// All of them side by side.
pub fn album(first: usize, ctx: &UiContext<'_>) -> impl Widget + use<> {
    let mut pager = Pager::new();
    for (n, name) in PICTURES.into_iter().enumerate() {
        pager = pager.push(name, Picture::new(n, None));
    }
    // It opens at this one and does not travel there.
    pager.set_page(first, ctx);
    pager.handle_event(&Event::Tick { dt_ms: 1000. }, ctx);
    pager
}

/// `keeps` is false in a test, which must not touch what a person chose.
pub fn settings(post: &Post, keeps: bool) -> impl Widget + use<> {
    let post = post.clone();
    let mut loud = !(keeps && saved::read("pocket", "sounds").as_deref() == Some("no"));
    let field = |label: &str, kind, hint: &str| {
        TextBox::new()
            .with_label(label)
            .with_kind(kind)
            .with_placeholder(hint)
    };
    let all = Column::new()
        .with_gap(20.)
        .push_sized(
            FormRow::new("Name", field("Name", TextKind::Plain, "Ada Lovelace")),
            wide(),
        )
        .push_sized(
            FormRow::new("Mail", field("Mail", TextKind::Email, "ada@example.com")),
            wide(),
        )
        .push_sized(
            FormRow::new(
                "Website",
                field("Website", TextKind::Address, "example.com"),
            ),
            wide(),
        )
        .push_sized(
            Switch::new("Notifications")
                .with_trailing()
                .with_checked(true),
            wide(),
        )
        .push_sized(
            watch(
                Switch::new("Sounds").with_trailing().with_checked(loud),
                move |switch, _, _| {
                    if std::mem::replace(&mut loud, switch.is_checked()) != loud && keeps {
                        // Without room for it the switch still works until the app ends.
                        let _ = saved::write("pocket", "sounds", if loud { "yes" } else { "no" });
                    }
                    EventResponse::IGNORED
                },
            ),
            wide(),
        )
        .push_sized(Switch::new("Read receipts").with_trailing(), wide())
        .push_sized(
            FormRow::new(
                "Quiet after",
                SegmentedControl::new(vec![
                    SegmentOption::new("8", "20:00"),
                    SegmentOption::new("9", "21:00"),
                    SegmentOption::new("10", "22:00"),
                ])
                .with_selected("10"),
            ),
            wide(),
        )
        .push_sized(
            FormRow::new(
                "Loudness of sounds",
                Slider::new(0., 100., 60.).with_label("Loudness of sounds"),
            ),
            wide(),
        )
        .push_sized(
            FormRow::new("Code of a new computer", CodeInput::new(6)).with_description(
                "Shown on the computer you want to add. It can come in by message, too.",
            ),
            wide(),
        )
        .push(watch(
            Button::new("Sign out").with_variant(ButtonVariant::Danger),
            move |b, _, _| {
                if b.was_clicked() {
                    post.put(Ask::SignOut);
                }
                EventResponse::IGNORED
            },
        ));
    Place::new("Settings", page(all))
}
