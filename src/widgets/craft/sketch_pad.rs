use super::*;
use crate::{
    color::Oklch,
    diagram::freehand::{Options, Sample, outline},
};
use std::collections::VecDeque;

/// What a [`SketchPad`] draws with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SketchBrush {
    /// Ink that gets wider the harder it is pressed.
    #[default]
    Pen,
    /// A thin line that lets the paper through.
    Pencil,
    /// A broad line one can see through.
    Marker,
    /// Takes away what the layer has.
    Eraser,
}
impl SketchBrush {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Pen, Self::Pencil, Self::Marker, Self::Eraser];
    fn size(self) -> f32 {
        match self {
            Self::Pen => 7.,
            Self::Pencil => 3.,
            Self::Marker => 28.,
            Self::Eraser => 36.,
        }
    }
    fn alpha(self) -> f32 {
        match self {
            Self::Pen | Self::Eraser => 1.,
            Self::Pencil => 0.72,
            Self::Marker => 0.42,
        }
    }
}
/// One line on a layer of a [`SketchPad`].
#[derive(Clone, Debug, PartialEq)]
pub struct SketchStroke {
    /// What it was drawn with.
    pub brush: SketchBrush,
    /// Its color.
    pub color: Color,
    /// How wide it is on the paper.
    pub size: f32,
    /// Where it goes on the paper, and how hard the pen pressed there from 0 to 1. `None` when
    /// nothing said so, and the speed of the hand decides.
    pub points: Vec<(Point, Option<f32>)>,
}
impl SketchStroke {
    /// The outline of the line on the paper.
    fn shape(&self) -> Vec<Point> {
        let even = matches!(self.brush, SketchBrush::Marker | SketchBrush::Eraser);
        let samples: Vec<Sample> = self
            .points
            .iter()
            .map(|(p, force)| Sample {
                point: (f64::from(p.x), f64::from(p.y)),
                pressure: if even {
                    Some(0.5)
                } else {
                    force.map(f64::from)
                },
            })
            .collect();
        let real = even || self.points.iter().any(|p| p.1.is_some());
        let options = Options {
            size: f64::from(self.size),
            thinning: if even {
                0.
            } else if self.brush == SketchBrush::Pencil {
                0.35
            } else {
                0.6
            },
            smoothing: 0.5,
            streamline: 0.42,
            simulate_pressure: !real,
            last: true,
        };
        let line = outline(&samples, &options);
        line.iter()
            .map(|p| Point::new(p.0 as f32, p.1 as f32))
            .collect()
    }
}

/// A sheet of a [`SketchPad`]. The first one lies at the bottom.
#[derive(Clone, Debug)]
pub struct SketchLayer {
    id: u32,
    name: String,
    hidden: bool,
    opacity: f32,
    strokes: Vec<Arc<SketchStroke>>,
}
impl PartialEq for SketchLayer {
    fn eq(&self, o: &Self) -> bool {
        let same = |(a, b): (&Arc<SketchStroke>, &Arc<SketchStroke>)| Arc::ptr_eq(a, b);
        (self.id, &self.name, self.hidden) == (o.id, &o.name, o.hidden)
            && self.opacity == o.opacity
            && self.strokes.len() == o.strokes.len()
            && self.strokes.iter().zip(&o.strokes).all(same)
    }
}
impl SketchLayer {
    /// A layer with these lines.
    #[must_use]
    pub fn new(name: impl Into<String>, strokes: impl IntoIterator<Item = SketchStroke>) -> Self {
        Self {
            id: 0,
            name: name.into(),
            hidden: false,
            opacity: 1.,
            strokes: strokes.into_iter().map(Arc::new).collect(),
        }
    }
    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The lines from the first to the last.
    pub fn strokes(&self) -> impl Iterator<Item = &SketchStroke> {
        self.strokes.iter().map(|s| &**s)
    }
    /// Whether it is hidden.
    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }
    /// How much of it shows, from 0 to 1.
    #[must_use]
    pub fn opacity(&self) -> f32 {
        self.opacity
    }
}

/// The words of a [`SketchPad`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SketchWords {
    /// The name of the paper.
    pub name: String,
    /// Pen, pencil, marker, eraser.
    pub brushes: [String; 4],
    /// Back, again, all of the paper, layers.
    pub tools: [String; 4],
    /// The slider for the width of the line.
    pub size: String,
    /// A color. `{}` is its number.
    pub color: String,
    /// The name of a new layer. `{}` is its number.
    pub layer: String,
    /// The button that shows a layer. `{}` is its name.
    pub show: String,
    /// New layer, remove layer, one up, one down, and the slider for how much shows.
    pub layers: [String; 5],
}
impl Default for SketchWords {
    fn default() -> Self {
        Self {
            name: "Drawing".into(),
            brushes: ["Pen", "Pencil", "Marker", "Eraser"].map(Into::into),
            tools: ["Undo", "Redo", "Show all", "Layers"].map(Into::into),
            size: "Width of the line".into(),
            color: "Color {}".into(),
            layer: "Layer {}".into(),
            show: "Show {}".into(),
            layers: [
                "New layer",
                "Remove layer",
                "Move layer up",
                "Move layer down",
                "How much of the layer shows",
            ]
            .map(Into::into),
        }
    }
}

/// The pixels of a layer as far as they are painted.
#[derive(Clone, Default)]
struct Print {
    done: Vec<Arc<SketchStroke>>,
    pixels: Vec<u8>,
    image: Option<Arc<ImageData>>,
    /// Earlier states, so that a step back does not paint everything again.
    marks: VecDeque<(usize, Vec<u8>)>,
}

