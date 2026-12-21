//! Opt-in, deterministic headless recordings for the README demos.
//! Run with scripts/record-demos.sh. The imported native entry points are unused.

#[allow(dead_code)]
#[path = "../examples/agent_artifacts.rs"]
mod agent_artifacts;
#[allow(dead_code)]
#[path = "../examples/agent_conversation.rs"]
mod agent_conversation;
#[allow(dead_code)]
#[path = "../examples/agent_work.rs"]
mod agent_work;
#[allow(dead_code)]
#[path = "../examples/dashboard.rs"]
mod dashboard;
#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../examples/desktop_features.rs"]
mod desktop;
#[allow(dead_code)]
#[path = "../examples/gallery.rs"]
mod gallery;
#[allow(dead_code)]
#[path = "../examples/hello.rs"]
mod hello;
#[allow(dead_code)]
#[path = "../examples/composable_workspace.rs"]
mod workspace;
use rusty_gui::graphics::{Fill, PathBuilder, Stroke, fill_path, stroke_path};
use rusty_gui::{platform::headless::HeadlessHost, *};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

fn find(node: &LayoutNode, label: &str) -> Option<Rect> {
    if node.label == label {
        Some(node.bounds)
    } else {
        node.children.iter().find_map(|n| find(n, label))
    }
}

fn at(r: Rect, x: f32, y: f32) -> Point {
    Point::new(r.x + r.width * x, r.y + r.height * y)
}

fn ease(t: f32) -> f32 {
    t * t * (3. - 2. * t)
}

