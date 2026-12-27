//! Opt-in recordings of the characters and of the widgets for working with AI models.
//! Run with `scripts/record-demos.sh companion companion-eyes ...`. No window, clipboard or
//! shell is used.

#[allow(dead_code)]
#[path = "../examples/gallery.rs"]
mod gallery;

use gallery::{characters, workbench};
use rusty_gui::clipboard::MemoryClipboard;
use rusty_gui::graphics::{Fill, PathBuilder, Stroke, fill_path, stroke_path};
use rusty_gui::{platform::headless::HeadlessHost, *};
use std::{fs, path::PathBuf, time::Duration};

fn find(node: &LayoutNode, label: &str) -> Option<Rect> {
    if node.label == label {
        Some(node.bounds)
    } else {
        node.children.iter().find_map(|n| find(n, label))
    }
}

/// Films one widget with a pointer, twenty pictures a second.
struct Recorder<W: Widget> {
    host: HeadlessHost<W>,
    dir: PathBuf,
    frames: usize,
    cursor: Point,
    pressed: bool,
    opening: Pixmap,
}

impl<W: Widget> Recorder<W> {
    /// A stage of this size with the widget at its natural size in the middle.
    fn centered(name: &str, widget: W, width: u32, height: u32) -> Self {
        let edge = Theme::default_dark().spacing.s6;
        let stage = Size::new(width as f32 - 2. * edge, height as f32 - 2. * edge);
        let mut probe = HeadlessHost::new(widget, Theme::default_dark(), width, height, 1., false);
        let size = probe
            .widget
            .measure(Constraints::loose(stage), &probe.context());
        probe.padding = Insets::symmetric(
            edge + (stage.width - size.width) * 0.5,
            edge + (stage.height - size.height) * 0.5,
        );
        let padding = probe.padding;
        Self::staged(name, probe.widget, width, height, padding)
    }
    /// A stage of this size that the widget fills, for one that grows.
    fn new(name: &str, widget: W, width: u32, height: u32) -> Self {
        let edge = Theme::default_dark().spacing.s6;
        Self::staged(name, widget, width, height, Insets::all(edge))
    }
    fn staged(name: &str, widget: W, width: u32, height: u32, padding: Insets) -> Self {
        let dir = PathBuf::from(".private/evidence/gif-frames").join(name);
        // Frames of an earlier, longer take must not end up in this one.
        if dir.is_dir() {
            fs::remove_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        }
        fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display()));
        // The finished clip is at most 960 wide, so it is drawn at that size.
        let scale = (960. / width as f32).min(1.5);
        let mut host =
            HeadlessHost::new(widget, Theme::default_dark(), width, height, scale, false)
                .with_padding(padding);
        let findings = host.audit();
        assert!(findings.is_empty(), "{name}: {findings:#?}");
        let opening = host.render();
        let cursor = Point::new(width as f32 * 0.7, height as f32 + 8.);
        let mut r = Self {
            host,
            dir,
            frames: 0,
            cursor,
            pressed: false,
            opening: opening.clone(),
        };
        r.write(&opening);
        r.wait(9);
        r
    }

    fn write(&mut self, image: &Pixmap) {
        let path = self.dir.join(format!("frame_{:04}.png", self.frames));
        png::write_png(&path, image).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        self.frames += 1;
    }

    /// The widget with a pointer that stays legible on dark and light surfaces.
    fn picture(&mut self) -> Pixmap {
        let mut image = self.host.render();
        let p = self.host.theme.palette;
        let at = |x, y| Point::new(self.cursor.x + x, self.cursor.y + y);
        let arrow = PathBuilder::new()
            .move_to(self.cursor)
            .line_to(at(0., 17.))
            .line_to(at(4., 13.))
            .line_to(at(7., 20.))
            .line_to(at(10., 18.5))
            .line_to(at(7., 12.))
            .line_to(at(13., 12.))
            .close()
            .build();
        stroke_path(&mut image, &arrow, Stroke::new(2.5, p.bg));
        let ink = if self.pressed { p.accent } else { p.text };
        fill_path(&mut image, &arrow, Fill::new(ink));
        image
    }

    /// Three steps of a 60 Hz window for each picture.
    fn wait(&mut self, frames: usize) {
        for _ in 0..frames {
            for _ in 0..3 {
                self.host.dispatch(&Event::Tick { dt_ms: 1000. / 60. });
            }
            let image = self.picture();
            self.write(&image);
        }
    }

    fn bounds(&mut self, label: &str) -> Rect {
        let r = find(&self.host.layout(), label)
            .unwrap_or_else(|| panic!("Missing {label} at frame {}", self.frames));
        assert!(self.host.viewport().contains(r.center()), "{label} {r:?}");
        r
    }

    fn glide(&mut self, to: Point, frames: usize) {
        let from = self.cursor;
        for i in 1..=frames {
            let t = i as f32 / frames as f32;
            let t = t * t * (3. - 2. * t);
            self.cursor = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            self.host.dispatch(&Event::PointerMove(self.cursor));
            self.wait(1);
        }
    }

    fn approach(&mut self, to: Point) {
        let far = (self.cursor.x - to.x).hypot(self.cursor.y - to.y);
        self.glide(to, (5. + far / 60.).round() as usize);
        self.wait(2);
    }

    fn press(&mut self, hold: usize) {
        let (pos, button) = (self.cursor, MouseButton::Left);
        let modifiers = Modifiers::default();
        self.pressed = true;
        self.host.dispatch(&Event::PointerDown {
            pos,
            button,
            modifiers,
        });
        self.wait(hold);
        self.pressed = false;
        self.host.dispatch(&Event::PointerUp {
            pos,
            button,
            modifiers,
        });
    }

    fn click(&mut self, label: &str) {
        let r = self.bounds(label);
        self.approach(Point::new(r.x + r.width * 0.6, r.y + r.height * 0.6));
        self.press(2);
    }

    /// Takes the pointer out of the picture.
    fn leave(&mut self) {
        let out = Point::new(self.cursor.x, self.host.height as f32 + 8.);
        self.glide(out, 8);
    }

    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.host.dispatch(&Event::TextInput(ch.to_string()));
            self.wait(3);
        }
    }

    /// Dissolves what is left of the scene into the opening shot, so the loop closes.
    fn finish(mut self) {
        let last = self.picture();
        let mut out = last.clone();
        for i in 1..=6 {
            for ((dst, a), b) in out.data.iter_mut().zip(&last.data).zip(&self.opening.data) {
                *dst = ((u16::from(*a) * (6 - i) + u16::from(*b) * i + 3) / 6) as u8;
            }
            self.write(&out);
        }
        assert!(self.frames > 40);
        let image = |n: usize| {
            fs::read(self.dir.join(format!("frame_{n:04}.png")))
                .unwrap_or_else(|e| panic!("Cannot read frame {n}: {e}"))
        };
        assert!(image(0) != image(self.frames / 2), "nothing happens");
        assert!(
            image(0) == image(self.frames - 1),
            "loop must close cleanly"
        );
    }
}

