//! Widgets for working with models: comparing answers, token probabilities, prompt templates,
//! memory, picture generation, evaluations, handoffs, screen steps, sources, spend and tools.
//!
//! Run live, all of them or one:
//!   cargo run --release --example ai_workbench
//!   cargo run --release --example ai_workbench -- --widget handoff-graph
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example ai_workbench -- --snapshot .private/evidence/ai-workbench-dark.png
//!   cargo run --example ai_workbench -- --widget token-view --compact --light \
//!       --snapshot .private/evidence/token-view-phone-light.png
//!
//! `--at 1200` advances the clock by that many milliseconds first, `--width 480` sets the width.

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{AccessAction, prelude::*};
use std::env;

#[path = "gallery/agents.rs"]
mod agents;
#[path = "gallery/workbench.rs"]
mod workbench;

fn sample(name: &str) -> Option<Box<dyn Widget>> {
    Some(match name {
        "response-compare-writing" => Box::new(workbench::compare_writing()),
        "response-compare-four" => Box::new(workbench::compare_four()),
        "image-generation-drawing" => Box::new(workbench::image_drawing()),
        "computer-steps-playing" => {
            let mut live = workbench::steps();
            live.widget.play();
            Box::new(live)
        }
        "memory-list-forgetting" => {
            let mut list = workbench::memory();
            list.forget("food");
            Box::new(list)
        }
        "handoff-graph-selected" => {
            let mut live = workbench::handoffs();
            live.widget.select("review");
            Box::new(live)
        }
        "computer-steps-live" => Box::new(workbench::steps_live()),
        _ => workbench::SAMPLES
            .iter()
            .chain(&agents::SAMPLES)
            .find(|s| s.0 == name)?
            .1(),
    })
}

/// A sample whose type is only known when the program runs.
pub struct Sample(Box<dyn Widget>);

impl Widget for Sample {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.0.wants_tick()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.0.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.0.handle_accessibility_action(id, action, ctx)
    }
}

/// The chosen sample, or all of them below each other.
pub fn build(name: Option<&str>, theme: &Theme) -> Option<Column> {
    let fill = || Sizing::new(Length::Fill, Length::Shrink);
    let mut column = Column::new().with_gap(theme.spacing.s6);
    match name {
        Some(name) => column = column.push_sized(Sample(sample(name)?), fill()),
        None => {
            for (_, make) in workbench::SAMPLES.into_iter().chain(agents::SAMPLES) {
                column = column.push_sized(Sample(make()), fill());
            }
        }
    }
    Some(column)
}

/// Renders the chosen widget or opens a window with it.
pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let (mut snapshot, mut name, mut theme) = (None, None, Theme::default_dark());
    let (mut compact, mut width, mut at) = (false, None, 0.);
    let mut matrix = false;
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--snapshot" => snapshot = Some(value()?),
            "--widget" => name = Some(value()?),
            "--at" => at = value()?.parse::<f32>()?,
            "--width" => width = Some(value()?.parse::<u32>()?),
            "--matrix" => matrix = true,
            "--light" => theme = Theme::default_light(),
            "--compact" => compact = true,
            "--reduced" => theme.motion.reduced = true,
            _ => return Err(format!("Unknown argument {arg}").into()),
        }
    }
    if matrix {
        let base = snapshot.ok_or("--matrix needs a snapshot prefix")?;
        let names = name
            .as_deref()
            .ok_or("--matrix needs --widget name[,name]")?;
        for sample in names.split(',') {
            for (mode, mut variant) in [
                ("dark", Theme::default_dark()),
                ("light", Theme::default_light()),
            ] {
                variant.motion.reduced = theme.motion.reduced;
                for (width, compact) in [(720, false), (320, true)] {
                    let app = build(Some(sample), &variant).ok_or("Unknown widget name")?;
                    save(
                        app,
                        variant.clone(),
                        width,
                        compact,
                        at,
                        format!("{base}-{sample}-{mode}-{width}.png"),
                    )?;
                }
            }
        }
        return Ok(());
    }
    let app = build(name.as_deref(), &theme).ok_or("Unknown widget name")?;
    let width = width.unwrap_or(if compact { 390 } else { 800 });
    let Some(path) = snapshot else {
        let window = WindowConfig::desktop("AI workbench", width, 760, theme);
        run_window(window, Scrollable::new(app))?;
        return Ok(());
    };
    save(app, theme, width, compact, at, path)
}
fn save(
    app: Column,
    theme: Theme,
    width: u32,
    compact: bool,
    mut at: f32,
    path: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let pad = if compact {
        theme.spacing.s3
    } else {
        theme.spacing.s6
    };
    let mut host =
        HeadlessHost::new(app, theme, width, 400, 2., compact).with_padding(Insets::all(pad));
    host.layout();
    while at > 0. && host.step_tick(at.min(16.)).is_some() {
        at -= 16.;
    }
    // As tall as the content, so that nothing is cut off.
    let room = Size::new(width as f32 - pad * 2., f32::INFINITY);
    let height = host
        .widget
        .measure(Constraints::loose(room), &host.context())
        .height;
    host.height = (height + pad * 2.).ceil() as u32;
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    host.render_to_png(&path)?;
    println!("Saved {path}");
    Ok(())
}