fn clear_frames(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("frame_"))
            && path.extension().is_some_and(|e| e == "png")
        {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn save(dir: &Path, index: usize, image: &Pixmap) {
    let path = dir.join(format!("frame_{index:04}.png"));
    png::write_png(&path, image).unwrap_or_else(|e| panic!("Cannot write {}: {e}", path.display()));
}

struct Recorder<W: Widget> {
    host: HeadlessHost<W>,
    dir: PathBuf,
    frames: usize,
    cursor: Point,
    pressed: bool,
    opening: Pixmap,
    before_frame: fn(&mut HeadlessHost<W>),
}

impl<W: Widget> Recorder<W> {
    fn new(name: &str, widget: W, width: u32, height: u32) -> Self {
        // Keep full-resolution film takes separate from the README recordings.
        let film = std::env::var("RUSTY_GUI_FILM").as_deref() == Ok("1");
        let root = if film { "film-frames" } else { "gif-frames" };
        let dir = PathBuf::from(".private/evidence").join(root).join(name);
        clear_frames(&dir).unwrap_or_else(|e| panic!("Cannot prepare {}: {e}", dir.display()));
        let mut host = HeadlessHost::new(
            widget,
            Theme::default_dark(),
            width,
            height,
            if film {
                2.
            } else if width < 900 {
                1.5
            } else {
                1.
            },
            false,
        );
        let findings = host.audit();
        assert!(findings.is_empty(), "{name}: {findings:#?}");
        Self::advance(&mut host);
        let opening = host.render();
        save(&dir, 0, &opening);
        let mut r = Self {
            host,
            dir,
            frames: 1,
            cursor: Point::new(width as f32 * 0.52, height as f32 + 6.),
            pressed: false,
            opening,
            before_frame: |_| {},
        };
        r.wait(11);
        r
    }

    fn bounds(&mut self, label: &str) -> Rect {
        let r = find(&self.host.layout(), label)
            .unwrap_or_else(|| panic!("Missing {label} at frame {}", self.frames));
        assert!(self.host.viewport().contains(r.center()), "{label} {r:?}");
        r
    }

    fn write(&mut self, image: &Pixmap) {
        save(&self.dir, self.frames, image);
        self.frames += 1;
    }

    // A two-tone pointer remains legible on both dark and light surfaces.
    fn picture(&mut self) -> Pixmap {
        let mut image = self.host.render();
        let p = self.host.theme.palette;
        let pos = self.cursor;
        let pt = |x, y| Point::new(pos.x + x, pos.y + y);
        let arrow = PathBuilder::new()
            .move_to(pos)
            .line_to(pt(0., 17.))
            .line_to(pt(4., 13.))
            .line_to(pt(7., 20.))
            .line_to(pt(10., 18.5))
            .line_to(pt(7., 12.))
            .line_to(pt(13., 12.))
            .close()
            .build();
        stroke_path(&mut image, &arrow, Stroke::new(2.5, p.bg));
        fill_path(
            &mut image,
            &arrow,
            Fill::new(if self.pressed { p.accent } else { p.text }),
        );
        image
    }

    // Three 60 Hz simulation steps per frame at 20 fps, including holds.
    fn advance(host: &mut HeadlessHost<W>) {
        for _ in 0..3 {
            host.dispatch(&Event::Tick { dt_ms: 1000. / 60. });
        }
    }

    fn wait(&mut self, frames: usize) {
        for _ in 0..frames {
            Self::advance(&mut self.host);
            (self.before_frame)(&mut self.host);
            let image = self.picture();
            self.write(&image);
        }
    }

    fn glide(&mut self, to: Point, frames: usize) {
        let from = self.cursor;
        for i in 1..=frames {
            let t = ease(i as f32 / frames as f32);
            self.cursor = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            self.host.dispatch(&Event::PointerMove(self.cursor));
            self.wait(1);
        }
    }

    fn approach(&mut self, to: Point) {
        let distance = (self.cursor.x - to.x).hypot(self.cursor.y - to.y);
        self.glide(to, (4. + distance / 85.).round() as usize);
        self.wait(2);
    }

    fn press(&mut self, button: MouseButton) {
        let pos = self.cursor;
        let modifiers = Modifiers::default();
        self.pressed = true;
        self.host.dispatch(&Event::PointerDown {
            pos,
            button,
            modifiers,
        });
        self.wait(2);
    }

    fn release(&mut self, button: MouseButton) {
        self.pressed = false;
        self.host.dispatch(&Event::PointerUp {
            pos: self.cursor,
            button,
            modifiers: Modifiers::default(),
        });
        self.host.layout();
    }

    fn click(&mut self, label: &str) {
        let r = self.bounds(label);
        self.approach(at(r, 0.5, 0.6));
        self.press(MouseButton::Left);
        self.release(MouseButton::Left);
        eprintln!("{} {} {label}", self.dir.display(), self.frames);
    }

    fn drag(&mut self, from: Point, to: Point, frames: usize) {
        self.approach(from);
        self.press(MouseButton::Left);
        self.glide(to, frames);
        self.release(MouseButton::Left);
        self.wait(8);
    }

    fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            assert!(
                self.host
                    .dispatch(&Event::TextInput(ch.to_string()))
                    .handled
            );
            self.wait(2);
        }
        self.wait(9);
    }

    fn escape(&mut self) {
        self.host.dispatch(&Event::KeyDown {
            keypad: false,
            key: Key::Escape,
            modifiers: Modifiers::default(),
        });
        self.wait(6);
    }

    fn modes(&mut self) {
        self.click("Light mode");
        self.wait(16);
        self.click("Dark mode");
        self.wait(12);
        self.bounds("Light mode");
    }

    fn finish(mut self) {
        // Dissolve only the differences (e.g. entered text) back into the opening shot.
        let last = self.picture();
        let mut out = last.clone();
        for i in 1..=4 {
            for ((dst, a), b) in out.data.iter_mut().zip(&last.data).zip(&self.opening.data) {
                *dst = ((u16::from(*a) * (4 - i) + u16::from(*b) * i + 2) / 4) as u8;
            }
            self.write(&out);
        }
        assert!(self.frames > 40);
        let image = |n| {
            fs::read(self.dir.join(format!("frame_{n:04}.png")))
                .unwrap_or_else(|e| panic!("Cannot read frame {n}: {e}"))
        };
        let first = image(0);
        assert!(!first.is_empty());
        assert!(first != image(self.frames / 2));
        assert!(first == image(self.frames - 1), "loop must close cleanly");
    }
}

#[test]
#[ignore]
fn hello() {
    let mut r = Recorder::new(
        "hello",
        hello::HelloApp::new(Theme::default_dark()),
        600,
        288,
    );
    r.click("TextBox(Your name)");
    r.wait(22);
    r.type_text("Ada");
    r.click("Say hello");
    assert!(r.host.widget.greeting.starts_with("Hello, Ada!"));
    // The example's badge is static. Show the greeting status only in this recording.
    r.host.widget.badge = Badge::new("Greeted")
        .with_dot(true)
        .with_tone(Tone::Success);
    r.wait(15);
    r.modes();
    r.finish();
}

