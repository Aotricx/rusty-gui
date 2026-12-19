//! Rebuild these demo GIFs with ffmpeg and ffprobe on PATH:
//! RUSTY_GUI_LOCAL=1 ./scripts/dev.sh test --release --test record_demos_b -- --ignored --nocapture
//! Append a test name to record just one demo. No system clipboard, shell or window is used.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use rusty_gui::{
    Event, ImeEvent, Insets, Key, Modifiers, MouseButton, Pixmap, Point, Rect, Theme, Widget,
    WindowId,
    clipboard::MemoryClipboard,
    graphics::{Fill, PathBuilder, Stroke, VectorCanvas, fill_path, stroke_path},
    input::CursorIcon,
    platform::headless::HeadlessHost,
    png,
    renderer::{CpuRenderer, CpuSurface, Renderer},
    runtime::{ApplicationHost, RuntimeDriver},
    scene::Damage,
    widgets::{markdown::MarkdownView, terminal::Terminal},
};

// Import the actual demos without running their CLI entry points.
#[allow(dead_code)]
#[path = "../examples/canvas.rs"]
mod canvas;
#[allow(dead_code)]
#[path = "../examples/image.rs"]
mod image;
#[allow(dead_code)]
#[path = "../examples/markdown.rs"]
mod markdown;
#[allow(dead_code)]
#[path = "../examples/native_input.rs"]
mod native_input;
#[allow(dead_code)]
#[path = "../examples/reactive.rs"]
mod reactive;
#[allow(dead_code)]
#[path = "../examples/rich_text.rs"]
mod rich_text;
#[allow(dead_code)]
#[path = "../examples/scene.rs"]
mod scene;
#[allow(dead_code)]
#[path = "../examples/terminal.rs"]
mod terminal;

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn verify(path: &Path, count: usize) -> Result {
    let bytes = fs::metadata(path)?.len();
    assert!(
        (1..=1_500_000).contains(&bytes),
        "{}: {bytes} bytes",
        path.display()
    );
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "stream=codec_name,width,height,r_frame_rate,nb_read_frames",
            "-of",
            "default=nw=1",
        ])
        .arg(path)
        .output()?;
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let info = String::from_utf8(out.stdout)?;
    let field = |name: &str| {
        info.lines()
            .find_map(|l| l.strip_prefix(name))
            .unwrap_or_else(|| panic!("missing {name} in {info}"))
    };
    assert_eq!(field("codec_name="), "gif");
    assert!(field("width=").parse::<usize>()? <= 960);
    assert_eq!(field("r_frame_rate="), "20/1");
    assert!(count > 40);
    assert_eq!(field("nb_read_frames=").parse::<usize>()?, count);
    println!("{} ({bytes} bytes) {info}", path.display());
    Ok(())
}

struct Recording<W: Widget> {
    host: HeadlessHost<W>,
    name: &'static str,
    dir: PathBuf,
    count: usize,
    pointer: Option<Point>,
    previous: Vec<u8>,
}

fn ease(i: usize, frames: usize) -> f32 {
    let x = i as f32 / frames as f32;
    x * x * (3. - 2. * x)
}

