use super::*;
use crate::{Router, TextBox, color::Oklch, input::RouteItem};
use std::f32::consts::{PI, TAU};

/// The outline of a [`Sticker`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StickerShape {
    /// A circle.
    #[default]
    Circle,
    /// A circle with a wavy edge, like a seal.
    Seal,
    /// Eight round leaves.
    Flower,
    /// Six sides with round corners.
    Six,
    /// A shield.
    Shield,
    /// A heart.
    Heart,
}
impl StickerShape {
    /// All of them.
    pub const ALL: [Self; 6] = [
        Self::Circle,
        Self::Seal,
        Self::Flower,
        Self::Six,
        Self::Shield,
        Self::Heart,
    ];
    /// The outline around 0, not farther out than 1.
    fn outline(self) -> Vec<Point> {
        let ring = |n: usize, f: &dyn Fn(f32) -> f32| -> Vec<Point> {
            (0..n)
                .map(|i| {
                    let a = i as f32 / n as f32 * TAU - PI * 0.5;
                    let r = f(a);
                    Point::new(a.cos() * r, a.sin() * r)
                })
                .collect()
        };
        let path = |data: &str| {
            let mut all = crate::svg::parse_path_data(data).flatten(0.002);
            all.pop().map(|l| l.points).unwrap_or_default()
        };
        match self {
            Self::Circle => ring(120, &|_| 1.),
            Self::Seal => ring(360, &|a| 0.955 + 0.045 * (a * 20.).cos()),
            Self::Flower => ring(360, &|a| {
                0.86 + 0.14 * ((a + PI * 0.5) * 4.).cos().abs().sqrt()
            }),
            Self::Six => {
                let side = |a: f32| {
                    let k = PI / 3.;
                    let a = (a + PI * 0.5 + k * 0.5).rem_euclid(k) - k * 0.5;
                    let plain = (k * 0.5).cos() / (k * 0.5 - a.abs()).cos();
                    // The corners are as round as a circle a little inside.
                    1. / (plain.powi(-14) + 0.985_f32.powi(-14)).powf(1. / 14.)
                };
                ring(240, &|a| side(a) * 1.04)
            }
            Self::Shield => path(
                "M0 -1C0.3 -0.86 0.6 -0.8 0.9 -0.82C0.96 -0.2 0.88 0.56 0 1C-0.88 0.56 -0.96 -0.2 -0.9 -0.82C-0.6 -0.8 -0.3 -0.86 0 -1Z",
            ),
            Self::Heart => path(
                "M0 0.95C-0.42 0.66 -1 0.26 -1 -0.28C-1 -0.64 -0.74 -0.88 -0.46 -0.88C-0.24 -0.88 -0.08 -0.76 0 -0.6C0.08 -0.76 0.24 -0.88 0.46 -0.88C0.74 -0.88 1 -0.64 1 -0.28C1 0.26 0.42 0.66 0 0.95Z",
            ),
        }
    }
    /// Where the words run around: how far down the middle is, how far out they go, and how large
    /// the field for the sign is.
    fn room(self) -> (f32, f32, f32) {
        match self {
            Self::Circle | Self::Seal => (0., 0.735, 0.54),
            Self::Flower => (0., 0.67, 0.49),
            Self::Six => (0., 0.7, 0.51),
            Self::Shield => (-0.13, 0.57, 0.4),
            Self::Heart => (-0.1, 0.53, 0.36),
        }
    }
}
/// The picture in the middle of a [`Sticker`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StickerSign {
    /// Mountains with a sun.
    #[default]
    Peaks,
    /// A sail boat.
    Boat,
    /// A leaf.
    Leaf,
    /// A flash.
    Flash,
    /// A star.
    Star,
    /// A cup.
    Cup,
    /// A note.
    Note,
    /// A paw.
    Paw,
}
impl StickerSign {
    /// All of them.
    pub const ALL: [Self; 8] = [
        Self::Peaks,
        Self::Boat,
        Self::Leaf,
        Self::Flash,
        Self::Star,
        Self::Cup,
        Self::Note,
        Self::Paw,
    ];
    /// Filled areas on a field of 24 by 24.
    fn data(self) -> Glyph {
        Glyph::Shape(match self {
            Self::Peaks => {
                "M1.5 20L9 7.5L12.4 13.2L14.6 9.8L22.5 20ZM18 8.4A2.7 2.7 0 1 0 18 3A2.7 2.7 0 0 0 18 8.4Z"
            }
            Self::Boat => "M11 2.5V14.5H3.5ZM12.8 5.5L20 14.5H12.8ZM2.5 16.3H21.5L18.6 21H5.4Z",
            Self::Leaf => {
                "M20.5 3.5C9.5 3.5 4 8.6 4 14.8C4 16.2 4.3 17.4 4.8 18.4L2.8 21L4.2 22L6.2 19.6C12.8 23 20.5 17.4 20.5 3.5Z"
            }
            Self::Flash => "M13.8 1.8L4.6 13.6H10.8L9.4 22.2L19.4 9.6H12.8Z",
            Self::Star => {
                "M12 2L15 8.6L22.2 9.4L16.8 14.2L18.4 21.3L12 17.6L5.6 21.3L7.2 14.2L1.8 9.4L9 8.6Z"
            }
            Self::Cup => {
                "M4 8H17.5V9.5H18.5A3.3 3.3 0 0 1 18.5 16.1H16.9A6 6 0 0 1 11.5 19.5H10A6 6 0 0 1 4 13.5ZM3.5 20.6H18V22H3.5ZM8 6.4C6.8 4.9 9.2 4 8 2H9.4C10.6 4 8.2 4.9 9.4 6.4ZM12 6.4C10.8 4.9 13.2 4 12 2H13.4C14.6 4 12.2 4.9 13.4 6.4Z"
            }
            Self::Note => {
                "M9 4.6L20 2.4V15.8A3.4 2.8 0 1 1 18 13.3V7L11 8.4V18.2A3.4 2.8 0 1 1 9 15.7Z"
            }
            Self::Paw => {
                "M12 11C15.2 11 18.4 14.8 18.4 18C18.4 20.4 16.6 21.4 14.8 21C13 20.6 11 20.6 9.2 21C7.4 21.4 5.6 20.4 5.6 18C5.6 14.8 8.8 11 12 11ZM8.8 9.6A2.2 2.9 0 1 0 8.8 3.8A2.2 2.9 0 0 0 8.8 9.6ZM15.2 9.6A2.2 2.9 0 1 0 15.2 3.8A2.2 2.9 0 0 0 15.2 9.6ZM4.4 14A2 2.6 0 1 0 4.4 8.8A2 2.6 0 0 0 4.4 14ZM19.6 14A2 2.6 0 1 0 19.6 8.8A2 2.6 0 0 0 19.6 14Z"
            }
        })
    }
}

