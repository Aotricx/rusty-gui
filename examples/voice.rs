//! The orb in every state and look, live and recorded waveforms, a record button and captions.
//!
//! Run live, all of them or one:
//!   cargo run --release --example voice
//!   cargo run --release --example voice -- --widget orb
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example voice -- --snapshot .private/evidence/voice-dark.png
//!   cargo run --example voice -- --widget sound-track --compact --light \
//!       --snapshot .private/evidence/sound-track-phone-light.png
//!
//! `--orb-sheet FILE` renders the orb as a sheet of frames: a row for every state, or with
//! `--changes` a row for every change of state. `--style NAME` and `--size PIXELS` choose the orb.
//! `--measure` prints how long a frame of each animated widget takes to paint.

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{Waveform, WaveformStyle, prelude::*};
use std::{env, time::Instant};

#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/sound.rs"]
mod sound;
#[path = "gallery/stage.rs"]
mod stage;
#[path = "gallery/voice.rs"]
mod voice;

type Fault = Box<dyn std::error::Error>;

fn value(name: &str) -> Option<String> {
    let mut args = env::args().skip_while(|a| a != name);
    args.next();
    args.next()
}
fn has(name: &str) -> bool {
    env::args().any(|a| a == name)
}
fn style() -> Result<OrbStyle, Fault> {
    let Some(name) = value("--style") else {
        return Ok(OrbStyle::Silk);
    };
    let found = OrbStyle::ALL
        .into_iter()
        .find(|s| s.label().eq_ignore_ascii_case(&name));
    found.ok_or_else(|| format!("Unknown style {name}").into())
}

/// Several orbs in rows, each at its own moment.
struct Frames {
    id: WidgetId,
    side: f32,
    columns: usize,
    orbs: Vec<Orb>,
}
impl Widget for Frames {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        for (i, orb) in self.orbs.iter_mut().enumerate() {
            let (row, column) = (i / self.columns, i % self.columns);
            let high = self.side + 28.;
            let (x, y) = (r.x + column as f32 * self.side, r.y + row as f32 * high);
            orb.layout(Rect::new(x, y, self.side, high), ctx);
        }
        LayoutNode::new(self.id, "Frames", WidgetRole::Container, r)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for orb in &self.orbs {
            orb.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

fn orb_sheet(path: &str) -> Result<(), Fault> {
    let mut theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    theme.motion.reduced = has("--reduced");
    let side = value("--size").map_or(Ok(132.), |v| v.parse::<f32>())?;
    let style = style()?;
    let states = OrbState::ALL;
    let changes = has("--changes");
    let columns = 8;
    let mut orbs = Vec::new();
    for (row, state) in states.into_iter().enumerate() {
        for column in 0..columns {
            let orb = Orb::new().with_style(style).with_size(OrbSize::Fill);
            let first = if changes {
                states[(row + 7) % 8]
            } else {
                state
            };
            let mut host =
                HeadlessHost::new(orb.with_state(first), theme.clone(), 240, 268, 1., false);
            let mut ms = 0.;
            let mut run = |host: &mut HeadlessHost<Orb>, long: f32| {
                let end = ms + long;
                while ms < end {
                    host.widget.set_level(sound::speech(ms));
                    host.widget.set_bands(&sound::vowels(ms));
                    host.dispatch(&Event::Tick { dt_ms: 16. });
                    ms += 16.;
                }
            };
            host.layout();
            run(&mut host, 1400.);
            if changes {
                host.widget.set_state(state);
                run(&mut host, column as f32 * 75.);
            } else {
                run(&mut host, column as f32 * 190.);
            }
            orbs.push(host.widget);
        }
    }
    let rows = states.len();
    let frames = Frames {
        id: WidgetId::next(),
        side,
        columns,
        orbs,
    };
    let (w, h) = (side * columns as f32, (side + 28.) * rows as f32);
    let mut host = HeadlessHost::new(frames, theme, w as u32, h as u32, 2., false)
        .with_padding(Insets::all(0.));
    host.render_to_png(path)?;
    println!("{path}");
    Ok(())
}

/// The middle and the slowest of 200 frames, painted as a window without a GPU paints them, and
/// recorded as one with a GPU does.
fn measure() {
    fn time<W: Widget>(name: &str, widget: W, w: u32, h: u32, feed: fn(&mut W, f32)) {
        let mut host = HeadlessHost::new(widget, Theme::default_dark(), w, h, 2., false)
            .with_padding(Insets::all(0.));
        let mut canvas = Pixmap::new(w, h, 2.);
        host.render();
        let mut spent = [Vec::new(), Vec::new(), Vec::new()];
        for i in 0..200 {
            feed(&mut host.widget, i as f32 * 16.);
            let from = Instant::now();
            host.dispatch(&Event::Tick { dt_ms: 16. });
            spent[0].push(from.elapsed());
            host.layout();
            let from = Instant::now();
            // Making the picture happens here, once a frame.
            host.record_scene();
            spent[1].push(from.elapsed());
            let from = Instant::now();
            let ctx = host.context();
            host.widget.paint(&mut canvas.canvas(), &ctx);
            spent[2].push(from.elapsed());
        }
        let mut line = format!("{name:<26}");
        for (what, all) in ["tick", "record", "raster"].iter().zip(&mut spent) {
            all.sort();
            let ms = |i: usize| all[i].as_secs_f64() * 1000.;
            line += &format!("  {what} {:.3} ms (slowest {:.3})", ms(100), ms(199));
        }
        println!("{line}");
    }
    let feed = |orb: &mut Orb, ms: f32| {
        orb.set_level(sound::speech(ms));
        orb.set_bands(&sound::vowels(ms));
    };
    for style in OrbStyle::ALL {
        for state in [OrbState::Speaking, OrbState::Listening, OrbState::Thinking] {
            let orb = Orb::new().with_style(style).with_caption(false);
            let orb = orb.with_size(OrbSize::Xl).with_state(state);
            let name = format!("orb 240 {} {}", style.label(), state.label());
            time(&name, orb, 240, 240, feed);
        }
    }
    let orb = Orb::new().with_size(OrbSize::Fill).with_caption(false);
    let orb = orb.with_state(OrbState::Speaking);
    time("orb 900 Silk Speaking", orb, 900, 900, feed);
    for style in WaveformStyle::ALL {
        let wave = Waveform::new().with_style(style);
        let (w, h) = if style == WaveformStyle::Circular {
            (240, 240)
        } else {
            (560, 64)
        };
        time(
            &format!("waveform {}", style.label()),
            wave,
            w,
            h,
            |w, ms| {
                w.set_level(sound::speech(ms));
            },
        );
    }
}

/// Renders the chosen widget or opens a window with it.
pub fn main() -> Result<(), Fault> {
    if let Some(path) = value("--orb-sheet") {
        return orb_sheet(&path);
    }
    if has("--measure") {
        measure();
        return Ok(());
    }
    sheet::run("Voice", &voice::SAMPLES)
}