const BRUSH: usize = 0;
const UNDO: usize = 5;
const REDO: usize = 6;
const FIT_ALL: usize = 7;
const LAYERS: usize = 8;
const SIZE: usize = 9;
const PAPER: usize = 10;
const NEW: usize = 11;
const GONE: usize = 12;
const UP: usize = 13;
const DOWN: usize = 14;
const SHOWS: usize = 15;
const COLOR: usize = 100;
const LAYER: usize = 1000;
const EYE: usize = 5000;

const PEN: Glyph = Glyph::Lines(
    "M4 20L5.2 15.4L15.8 4.8A2 2 0 0 1 18.6 4.8L19.2 5.4A2 2 0 0 1 19.2 8.2L8.6 18.8ZM13.8 6.8L17.2 10.2",
);
const PENCIL: Glyph = Glyph::Lines(
    "M12 21L8.5 14V4.5A1.5 1.5 0 0 1 10 3H14A1.5 1.5 0 0 1 15.5 4.5V14ZM8.5 14H15.5M10.8 18.6H13.2",
);
const MARKER: Glyph = Glyph::Lines("M9 13V5L15 3V13M7 13H17V17H7ZM9.5 17V21L14.5 19.5V17");
const RUBBER: Glyph = Glyph::Lines(
    "M8.5 19.5L3.8 14.8A1.8 1.8 0 0 1 3.8 12.2L12.2 3.8A1.8 1.8 0 0 1 14.8 3.8L20.2 9.2A1.8 1.8 0 0 1 20.2 11.8L12.5 19.5ZM8 8L16 16M8.5 19.5H20",
);
const SHEETS: Glyph = Glyph::Lines(
    "M12 3.5L21 8.5L12 13.5L3 8.5ZM3.5 12.5L12 17.2L20.5 12.5M3.5 16.3L12 21L20.5 16.3",
);