/// A round sticker with words along its edge and a sign in the middle.
///
/// ```
/// use rusty_gui::prelude::*;
/// let sticker = Sticker { top: "HIGH LAKES".into(), ..Sticker::default() };
/// assert_eq!(sticker.picture(256).width(), 256);
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Sticker {
    /// The outline.
    pub shape: StickerShape,
    /// What is in the middle.
    pub sign: StickerSign,
    /// The words along the upper edge.
    pub top: String,
    /// The words along the lower edge.
    pub bottom: String,
    /// The edge, the field in the middle, and the words and the sign.
    pub colors: [Color; 3],
}
impl Default for Sticker {
    fn default() -> Self {
        Self {
            shape: StickerShape::default(),
            sign: StickerSign::default(),
            top: String::new(),
            bottom: String::new(),
            colors: Self::palettes()[0],
        }
    }
}
impl Sticker {
    /// Colors that go well together: edge, middle, words.
    #[must_use]
    pub fn palettes() -> [[Color; 3]; 8] {
        let ink = |(l, c, h)| Color::from_oklch(Oklch::new(l, c, h));
        [
            [(0.33, 0.07, 236.), (0.78, 0.12, 62.), (0.97, 0.03, 90.)],
            [(0.56, 0.2, 28.), (0.95, 0.05, 88.), (0.99, 0.01, 90.)],
            [(0.42, 0.09, 156.), (0.86, 0.12, 110.), (0.98, 0.03, 100.)],
            [(0.86, 0.15, 88.), (0.36, 0.06, 262.), (0.24, 0.04, 262.)],
            [(0.46, 0.17, 300.), (0.82, 0.12, 340.), (0.98, 0.02, 320.)],
            [(0.8, 0.1, 200.), (0.98, 0.02, 200.), (0.3, 0.08, 250.)],
            [(0.24, 0.02, 260.), (0.7, 0.19, 42.), (0.98, 0.01, 80.)],
            [(0.95, 0.03, 80.), (0.58, 0.17, 24.), (0.32, 0.07, 26.)],
        ]
        .map(|set| set.map(ink))
    }
    /// The finished sticker, `side` pixels wide and high, with nothing around it.
    #[must_use]
    pub fn picture(&self, side: u32) -> ImageData {
        let side = side.clamp(16, 4096);
        let mut pix = Pixmap::with_physical_size(side, side, 1.);
        self.paint(&mut pix.canvas(), side as f32);
        ImageData::new(pix.width, pix.height, pix.data)
            .unwrap_or_else(|| ImageData::from_solid(1, 1, Color::rgba(0, 0, 0, 0)))
    }
    fn paint(&self, c: &mut Canvas<'_>, side: f32) {
        let o = Point::new(side * 0.5, side * 0.5);
        let far = side * 0.455;
        let line = self.shape.outline();
        let at = |k: f32, down: f32| -> Vec<Point> {
            line.iter()
                .map(|p| Point::new(o.x + p.x * k, o.y + p.y * k + down))
                .collect()
        };
        let [edge, middle, ink] = self.colors;
        let edge_of = |c: &mut Canvas<'_>, k: f32, down: f32, wide: f32, color: Color| {
            let mut way = at(k, down);
            c.fill_polygon(&way, color);
            way.extend(way.first().copied());
            way.extend(way.get(1).copied());
            trace(c, &way, wide, color);
        };
        // The paper it is cut from, thicker at the bottom where the light does not reach.
        let paper = side * 0.035;
        let k = far - paper;
        edge_of(
            c,
            k,
            side * 0.012,
            paper * 2.,
            Color::BLACK.with_alpha(0.16),
        );
        edge_of(c, k, 0., paper * 2., Color::WHITE);
        edge_of(c, k * 0.985, 0., side * 0.006, edge);
        let mut ring = at(k * 0.925, 0.);
        ring.extend(ring.first().copied());
        ring.extend(ring.get(1).copied());
        trace(c, &ring, side * 0.006, ink.with_alpha(0.75));
        let (down, out, field) = self.shape.room();
        let o = Point::new(o.x, o.y + down * k);
        c.fill_circle(o, field * k * 1.035, ink);
        c.fill_circle(o, field * k, middle);
        // The sign takes the color that can be told from the field.
        let sign = [edge, ink]
            .into_iter()
            .max_by(|a, b| {
                a.contrast_ratio(middle)
                    .total_cmp(&b.contrast_ratio(middle))
            })
            .unwrap_or(ink);
        glyph(c, around(o, field * k * 1.24), self.sign.data(), 1., sign);
        let size = k * 0.185 * (out / 0.735);
        let words = [(self.top.as_str(), false), (self.bottom.as_str(), true)];
        for (words, below) in words {
            bend_words(c, words, o, out * k, size, below, ink);
        }
        if !matches!(self.shape, StickerShape::Shield | StickerShape::Heart) {
            for d in [-1., 1.] {
                let at = Point::new(o.x + d * out * k, o.y);
                c.fill_circle(at, size * 0.14, ink);
            }
        }
        // Light that falls on the upper half.
        let shine: Vec<Point> = (0..=40)
            .map(|i| {
                let a = PI + (i as f32 / 40.) * PI * 0.55 + 0.2;
                Point::new(
                    o.x + a.cos() * field * k * 0.9,
                    o.y + a.sin() * field * k * 0.9,
                )
            })
            .collect();
        trace(c, &shine, side * 0.012, Color::WHITE.with_alpha(0.28));
    }
}
/// Words along a circle, each letter upright on it. Long ones get smaller until they fit.
fn bend_words(
    c: &mut Canvas<'_>,
    words: &str,
    o: Point,
    r: f32,
    size: f32,
    below: bool,
    ink: Color,
) {
    let words = crate::untrusted::display_text(words.trim());
    let weight = FontWeight::Bold;
    let wide = |size: f32| -> (Vec<(String, f32)>, f32) {
        let all: Vec<_> = words
            .chars()
            .map(|c| {
                let one = c.to_string();
                let w = font::measure_text(&one, size, weight).width + size * 0.09;
                (one, w)
            })
            .collect();
        let sum = all.iter().map(|w| w.1).sum();
        (all, sum)
    };
    let most = r * PI * 0.8;
    let (_, whole) = wide(size);
    let size = size * (most / whole.max(1.)).min(1.);
    let (all, whole) = wide(size);
    let high = font::line_height(size);
    // The middle of the letters lies on the circle.
    let mut along = -whole * 0.5;
    for (one, w) in all {
        let a = (along + w * 0.5) / r;
        along += w;
        let (turn, at) = if below {
            (-a, Point::new(o.x + a.sin() * r, o.y + a.cos() * r))
        } else {
            (a, Point::new(o.x + a.sin() * r, o.y - a.cos() * r))
        };
        let own = Rect::new(at.x - w * 0.5, at.y - high * 0.5, w, high);
        c.draw_rotated(around(at, high * 1.6), at, turn, 1., |c| {
            c.draw_text(
                &one,
                Point::new(own.x + size * 0.045, own.y),
                size,
                weight,
                ink,
            );
        });
    }
}