#[test]
#[ignore]
fn animations() {
    // Keep the example's own #[test] in its native test target. Importing it
    // at crate scope would register it again in this opt-in recorder.
    #[allow(dead_code, unnameable_test_items)]
    #[path = "../examples/animations.rs"]
    mod animations;

    let mut r = Recorder::new(
        "animations",
        animations::Studio::new(&Theme::default_dark()),
        960,
        652,
    );
    // The example feeds already-eased timeline samples to ProgressBar::set_value,
    // but does not deliver events to those bars. Commit each sample directly so
    // the bars neither stay frozen nor add a second easing curve.
    r.before_frame = |host| {
        let mut theme = host.theme.clone();
        theme.motion.reduced = true;
        let ctx = UiContext {
            theme: &theme,
            focused: None,
            compact: host.compact,
            scale_factor: host.scale_factor,
            focus_visible: false,
        };
        for bar in &mut host.widget.bars {
            bar.handle_event(&Event::Tick { dt_ms: 0. }, &ctx);
        }
    };
    for (button, frames) in [
        ("Play all", 12),
        ("Play all", 14),
        ("Collapse panel", 12),
        ("Collapse panel", 14),
        ("Move", 12),
        ("Replay", 12),
        ("Move", 10),
        ("Play all", 10),
        ("Play all", 17),
    ] {
        r.click(button);
        if button == "Replay" {
            let rect = r
                .host
                .layout()
                .children
                .iter()
                .find(|n| find(n, "Replay").is_some())
                .and_then(|n| find(n, "Progress"))
                .unwrap_or_else(|| panic!("Missing keyframe track"));
            let sample = |image: &Pixmap| {
                let center = rect.center();
                image.pixel(
                    (center.x * image.scale_factor) as u32,
                    (center.y * image.scale_factor) as u32,
                )
            };
            let filled = sample(&r.host.render());
            r.wait(1);
            assert_ne!(
                filled,
                sample(&r.host.render()),
                "Replay must visibly restart the first bar"
            );
            r.wait(frames - 1);
        } else {
            r.wait(frames);
        }
    }
    r.bounds("Inside the accordion");
    r.finish();
}

fn gallery(page: &str, height: u32) -> Recorder<gallery::GalleryApp> {
    Recorder::new(
        &format!("gallery-{page}"),
        gallery::GalleryApp::new(page, ThemeMode::Dark),
        960,
        height,
    )
}

#[test]
#[ignore]
fn gallery_themes() {
    let mut r = gallery("themes", 884);
    for preset in ["Ember", "Iris", "Sakura", "Ocean"] {
        r.click(preset);
        r.wait(9);
        assert_eq!(
            BUILTIN_PRESETS[r.host.widget.samples.selector.selection().preset_index].name,
            preset
        );
    }
    let shade = r.bounds("Saturation and brightness");
    r.drag(at(shade, 0.28, 0.34), at(shade, 0.85, 0.11), 19);
    assert!(
        r.host
            .widget
            .samples
            .selector
            .selection()
            .custom_accent
            .is_some()
    );
    r.click("Continue");
    r.wait(12);
    r.modes();
    r.finish();
}

#[test]
#[ignore]
fn gallery_controls() {
    let mut r = gallery("controls", 828);
    for label in [
        "Auto-sync",
        "Auto-sync",
        "Month",
        "Day",
        "Files",
        "Activity",
    ] {
        r.click(label);
        r.wait(8);
    }
    r.click("TextBox(Title)");
    r.wait(22);
    r.type_text(" 2026");
    let slider = r.bounds("Slider");
    r.drag(at(slider, 0.65, 0.5), at(slider, 0.92, 0.5), 14);
    assert!(r.host.widget.samples.progress.value() > 90.);
    r.click("Map (unsaved)");
    r.wait(9);
    r.click("Notes");
    r.wait(12);
    r.finish();
}

#[test]
#[ignore]
fn gallery_overlays() {
    let mut r = gallery("overlays", 856);
    r.click("Actions");
    r.wait(12);
    assert!(r.host.widget.samples.menu.is_open());
    r.click("Open dialog");
    r.wait(15);
    assert!(r.host.widget.dialog.is_open());
    r.click("Confirm");
    r.wait(8);
    assert!(!r.host.widget.dialog.is_open());
    r.click("Open sheet");
    r.wait(15);
    assert!(r.host.widget.sheet.is_open());
    r.click("Close");
    r.wait(8);
    assert!(!r.host.widget.sheet.is_open());
    r.click("Request access");
    r.wait(15);
    r.click("Allow");
    r.wait(12);
    r.bounds("Allowed");
    r.finish();
}

// The stock dashboard has static fixtures. Feed it a short load trace on
// agent activation and put a live progress bar below the verifier card.
struct Monitor {
    app: dashboard::DashboardApp,
    progress: ProgressBar,
}