impl<W: Widget> Recording<W> {
    fn new(name: &'static str, widget: W, width: u32, height: u32) -> Result<Self> {
        let mut host = HeadlessHost::new(widget, Theme::default_dark(), width, height, 2., false);
        if matches!(name, "scene" | "reactive") {
            host.padding = Insets::ZERO;
        }
        for theme in [Theme::default_light(), Theme::default_dark()] {
            host.theme = theme;
            for compact in [true, false] {
                host.compact = compact;
                let findings = host.audit();
                assert!(
                    findings.is_empty(),
                    "{name}, compact={compact}: {findings:?}"
                );
            }
        }
        // Isolate overlapping runs and never pick up trailing frames of an interrupted run.
        let root = Path::new(".private/evidence/gif-frames").join(name);
        fs::create_dir_all(&root)?;
        let dir = root.join(format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::create_dir(&dir)?;
        Ok(Self {
            host,
            name,
            dir,
            count: 0,
            pointer: None,
            previous: Vec::new(),
        })
    }

    fn tick(&mut self) {
        for _ in 0..3 {
            self.host.dispatch(&Event::Tick { dt_ms: 16.6667 });
        }
    }

    fn save(&mut self, frame: &Pixmap) -> Result {
        let path = |n| self.dir.join(format!("frame_{n:04}.png"));
        if frame.data == self.previous {
            fs::hard_link(path(self.count - 1), path(self.count))?;
        } else {
            png::write_png(path(self.count), frame)?;
            self.previous.clone_from(&frame.data);
        }
        self.count += 1;
        Ok(())
    }

    fn hold(&mut self, frames: usize) -> Result {
        for _ in 0..frames {
            self.tick();
            let mut frame = self.host.render();
            if let Some(pos) = self.pointer {
                // The headless host has no OS cursor. Draw one at the dispatched position.
                let p = self.host.theme.palette;
                let scale: f32 = if self.host.captured().is_some() {
                    0.8
                } else {
                    1.
                };
                let at = |x: f32, y: f32| Point::new(pos.x + x * scale, pos.y + y * scale);
                let arrow = PathBuilder::new()
                    .move_to(pos)
                    .line_to(at(1., 17.))
                    .line_to(at(5., 13.))
                    .line_to(at(9., 20.))
                    .line_to(at(12., 18.))
                    .line_to(at(8., 11.))
                    .line_to(at(14., 11.))
                    .close()
                    .build();
                stroke_path(
                    &mut frame,
                    &arrow,
                    Stroke::new(self.host.theme.focus_width, p.bg),
                );
                fill_path(&mut frame, &arrow, Fill::new(p.text));
            }
            self.save(&frame)?;
        }
        Ok(())
    }

    fn outside(&self) -> Point {
        Point::new(self.host.width as f32 * 0.8, self.host.height as f32 + 1.)
    }

    fn glide(&mut self, to: Point, frames: usize) -> Result {
        let from = self.pointer.unwrap_or_else(|| self.outside());
        for i in 1..=frames {
            let t = ease(i, frames);
            let pos = Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t);
            self.pointer = Some(pos);
            self.host.dispatch(&Event::PointerMove(pos));
            self.hold(1)?;
        }
        Ok(())
    }

    fn leave(&mut self) -> Result {
        self.glide(self.outside(), 10)?;
        self.pointer = None;
        Ok(())
    }

    fn drag(&mut self, to: Point, frames: usize) -> Result {
        let pos = self.pointer.ok_or("missing starting point")?;
        let button = MouseButton::Left;
        let modifiers = Modifiers::default();
        self.host.dispatch(&Event::PointerDown {
            pos,
            button,
            modifiers,
        });
        assert!(self.host.captured().is_some());
        self.hold(2)?;
        if frames > 0 {
            self.glide(to, frames)?;
        }
        self.host.dispatch(&Event::PointerUp {
            pos: to,
            button,
            modifiers,
        });
        self.hold(1)
    }

    fn click(&mut self, pos: Point) -> Result {
        self.glide(pos, 10)?;
        self.hold(3)?;
        self.drag(pos, 0)
    }

    fn key(&mut self, key: Key) -> Result {
        let modifiers = Modifiers::default();
        self.host.dispatch(&Event::KeyDown {
            keypad: false,
            key,
            modifiers,
        });
        self.hold(2)?;
        self.host.dispatch(&Event::KeyUp { key, modifiers });
        self.hold(8)
    }

    fn finish(self) -> Result {
        let out = Path::new("docs/assets/demos");
        fs::create_dir_all(out)?;
        let gif = self.dir.join(format!("{}.gif", self.name));
        // Full-page scrolling and resizing the gallery change most pixels per frame.
        let (width, colors, bayer) = match self.name {
            "markdown" => (680, 128, 5),
            "image" => (880, 192, 4),
            _ => (960, 192, 3),
        };
        let filter = format!(
            "scale='min({width},iw)':-1:flags=lanczos,split[s0][s1];[s0]palettegen=max_colors={colors}:stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale={bayer}:diff_mode=rectangle"
        );
        let status = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-framerate", "20", "-i"])
            .arg(self.dir.join("frame_%04d.png"))
            .args(["-vf", &filter, "-loop", "0"])
            .arg(&gif)
            .status()?;
        assert!(status.success(), "ffmpeg failed for {}", self.name);
        verify(&gif, self.count)?;
        fs::rename(gif, out.join(format!("{}.gif", self.name)))?;
        fs::remove_dir_all(self.dir)?;
        Ok(())
    }
}

