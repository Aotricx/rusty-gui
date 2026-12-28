//! Pictures for the site: every gallery section, and single widgets for the guides.
use crate::gallery::{
    self, characters, charts, craft, fields, figures, glance, guides, parts, scenes, voice,
    workbench,
};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{
    Canvas, Celebration, CommandDial, Companion, CompanionPeek, CompanionState, Constraints,
    CornerRadii, Event, EventResponse, Image, Insets, LayoutNode, MoodMeter, MoodReason, MoodScale,
    Orb, OrbSize, OrbState, OrbStyle, Point, Rect, SecureInput, Size, Species, Theme, ThemeMode,
    UiContext, Widget, WidgetId, WidgetRole,
};
use std::fs;
use std::path::Path;

const MODES: [(ThemeMode, &str); 2] = [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")];
/// Width of a widget's picture beside text, and on a phone.
const WIDTHS: [(u32, &str); 2] = [(720, ""), (390, "-compact")];
/// Long enough for every entrance and blend, short enough to catch what keeps moving.
const PAUSE_MS: f32 = 600.;

type Make = fn() -> Box<dyn Widget>;

/// Several widgets in columns, for comparing states and kinds.
struct Sheet {
    id: WidgetId,
    cells: Vec<Box<dyn Widget>>,
    /// Least width of a column.
    least: f32,
}
impl Sheet {
    fn boxed(least: f32, cells: Vec<Box<dyn Widget>>) -> Box<dyn Widget> {
        Box::new(Self {
            id: WidgetId::next(),
            cells,
            least,
        })
    }
    /// As many columns as fit and leave no gap in the last row, and the size of a cell.
    fn grid(&self, width: f32, ctx: &UiContext<'_>) -> (usize, Size) {
        let gap = ctx.theme.spacing.s6;
        let n = self.cells.len().max(1);
        let most = (((width + gap) / (self.least + gap)) as usize).clamp(1, n);
        let columns = (1..=most).rev().find(|c| n % c == 0).unwrap_or(1);
        let cell = (width + gap) / columns as f32 - gap;
        let room = Constraints::loose(Size::new(cell, f32::INFINITY));
        let heights = self.cells.iter().map(|w| w.measure(room, ctx).height);
        (columns, Size::new(cell, heights.fold(0., f32::max)))
    }
}
impl Widget for Sheet {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (columns, cell) = self.grid(c.max_width, ctx);
        let rows = self.cells.len().div_ceil(columns) as f32;
        let gap = ctx.theme.spacing.s6;
        c.constrain(Size::new(c.max_width, rows * (cell.height + gap) - gap))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (columns, cell) = self.grid(r.width, ctx);
        let gap = ctx.theme.spacing.s6;
        let nodes = self.cells.iter_mut().enumerate().map(|(i, w)| {
            let x = r.x + (i % columns) as f32 * (cell.width + gap);
            let y = r.y + (i / columns) as f32 * (cell.height + gap);
            let room = Constraints::loose(Size::new(cell.width, f32::INFINITY));
            let own = w.measure(room, ctx).height;
            // Different ones side by side share a middle line.
            let y = (y + (cell.height - own) * 0.5).floor();
            w.layout(Rect::new(x, y, cell.width, own), ctx)
        });
        let nodes = nodes.collect();
        LayoutNode::new(self.id, "Samples", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for w in &self.cells {
            w.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.cells.iter_mut().fold(EventResponse::IGNORED, |r, w| {
            r.merge(w.handle_event(e, ctx))
        })
    }
}

/// Lets the host hold any sample.
struct Any(Box<dyn Widget>);
impl Widget for Any {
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
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
}

fn states() -> Box<dyn Widget> {
    let who = |state| -> Box<dyn Widget> {
        let who = Companion::new("Juniper").with_species(Species::Sprout);
        Box::new(who.with_state(state))
    };
    Sheet::boxed(104., CompanionState::ALL.map(who).into())
}

fn species() -> Box<dyn Widget> {
    let names = ["Juniper", "Marlow", "Wisp", "Hazel", "Wren", "Flint"];
    let who = |(species, name): (Species, &str)| -> Box<dyn Widget> {
        let mut who = Companion::new(name).with_species(species);
        who.set_status(Some(species.label()));
        Box::new(who)
    };
    let all = Species::ALL.into_iter().zip(names);
    Sheet::boxed(104., all.map(who).collect())
}

fn peeks() -> Box<dyn Widget> {
    let secret = CompanionPeek::new(
        "Wren",
        SecureInput::new("Password").with_placeholder("Password"),
    )
    .with_eyes_covered(true);
    Sheet::boxed(
        280.,
        vec![Box::new(characters::field().top), Box::new(secret)],
    )
}

fn celebrations() -> Box<dyn Widget> {
    let plain = Celebration::new("Release is out")
        .with_detail("All 214 checks passed")
        .with_action("Open the notes")
        .settled();
    Sheet::boxed(
        280.,
        vec![Box::new(characters::celebration().top), Box::new(plain)],
    )
}

fn moods() -> Box<dyn Widget> {
    let load = MoodMeter::new(MoodScale::Load, 0.85).with_reasons([
        MoodReason::up("Seven open tasks"),
        MoodReason::up("Two reviews are waiting"),
    ]);
    let sure = characters::mood().top;
    Sheet::boxed(
        280.,
        vec![
            Box::new(sure.with_open(true)),
            Box::new(load.with_open(true)),
        ],
    )
}

/// An orb that hears a loud moment.
fn orb(state: OrbState, style: OrbStyle, size: OrbSize) -> Orb {
    let mut orb = Orb::new()
        .with_state(state)
        .with_style(style)
        .with_size(size);
    orb.set_bands(&voice::loud());
    orb.set_level(0.8);
    orb
}
fn orb_states() -> Box<dyn Widget> {
    let one = |state| -> Box<dyn Widget> { Box::new(orb(state, OrbStyle::Silk, OrbSize::Md)) };
    Sheet::boxed(140., OrbState::ALL.map(one).into())
}
fn orb_styles() -> Box<dyn Widget> {
    let one = |style: OrbStyle| -> Box<dyn Widget> {
        let orb = orb(OrbState::Speaking, style, OrbSize::Lg).with_caption(false);
        Box::new(orb)
    };
    Sheet::boxed(160., OrbStyle::ALL.map(one).into())
}
fn waveforms() -> Box<dyn Widget> {
    let all: [Box<dyn Widget>; 4] = [
        Box::new(voice::bars()),
        Box::new(voice::mirrored()),
        Box::new(voice::line()),
        Box::new(voice::circular()),
    ];
    Sheet::boxed(280., all.into())
}

/// A photo with a place for the circle of commands.
struct Photo {
    image: Image,
    bounds: Rect,
}
impl Widget for Photo {
    fn id(&self) -> WidgetId {
        self.image.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, 320.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.image.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.image.paint(c, ctx);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
fn dial() -> Box<dyn Widget> {
    let Some(scene) = guides::scene(true) else {
        return fields::dates();
    };
    let image = Image::new(scene)
        .with_fit(rusty_gui::ContentFit::Cover)
        .with_radii(CornerRadii::all(16.))
        .with_alt("Hills at sunset");
    let photo = Photo {
        image,
        bounds: Rect::ZERO,
    };
    let mut dial = CommandDial::new(photo, fields::commands());
    dial.open_at(Point::new(360., 180.));
    Box::new(dial)
}
fn tour() -> Box<dyn Widget> {
    let mut tour = guides::tour();
    tour.parts.window.start();
    Box::new(tour)
}

/// Every widget picture by name. Most samples are the ones the gallery runs.
pub(crate) fn widgets() -> Vec<(&'static str, Make)> {
    let mut all: Vec<(&'static str, Make)> = vec![
        ("companion-states", states),
        ("companion-species", species),
        ("companion-bubble", || {
            Box::new(characters::conversation().top)
        }),
        ("companion-crew", || Box::new(characters::crew().top)),
        ("companion-peek", peeks),
        ("reactions", || Box::new(characters::reactions())),
        ("celebration", celebrations),
        ("mood-meter", moods),
        ("orb-states", orb_states),
        ("orb-styles", orb_styles),
        ("waveforms", waveforms),
        ("command-dial", dial),
        ("guided-tour", tour),
    ];
    all.extend(workbench::SAMPLES);
    all.extend(gallery::agents::SAMPLES);
    all.extend(gallery::studio::SAMPLES);
    // The guides show these another way.
    let other = |name: &str| {
        name == "orb" || name.starts_with("waveform-") || all.iter().any(|known| known.0 == name)
    };
    let more = [
        &voice::SAMPLES[..],
        &figures::SAMPLES,
        charts::SAMPLES,
        &fields::SAMPLES,
        &guides::SAMPLES,
        &parts::SAMPLES[..parts::MAIN],
        &craft::SAMPLES[..craft::SHOTS],
        scenes::WIDGETS,
    ];
    let more: Vec<_> = (more.concat().into_iter())
        .filter(|sample| !other(sample.0))
        .collect();
    all.extend(more);
    all
}

fn save<W: Widget>(host: &mut HeadlessHost<W>, path: &Path) -> Result<(), String> {
    host.render_to_png(path)
        .map(|_| ())
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// Renders everything in both appearances, at desktop and compact widths.
pub fn render(out: &Path) -> Result<(), String> {
    let folder = out.join("assets/shots");
    fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let shelves = glance::SHELVES.map(|(id, ..)| format!("glance-{id}"));
    let sections = gallery::SECTIONS.map(|(id, ..)| id);
    for section in sections
        .into_iter()
        .chain(shelves.iter().map(String::as_str))
    {
        for (mode, name) in MODES {
            // A phone of 390 less the margins of the page.
            for (width, suffix) in [(1200, ""), (356, "-compact")] {
                let inline = section == "scenes" || section.starts_with("glance");
                let kind = match suffix {
                    "" if inline => "inline/",
                    "" => "",
                    _ => "fit/",
                };
                let route = format!("{kind}{section}");
                let app = gallery::GalleryApp::new(&route, mode);
                let theme = app.active_theme.clone();
                let mut host = HeadlessHost::new(app, theme, width, 840, 2., !suffix.is_empty())
                    .with_padding(Insets::all(0.));
                gallery::settle(&mut host);
                if !suffix.is_empty() {
                    // As high as the demo makes itself there.
                    let room = Constraints::loose(Size::new(width as f32, f32::INFINITY));
                    host.height = host.widget.measure(room, &host.context()).height as u32;
                    gallery::settle(&mut host);
                }
                save(
                    &mut host,
                    &folder.join(format!("gallery-{section}-{name}{suffix}.png")),
                )?;
            }
        }
        println!("docs: rendered {section}");
    }
    type Picture = (&'static str, u32, Box<dyn Fn() -> Box<dyn Widget>>);
    let mut all: Vec<Picture> = vec![];
    for (widget, make) in widgets() {
        all.push((widget, WIDTHS[0].0, Box::new(make)));
    }
    // Three sizes stand side by side.
    for (subject, make) in glance::samples() {
        all.push((subject, 760, Box::new(move || glance::Board::of(make))));
    }
    for (widget, desktop, make) in all {
        for (mode, name) in MODES {
            for (width, suffix) in [(desktop, WIDTHS[0].1), WIDTHS[1]] {
                let theme = match mode {
                    ThemeMode::Dark => Theme::default_dark(),
                    ThemeMode::Light => Theme::default_light(),
                };
                let mut host =
                    HeadlessHost::new(Any(make()), theme, width, 200, 2., !suffix.is_empty());
                let edge = if suffix.is_empty() { 24. } else { 16. };
                let room = width as f32 - 2. * edge;
                let size = host.widget.measure(
                    Constraints::loose(Size::new(room, f32::INFINITY)),
                    &host.context(),
                );
                // A widget that needs less stands in the middle.
                let side = (edge + (room - size.width) * 0.5).floor().max(edge);
                host.padding = Insets {
                    top: edge,
                    right: side,
                    bottom: edge,
                    left: side,
                };
                host.height = (size.height + 2. * edge).ceil() as u32;
                let mut left = PAUSE_MS;
                while left > 0. {
                    host.dispatch(&Event::Tick { dt_ms: 20. });
                    left -= 20.;
                }
                let findings = host.audit();
                if !findings.is_empty() {
                    return Err(format!("{widget}, {name}{suffix}: {findings:?}"));
                }
                save(
                    &mut host,
                    &folder.join(format!("widget-{widget}-{name}{suffix}.png")),
                )?;
            }
        }
        println!("docs: rendered {widget}");
    }
    Ok(())
}
