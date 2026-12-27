//! What leads through work: messages, a tour, steps, a board and two pictures.
#[path = "drag_targets.rs"]
mod drag_targets;
#[path = "nav_strip.rs"]
mod nav_strip;
#[path = "pane_grid.rs"]
mod pane_grid;
#[path = "reveal_actions.rs"]
mod reveal_actions;
use super::stage::{self, Parts, Stage};
use rusty_gui::{
    CompareSlider, ContentFit, GuidedTour, KanbanBoard, KanbanCard, KanbanColumn, List,
    ListRowItem, Step, Stepper, Toast, ToastEvent, ToastStack, Tone, TourStep, prelude::*,
    scene::ImageData,
};
use std::sync::{Arc, OnceLock};

/// What is left in the inbox when the first `gone` messages are in the archive.
fn inbox(gone: usize) -> List {
    let mails = [
        ("Maren Holt", "The boat leaves at nine, not at ten", "08:12"),
        (
            "Tomás Ribeiro",
            "Three rooms with a view of the river",
            "07:40",
        ),
        ("Yuki Tanaka", "Photos from the workshop", "Tue"),
        ("Library", "Your book is ready to be picked up", "Mon"),
        ("Ines Duarte", "Dinner on Friday?", "Mon"),
        ("Bike shop", "The new wheel is in", "Sun"),
        ("Oskar Lind", "Notes about the garden", "Sat"),
        ("Amara Obi", "The recipe you asked for", "Sat"),
        ("Theater", "Two tickets for the evening", "Fri"),
        ("Paul Weiss", "Keys are under the pot", "Fri"),
    ];
    let row = |i: usize| {
        let (who, what, when) = mails[i % mails.len()];
        ListRowItem::new(format!("mail-{i}"), who)
            .with_description(what)
            .with_meta(when)
    };
    List::new((gone..gone + 5).map(row).collect()).with_label("Inbox")
}

/// Buttons that send messages.
pub struct Mail {
    pub stack: ToastStack<List>,
    buttons: [Button; 3],
    /// How many messages are in the archive.
    gone: usize,
    /// Milliseconds until the photo is sent.
    sending: Option<f32>,
}
impl Parts for Mail {
    fn all(&self) -> Vec<&dyn Widget> {
        let mut all: Vec<&dyn Widget> = vec![&self.stack];
        all.extend(self.buttons.iter().map(|b| b as &dyn Widget));
        all
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        let mut all: Vec<&mut dyn Widget> = vec![&mut self.stack];
        all.extend(self.buttons.iter_mut().map(|b| b as &mut dyn Widget));
        all
    }
}
pub fn toasts() -> Stage<Mail> {
    let mut stack = ToastStack::new(inbox(1));
    stack.push(
        Toast::new("Draft saved")
            .with_tone(Tone::Success)
            .with_lifetime(None),
    );
    stack.push(
        Toast::new("No connection")
            .with_text("Your changes stay on this computer and are sent later.")
            .with_tone(Tone::Warning)
            .with_lifetime(None),
    );
    stack.push(
        Toast::new("Message archived")
            .with_id("mail-0")
            .with_action("Undo")
            .with_lifetime(None),
    );
    let button = |name| Button::new(name).with_variant(ButtonVariant::Secondary);
    let parts = Mail {
        stack,
        buttons: [
            button("Archive a message"),
            button("Send a photo"),
            button("Fail"),
        ],
        gone: 1,
        sending: None,
    };
    let play = |s: &mut Mail, dt: f32| {
        let mut changed = false;
        while let Some(event) = s.stack.take_event() {
            if let ToastEvent::Action(_) = event {
                s.gone = s.gone.saturating_sub(1);
                *s.stack.child_mut() = inbox(s.gone);
                s.stack.push(Toast::new("Back in the inbox"));
                changed = true;
            }
        }
        if s.buttons[0].was_clicked() {
            let toast = Toast::new("Message archived").with_action("Undo");
            s.stack.push(toast.with_id(format!("mail-{}", s.gone)));
            s.gone += 1;
            *s.stack.child_mut() = inbox(s.gone);
            changed = true;
        }
        if s.buttons[1].was_clicked() {
            s.stack.push(Toast::working("photo", "Sending photo"));
            s.sending = Some(2_500.);
            changed = true;
        }
        if s.buttons[2].was_clicked() {
            s.stack.push(
                Toast::new("The photo was not sent")
                    .with_text("The server did not answer. Try it again in a minute.")
                    .with_tone(Tone::Danger),
            );
            changed = true;
        }
        if let Some(left) = &mut s.sending {
            *left -= dt;
            if *left <= 0. {
                s.sending = None;
                let sent = Toast::new("Photo sent").with_tone(Tone::Success);
                s.stack.update("photo", sent);
                changed = true;
            }
        }
        changed
    };
    Stage::new(parts, play, |s| s.sending.is_some())
}