#[test]
#[ignore]
fn record_reactive() -> Result {
    let (driver, _) = RuntimeDriver::<reactive::Reading>::deterministic();
    let app =
        ApplicationHost::with_driver(WindowId::next(), driver).with_theme(Theme::default_dark());
    let mut r = Recording::new("reactive", app, 480, 236)?;
    let button = r.host.layout().children[1].bounds;
    r.hold(12)?;
    // Reach the goal with the pointer, reset with Enter and advance to the initial count.
    let target = Point::new(
        button.right() - r.host.theme.spacing.s2,
        button.bottom() - r.host.theme.spacing.s2,
    );
    r.click(target)?;
    r.hold(12)?;
    r.drag(target, 0)?;
    r.hold(10)?;
    r.leave()?;
    r.key(Key::Tab)?;
    r.key(Key::Enter)?;
    r.hold(6)?;
    let left = Point::new(button.x + r.host.theme.spacing.s2, target.y);
    r.click(left)?;
    r.hold(10)?;
    r.drag(left, 0)?;
    r.hold(10)?;
    r.glide(target, 10)?;
    r.drag(target, 0)?;
    r.hold(8)?;
    r.leave()?;
    r.finish()
}

#[test]
#[ignore]
fn record_canvas() -> Result {
    let mut r = Recording::new("canvas", VectorCanvas::new(canvas::Report), 960, 536)?;
    let bounds = r.host.layout().bounds;
    let (_, _, plot) = canvas::layout(&r.host.theme, bounds).ok_or("chart hidden")?;
    let day = |i: f32| {
        Point::new(
            bounds.x + plot.x + plot.width * i / 6.,
            bounds.y + plot.center().y,
        )
    };
    r.hold(12)?;
    r.click(day(3.))?;
    r.hold(10)?;
    r.glide(day(0.), 12)?;
    r.drag(day(6.), 42)?;
    r.hold(10)?;
    r.leave()?;
    for key in [
        Key::Home,
        Key::ArrowRight,
        Key::ArrowRight,
        Key::End,
        Key::ArrowLeft,
    ] {
        r.key(key)?;
    }
    r.finish()
}

#[test]
#[ignore]
fn record_rich_text() -> Result {
    let mut r = Recording::new("rich-text", rich_text::Guide::new(), 640, 344)?;
    let spans = &r.host.layout().children[0].children;
    let start = spans[0].bounds;
    let code = spans[2].bounds;
    r.hold(12)?;
    r.glide(Point::new(start.x, start.center().y), 12)?;
    r.drag(Point::new(code.right(), code.center().y), 32)?;
    r.hold(12)?;
    // Locate the first link by its actual cursor response, independent of font metrics.
    let link = spans
        .iter()
        .map(|span| span.bounds.center())
        .find(|&pos| r.host.dispatch(&Event::PointerMove(pos)).cursor == Some(CursorIcon::Pointer))
        .ok_or("no visible link")?;
    r.glide(link, 12)?;
    r.hold(8)?;
    r.drag(link, 0)?;
    r.hold(12)?;
    r.leave()?;
    r.key(Key::Tab)?;
    assert!(r.host.context().is_focus_visible(r.host.widget.id()));
    r.key(Key::Enter)?;
    r.hold(8)?;
    r.key(Key::Escape)?;
    r.finish()
}