/// Three characters that all see every pointer event.
struct Trio {
    id: WidgetId,
    who: [Companion; 3],
}
impl Widget for Trio {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.who.iter().any(Widget::wants_tick)
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let w = r.width / 3.;
        let nodes = self
            .who
            .iter_mut()
            .enumerate()
            .map(|(i, who)| who.layout(Rect::new(r.x + i as f32 * w, r.y, w, r.height), ctx));
        let nodes = nodes.collect();
        LayoutNode::new(self.id, "Agents", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for who in &self.who {
            who.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.who.iter_mut().fold(EventResponse::IGNORED, |r, who| {
            r.merge(who.handle_event(e, ctx))
        })
    }
}

#[test]
#[ignore]
fn companion() {
    let juniper = Companion::new("Juniper")
        .with_species(Species::Sprout)
        .with_size(CompanionSize::Lg);
    let mut r = Recorder::centered("companion", juniper, 400, 240);
    let head = r.host.widget.figure_bounds().center();
    r.approach(Point::new(head.x + 14., head.y + 8.));
    r.wait(6);
    for _ in 0..2 {
        r.press(9);
        r.wait(12);
    }
    assert!(r.host.widget.take_petted());
    r.leave();
    for (state, frames) in [
        (CompanionState::Thinking, 36),
        (CompanionState::Working, 36),
        (CompanionState::Happy, 40),
        (CompanionState::Idle, 16),
    ] {
        r.host.widget.set_state(state);
        r.wait(frames);
    }
    r.finish();
}

#[test]
#[ignore]
fn companion_eyes() {
    let who = |name, species| {
        Companion::new(name)
            .with_species(species)
            .with_size(CompanionSize::Lg)
    };
    let trio = Trio {
        id: WidgetId::next(),
        who: [
            who("Hazel", Species::Glimmer),
            who("Wren", Species::Tuft),
            who("Marlow", Species::Moth),
        ],
    };
    let mut r = Recorder::new("companion-eyes", trio, 600, 250);
    for (x, y, frames) in [
        (60., 30., 22),
        (300., 20., 16),
        (560., 60., 16),
        (480., 225., 14),
        (200., 215., 22),
    ] {
        r.glide(Point::new(x, y), frames);
        r.wait(5);
    }
    r.leave();
    r.wait(10);
    r.finish();
}

#[test]
#[ignore]
fn companion_crew() {
    let mut r = Recorder::centered("companion-crew", characters::crew(), 480, 280);
    r.click("Hand over");
    r.wait(28);
    r.host
        .widget
        .top
        .set_state("write", CompanionState::Working, Some("Applying the plan"));
    r.wait(24);
    r.click("Hand over");
    r.wait(28);
    r.host
        .widget
        .top
        .set_state("check", CompanionState::Working, Some("Running the tests"));
    r.wait(26);
    r.leave();
    r.wait(16);
    r.finish();
}

#[test]
#[ignore]
fn companion_peek() {
    let field = SecureInput::new("Password")
        .with_placeholder("Password")
        .with_clipboard(MemoryClipboard::new());
    let peek = CompanionPeek::new("Wren", field);
    let mut r = Recorder::centered("companion-peek", peek, 440, 180);
    r.glide(Point::new(60., 40.), 16);
    r.wait(4);
    r.approach(Point::new(150., 128.));
    r.press(2);
    // The app covers the eyes for as long as the field has the keyboard.
    r.host.widget.set_eyes_covered(true);
    r.wait(12);
    r.glide(Point::new(180., 50.), 12);
    r.type_text("harbor light");
    r.wait(12);
    r.host.dispatch(&Event::FocusLost);
    r.host.widget.set_eyes_covered(false);
    r.wait(6);
    r.host.widget.set_state(CompanionState::Happy);
    r.wait(26);
    r.leave();
    r.wait(6);
    r.finish();
}

#[test]
#[ignore]
fn companion_bubble() {
    let talk = CompanionBubble::new(Companion::new("Wisp").with_species(Species::Puff));
    let mut r = Recorder::new("companion-bubble", talk, 600, 200);
    r.host.widget.begin();
    r.wait(26);
    r.host
        .widget
        .set_answers(["Open the request", "Show me the change"]);
    let reply = "The cache was cleared one step too early. I moved it behind the refresh, added a \
                 test for two sessions at once, and all 214 checks pass. What next?";
    // A model sends a few letters at a time.
    let mut rest = reply;
    while !rest.is_empty() {
        let (chunk, tail) = rest.split_at(rest.len().min(7));
        r.host.widget.push(chunk);
        rest = tail;
        r.wait(3);
    }
    r.host.widget.finish();
    while r.host.widget.is_speaking() {
        r.wait(1);
    }
    r.wait(14);
    r.click("Open the request");
    assert_eq!(
        r.host.widget.take_answer().as_deref(),
        Some("Open the request")
    );
    r.host.widget.set_state(CompanionState::Happy);
    r.host.widget.say("Done. It is waiting for a review.");
    r.wait(10);
    r.leave();
    r.wait(44);
    r.finish();
}

#[test]
#[ignore]
fn reactions() {
    let mut r = Recorder::centered("reactions", characters::reactions(), 560, 240);
    for mark in [Reaction::Love, Reaction::Cheer, Reaction::Idea] {
        r.click(mark.label());
        r.wait(24);
    }
    r.leave();
    r.wait(6);
    r.finish();
}

#[test]
#[ignore]
fn celebration() {
    let mut r = Recorder::centered("celebration", characters::celebration(), 440, 350);
    r.click("Celebrate again");
    r.wait(8);
    r.leave();
    r.wait(62);
    r.finish();
}

#[test]
#[ignore]
fn image_generation() {
    let mut r = Recorder::new("image-generation", workbench::image(), 460, 560);
    r.click("Try again");
    r.leave();
    while !matches!(r.host.widget.widget.state(), ImageGenerationState::Done) {
        r.wait(1);
    }
    r.wait(36);
    r.click("Picture 3 of 4");
    r.wait(16);
    r.leave();
    r.wait(6);
    r.finish();
}

#[test]
#[ignore]
fn handoff_graph() {
    let mut r = Recorder::new("handoff-graph", workbench::handoffs(), 760, 470);
    // The sample tells its own story, here twice as fast: a patch, one missing test, approval.
    while r.host.widget.script.running {
        r.host.widget.script.ms += 50.;
        r.wait(1);
    }
    r.click("Reviewer");
    r.wait(10);
    r.wait(24);
    r.leave();
    r.finish();
}

#[test]
#[ignore]
fn computer_steps() {
    let mut steps = workbench::steps();
    steps.widget.select(0);
    let mut r = Recorder::new("computer-steps", steps, 600, 630);
    r.click("Play");
    r.leave();
    while r.host.widget.widget.is_playing() {
        r.wait(1);
    }
    r.wait(24);
    r.finish();
}

#[test]
#[ignore]
fn response_compare() {
    let mut r = Recorder::new("response-compare", workbench::compare_writing(), 800, 460);
    while r.host.widget.script.running {
        r.wait(1);
    }
    r.wait(30);
    r.click("Prefer A");
    r.wait(24);
    r.leave();
    r.finish();
}

#[test]
#[ignore]
fn memory_list() {
    let mut r = Recorder::new("memory-list", workbench::memory(), 600, 500);
    r.click("Does not eat shellfish");
    r.wait(10);
    r.click("Forget");
    r.wait(8);
    r.glide(Point::new(420., 40.), 14);
    r.wait(60);
    r.click("Undo");
    r.wait(16);
    r.leave();
    r.wait(6);
    r.finish();
}

/// The dome turned from heating to cooling. The device answers as a real one would: it heats
/// below the target, cools above it and rests in between.
#[test]
#[ignore]
fn thermostat() {
    const NOW: f64 = 20.5;
    let plan = [
        ClimatePeriod::new(390, 21., "Morning"),
        ClimatePeriod::new(540, 18.5, "Away"),
        ClimatePeriod::new(1020, 24., "Evening"),
        ClimatePeriod::new(1350, 17., "Night"),
    ];
    let card = Thermostat::new("Living room", 24.)
        .with_now(NOW)
        .with_mode(ClimateMode::Auto)
        .with_activity(ClimateActivity::Heating)
        .with_humidity(46)
        .with_fan(false)
        .with_plan(plan, 1105)
        .with_size(GlanceSize::Large);
    let mut r = Recorder::centered("thermostat", card, 480, 420);
    let dome = r.bounds("Target temperature");
    let (center, radius) = (Point::new(dome.center().x, dome.y + 16. + 94.), 94.);
    let at = |target: f64| {
        let turn = ((target - 10.) / 20. * 2. - 1.) as f32 * 0.28 * std::f32::consts::TAU;
        Point::new(
            center.x + turn.sin() * radius,
            center.y - turn.cos() * radius,
        )
    };
    r.approach(at(24.));
    r.pressed = true;
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    r.host.dispatch(&Event::PointerDown {
        pos: at(24.),
        button,
        modifiers,
    });
    for i in 1..=64 {
        let t = i as f32 / 64.;
        let t = f64::from(t * t * (3. - 2. * t));
        r.cursor = at(24. - 9. * t);
        r.host.dispatch(&Event::PointerMove(r.cursor));
        let target = r.host.widget.target();
        r.host.widget.set_activity(if target > NOW {
            ClimateActivity::Heating
        } else if target < NOW {
            ClimateActivity::Cooling
        } else {
            ClimateActivity::Idle
        });
        r.wait(1);
    }
    r.pressed = false;
    r.host.dispatch(&Event::PointerUp {
        pos: r.cursor,
        button,
        modifiers,
    });
    r.wait(6);
    r.leave();
    r.wait(19);
    assert_eq!(r.host.widget.target(), 15.);
    r.finish();
}

/// A day in a house with panels: from the morning into the night and back to now.
#[test]
#[ignore]
fn home_energy() {
    let mut level: f64 = 34.;
    let day: Vec<_> = (0..48)
        .map(|i| {
            let hour = f64::from(i) * 0.5;
            let up = (6.5..19.5).contains(&hour);
            let sun = ((hour - 6.5) / 13. * std::f64::consts::PI).sin().max(0.);
            let sun = if up { 5.4 * sun.powf(1.3) } else { 0. };
            let near = |at: f64, wide: f64| (-((hour - at) / wide).powi(2)).exp();
            let house = 0.35 + 1.5 * near(7.5, 1.1) + 0.7 * near(12.5, 1.) + 2.3 * near(19.2, 1.9);
            let left = sun - house;
            let battery = if left > 0. && level < 100. {
                left.min(2.4)
            } else if left < 0. && level > 12. {
                left.max(-2.2)
            } else {
                0.
            };
            level = (level + battery * 0.5 / 13.5 * 100.).clamp(0., 100.);
            let now = EnergyReading::new(house)
                .with_solar(sun)
                .with_battery(level, battery)
                .with_grid(battery - left);
            (i * 30, now)
        })
        .collect();
    let card = HomeEnergy::new("Birch House", day[21].1)
        .with_time(630)
        .with_day(day)
        .with_size(GlanceSize::Large);
    let mut r = Recorder::centered("home-energy", card, 480, 420);
    let bar = r.bounds("Day");
    let at = |hour: f32| Point::new(bar.x + bar.width * hour / 24., bar.center().y);
    r.wait(8);
    r.approach(at(10.5));
    r.pressed = true;
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    r.host.dispatch(&Event::PointerDown {
        pos: r.cursor,
        button,
        modifiers,
    });
    for i in 1..=80 {
        let t = i as f32 / 80.;
        r.cursor = at(10.5 + 11.5 * t * t * (3. - 2. * t));
        r.host.dispatch(&Event::PointerMove(r.cursor));
        r.wait(1);
    }
    r.wait(6);
    assert_eq!(r.host.widget.looked_at(), Some(22 * 60));
    r.pressed = false;
    r.host.dispatch(&Event::PointerUp {
        pos: r.cursor,
        button,
        modifiers,
    });
    r.leave();
    r.wait(12);
    r.finish();
}

/// A hold opens a door, somebody walks through, and one press locks it again.
#[test]
#[ignore]
fn door_lock() {
    let card = DoorLock::new("Front door", LockState::Locked)
        .with_since(1104)
        .with_log([
            LockEntry::new(1104, "Ada locked"),
            LockEntry::new(1031, "Noor unlocked"),
        ])
        .with_size(GlanceSize::Large);
    let mut r = Recorder::centered("door-lock", card, 480, 420);
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let at = r.bounds("Unlock").center();
    r.wait(8);
    r.approach(at);
    let pos = r.cursor;
    let (down, up) = (
        Event::PointerDown {
            pos,
            button,
            modifiers,
        },
        Event::PointerUp {
            pos,
            button,
            modifiers,
        },
    );
    r.pressed = true;
    r.host.dispatch(&down);
    r.wait(20);
    assert_eq!(r.host.widget.take_change(), Some(LockChange::Unlock));
    r.pressed = false;
    r.host.dispatch(&up);
    r.wait(14);
    r.host.widget.set_lock(LockState::Unlocked);
    r.host.widget.set_since(Some(1110));
    let log = |minute, text| {
        [
            LockEntry::new(minute, text),
            LockEntry::new(1110, "Noor unlocked"),
        ]
    };
    let before = LockEntry::new(1104, "Ada locked");
    r.host
        .widget
        .set_log([LockEntry::new(1110, "Noor unlocked"), before]);
    r.wait(12);
    r.host.widget.set_open(true);
    r.wait(24);
    r.host.widget.set_open(false);
    r.wait(12);
    r.pressed = true;
    r.host.dispatch(&down);
    r.wait(2);
    r.pressed = false;
    r.host.dispatch(&up);
    assert_eq!(r.host.widget.take_change(), Some(LockChange::Lock));
    r.wait(12);
    r.host.widget.set_lock(LockState::Locked);
    r.host.widget.set_since(Some(1111));
    r.host.widget.set_log(log(1111, "Noor locked"));
    r.leave();
    r.wait(12);
    r.finish();
}

/// A song plays, a hand goes further into it, and the next record comes out of its cover.
#[test]
#[ignore]
fn now_playing() {
    let wave = |shift: usize| {
        (0..120).map(move |i| {
            let part = [0.35, 0.6, 0.95, 0.5, 1., 0.7][(i + shift) / 20 % 6];
            part * (0.62 + 0.38 * ((i * 7919 % 101) as f32 / 100.))
        })
    };
    let song = PlayingTrack::new("Low Tide", "Paper Harbour")
        .with_album("Slow Weather")
        .with_length(Duration::from_secs(235))
        .with_peaks(wave(0));
    let card = NowPlaying::new(song)
        .with_playing(true)
        .with_position(Duration::from_secs(62))
        .with_liked(true)
        .with_size(GlanceSize::Large);
    let mut r = Recorder::centered("now-playing", card, 480, 420);
    let bar = r.bounds("Position");
    let at = |part: f32| Point::new(bar.x + bar.width * part, bar.center().y);
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    r.wait(16);
    r.approach(at(0.27));
    r.pressed = true;
    r.host.dispatch(&Event::PointerDown {
        pos: r.cursor,
        button,
        modifiers,
    });
    for i in 1..=24 {
        let t = i as f32 / 24.;
        r.cursor = at(0.27 + 0.36 * t * t * (3. - 2. * t));
        r.host.dispatch(&Event::PointerMove(r.cursor));
        r.wait(1);
    }
    r.pressed = false;
    r.host.dispatch(&Event::PointerUp {
        pos: r.cursor,
        button,
        modifiers,
    });
    assert!(matches!(
        r.host.widget.take_change(),
        Some(PlayChange::Seek(_))
    ));
    r.wait(12);
    let next = r.bounds("Next").center();
    r.approach(next);
    r.press(3);
    assert_eq!(r.host.widget.take_change(), Some(PlayChange::Next));
    let song = PlayingTrack::new("Two Sails", "Paper Harbour")
        .with_album("Small Boats")
        .with_length(Duration::from_secs(198))
        .with_peaks(wave(50));
    r.host.widget.set_track(song);
    r.host.widget.set_liked(false);
    r.leave();
    r.wait(26);
    r.finish();
}

/// Devices charge and run down, and a hand looks at one after the other.
#[test]
#[ignore]
fn device_batteries() {
    let at = |laptop: f64, phone: f64| {
        [
            DeviceBattery::new(DeviceShape::Laptop, "Laptop", laptop)
                .with_charging(true)
                .with_note("Full at 7:10 PM"),
            DeviceBattery::new(DeviceShape::Tablet, "Tablet", 91.),
            DeviceBattery::new(DeviceShape::Phone, "Phone", phone).with_note("Until tonight"),
            DeviceBattery::new(DeviceShape::Watch, "Watch", 12.).with_note("About 1 hour"),
            DeviceBattery::new(DeviceShape::Earbuds, "Earbuds", 77.).with_away("2 h ago"),
        ]
    };
    let card = DeviceBatteries::new(at(42., 38.)).with_size(GlanceSize::Large);
    let mut r = Recorder::centered("device-batteries", card, 480, 420);
    r.wait(20);
    for (name, device) in [
        ("Phone 38%, Until tonight", 2),
        ("Laptop 42%, Full at 7:10 PM", 0),
    ] {
        let place = r.bounds(name).center();
        r.approach(place);
        r.press(3);
        assert_eq!(r.host.widget.take_chosen(), Some(device));
        r.wait(16);
    }
    r.host.widget.set_devices(at(78., 34.));
    r.leave();
    r.wait(34);
    r.finish();
}