/// A small window and a tour of it.
pub struct Tour {
    pub window: GuidedTour<Container<Column>>,
    button: Button,
}
impl Parts for Tour {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.window, &self.button]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.window, &mut self.button]
    }
    fn front(&self) -> Option<usize> {
        self.window.step().map(|_| 0)
    }
}
pub fn tour() -> Stage<Tour> {
    let fill = || Sizing::new(Length::Fill, Length::Shrink);
    let mut photos = Row::new().with_gap(8.);
    let names = ["The bay", "Above the river", "On the way home"];
    for (i, name) in names.into_iter().enumerate() {
        if let Some(photo) = hills(320, 214, 0.9 * i as f32, true) {
            let photo = Image::new(photo).with_fit(ContentFit::Cover).with_alt(name);
            photos = photos.push_sized(photo, Sizing::new(Length::Fill, Length::Fixed(104.)));
        }
    }
    let album = Card::new()
        .with_title("Lisbon, spring")
        .with_subtitle("128 photos, 3 people");
    let card = album.id();
    let window = Column::new()
        .with_gap(12.)
        .push_sized(SearchField::new().with_placeholder("Search photos"), fill())
        .push_sized(album, fill())
        .push_sized(photos, fill())
        .push(
            WrapRow::new()
                .push(Button::new("Share album"))
                .push(Button::new("Copy link")),
        );
    let steps = [
        TourStep::new(
            "Find anything",
            "Type a place, a person, or what is in the picture.",
        )
        .at("Search"),
        TourStep::new(
            "Albums",
            "Press an album to open it. Its people see new photos at once.",
        )
        .at_widget(card),
        TourStep::new("Show it to others", "Anyone with the link can look at it.")
            .at("Share album"),
    ];
    let parts = Tour {
        window: GuidedTour::new(Container::new(window).with_padding(Insets::all(12.)), steps),
        button: Button::new("Start the tour"),
    };
    let play = |s: &mut Tour, _| {
        let start = s.button.was_clicked();
        if start {
            s.window.start();
        }
        start
    };
    Stage::new(parts, play, |_| false)
}

/// The steps of an order, and buttons to go through them.
pub struct Order {
    pub steps: Stepper,
    buttons: [Button; 2],
}
impl Parts for Order {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.steps, &self.buttons[0], &self.buttons[1]]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        let [next, back] = &mut self.buttons;
        vec![&mut self.steps, next, back]
    }
}
pub fn order() -> Stage<Order> {
    let names = ["Cart", "Address", "Payment", "Review"];
    let parts = Order {
        steps: Stepper::new(names.map(Step::new)).with_current(2),
        buttons: [
            Button::new("Go on").with_variant(ButtonVariant::Primary),
            Button::new("Back").with_variant(ButtonVariant::Ghost),
        ],
    };
    let play = |s: &mut Order, _| {
        let [next, back] = &mut s.buttons;
        let (next, back) = (next.was_clicked(), back.was_clicked());
        if next && s.steps.is_finished() {
            s.steps.set_current(0);
        } else if next {
            s.steps.advance();
        } else if back {
            s.steps.back();
        }
        next || back
    };
    Stage::new(parts, play, |_| false)
}
/// The same below each other, with one that went wrong.
pub fn setup() -> Box<dyn Widget> {
    let mut steps = Stepper::new([
        Step::new("Create the workspace").with_text("Done two minutes ago"),
        Step::new("Connect the repository").with_text("The key was refused. Add it again."),
        Step::new("Invite your team").with_text("They get a link by mail"),
        Step::new("First build").with_text("Starts by itself"),
    ])
    .with_vertical(true)
    .with_current(2);
    steps.set_error(1, true);
    Box::new(steps)
}

/// Work for a small team.
pub fn board() -> Box<dyn Widget> {
    let card = KanbanCard::new;
    let board = KanbanBoard::new([
        KanbanColumn::new("todo", "To do").with_cards([
            card("a", "Write the text for the start page")
                .with_text("Two sentences, no big words.")
                .with_tag("Text", 2)
                .with_note("Fri"),
            card("b", "Choose the photos").with_tag("Design", 1),
            card("c", "Ask three people to try it")
                .with_tag("Research", 0)
                .with_note("Mon"),
        ]),
        KanbanColumn::new("doing", "Doing")
            .with_limit(2)
            .with_cards([
                card("d", "Sign in with a passkey")
                    .with_text("Works on the phone, not yet on the laptop.")
                    .with_tag("Code", 3)
                    .with_note("Today"),
                card("e", "Faster search").with_tag("Code", 3),
                card("f", "New icon").with_tag("Design", 1),
            ]),
        KanbanColumn::new("done", "Done")
            .with_cards([card("g", "Move to the new server").with_tag("Code", 3)]),
    ]);
    Box::new(board.with_label("Launch"))
}