/// A sheet of paper to draw on with a finger, a mouse or a pen: ink that follows the pressure,
/// pencil, marker and eraser, layers, and a view one can move closer to.
///
/// A pen presses harder or softer in the browser, on a Mac, an iPad and Android. Elsewhere the
/// speed of the hand makes a line thin or wide, as with a finger. For the keyboard, arrows move
/// the pen over the paper, and Space puts it down or lifts it.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut pad = SketchPad::new(400., 300.);
/// pad.draw(SketchStroke {
///     brush: SketchBrush::Pen,
///     color: Color::BLACK,
///     size: 8.,
///     points: vec![(Point::new(20., 20.), None), (Point::new(200., 150.), None)],
/// });
/// assert_eq!(pad.layers()[0].strokes().count(), 1);
/// assert_eq!(pad.picture(2.).width(), 800);
/// assert!(pad.undo());
/// ```
pub struct SketchPad {
    id: WidgetId,
    paper: Size,
    ground: Color,
    layers: Vec<SketchLayer>,
    steps: Steps<Vec<SketchLayer>>,
    prints: std::collections::HashMap<u32, Print>,
    next: u32,
    active: usize,
    words: SketchWords,
    colors: Vec<Color>,
    brush: SketchBrush,
    color: Color,
    sizes: [f32; 4],
    high: f32,
    open: Option<bool>,
    zoom: f32,
    pan: (f32, f32),
    controls: Controls,
    tools: Tools,
    live: Option<SketchStroke>,
    /// The chosen layer without what the eraser takes right now.
    rubbed: Option<Arc<ImageData>>,
    /// The pen of the keyboard: where it is, and whether it is down.
    pen: Option<(Point, bool)>,
    /// Two fingers have the paper, so that one of them draws nothing.
    pinched: bool,
    opacity: Option<Vec<SketchLayer>>,
    hover: Option<Point>,
    changes: usize,
    field: Rect,
    sheet: Rect,
    panel: Rect,
}
impl SketchPad {
    /// An empty paper of this size, in units of its own.
    #[must_use]
    pub fn new(width: f32, height: f32) -> Self {
        let good = |v: f32| {
            if v.is_finite() {
                v.clamp(16., 8192.)
            } else {
                512.
            }
        };
        let paint = |(l, c, h)| Color::from_oklch(Oklch::new(l, c, h));
        let colors: Vec<_> = [
            (0.24, 0.02, 264.),
            (0.99, 0., 0.),
            (0.58, 0.21, 27.),
            (0.74, 0.17, 56.),
            (0.86, 0.16, 92.),
            (0.62, 0.15, 150.),
            (0.6, 0.15, 245.),
            (0.48, 0.18, 295.),
        ]
        .map(paint)
        .to_vec();
        let words = SketchWords::default();
        let mut pad = Self {
            id: WidgetId::next(),
            paper: Size::new(good(width), good(height)),
            ground: Color::WHITE,
            layers: Vec::new(),
            steps: Steps::new(),
            prints: std::collections::HashMap::new(),
            next: 0,
            active: 0,
            words,
            color: colors[0],
            colors,
            brush: SketchBrush::Pen,
            sizes: SketchBrush::ALL.map(SketchBrush::size),
            high: 360.,
            open: None,
            zoom: 1.,
            pan: (0., 0.),
            controls: Controls::default(),
            tools: Tools::default(),
            live: None,
            rubbed: None,
            pen: None,
            pinched: false,
            opacity: None,
            hover: None,
            changes: 0,
            field: Rect::ZERO,
            sheet: Rect::ZERO,
            panel: Rect::ZERO,
        };
        pad.set_layers([]);
        pad
    }
    /// The color of the paper, white when nothing is said.
    #[must_use]
    pub fn with_paper(mut self, color: Color) -> Self {
        self.ground = color;
        self
    }
    /// The colors to choose from.
    #[must_use]
    pub fn with_colors(mut self, colors: impl IntoIterator<Item = Color>) -> Self {
        self.colors = colors.into_iter().collect();
        if let Some(first) = self.colors.first() {
            self.color = *first;
        }
        self
    }
    /// What is on the paper already, from the lowest layer up.
    #[must_use]
    pub fn with_layers(mut self, layers: impl IntoIterator<Item = SketchLayer>) -> Self {
        self.set_layers(layers);
        self
    }
    /// How high the field with the paper is, 360 when nothing is said.
    #[must_use]
    pub fn with_height(mut self, height: f32) -> Self {
        self.high = height.max(120.);
        self
    }
    /// Shows the layers from the beginning or not. Without this a wide pad shows them.
    #[must_use]
    pub fn with_open_layers(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: SketchWords) -> Self {
        for (i, layer) in self.layers.iter_mut().enumerate() {
            if layer.strokes.is_empty() {
                layer.name = words.layer.replace("{}", &(i + 1).to_string());
            }
        }
        self.words = words;
        self
    }
    /// Other layers. There is nothing to take back then.
    pub fn set_layers(&mut self, layers: impl IntoIterator<Item = SketchLayer>) {
        self.layers = layers.into_iter().collect();
        if self.layers.is_empty() {
            let name = self.words.layer.replace("{}", "1");
            self.layers.push(SketchLayer::new(name, []));
        }
        for layer in &mut self.layers {
            layer.id = self.next;
            self.next += 1;
        }
        self.active = self.layers.len() - 1;
        self.steps.clear();
        self.prints.clear();
        self.live = None;
    }
    /// The layers from the lowest up.
    #[must_use]
    pub fn layers(&self) -> &[SketchLayer] {
        &self.layers
    }
    /// The brush that is held.
    #[must_use]
    pub fn brush(&self) -> SketchBrush {
        self.brush
    }
    /// Takes another brush.
    pub fn set_brush(&mut self, brush: SketchBrush) {
        self.brush = brush;
    }
    /// The color of the next line.
    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }
    /// Puts a line on the chosen layer.
    pub fn draw(&mut self, stroke: SketchStroke) {
        if stroke.points.is_empty() {
            return;
        }
        let before = self.layers.clone();
        if let Some(layer) = self.layers.get_mut(self.active) {
            layer.strokes.push(Arc::new(stroke));
            layer.hidden = false;
        }
        self.edited(before);
    }
    /// Whether something changed since the last time.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changes) > 0
    }
    /// All layers on the paper as one picture, `scale` pixels for each unit.
    #[must_use]
    pub fn picture(&self, scale: f32) -> ImageData {
        let scale = scale.clamp(0.05, 8.);
        let (w, h) = (
            (self.paper.width * scale).round().max(1.) as u32,
            (self.paper.height * scale).round().max(1.) as u32,
        );
        let mut all = Pixmap::with_physical_size(w, h, 1.);
        let r = Rect::new(0., 0., w as f32, h as f32);
        all.canvas().fill_rect(r, self.ground);
        for layer in self.layers.iter().filter(|l| !l.hidden) {
            let mut pixels = vec![0; w as usize * h as usize * 4];
            for stroke in &layer.strokes {
                print(&mut pixels, (w, h), scale, stroke);
            }
            if let Some(image) = ImageData::new(w, h, pixels) {
                all.canvas()
                    .draw_image(&image, r, r, CornerRadii::ZERO, layer.opacity);
            }
        }
        ImageData::new(all.width, all.height, all.data)
            .unwrap_or_else(|| ImageData::from_solid(1, 1, self.ground))
    }
    step_methods!(layers);

    fn restored(&mut self) {
        self.active = self.active.min(self.layers.len().saturating_sub(1));
        self.live = None;
        self.changes += 1;
    }
    fn edited(&mut self, before: Vec<SketchLayer>) {
        if self.steps.keep(before, &self.layers) {
            self.changes += 1;
        }
    }
    /// How many pixels a unit of the paper has in the pictures of the layers.
    fn fine(&self) -> f32 {
        (1800. / self.paper.width.max(self.paper.height)).clamp(0.25, 2.)
    }
    /// Brings the pictures of the layers to what is on them.
    fn develop(&mut self) {
        let k = self.fine();
        let size = (
            (self.paper.width * k).round().max(1.) as u32,
            (self.paper.height * k).round().max(1.) as u32,
        );
        let there: Vec<u32> = self.layers.iter().map(|l| l.id).collect();
        self.prints.retain(|id, _| there.contains(id));
        for layer in &self.layers {
            let print_of = self.prints.entry(layer.id).or_default();
            let begins = |n: usize| {
                n <= layer.strokes.len()
                    && print_of.done.len() >= n
                    && (print_of.done[..n].iter().zip(&layer.strokes))
                        .all(|(a, b)| Arc::ptr_eq(a, b))
            };
            let mut from = print_of.done.len();
            if print_of.pixels.is_empty() || !begins(from) {
                let mark = print_of.marks.iter().rposition(|m| begins(m.0));
                let empty = || vec![0; size.0 as usize * size.1 as usize * 4];
                (from, print_of.pixels) = mark
                    .map(|i| print_of.marks[i].clone())
                    .unwrap_or_else(|| (0, empty()));
                print_of.marks.truncate(mark.map_or(0, |i| i + 1));
                print_of.image = None;
            }
            if from == layer.strokes.len() && print_of.image.is_some() {
                continue;
            }
            for (i, stroke) in layer.strokes.iter().enumerate().skip(from) {
                // The state before the newest line, and one every so often, are quick to go to.
                if i > 0 && (i % 24 == 0 || i + 1 == layer.strokes.len()) {
                    print_of.marks.push_back((i, print_of.pixels.clone()));
                    if print_of.marks.len() > 4 {
                        print_of.marks.pop_front();
                    }
                }
                print(&mut print_of.pixels, size, k, stroke);
            }
            print_of.done.clone_from(&layer.strokes);
            let image = ImageData::new(size.0, size.1, print_of.pixels.clone());
            print_of.image = image.map(Arc::new);
        }
        // An eraser shows what lies below its layer while it moves.
        let own = self
            .layers
            .get(self.active)
            .and_then(|l| self.prints.get(&l.id));
        let rubs = self
            .live
            .as_ref()
            .filter(|l| l.brush == SketchBrush::Eraser);
        self.rubbed = own.zip(rubs).and_then(|(own, live)| {
            let mut pixels = own.pixels.clone();
            print(&mut pixels, size, k, live);
            ImageData::new(size.0, size.1, pixels).map(Arc::new)
        });
    }
    fn unit(&self) -> f32 {
        self.sheet.width / self.paper.width
    }
    fn to_paper(&self, at: Point) -> Point {
        let k = self.unit().max(1e-4);
        Point::new((at.x - self.sheet.x) / k, (at.y - self.sheet.y) / k)
    }
    fn begin(&mut self, at: Point, force: Option<f32>) {
        let size = self.sizes[self.brush as usize];
        self.live = Some(SketchStroke {
            brush: self.brush,
            color: self.color,
            size,
            points: vec![(at, force)],
        });
    }
    fn end(&mut self) {
        if let Some(stroke) = self.live.take() {
            self.draw(stroke);
        }
    }
    fn hold(&mut self) {
        self.zoom = self.zoom.clamp(1., 12.);
        let most = 0.5 - 0.5 / self.zoom;
        self.pan.0 = self.pan.0.clamp(-most, most);
        self.pan.1 = self.pan.1.clamp(-most, most);
    }
    fn zoom_at(&mut self, by: f32, at: Point) {
        let (o, was) = (self.field.center(), self.sheet);
        let zoom = (self.zoom * by).clamp(1., 12.);
        let k = zoom / self.zoom;
        self.pan.0 += (at.x - o.x) / was.width * (1. - 1. / k);
        self.pan.1 += (at.y - o.y) / was.height * (1. - 1. / k);
        self.zoom = zoom;
        self.hold();
        self.lay_sheet();
    }
    fn lay_sheet(&mut self) {
        let (r, size) = (self.field, self.paper);
        let k = (r.width / size.width).min(r.height / size.height) * self.zoom;
        let (w, h) = (size.width * k, size.height * k);
        let o = r.center();
        let (x, y) = (o.x - w * (0.5 + self.pan.0), o.y - h * (0.5 + self.pan.1));
        self.sheet = Rect::new(x, y, w, h);
    }
    fn act(&mut self, act: Act, ctx: &UiContext<'_>) {
        let before = self.layers.clone();
        match act {
            Act::Press(key) if key < 4 => self.brush = SketchBrush::ALL[key],
            Act::Press(UNDO) => {
                self.undo();
                return;
            }
            Act::Press(REDO) => {
                self.redo();
                return;
            }
            Act::Press(FIT_ALL) => (self.zoom, self.pan) = (1., (0., 0.)),
            Act::Press(LAYERS) => self.open = Some(!self.is_open(ctx)),
            Act::Press(NEW) => {
                let name = self.words.layer.replace("{}", &(self.next + 1).to_string());
                let mut layer = SketchLayer::new(name, []);
                layer.id = self.next;
                self.next += 1;
                self.layers.insert(self.active + 1, layer);
                self.active += 1;
            }
            Act::Press(GONE) if self.layers.len() > 1 => {
                self.layers.remove(self.active);
                self.active = self.active.saturating_sub(1);
            }
            Act::Press(UP) if self.active + 1 < self.layers.len() => {
                self.layers.swap(self.active, self.active + 1);
                self.active += 1;
            }
            Act::Press(DOWN) if self.active > 0 => {
                self.layers.swap(self.active, self.active - 1);
                self.active -= 1;
            }
            Act::Press(key) if (EYE..EYE * 2).contains(&key) => {
                if let Some(layer) = self.layers.get_mut(key - EYE) {
                    layer.hidden = !layer.hidden;
                }
            }
            Act::Press(key) if (LAYER..EYE).contains(&key) => self.active = key - LAYER,
            Act::Press(key) if (COLOR..LAYER).contains(&key) => {
                if let Some(color) = self.colors.get(key - COLOR) {
                    self.color = *color;
                    if self.brush == SketchBrush::Eraser {
                        self.brush = SketchBrush::Pen;
                    }
                }
            }
            Act::Drag(SIZE, at) => {
                let part = slim_part(self.controls.rect(SIZE), at.x, ctx.theme);
                self.sizes[self.brush as usize] = size_of(part);
            }
            Act::Step(SIZE, by) => {
                let now = &mut self.sizes[self.brush as usize];
                *now = size_of(part_of(*now) + by as f32 * 0.04);
            }
            Act::End(SIZE, last) => {
                self.sizes[self.brush as usize] = size_of(f32::from(u8::from(last)));
            }
            Act::Set(SIZE, v) => self.sizes[self.brush as usize] = (v as f32).clamp(1., 120.),
            Act::Drag(SHOWS, at) => {
                self.opacity.get_or_insert(before);
                let part = slim_part(self.controls.rect(SHOWS), at.x, ctx.theme);
                self.layers[self.active].opacity = part;
                return;
            }
            Act::Drop(SHOWS) => {
                if let Some(before) = self.opacity.take() {
                    self.edited(before);
                }
                return;
            }
            Act::Undo(SHOWS) => {
                if let Some(before) = self.opacity.take() {
                    self.layers = before;
                }
                return;
            }
            Act::Step(SHOWS, by) => {
                let now = &mut self.layers[self.active].opacity;
                *now = (*now + by as f32 * 0.05).clamp(0., 1.);
            }
            Act::End(SHOWS, last) => {
                self.layers[self.active].opacity = f32::from(u8::from(last));
            }
            Act::Set(SHOWS, v) => self.layers[self.active].opacity = (v as f32).clamp(0., 1.),
            _ => {}
        }
        self.edited(before);
    }
    fn is_open(&self, ctx: &UiContext<'_>) -> bool {
        self.open.unwrap_or(!ctx.compact)
    }
    fn beside(&self, wide: f32, ctx: &UiContext<'_>) -> bool {
        self.is_open(ctx) && wide >= ctx.theme.spacing.s8 * 17.
    }
    fn tool_list(&self, ctx: &UiContext<'_>) -> Vec<Tool> {
        let w = &self.words;
        let mut all: Vec<Tool> = [PEN, PENCIL, MARKER, RUBBER]
            .into_iter()
            .zip(SketchBrush::ALL)
            .enumerate()
            .map(|(i, (sign, brush))| {
                Tool::new(BRUSH + i, sign, &w.brushes[i], true).on(self.brush == brush)
            })
            .collect();
        let icon = Glyph::Icon;
        all.push(Tool::new(UNDO, icon(IconName::Undo), &w.tools[0], self.can_undo()).apart());
        all.push(Tool::new(
            REDO,
            icon(IconName::Redo),
            &w.tools[1],
            self.can_redo(),
        ));
        if self.zoom > 1.001 {
            all.push(Tool::new(
                FIT_ALL,
                icon(IconName::Maximize),
                &w.tools[2],
                true,
            ));
        }
        all.push(Tool::new(LAYERS, SHEETS, &w.tools[3], true).on(self.is_open(ctx)));
        all
    }
    /// Colors and slider below the tools: how high they are, the colors and the slider, from the
    /// top left corner.
    fn paints(&self, wide: f32, ctx: &UiContext<'_>) -> (f32, Vec<Rect>, Rect) {
        let s = ctx.theme.spacing;
        let side = target(ctx).max(s.s6 + s.s1);
        let gap = if ctx.compact { 0. } else { s.s1 };
        let slider = s.s8 * 4.;
        let whole = (side + gap) * self.colors.len() as f32;
        let one = whole + s.s4 + slider <= wide;
        let room = if one { wide - slider - s.s4 } else { wide };
        let (mut x, mut y, mut all) = (0., 0., Vec::new());
        for _ in &self.colors {
            if x + side > room + 0.5 && x > 0. {
                (x, y) = (0., y + side);
            }
            all.push(Rect::new(x, y, side, side));
            x += side + gap;
        }
        let bottom = if all.is_empty() { 0. } else { y + side };
        let at = if one {
            Rect::new(wide - slider, y, slider, side)
        } else {
            Rect::new(0., bottom, wide, side)
        };
        (at.bottom().max(bottom), all, at)
    }
    fn row_high(ctx: &UiContext<'_>) -> f32 {
        (ctx.theme.spacing.s8 + ctx.theme.spacing.s4).max(target(ctx) + ctx.theme.spacing.s1)
    }
    fn panel_high(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let rows = Self::row_high(ctx) * self.layers.len() as f32;
        target(ctx).max(s.s8) * 2. + s.s2 + rows
    }
    fn lay_panel(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let s = ctx.theme.spacing;
        let side = target(ctx).max(s.s8);
        let w = &self.words.layers;
        let (active, count) = (self.active, self.layers.len());
        let all = [
            (NEW, &w[0], true),
            (GONE, &w[1], count > 1),
            (UP, &w[2], active + 1 < count),
            (DOWN, &w[3], active > 0),
        ];
        let gap = if ctx.compact { s.touch_gap } else { s.s1 };
        let gap = gap.min((r.width - side * 4.) / 3.).max(0.);
        for (i, (key, name, on)) in all.into_iter().enumerate() {
            let at = Rect::new(r.x + (side + gap) * i as f32, r.y, side, side);
            self.controls.add(key, at, name.as_str(), Deed::Press, on);
        }
        let mut y = r.y + side + s.s2;
        let high = Self::row_high(ctx);
        self.controls.next_row();
        for i in (0..count).rev() {
            let layer = &self.layers[i];
            let eye = target(ctx);
            let at = Rect::new(r.right() - eye, y + (high - eye) * 0.5, eye, eye);
            let name = self.words.show.replace("{}", &layer.name);
            self.controls
                .add(EYE + i, at, name, Deed::Toggle(!layer.hidden), true);
            let at = Rect::new(r.x, y, r.width - eye, high);
            let deed = Deed::Pick(i == active);
            self.controls
                .add(LAYER + i, at, layer.name.as_str(), deed, true);
            y += high;
        }
        let shown = f64::from(self.layers[active].opacity);
        let deed = Deed::Turn([shown, 0., 1., 0.05], format!("{:.0} %", shown * 100.));
        let at = Rect::new(r.x, y, r.width, side);
        self.controls.add(SHOWS, at, w[4].as_str(), deed, true);
        self.controls.grip(at);
    }
    fn paint_panel(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let icon = Glyph::Icon;
        for (key, sign) in [
            (NEW, icon(IconName::Plus)),
            (GONE, icon(IconName::Trash)),
            (UP, icon(IconName::ArrowUp)),
            (DOWN, icon(IconName::ArrowDown)),
        ] {
            let tool = Tool::new(key, sign, "", self.controls.enabled(key));
            let look = self.controls.look(self.id, key, ctx);
            tool_face(c, self.controls.rect(key), &tool, look, t);
        }
        for (i, layer) in self.layers.iter().enumerate() {
            let at = self.controls.rect(LAYER + i);
            let eye = self.controls.rect(EYE + i);
            let look = self.controls.look(self.id, LAYER + i, ctx);
            let on = i == self.active;
            let row = Rect::new(at.x, at.y + 1., eye.right() - at.x, at.height - 2.);
            let round = CornerRadii::all(t.radii.md);
            if on {
                c.fill_rounded_rect(row, round, p.selected);
                c.stroke_rounded_rect(row, round, t.border_width(), p.border_strong);
            } else if look.hover || look.press {
                c.fill_rounded_rect(row, round, plate(look, p.surface, t));
            }
            ring(c, row, round, look, t);
            let high = row.height - s.s2;
            let wide = (high * self.paper.width / self.paper.height).min(s.s8 * 2.);
            let small = Rect::new(row.x + s.s1, row.y + s.s1, wide, high);
            let edge = CornerRadii::all(t.radii.xs);
            c.fill_rounded_rect(small, edge, self.ground);
            if let Some(image) = self.prints.get(&layer.id).and_then(|p| p.image.as_ref()) {
                c.draw_shared_image(image, small, small, edge, layer.opacity);
            }
            c.stroke_rounded_rect(small, edge, 1., p.border);
            let x = small.right() + s.s2;
            let words = Rect::new(x, row.y, (eye.x - x).max(0.), row.height);
            let ink = if layer.hidden { p.muted } else { p.text };
            let size = t.type_scale.copy;
            line_label(c, words, &layer.name, size, FontWeight::Medium, ink, false);
            let sign = if layer.hidden {
                IconName::EyeOff
            } else {
                IconName::Eye
            };
            let look = self.controls.look(self.id, EYE + i, ctx);
            tool_face(c, eye, &Tool::new(EYE + i, icon(sign), "", true), look, t);
        }
        let look = self.controls.look(self.id, SHOWS, ctx);
        let shown = self.layers[self.active].opacity;
        slim(c, self.controls.rect(SHOWS), shown, (look, p.text), t);
    }
    fn paint_sheet(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let p = &ctx.theme.palette;
        let r = self.sheet;
        c.fill_rect(r, self.ground);
        for (i, layer) in self.layers.iter().enumerate() {
            if layer.hidden {
                continue;
            }
            let rubbed = self.rubbed.as_ref().filter(|_| i == self.active);
            let own = || self.prints.get(&layer.id).and_then(|p| p.image.as_ref());
            if let Some(image) = rubbed.or_else(own) {
                c.draw_shared_image(image, r, r, CornerRadii::ZERO, layer.opacity);
            }
            let live = self
                .live
                .as_ref()
                .filter(|_| i == self.active && rubbed.is_none());
            if let Some(live) = live {
                let k = self.unit();
                let area: Vec<Point> = live
                    .shape()
                    .iter()
                    .map(|p| Point::new(r.x + p.x * k, r.y + p.y * k))
                    .collect();
                let alpha = live.brush.alpha() * layer.opacity;
                c.fill_polygon(&area, live.color.with_alpha(alpha));
            }
        }
        c.stroke_rounded_rect(r, CornerRadii::ZERO, 1., p.border);
        // How wide the line will be, where it will be.
        let k = self.unit();
        let far = self.sizes[self.brush as usize] * k * 0.5;
        let keys = self.controls.look(self.id, PAPER, ctx).focus;
        let pen = self.pen.filter(|_| keys);
        let pen = pen.map(|(p, _)| Point::new(r.x + p.x * k, r.y + p.y * k));
        if let Some(o) = pen.or(self.hover) {
            let around = around(o, (far * 2.).max(4.));
            let round = CornerRadii::all(around.width * 0.5);
            c.stroke_rounded_rect(around, round, 2., Color::WHITE.with_alpha(0.9));
            c.stroke_rounded_rect(around.inflate(0.5), round, 1., Color::BLACK.with_alpha(0.7));
            if pen.is_some() {
                for (dx, dy) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
                    let (a, b) = (far + 4., far + 12.);
                    let from = Point::new(o.x + dx * a, o.y + dy * a);
                    let to = Point::new(o.x + dx * b, o.y + dy * b);
                    c.draw_line(from, to, 1.5, p.accent);
                }
            }
        }
    }
}
fn size_of(part: f32) -> f32 {
    // Small widths need finer steps than large ones.
    1. + 119. * part.clamp(0., 1.).powi(2)
}
fn part_of(size: f32) -> f32 {
    ((size - 1.) / 119.).clamp(0., 1.).sqrt()
}
/// Puts a line into the pixels of a layer.
fn print(pixels: &mut [u8], (w, h): (u32, u32), k: f32, stroke: &SketchStroke) {
    let shape: Vec<Point> = stroke
        .shape()
        .iter()
        .map(|p| Point::new(p.x * k, p.y * k))
        .collect();
    if shape.len() < 3 {
        return;
    }
    let edge = |v: f32, most: u32| v.clamp(0., most as f32) as u32;
    let low = |f: fn(&Point) -> f32| shape.iter().map(f).fold(f32::INFINITY, f32::min) - 1.;
    let high = |f: fn(&Point) -> f32| shape.iter().map(f).fold(0., f32::max) + 2.;
    let (x0, x1) = (edge(low(|p| p.x), w), edge(high(|p| p.x), w));
    let (y0, y1) = (edge(low(|p| p.y), h), edge(high(|p| p.y), h));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let mut part = Pixmap::with_physical_size(x1 - x0, y1 - y0, 1.);
    let moved: Vec<_> = shape
        .iter()
        .map(|p| Point::new(p.x - x0 as f32, p.y - y0 as f32))
        .collect();
    part.canvas().fill_polygon(&moved, Color::BLACK);
    let gone = stroke.brush == SketchBrush::Eraser;
    let ink = [stroke.color.r, stroke.color.g, stroke.color.b].map(f32::from);
    let strong = stroke.brush.alpha() * f32::from(stroke.color.a) / 255.;
    let wide = part.width as usize;
    for (i, pixel) in part.data.chunks_exact(4).enumerate() {
        let a = f32::from(pixel[3]) / 255. * strong;
        if a <= 0. {
            continue;
        }
        let (x, y) = (i % wide + x0 as usize, i / wide + y0 as usize);
        let at = (y * w as usize + x) * 4;
        let Some(to) = pixels.get_mut(at..at + 4) else {
            continue;
        };
        let was = f32::from(to[3]) / 255.;
        if gone {
            to[3] = ((was * (1. - a)) * 255. + 0.5) as u8;
            continue;
        }
        let now = a + was * (1. - a);
        for (to, ink) in to.iter_mut().zip(ink) {
            let mixed = (ink * a + f32::from(*to) * was * (1. - a)) / now;
            *to = (mixed + 0.5) as u8;
        }
        to[3] = (now * 255. + 0.5) as u8;
    }
}
impl Widget for SketchPad {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 32.);
        let tools = Tools::height(&self.tool_list(ctx), wide, ctx);
        let paints = self.paints(wide, ctx).0;
        let mut high = tools + s.s2 + paints + s.s2;
        let beside = self.beside(wide, ctx);
        let room = if beside { wide - s.s8 * 6.5 } else { wide };
        let own = (room * self.paper.height / self.paper.width).min(self.high);
        high += if beside {
            own.max(self.panel_high(ctx))
        } else {
            own
        };
        if self.is_open(ctx) && !beside {
            high += s.s3 + self.panel_high(ctx);
        }
        c.constrain(Size::new(wide, high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (p, s) = (&ctx.theme.palette, ctx.theme.spacing);
        self.develop();
        self.controls.start();
        let list = self.tool_list(ctx);
        let tools = Rect::new(r.x, r.y, r.width, Tools::height(&list, r.width, ctx));
        let mut row = std::mem::take(&mut self.tools);
        row.lay(list, tools, &mut self.controls, ctx);
        self.tools = row;
        let top = tools.bottom() + s.s2;
        let (high, colors, slider) = self.paints(r.width, ctx);
        self.controls.next_row();
        for (i, at) in colors.into_iter().enumerate() {
            let at = Rect::new(r.x + at.x, top + at.y, at.width, at.height);
            let on = self.colors[i] == self.color && self.brush != SketchBrush::Eraser;
            let name = self.words.color.replace("{}", &(i + 1).to_string());
            self.controls.add(COLOR + i, at, name, Deed::Pick(on), true);
        }
        let size = self.sizes[self.brush as usize];
        let at = Rect::new(r.x + slider.x, top + slider.y, slider.width, slider.height);
        let deed = Deed::Turn([f64::from(size), 1., 120., 1.], format!("{size:.0}"));
        self.controls
            .add(SIZE, at, self.words.size.as_str(), deed, true);
        self.controls.grip(at);
        let top = top + high + s.s2;
        let beside = self.beside(r.width, ctx);
        let open = self.is_open(ctx);
        let panel = self.panel_high(ctx);
        let (wide, bottom) = match (beside, open) {
            (true, _) => (r.width - s.s8 * 6.5, r.bottom()),
            (_, true) => (r.width, r.bottom() - s.s3 - panel),
            _ => (r.width, r.bottom()),
        };
        self.field = Rect::new(r.x, top, wide.max(1.), (bottom - top).max(1.));
        self.hold();
        self.lay_sheet();
        self.panel = if beside {
            let x = self.field.right() + s.s4;
            Rect::new(x, top, r.right() - x, r.bottom() - top)
        } else {
            Rect::new(r.x, bottom + s.s3, r.width, panel)
        };
        if open {
            self.lay_panel(self.panel, ctx);
        }
        // The paper takes every finger by itself. The control is there for keys and readers.
        let shown = self.sheet.intersection(&self.field).unwrap_or(self.field);
        self.controls
            .add(PAPER, shown, self.words.name.as_str(), Deed::Press, true);
        self.controls.grip(shown);
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.tools.paint(c, self.id, &self.controls, ctx);
        for (i, color) in self.colors.iter().enumerate() {
            let r = self.controls.rect(COLOR + i);
            let look = self.controls.look(self.id, COLOR + i, ctx);
            let on = *color == self.color && self.brush != SketchBrush::Eraser;
            let side = s.s5 + if on { s.s1 } else { 0. };
            let dot = middle(r, side);
            let round = CornerRadii::all(side * 0.5);
            if on {
                c.stroke_rounded_rect(dot.inflate(3.), CornerRadii::all(side), 2., p.text);
            }
            c.fill_rounded_rect(dot, round, *color);
            let edge = if look.hover { p.text } else { p.border_strong };
            c.stroke_rounded_rect(dot, round, 1., edge);
            ring(c, dot.inflate(3.), CornerRadii::all(side), look, t);
        }
        let look = self.controls.look(self.id, SIZE, ctx);
        let part = part_of(self.sizes[self.brush as usize]);
        slim(c, self.controls.rect(SIZE), part, (look, p.text), t);
        c.push_clip(self.field);
        self.paint_sheet(c, ctx);
        c.pop_clip();
        let look = self.controls.look(self.id, PAPER, ctx);
        ring(c, self.controls.rect(PAPER), CornerRadii::ZERO, look, t);
        if self.is_open(ctx) {
            self.paint_panel(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        let force = e.pointer_info().and_then(|i| i.pressure());
        let on_paper = |pad: &Self, pos: Point| pad.controls.rect(PAPER).contains_half_open(pos);
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if on_paper(self, pos) => {
                self.pinched = false;
                (self.pen, self.hover) = (None, None);
                self.begin(self.to_paper(pos), force);
                self.controls.set_focus(Some(PAPER));
                return EventResponse {
                    request_focus: true,
                    ..DONE
                };
            }
            Event::PointerMove(pos) if self.live.is_some() => {
                let at = self.to_paper(pos);
                let near = 0.6 / self.unit().max(1e-3);
                if let Some(live) = &mut self.live {
                    let last = live.points.last().map(|p| p.0);
                    if last.is_none_or(|p| (p.x - at.x).hypot(p.y - at.y) > near) {
                        live.points.push((at, force));
                    }
                }
                return DONE;
            }
            Event::PointerMove(pos) => {
                let mouse = e
                    .pointer_info()
                    .is_some_and(|i| i.kind != crate::PointerKind::Touch);
                let here = (mouse && on_paper(self, pos)).then_some(pos);
                if here.is_some() || self.hover.is_some() {
                    self.hover = here;
                    let (mut response, _) = self.controls.event(self.id, e, ctx);
                    response.needs_repaint = true;
                    if here.is_some() {
                        response.cursor = Some(crate::input::CursorIcon::Crosshair);
                    }
                    return response;
                }
            }
            Event::PointerUp { pos, .. } if self.live.is_some() => {
                if pos == Point::new(-1., -1.) || self.pinched {
                    self.live = None;
                } else {
                    self.end();
                }
                return DONE;
            }
            Event::Magnify { pos, delta } if self.field.contains_half_open(pos) => {
                (self.live, self.pinched) = (None, true);
                self.zoom_at((1. + delta).max(0.1), pos);
                return DONE;
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if self.field.contains_half_open(pos) => {
                if modifiers.primary() || modifiers.ctrl {
                    self.zoom_at((-delta_y * 0.01).exp2(), pos);
                    return DONE;
                }
                let was = self.pan;
                self.pan.0 += delta_x / self.sheet.width.max(1.);
                self.pan.1 += delta_y / self.sheet.height.max(1.);
                self.hold();
                return if was == self.pan {
                    EventResponse::IGNORED
                } else {
                    DONE
                };
            }
            Event::FocusLost => {
                if self.pen.take().is_some() {
                    self.end();
                }
                (self.live, self.hover) = (None, None);
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                if let Some(back) = undo_key(e) {
                    let done = if back { self.undo() } else { self.redo() };
                    return if done { DONE } else { EventResponse::IGNORED };
                }
                if self.controls.focused() == Some(PAPER) && !modifiers.primary() {
                    let o = Point::new(self.paper.width * 0.5, self.paper.height * 0.5);
                    let (at, down) = self.pen.unwrap_or((o, false));
                    if let Some((dx, dy)) = arrow(key) {
                        let step = if modifiers.shift { 2. } else { 12. };
                        let to = Point::new(
                            (at.x + dx as f32 * step).clamp(0., self.paper.width),
                            (at.y + dy as f32 * step).clamp(0., self.paper.height),
                        );
                        self.pen = Some((to, down));
                        if let (true, Some(live)) = (down, &mut self.live) {
                            live.points.push((to, None));
                        }
                        return DONE;
                    }
                    if matches!(key, Key::Enter | Key::Character(' ')) {
                        if down {
                            self.end();
                        } else {
                            self.begin(at, None);
                        }
                        self.pen = Some((at, !down));
                        return DONE;
                    }
                    if key == Key::Escape && self.live.take().is_some() {
                        self.pen = Some((at, false));
                        return DONE;
                    }
                }
            }
            _ => {}
        }
        let (response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response
    }
    craft_access!();
}