#[test]
#[ignore]
fn record_native_input() -> Result {
    let mut r = Recording::new("native-input", native_input::Monitor::new(), 496, 312)?;
    r.hold(12)?;
    r.key(Key::Tab)?;
    for (ch, text) in [('o', "ø"), ('-', "—")] {
        let key = Key::Character(ch);
        let modifiers = Modifiers {
            alt: true,
            shift: ch == '-',
            ..Default::default()
        };
        r.host.dispatch(&Event::KeyDown {
            keypad: false,
            key,
            modifiers,
        });
        r.host.dispatch(&Event::TextInput(text.into()));
        r.hold(4)?;
        r.host.dispatch(&Event::KeyUp { key, modifiers });
        r.host.dispatch(&Event::TextInput(" ".into()));
        r.hold(8)?;
    }
    r.host.dispatch(&Event::Ime(ImeEvent::Start));
    for text in ["に", "日本"] {
        r.host.dispatch(&Event::Ime(ImeEvent::Preedit {
            text: text.into(),
            selection: None,
            replacement: None,
        }));
        r.hold(14)?;
    }
    r.host.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "日本".into(),
        replacement: None,
    }));
    r.host.dispatch(&Event::Ime(ImeEvent::End));
    r.hold(14)?;
    r.key(Key::ArrowLeft)?;
    r.key(Key::End)?;
    let select = Key::Character('a');
    let modifiers = Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    r.host.dispatch(&Event::KeyDown {
        keypad: false,
        key: select,
        modifiers,
    });
    r.host.dispatch(&Event::KeyUp {
        key: select,
        modifiers,
    });
    r.hold(8)?;
    r.key(Key::Backspace)?;
    r.host.dispatch(&Event::FocusLost);
    r.hold(8)?;
    r.finish()
}

#[test]
#[ignore]
fn record_markdown() -> Result {
    let doc = MarkdownView::new(markdown::REVIEW).with_clipboard(MemoryClipboard::new());
    let mut r = Recording::new("markdown", doc, 680, 614)?;
    let root = r.host.layout();
    let copy = root.children[0].children[0].bounds;
    let tasks: Vec<_> = root
        .children
        .iter()
        .filter(|n| n.label == "Task")
        .map(|n| n.bounds.center())
        .collect();
    let travel = (tasks[2].y - root.bounds.bottom() + r.host.theme.spacing.s8).ceil();
    r.hold(12)?;
    r.click(Point::new(
        copy.right() - r.host.theme.spacing.s2,
        copy.center().y,
    ))?;
    assert!(r.host.is_tick_armed());
    r.hold(14)?;
    r.glide(
        Point::new(copy.x, root.bounds.bottom() - r.host.theme.spacing.s4),
        10,
    )?;
    for down in [true, false] {
        let start = r.host.widget.scroll_offset();
        for i in 1..=15 {
            let t = ease(i, 15);
            let next = if down { travel * t } else { start * (1. - t) };
            r.host.dispatch(&Event::Scroll {
                pos: r.pointer.ok_or("missing pointer")?,
                delta_y: next.round() - r.host.widget.scroll_offset(),
                delta_x: 0.,
                modifiers: Modifiers::default(),
            });
            r.hold(1)?;
        }
        if down {
            r.hold(8)?;
            for index in [1, 2] {
                let mut task = tasks[index];
                task.y -= r.host.widget.scroll_offset();
                r.click(task)?;
                assert_eq!(r.host.widget.take_toggled_task(), Some((index, true)));
                r.hold(9)?;
            }
            r.glide(root.bounds.center(), 12)?;
        }
    }
    assert_eq!(r.host.widget.scroll_offset(), 0.);
    r.leave()?;
    r.finish()
}

#[test]
#[ignore]
fn record_terminal() -> Result {
    let mut r = Recording::new("terminal", Terminal::new(), 680, 410)?;
    let (prompt, transcript) = terminal::SESSION
        .split_once("cargo")
        .ok_or("missing command")?;
    r.host.focused = Some(r.host.widget.id());
    r.host.widget.feed_bytes(prompt.as_bytes());
    r.hold(12)?;
    for byte in b"cargo test --lib" {
        r.host.widget.feed_bytes(&[*byte]);
        r.hold(2)?;
    }
    let (_, output) = transcript.split_once("\r\n").ok_or("missing output")?;
    r.host.widget.feed_bytes(b"\r\n");
    for line in output
        .split_inclusive('\n')
        .take_while(|line| !line.contains("atlas build"))
    {
        r.host.widget.feed_bytes(line.as_bytes());
        r.hold(if line.trim().is_empty() { 1 } else { 5 })?;
    }
    r.hold(8)?;
    r.host
        .widget
        .feed_bytes(b"\x1b[38;2;109;186;244m  +-----------------------------------+\r\n");
    for n in 0..=24 {
        let progress = format!(
            "\r  |  Build  [{:<16}]  {:>3}%  |",
            "=".repeat(n * 16 / 24),
            n * 100 / 24
        );
        r.host.widget.feed_bytes(progress.as_bytes());
        r.hold(1)?;
    }
    r.host
        .widget
        .feed_bytes(b"\r\n  +-----------------------------------+\x1b[0m\r\n");
    let ready = output
        .lines()
        .find(|line| line.contains("Ready"))
        .ok_or("missing status")?;
    r.host
        .widget
        .feed_bytes(format!("{ready}\r\n\r\n{prompt}").as_bytes());
    r.hold(14)?;
    r.glide(r.host.widget.cell_rect(0, 7).center(), 14)?;
    r.drag(r.host.widget.cell_rect(36, 7).center(), 20)?;
    assert!(
        r.host
            .widget
            .selected_text()
            .contains("compose_frame    ... ok")
    );
    r.hold(14)?;
    r.click(r.host.widget.cell_rect(37, 9).center())?;
    assert!(r.host.widget.selected_text().is_empty());
    r.leave()?;
    r.host.widget.feed_bytes(b"\x1b[2J\x1b[H");
    r.host.widget.feed_bytes(prompt.as_bytes());
    r.host.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers::default(),
    });
    r.hold(1)?;
    r.finish()
}