impl Widget for Monitor {
    fn id(&self) -> WidgetId {
        self.app.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext) -> Size {
        self.app.measure(c, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext) -> LayoutNode {
        let mut node = self.app.layout(bounds, ctx);
        let card = find(&node, "AgentCard").unwrap_or_else(|| panic!("Missing verifier card"));
        let ctx = &UiContext {
            theme: &self.app.theme,
            ..*ctx
        };
        let s = ctx.theme.spacing;
        let track = Rect::new(card.x, card.bottom() + s.s4, card.width, s.s2);
        node.children.push(self.progress.layout(track, ctx));
        node
    }
    fn paint(&self, c: &mut Canvas, ctx: &UiContext) {
        self.app.paint(c, ctx);
        self.progress.paint(
            c,
            &UiContext {
                theme: &self.app.theme,
                ..*ctx
            },
        );
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        let response = self.app.handle_event(e, ctx);
        let ctx = &UiContext {
            theme: &self.app.theme,
            ..*ctx
        };
        response.merge(self.progress.handle_event(e, ctx))
    }
}

#[test]
#[ignore]
fn dashboard() {
    let monitor = Monitor {
        app: dashboard::DashboardApp::new(Theme::default_dark()),
        progress: ProgressBar::new(0.25, 1.),
    };
    let mut r = Recorder::new("dashboard", monitor, 960, 720);
    let chart = r.bounds("Sparkline");
    r.approach(at(chart, 0.04, 0.75));
    r.glide(at(chart, 0.96, 0.24), 30);
    assert!(r.host.widget.app.sparkline.hovered_index().is_some());
    r.wait(7);
    r.click("AgentCard");
    assert!(r.host.widget.app.agent_card.take_open_requested());
    r.host.widget.progress.set_value(0.94);
    for i in 1..=16 {
        let t = ease(i as f32 / 16.);
        let app = &mut r.host.widget.app;
        let meter = |name, percent: f32| {
            Meter::new(percent / 100.)
                .with_label(name)
                .with_value(format!("{percent:.0}%"))
        };
        app.meter_cpu = meter("CPU utilization", 58. + 27. * t);
        app.meter_mem = meter("Memory budget", 42. + 29. * t);
        let percent = 86. - 32. * t;
        app.ring = RingGauge::new(percent / 100.).with_readout(format!("{percent:.0}%"));
        app.kpi_throughput = StatTile::new("Requests / sec", format!("{:.1}k", 14.8 + 7.6 * t))
            .with_delta(12.4 + 38.9 * t);
        app.kpi_latency = StatTile::new("P95 Latency", format!("{:.0} ms", 18. - 6. * t))
            .with_delta(-4.1 - 29.2 * t);
        r.wait(1);
    }
    r.wait(10);
    let tasks = r.host.layout();
    let last = tasks
        .children
        .iter()
        .find(|n| n.label == "MarkdownView")
        .unwrap_or_else(|| panic!("Missing build summary"))
        .children
        .iter()
        .rev()
        .find(|n| n.label == "Task")
        .unwrap_or_else(|| panic!("Missing release task"))
        .bounds;
    r.approach(last.center());
    r.press(MouseButton::Left);
    r.release(MouseButton::Left);
    assert_eq!(r.host.widget.app.notes.take_toggled_task(), Some((2, true)));
    r.wait(11);
    r.modes();
    r.finish();
}

#[test]
#[ignore]
fn composable_workspace() {
    let studio = workspace::Studio::new(false);
    let mut r = Recorder::new("composable-workspace", studio, 920, 546);
    let list = r.bounds("VirtualList");
    r.approach(at(list, 0.75, 0.45));
    for i in 1..=24 {
        let delta_y = 384. * (ease(i as f32 / 24.) - ease((i - 1) as f32 / 24.));
        assert!(
            r.host
                .dispatch(&Event::Scroll {
                    pos: r.cursor,
                    delta_y,
                    delta_x: 0.,
                    modifiers: Modifiers::default()
                })
                .handled
        );
        r.wait(1);
    }
    r.wait(8);
    let split = r.bounds("Resize").center();
    r.drag(split, Point::new(split.x + 88., split.y), 16);
    assert!(r.bounds("Resize").center().x > split.x + 70.);
    r.click("ComboBox");
    r.wait(10);
    r.type_text("Con");
    assert_eq!(r.host.widget.preset.matches(), &[3]);
    r.click("Concert hall");
    assert_eq!(r.host.widget.preset.selected(), Some(3));
    r.wait(8);
    r.click("Options");
    r.wait(13);
    r.click("Loop playback");
    r.wait(9);
    r.escape();
    let gain = r.bounds("VerticalSlider");
    r.drag(at(gain, 0.5, 0.33), at(gain, 0.5, 0.79), 18);
    r.finish();
}

#[test]
#[ignore]
#[cfg(target_os = "macos")]
fn desktop_features() {
    let mut r = Recorder::new("desktop-features", desktop::Desktop::new(), 560, 516);
    r.click("File");
    r.wait(12);
    r.bounds("Clear message");
    r.escape();
    let first = r.bounds("Launch notes 🚀");
    let third = r.bounds("Hello 世界");
    r.drag(at(first, 0.05, 0.5), at(third, 0.05, 0.5), 18);
    assert_eq!(r.bounds("Launch notes 🚀"), third);
    r.approach(at(third, 0.48, 0.5));
    r.press(MouseButton::Right);
    r.release(MouseButton::Right);
    assert!(
        r.host
            .dispatch(&Event::ContextMenu { pos: r.cursor })
            .handled
    );
    r.wait(12);
    let up = r.bounds("Move up");
    r.approach(up.center());
    r.wait(6);
    r.escape();
    let zone = r.bounds("Drop files or text here, or click to browse");
    r.glide(at(zone, 0.95, 0.2), 10);
    for phase in [DragPhase::Enter, DragPhase::Hover, DragPhase::Drop] {
        assert!(
            r.host
                .dispatch(&Event::FileDrop {
                    pos: r.cursor,
                    phase,
                    payload: (phase != DragPhase::Hover)
                        .then(|| DropPayload::Files(vec!["notes.md".into(), "palette.png".into()]))
                })
                .handled
        );
        if phase == DragPhase::Enter {
            r.glide(at(zone, 0.65, 0.5), 10);
        } else {
            r.wait(14);
        }
    }
    assert_eq!(r.host.widget.status, "Received 2 file(s)");
    r.finish();
}

fn count(node: &LayoutNode, label: &str) -> usize {
    usize::from(node.label == label) + node.children.iter().map(|n| count(n, label)).sum::<usize>()
}

impl<W: Widget> Recorder<W> {
    fn scroll(&mut self, total: f32, frames: usize) {
        for i in 1..=frames {
            let delta_y =
                total * (ease(i as f32 / frames as f32) - ease((i - 1) as f32 / frames as f32));
            self.host.dispatch(&Event::Scroll {
                pos: self.cursor,
                delta_y,
                delta_x: 0.,
                modifiers: Modifiers::default(),
            });
            self.wait(1);
        }
    }

