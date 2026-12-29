//! What the examples with many samples share: a list of names, a window and audited pictures.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{AccessAction, prelude::*};
use std::{env, time::Instant};

/// Samples by name.
#[allow(dead_code)]
pub type Samples = [(&'static str, fn() -> Box<dyn Widget>)];

/// A sample whose type is only known when the program runs.
pub struct Sample(pub Box<dyn Widget>);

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
    fn tick_interval_ms(&self) -> Option<f32> {
        self.0.tick_interval_ms()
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

/// Opens a window with the samples, or one of them, or renders a picture:
/// `--widget NAME`, `--snapshot FILE`, `--light`, `--compact`, `--reduced`, `--round` for the roundest corners, `--width N`,
/// `--at MS`.
#[allow(dead_code)]
pub fn run(title: &str, samples: &Samples) -> Result<(), Box<dyn std::error::Error>> {
    run_wide(title, samples, 560)
}

/// [`run`] with another width for a desktop.
pub fn run_wide<F: Fn() -> Box<dyn Widget>>(
    title: &str,
    samples: &[(&'static str, F)],
    desktop: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let (mut snapshot, mut name, mut theme) = (None, None, Theme::default_dark());
    let (mut compact, mut width, mut at) = (false, None, 0.);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--snapshot" => snapshot = Some(value()?),
            "--widget" => name = Some(value()?),
            "--at" => at = value()?.parse::<f32>()?,
            "--width" => width = Some(value()?.parse::<u32>()?),
            "--light" => theme = Theme::default_light(),
            "--compact" => compact = true,
            "--reduced" => theme.motion.reduced = true,
            "--round" => theme.radii = Radii::from_factor(2.),
            _ => return Err(format!("Unknown argument {arg}").into()),
        }
    }
    let fill = || Sizing::new(Length::Fill, Length::Shrink);
    let mut app = Column::new().with_gap(theme.spacing.s8);
    let mut found = false;
    for (id, make) in samples {
        if name.as_deref().is_none_or(|n| n == *id) {
            app = app.push_sized(Sample(make()), fill());
            found = true;
        }
    }
    if !found {
        let names: Vec<_> = samples.iter().map(|s| s.0).collect();
        return Err(format!("Unknown widget name. There are {}", names.join(", ")).into());
    }
    let width = width.unwrap_or(if compact { 390 } else { desktop });
    let Some(path) = snapshot else {
        let window = WindowConfig::desktop(title, width, 760, theme);
        run_window(window, Scrollable::new(app))?;
        return Ok(());
    };
    let pad = if compact {
        theme.spacing.s3
    } else {
        theme.spacing.s6
    };
    // As tall as the content, so that nothing is cut off.
    let mut host =
        HeadlessHost::new(app, theme, width, 400, 2., compact).with_padding(Insets::all(pad));
    let room = Size::new(width as f32 - pad * 2., f32::INFINITY);
    let height = host
        .widget
        .measure(Constraints::loose(room), &host.context())
        .height;
    host.height = (height + pad * 2.).ceil() as u32;
    host.layout();
    while at > 0. && host.step_tick(at.min(16.)).is_some() {
        at -= 16.;
    }
    let findings = host.audit();
    if !findings.is_empty() {
        return Err(format!("{findings:#?}").into());
    }
    host.render_to_png(&path)?;
    println!("{path}");
    Ok(())
}

/// Prints the middle and the slowest of 200 frames of `widget`: the step in time, the recording
/// a graphics card draws from, and the painting by the software renderer. `feed` gets the time in
/// milliseconds before each frame.
#[allow(dead_code)]
pub fn time<W: Widget>(name: &str, widget: W, w: u32, h: u32, feed: fn(&mut W, f32)) {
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
        // Making the picture of an orb happens here, once a frame.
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