#[test]
#[ignore]
fn record_scene() -> Result {
    let (w, h) = (920, 608);
    let mut r = Recording::new("scene", scene::SceneGalleryWidget::new(), w, h)?;
    let mut renderer = CpuRenderer::new();
    let mut surface = CpuSurface::new(w, h, 2.);
    let size = r.host.viewport().size();
    let dark = scene::build_gallery_scene(&r.host.theme, size);
    let light = scene::build_gallery_scene(&Theme::default_light(), size);
    renderer.render(&mut surface, &dark, &Damage::Full)?;
    let tile = renderer.tile_size();
    let cols = surface.pixmap.width.div_ceil(tile);
    let rows = surface.pixmap.height.div_ceil(tile);
    let step = tile as f32 / surface.pixmap.scale_factor;
    // Reveal the opposite theme one diagonal of real damage tiles at a time.
    for (scene, reverse) in [(&light, false), (&dark, true)] {
        for _ in 0..12 {
            r.tick();
            r.save(&surface.pixmap)?;
        }
        let diagonals = cols + rows - 1;
        for i in 0..diagonals {
            let d = if reverse { diagonals - 1 - i } else { i };
            let regions = (0..rows)
                .filter(|&y| y <= d && d - y < cols)
                .map(|y| Rect::new((d - y) as f32 * step, y as f32 * step, step, step))
                .collect();
            r.tick();
            let stats = renderer.render(&mut surface, scene, &Damage::Regions(regions))?;
            assert!((1..stats.total_tiles).contains(&stats.dirty_tiles));
            r.save(&surface.pixmap)?;
        }
        renderer.render(&mut surface, scene, &Damage::Full)?;
        assert!(surface.pixmap.data == r.previous, "incomplete tiled reveal");
    }
    r.finish()
}

#[test]
#[ignore]
fn record_image() -> Result {
    let mut r = Recording::new("image", image::Gallery::new()?, 960, 600)?;
    let s = r.host.theme.spacing;
    r.hold(12)?;
    // A vertical resize shows how all five fits respond to the same constraint.
    for shrink in [true, false] {
        for i in 1..=12 {
            let t = ease(i, 12);
            let inset = s.s6 + (s.s6 * 2. * if shrink { t } else { 1. - t }).round();
            r.host.padding.top = inset;
            r.host.padding.bottom = inset;
            r.hold(1)?;
        }
        r.hold(8)?;
        // Sweep between two real gallery renders at the same viewport size.
        let mut frame = r.host.render();
        r.host.theme = if shrink {
            Theme::default_light()
        } else {
            Theme::default_dark()
        };
        let next = r.host.render();
        let row = frame.width as usize * 4;
        for i in 1..=20 {
            r.tick();
            let end = (ease(i, 20) * frame.width as f32).round() as usize * 4;
            for (dst, src) in frame
                .data
                .chunks_exact_mut(row)
                .zip(next.data.chunks_exact(row))
            {
                dst[..end].copy_from_slice(&src[..end]);
            }
            r.save(&frame)?;
        }
        r.hold(8)?;
    }
    r.finish()
}