/// Hills in the evening. `graded` is the same picture after somebody worked on it. Each is
/// mixed once, however often the page opens.
pub fn scene(graded: bool) -> Option<Arc<ImageData>> {
    static MADE: [OnceLock<Option<Arc<ImageData>>>; 2] = [const { OnceLock::new() }; 2];
    MADE[usize::from(graded)]
        .get_or_init(|| hills(1040, 600, 0., graded))
        .clone()
}

/// Such a picture of any size, `along` the way to the next valley.
fn hills(wide: usize, high: usize, along: f32, graded: bool) -> Option<Arc<ImageData>> {
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| {
        [
            a[0] + (b[0] - a[0]) * k,
            a[1] + (b[1] - a[1]) * k,
            a[2] + (b[2] - a[2]) * k,
        ]
    };
    let soft = |a: f32, b: f32, x: f32| {
        let k = ((x - a) / (b - a)).clamp(0., 1.);
        k * k * (3. - 2. * k)
    };
    // Hills behind each other, darker toward the front. Where one begins depends on the column.
    let tones: [[f32; 3]; 5] = std::array::from_fn(|k| {
        mix(
            [0.62, 0.42, 0.46],
            [0.05, 0.09, 0.14],
            (k as f32 + 0.4) / 4.6,
        )
    });
    let tops: Vec<[f32; 5]> = (0..wide)
        .map(|i| {
            let x = i as f32 / wide as f32 + along;
            std::array::from_fn(|k| {
                let f = k as f32;
                0.5 + f * 0.1
                    + 0.05 * (x * (5. + f * 2.3) + f * 1.9).sin()
                    + 0.022 * (x * (13. + f * 5.) + f * 4.1).sin()
                    + 0.004 * (x * (61. + f * 13.) + f).sin()
            })
        })
        .collect();
    let mut pixels = Vec::with_capacity(wide * high * 4);
    for j in 0..high {
        let y = j as f32 / high as f32;
        let sky = mix([0.16, 0.24, 0.46], [0.98, 0.62, 0.38], soft(0., 0.62, y));
        for (i, tops) in tops.iter().enumerate() {
            let x = i as f32 / wide as f32;
            let far = (x - 0.68 + along * 0.2).hypot((y - 0.42) * high as f32 / wide as f32);
            let mut color = mix(sky, [1., 0.86, 0.6], (-far * 7.).exp() * 0.9);
            color = mix(color, [1., 0.97, 0.88], 1. - soft(0.043, 0.047, far));
            for (k, &top) in tops.iter().enumerate() {
                if y <= top - 0.0015 {
                    continue;
                }
                // Fog lies between them.
                let fog = mix(
                    tones[k],
                    [0.95, 0.66, 0.5],
                    (0.34 - k as f32 * 0.07) * soft(top, top + 0.2, y),
                );
                color = mix(color, fog, soft(top - 0.0015, top + 0.0015, y));
            }
            if !graded {
                // As the camera saw it: flat, gray and a little blue.
                let gray = color[0] * 0.3 + color[1] * 0.59 + color[2] * 0.11;
                color = mix(color, [gray, gray, gray * 1.06], 0.72).map(|v| 0.2 + v * 0.52);
            }
            let byte = |v: f32| (v.clamp(0., 1.) * 255.) as u8;
            pixels.extend_from_slice(&[byte(color[0]), byte(color[1]), byte(color[2]), 255]);
        }
    }
    ImageData::new(wide as u32, high as u32, pixels).map(Arc::new)
}
pub fn compare() -> Box<dyn Widget> {
    match (scene(false), scene(true)) {
        (Some(camera), Some(edited)) => {
            Box::new(CompareSlider::new(camera, edited).with_labels("Camera", "Edited"))
        }
        _ => Box::new(Text::new("No picture")),
    }
}

/// Every sample by the name the example takes, in the order the gallery shows them.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 11] = [
    ("toast-stack", || Box::new(toasts())),
    ("guided-tour", || Box::new(tour())),
    ("stepper", || Box::new(order())),
    ("stepper-vertical", setup),
    ("drag-targets", drag_targets::sample),
    ("nav-strip", nav_strip::sample),
    ("pane-grid", pane_grid::sample),
    ("reveal-actions", reveal_actions::sample),
    ("kanban-board", board),
    ("compare-slider", compare),
    ("image-viewport", || match scene(true) {
        Some(image) => Box::new(ImageViewport::new(image).with_alt("Hills at sunset")),
        None => Box::new(Text::new("No picture")),
    }),
];