    fn theme(&mut self, theme: Theme) {
        self.host.theme = theme;
        self.host.layout();
    }
}

#[test]
#[ignore]
fn agent_conversation() {
    let layers = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::new()));
    let demo = agent_conversation::Demo::new(&layers);
    let mut r = Recorder::new("agent-conversation", demo, 1180, 860);
    assert_eq!(count(&r.host.layout(), "User message"), 1);
    let prompt = r.bounds("PromptInput");
    r.approach(Point::new(prompt.x + 160., prompt.y + 58.));
    r.press(MouseButton::Left);
    r.release(MouseButton::Left);
    r.wait(6);
    r.type_text("Add a dark mode toggle");
    r.click("Send message");
    r.bounds("0 / 4000");
    r.wait(60);
    r.click("High");
    r.wait(14);
    r.finish();
}

#[test]
#[ignore]
fn agent_work() {
    let theme = Theme::default_dark();
    let mut r = Recorder::new("agent-work", agent_work::build(&theme), 1280, 900);
    r.click("run_tests, Running");
    r.wait(14);
    r.approach(Point::new(330., 560.));
    r.scroll(420., 18);
    r.wait(6);
    r.click("Approve");
    r.wait(16);
    assert!(find(&r.host.layout(), "Approve").is_none());
    r.wait(4);
    r.finish();
}

#[test]
#[ignore]
fn agent_artifacts() {
    let theme = Theme::default_dark();
    let demo = agent_artifacts::Demo::new(&theme, false);
    let mut r = Recorder::new("agent-artifacts", demo, 1360, 1060);
    r.click("Show Failed 1");
    r.wait(14);
    assert!(find(&r.host.layout(), "centers text, passed, 1.25 s").is_none());
    r.click("Show All 7");
    r.wait(10);
    r.click("src");
    r.wait(12);
    r.click("src");
    r.wait(12);
    r.theme(Theme::default_light());
    r.wait(10);
    r.click("Start talking");
    r.wait(24);
    r.bounds("Stop talking");
    r.click("Show 2 internal frames");
    r.wait(18);
    r.theme(Theme::default_dark());
    r.wait(2);
    r.finish();
}