/// The words of a [`StickerMaker`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickerWords {
    /// The name of the picture.
    pub name: String,
    /// Back, again.
    pub tools: [String; 2],
    /// What the two fields are for.
    pub fields: [String; 2],
    /// The names of the shapes.
    pub shapes: [String; 6],
    /// The names of the signs.
    pub signs: [String; 8],
    /// A set of colors. `{}` is its number.
    pub colors: String,
}
impl Default for StickerWords {
    fn default() -> Self {
        Self {
            name: "Sticker".into(),
            tools: ["Undo", "Redo"].map(Into::into),
            fields: ["Words above", "Words below"].map(Into::into),
            shapes: ["Circle", "Seal", "Flower", "Six sides", "Shield", "Heart"].map(Into::into),
            signs: [
                "Mountains",
                "Boat",
                "Leaf",
                "Flash",
                "Star",
                "Cup",
                "Note",
                "Paw",
            ]
            .map(Into::into),
            colors: "Colors {}".into(),
        }
    }
}

const UNDO: usize = 0;
const REDO: usize = 1;
const SHAPE: usize = 10;
const SIGN: usize = 30;
const COLORS: usize = 50;

/// The picture and everything around it that is pressed.
struct Board {
    id: WidgetId,
    image: WidgetId,
    sticker: Sticker,
    words: StickerWords,
    controls: Controls,
    tools: Tools,
    can: [bool; 2],
    asked: Option<usize>,
    shown: Option<(Sticker, u32, Arc<ImageData>)>,
    picture: Rect,
    fields: Rect,
}
impl Board {
    fn wide(wide: f32, ctx: &UiContext<'_>) -> bool {
        wide >= ctx.theme.spacing.s8 * 17.
    }
    fn picture_side(wide: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        if Self::wide(wide, ctx) {
            (wide * 0.42).min(s.s8 * 9.5)
        } else {
            wide.min(s.s8 * 8.)
        }
    }
    fn side(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.control_heights.touch
    }
    /// The rows of the column with the choices: how high each is, for the width.
    fn row_high(count: usize, wide: f32, ctx: &UiContext<'_>) -> f32 {
        let (side, (per, _, gap)) = (Self::side(ctx), Self::row(count, wide, ctx));
        let lines = count.div_ceil(per) as f32;
        lines * side + (lines - 1.) * gap
    }
    /// How many stand beside each other, how wide each is, and the room between them. Rows are
    /// even, and fill the width of a phone.
    fn row(count: usize, wide: f32, ctx: &UiContext<'_>) -> (usize, f32, f32) {
        let s = ctx.theme.spacing;
        let (side, gap) = (
            Self::side(ctx),
            if ctx.compact { s.touch_gap } else { s.s1 },
        );
        let most = (((wide + gap) / (side + gap)).floor() as usize).clamp(1, count.max(1));
        let per = count.div_ceil(count.div_ceil(most)).max(1);
        let full = (wide + gap) / per as f32 - gap;
        (
            per,
            if ctx.compact {
                full
            } else {
                side.max(full.min(side * 1.4))
            },
            gap,
        )
    }
    fn fields_high(ctx: &UiContext<'_>) -> f32 {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        (font::line_height(t.type_scale.label) + s.s1 + ctx.control_height()) * 2. + s.s3
    }
    fn column_high(wide: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let rows = Self::row_high(6, wide, ctx) + Self::row_high(8, wide, ctx) * 2.;
        rows + s.s4 * 3. + Self::fields_high(ctx)
    }
    fn high(wide: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let (picture, tools) = (Self::picture_side(wide, ctx), ctx.control_height());
        if Self::wide(wide, ctx) {
            let column = wide - picture - s.s8;
            Self::column_high(column, ctx).max(picture + tools + s.s2)
        } else {
            picture + s.s2 + tools + s.s4 + Self::column_high(wide, ctx)
        }
    }
    fn lay(&mut self, r: Rect, ctx: &UiContext<'_>) -> Vec<LayoutNode> {
        let s = ctx.theme.spacing;
        self.controls.start();
        let side = Self::picture_side(r.width, ctx);
        let wide = Self::wide(r.width, ctx);
        let tools_high = ctx.control_height();
        let left = if wide { r.x } else { r.center().x - side * 0.5 };
        let block = side + s.s2 + tools_high;
        let top = if wide {
            r.y + ((r.height - block) * 0.5).max(0.)
        } else {
            r.y
        };
        self.picture = Rect::new(left, top, side, side);
        let icon = Glyph::Icon;
        let list = vec![
            Tool::new(
                UNDO,
                icon(IconName::Undo),
                &self.words.tools[0],
                self.can[0],
            ),
            Tool::new(
                REDO,
                icon(IconName::Redo),
                &self.words.tools[1],
                self.can[1],
            ),
        ];
        let gap = Tools::gap(ctx);
        let row_wide = tools_high * 2. + gap;
        let at = Rect::new(
            self.picture.center().x - row_wide * 0.5,
            self.picture.bottom() + s.s2,
            row_wide,
            tools_high,
        );
        let mut tools = std::mem::take(&mut self.tools);
        tools.lay(list, at, &mut self.controls, ctx);
        self.tools = tools;
        let column = if wide {
            let x = r.x + side + s.s8;
            Rect::new(x, r.y, r.right() - x, r.height)
        } else {
            let y = at.bottom() + s.s4;
            Rect::new(r.x, y, r.width, r.bottom() - y)
        };
        self.fields = Rect::new(column.x, column.y, column.width, Self::fields_high(ctx));
        let mut y = self.fields.bottom() + s.s4;
        let one = &self.sticker;
        let shapes = StickerShape::ALL.map(|x| x == one.shape);
        let signs = StickerSign::ALL.map(|x| x == one.sign);
        let colors = Sticker::palettes().map(|x| x == one.colors);
        let named: Vec<String> = (1..=8)
            .map(|n| self.words.colors.replace("{}", &n.to_string()))
            .collect();
        let rows: [(usize, &[bool], &[String]); 3] = [
            (SHAPE, &shapes, &self.words.shapes),
            (SIGN, &signs, &self.words.signs),
            (COLORS, &colors, &named),
        ];
        let side = Self::side(ctx);
        for (base, on, names) in rows {
            self.controls.next_row();
            let (per, broad, gap) = Self::row(on.len(), column.width, ctx);
            for (i, (on, name)) in on.iter().zip(names).enumerate() {
                let at = Rect::new(
                    column.x + (i % per) as f32 * (broad + gap),
                    y + (i / per) as f32 * (side + gap),
                    broad,
                    side,
                );
                let deed = Deed::Pick(*on);
                self.controls.add(base + i, at, name.as_str(), deed, true);
            }
            y += Self::row_high(on.len(), column.width, ctx) + s.s4;
        }
        self.controls.nodes()
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        let Act::Press(key) = act else { return };
        match key {
            UNDO | REDO => self.asked = Some(key),
            key if key >= COLORS => {
                if let Some(colors) = Sticker::palettes().get(key - COLORS) {
                    self.sticker.colors = *colors;
                }
            }
            key if key >= SIGN => {
                if let Some(sign) = StickerSign::ALL.get(key - SIGN) {
                    self.sticker.sign = *sign;
                }
            }
            key => {
                if let Some(shape) = StickerShape::ALL.get(key - SHAPE) {
                    self.sticker.shape = *shape;
                }
            }
        }
    }
}
impl Widget for Board {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, Self::high(c.max_width, ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let p = &ctx.theme.palette;
        let mut nodes = self.lay(r, ctx);
        let side = ((self.picture.width * 2.) as u32).max(16);
        let same = |s: &(Sticker, u32, _)| s.0 == self.sticker && s.1 == side;
        if !self.shown.as_ref().is_some_and(same) {
            let picture = Arc::new(self.sticker.picture(side));
            self.shown = Some((self.sticker.clone(), side, picture));
        }
        let said = format!("{}. {}", self.sticker.top, self.sticker.bottom);
        nodes.push(
            LayoutNode::new(
                self.image,
                &self.words.name,
                WidgetRole::Container,
                self.picture,
            )
            .with_semantics(
                Semantics::new(AccessRole::Image)
                    .named(self.words.name.as_str())
                    .described(said),
            ),
        );
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        well(c, self.picture, t);
        if let Some((.., picture)) = &self.shown {
            let r = self.picture.inset(Insets::all(s.s3));
            c.draw_shared_image(picture, r, r, CornerRadii::ZERO, 1.);
        }
        self.tools.paint(c, self.id, &self.controls, ctx);
        let round = CornerRadii::all(t.radii.md);
        let rows = [(SHAPE, 6), (SIGN, 8), (COLORS, 8)];
        let palettes = Sticker::palettes();
        for (base, count) in rows {
            for (i, palette) in palettes.iter().enumerate().take(count) {
                let r = self.controls.rect(base + i);
                let look = self.controls.look(self.id, base + i, ctx);
                let on = match base {
                    SHAPE => StickerShape::ALL[i] == self.sticker.shape,
                    SIGN => StickerSign::ALL[i] == self.sticker.sign,
                    _ => *palette == self.sticker.colors,
                };
                let fill = if on {
                    p.selected
                } else {
                    plate(look, p.surface, t)
                };
                c.fill_rounded_rect(r, round, fill);
                let edge = if on { p.accent } else { p.border };
                let width = if on { t.focus_width } else { t.border_width() };
                c.stroke_rounded_rect(r, round, width, edge);
                ring(c, r, round, look, t);
                let o = r.center();
                match base {
                    SHAPE => {
                        let k = r.height * 0.27;
                        let line: Vec<_> = StickerShape::ALL[i]
                            .outline()
                            .iter()
                            .map(|p| Point::new(o.x + p.x * k, o.y + p.y * k))
                            .collect();
                        c.fill_polygon(&line, if on { p.text } else { p.muted });
                    }
                    SIGN => {
                        let ink = if on { p.text } else { p.muted };
                        glyph(c, middle(r, s.s6), StickerSign::ALL[i].data(), 1., ink);
                    }
                    _ => {
                        let [edge, middle, words] = *palette;
                        c.fill_circle(o, r.height * 0.32, p.border_strong);
                        c.fill_circle(o, r.height * 0.32 - 1., edge);
                        c.fill_circle(o, r.height * 0.2, words);
                        c.fill_circle(o, r.height * 0.175, middle);
                    }
                }
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response
    }
    craft_access!();
}

/// Makes a sticker: words that run along its edge, a sign, a shape and colors, and the finished
/// picture beside them all the time.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut maker = StickerMaker::new(Sticker { top: "OLD MILL".into(), ..Sticker::default() });
/// maker.set_sticker(Sticker { shape: StickerShape::Heart, ..maker.sticker().clone() });
/// assert_eq!(maker.sticker().top, "OLD MILL");
/// ```
pub struct StickerMaker {
    id: WidgetId,
    board: Board,
    fields: [TextBox; 2],
    router: Router<usize>,
    now: Sticker,
    steps: Steps<Sticker>,
    /// The field whose letters belong to one step.
    typing: Option<usize>,
    changed: bool,
}
impl StickerMaker {
    /// Begins with this sticker.
    #[must_use]
    pub fn new(sticker: Sticker) -> Self {
        let words = StickerWords::default();
        let mut maker = Self {
            id: WidgetId::next(),
            board: Board {
                id: WidgetId::next(),
                image: WidgetId::next(),
                sticker: sticker.clone(),
                words: words.clone(),
                controls: Controls::default(),
                tools: Tools::default(),
                can: [false; 2],
                asked: None,
                shown: None,
                picture: Rect::ZERO,
                fields: Rect::ZERO,
            },
            fields: [TextBox::new(), TextBox::new()],
            router: Router::new(),
            now: sticker,
            steps: Steps::new(),
            typing: None,
            changed: false,
        };
        maker.name_fields();
        maker.restored();
        maker.changed = false;
        maker
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: StickerWords) -> Self {
        self.board.words = words;
        self.name_fields();
        self
    }
    fn name_fields(&mut self) {
        let words = &self.board.words.fields;
        self.fields = [0, 1].map(|i| TextBox::new().with_label(words[i].as_str()));
        for (field, value) in self
            .fields
            .iter_mut()
            .zip([&self.now.top, &self.now.bottom])
        {
            field.set_value(value.as_str());
        }
    }
    /// The sticker as it is.
    #[must_use]
    pub fn sticker(&self) -> &Sticker {
        &self.now
    }
    /// Shows another sticker. It is a step a person can take back.
    pub fn set_sticker(&mut self, sticker: Sticker) {
        let before = std::mem::replace(&mut self.now, sticker);
        self.steps.keep(before, &self.now);
        let changed = self.changed;
        self.restored();
        self.changed = changed;
    }
    /// Whether a person changed something since the last time.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    step_methods!(now);

    fn restored(&mut self) {
        self.board.sticker = self.now.clone();
        for (field, value) in self
            .fields
            .iter_mut()
            .zip([&self.now.top, &self.now.bottom])
        {
            if field.value() != value.as_str() {
                field.set_value(value.as_str());
            }
        }
        self.typing = None;
        self.changed = true;
    }
    /// Takes over what the board or a field was told.
    fn gather(&mut self) {
        if let Some(key) = self.board.asked.take() {
            if key == UNDO {
                self.undo();
            } else {
                self.redo();
            }
            return;
        }
        let mut next = self.board.sticker.clone();
        next.top = self.fields[0].value().to_owned();
        next.bottom = self.fields[1].value().to_owned();
        if next == self.now {
            return;
        }
        let typed = if next.top != self.now.top {
            Some(0)
        } else if next.bottom != self.now.bottom {
            Some(1)
        } else {
            None
        };
        let before = std::mem::replace(&mut self.now, next);
        // Letters in one field are one step.
        if typed.is_none() || typed != self.typing {
            self.steps.keep(before, &self.now);
        }
        self.typing = typed;
        self.board.sticker = self.now.clone();
        self.changed = true;
    }
}
const BOARD: usize = 2;
impl Widget for StickerMaker {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let wide = c.max_width.min(ctx.theme.spacing.s8 * 26.);
        c.constrain(Size::new(wide, Board::high(wide, ctx)))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.board.can = [self.can_undo(), self.can_redo()];
        let own = self.router.child_ctx(self.id, &BOARD, self.board.id, ctx);
        let board = self.board.layout(r, &own);
        let words = font::line_height(t.type_scale.label) + s.s1;
        let high = ctx.control_height();
        let mut y = self.board.fields.y;
        let mut nodes = Vec::new();
        for (i, field) in self.fields.iter_mut().enumerate() {
            let at = Rect::new(
                self.board.fields.x,
                y + words,
                self.board.fields.width,
                high,
            );
            let own = self.router.child_ctx(self.id, &i, field.id(), ctx);
            nodes.push(field.layout(at, &own));
            y += words + high + s.s3;
        }
        nodes.push(board);
        frame(self.id, &self.board.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let own = self.router.child_ctx(self.id, &BOARD, self.board.id, ctx);
        self.board.paint(c, &own);
        let size = t.type_scale.label;
        let words = font::line_height(size);
        for (i, field) in self.fields.iter().enumerate() {
            let r = field.bounds();
            let at = Rect::new(r.x, r.y - words - s.s1, r.width, words);
            let name = &self.board.words.fields[i];
            line_label(c, at, name, size, FontWeight::Medium, p.muted, false);
            let own = self.router.child_ctx(self.id, &i, field.id(), ctx);
            field.paint(c, &own);
        }
    }
    fn wants_tick(&self) -> bool {
        self.fields.iter().any(Widget::wants_tick)
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.fields
            .iter()
            .filter_map(Widget::tick_interval_ms)
            .reduce(f32::min)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let i = *self.router.focused()?;
        let field = self.fields.get(i)?;
        field.ime_cursor_rect(&self.router.child_ctx(self.id, &i, field.id(), ctx))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let in_text = self.router.focused().is_some_and(|i| *i < BOARD);
        if let (Some(back), true, false) = (undo_key(e), ctx.is_focused(self.id), in_text) {
            let done = if back { self.undo() } else { self.redo() };
            return if done {
                EventResponse::HANDLED_REPAINT
            } else {
                EventResponse::IGNORED
            };
        }
        let all = self.board.fields;
        let ground = Rect::new(all.x - 1e4, all.y - 1e4, 3e4, 3e4);
        let [a, b] = &mut self.fields;
        let mut items = [
            RouteItem::leaf(BOARD, ground, &mut self.board),
            RouteItem::leaf(0, a.bounds(), a),
            RouteItem::leaf(1, b.bounds(), b),
        ];
        let mut response = self.router.route(self.id, &mut items, e, ctx);
        let before = self.now.clone();
        self.gather();
        response.needs_repaint |= before != self.now;
        response.request_tick |= self.wants_tick();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        for i in 0..self.fields.len() {
            if self.fields[i].id() == id {
                self.router.set_focused(Some(i));
                let own = self.router.child_ctx(self.id, &i, id, ctx);
                let response = self.fields[i].handle_accessibility_action(id, action, &own);
                self.gather();
                return response;
            }
        }
        let own = self.router.child_ctx(self.id, &BOARD, self.board.id, ctx);
        let response = self.board.handle_accessibility_action(id, action, &own);
        if response.handled {
            self.router.set_focused(Some(BOARD));
        }
        self.gather();
        response
    }
}
