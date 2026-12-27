//! A page of named measurements. Only visible rows format numbers and enter the tree.

use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    Theme, UiContext, Widget, WidgetId, WidgetRole, font,
    theme_presets::data_color,
    widgets::{Control, label, line_label},
};
mod box_plot;
mod csv;
mod details;
mod flows;
mod funnel;
mod goals;
mod legend;
mod periods;
mod state;
mod trends;
mod waterfall;

pub use state::SeriesState;

#[derive(Default)]
struct Numbers {
    csv: bool,
    full: bool,
    signs: Option<[char; 2]>,
    unit: String,
    custom: Option<Box<dyn Fn(f64) -> String>>,
}
impl Numbers {
    fn number(&self, v: f64) -> String {
        if !v.is_finite() {
            return "—".into();
        }
        if self.csv {
            return v.to_string();
        }
        let signs = self
            .signs
            .unwrap_or_else(|| crate::locale::current().separators);
        if self.full {
            let plain = v.to_string();
            let digits = plain
                .split_once('.')
                .map_or(0, |(_, fraction)| fraction.len());
            return super::write_number(v, digits, signs);
        }
        let mut text = super::write_number(v, 2, signs);
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with(signs[1]) {
            text.pop();
        }
        text
    }
    fn value(&self, v: f64) -> String {
        if !v.is_finite() {
            return "—".into();
        }
        if let Some(custom) = &self.custom {
            return custom(v);
        }
        let mut text = self.number(v);
        if !self.unit.is_empty() {
            text.push(' ');
            text.push_str(&self.unit);
        }
        text
    }
}

trait Mark {
    fn flow(&self) -> Option<&flows::Flow> {
        None
    }
    fn gap(&self) -> Option<f64> {
        None
    }
    fn note(&self, _: &Numbers) -> String {
        String::new()
    }
    fn summary(&self, f: &Numbers) -> String;
    fn fields(&self, f: &Numbers) -> Vec<(&'static str, String)>;
    fn draw(&self, c: &mut Canvas<'_>, plot: Plot<'_>);
}

struct Row {
    hidden: bool,
    source: usize,
    name: String,
    mark: Option<Box<dyn Mark>>,
}
impl Row {
    fn new(name: impl Into<String>, mark: Option<impl Mark + 'static>) -> Self {
        Self {
            hidden: false,
            source: 0,
            name: name.into(),
            mark: mark.map(|m| Box::new(m) as Box<dyn Mark>),
        }
    }
    fn summary(&self, f: &Numbers) -> String {
        if self.hidden {
            return "Hidden".into();
        }
        self.mark
            .as_ref()
            .map_or_else(|| "No data".into(), |m| m.summary(f))
    }
}
struct Plot<'a> {
    r: Rect,
    t: &'a Theme,
    ink: Color,
}
impl Plot<'_> {
    fn x(&self, f: f32) -> f32 {
        self.r.x + f * self.r.width
    }
    fn bar(&self, c: &mut Canvas<'_>, a: f32, b: f32, h: f32, ink: Color) {
        let r = Rect::new(
            self.x(a.min(b)),
            self.r.center().y - h / 2.,
            (a - b).abs() * self.r.width,
            h,
        );
        if !r.is_empty() {
            c.fill_rounded_rect(
                r,
                CornerRadii::all(self.t.radii.xs.min(h / 2.).min(r.width / 2.)),
                ink,
            );
        }
    }
    fn tick(&self, c: &mut Canvas<'_>, f: f32, ink: Color) {
        let w = self.t.spacing.s0_5;
        c.fill_rect(
            Rect::new(self.x(f) - w / 2., self.r.y, w, self.r.height),
            ink,
        );
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Row(usize),
    Switch(usize),
    ShowAll,
    Previous,
    Next,
}

/// A paged chart and its accessible table. The row order is the input order.
/// Arrows inspect, Home and End jump, Enter or a tap activates the current row.
pub struct SeriesChart {
    control: Control,
    state: SeriesState,
    legend_ids: WidgetId,
    legend_enabled: bool,
    key_width: f32,
    key_offset: f32,
    row_ids: WidgetId,
    title: String,
    title_size: Option<f32>,
    title_shown: bool,
    legend: String,
    rows: Vec<Row>,
    details: details::Details,
    numbers: Numbers,
    preview: bool,
    show_id: WidgetId,
    ribbons: Option<Rect>,
    cursor: Option<trends::Cursor>,
    chosen: bool,
    note_width: bool,
    current: usize,
    first: usize,
    visible: Vec<Rect>,
    pages: [Rect; 2],
    down: Option<Hit>,
    hover: Option<Hit>,
    pressed: Option<usize>,
}
impl SeriesChart {
    fn new(title: impl Into<String>, legend: impl Into<String>, mut rows: Vec<Row>) -> Self {
        for (i, r) in rows.iter_mut().enumerate() {
            r.source = i;
        }
        Self {
            control: Control::new(),
            state: SeriesState::Ready,
            legend_ids: WidgetId::next(),
            legend_enabled: false,
            key_width: 0.,
            key_offset: 0.,
            row_ids: WidgetId::next(),
            title: title.into(),
            title_size: None,
            title_shown: true,
            legend: legend.into(),
            rows,
            details: details::Details::new(),
            numbers: Numbers::default(),
            preview: false,
            show_id: WidgetId::next(),
            ribbons: None,
            cursor: None,
            chosen: false,
            note_width: false,
            current: 0,
            first: 0,
            visible: vec![],
            pages: [Rect::ZERO; 2],
            down: None,
            hover: None,
            pressed: None,
        }
    }
    /// Writes the title in another size, such as `theme.type_scale.copy_lg` in a small card.
    /// Without this it is a heading.
    #[must_use]
    pub fn with_title_size(mut self, size: f32) -> Self {
        self.title_size = Some(size);
        self
    }
    /// Leaves the title out where the app already wrote one above the chart. A screen reader
    /// still says it as the name of the table.
    #[must_use]
    pub fn without_title(mut self) -> Self {
        self.title_shown = false;
        self
    }
    /// Overrides regional grouping and decimal separators.
    #[must_use]
    pub fn with_separators(mut self, group: char, point: char) -> Self {
        self.numbers.signs = Some([group, point]);
        self
    }
    /// Appends a unit to the formatted measurements.
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.numbers.unit = unit.into();
        self
    }
    /// Replaces the number and unit formatter, including in the accessible table.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f64) -> String + 'static) -> Self {
        self.numbers.custom = Some(Box::new(format));
        self
    }
    /// Original index of the inspected measurement, or none until a choice is made.
    pub fn active(&self) -> Option<usize> {
        self.chosen.then(|| self.rows[self.current].source)
    }
    /// Takes the last row activated by tap, click, keyboard or assistive technology.
    pub fn take_pressed(&mut self) -> Option<usize> {
        self.pressed.take()
    }
    /// Hit area of a row on the current page, after layout.
    pub fn row_bounds(&self, index: usize) -> Option<Rect> {
        self.page()
            .find(|i| self.rows[*i].source == index)
            .map(|i| self.content(self.visible[i - self.first]))
    }
    fn page(&self) -> std::ops::Range<usize> {
        self.first..self.first + self.visible.len()
    }
    fn title_size(&self, t: &Theme) -> f32 {
        // The words of an app may ask for anything. Text that cannot be read helps nobody.
        self.title_size
            .filter(|size| size.is_finite())
            .map_or(t.type_scale.heading, |size| size.max(t.type_scale.label))
    }
    /// The line of the title and the gap below it.
    fn title_height(&self, t: &Theme) -> f32 {
        if self.title_shown {
            font::line_height(self.title_size(t)) + t.spacing.s1
        } else {
            0.
        }
    }
    fn header(&self, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        (self.title_height(t) + font::line_height(t.type_scale.label)).max(ctx.control_height())
            + t.spacing.s4
    }
    fn shown(&self) -> usize {
        if self.preview { 5 } else { self.rows.len() }
    }
    fn height(&self, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        if self.ribbons.is_some() {
            return ctx.control_height() + t.spacing.s8 + t.spacing.s2;
        }
        (font::line_height(t.type_scale.copy) + t.spacing.s6 + t.spacing.s4)
            .max(ctx.control_height())
    }
    fn hit(&self, p: Point) -> Option<Hit> {
        if self.preview && self.pages[0].contains_half_open(p) {
            return Some(Hit::ShowAll);
        }
        if self.pages[0].contains_half_open(p) && self.first > 0 {
            return Some(Hit::Previous);
        }
        if self.pages[1].contains_half_open(p) && self.page().end < self.rows.len() {
            return Some(Hit::Next);
        }
        self.visible.iter().enumerate().find_map(|(j, &r)| {
            let i = self.first + j;
            if self.legend_enabled && self.key_bounds(r).contains_half_open(p) {
                Some(Hit::Switch(i))
            } else if self.content(r).contains_half_open(p) {
                Some(if self.rows[i].hidden {
                    Hit::Switch(i)
                } else {
                    Hit::Row(i)
                })
            } else {
                None
            }
        })
    }
    fn action(&mut self, hit: Hit, activate: bool) {
        let n = self.visible.len();
        if hit == Hit::ShowAll {
            self.preview = false;
            self.hover = None;
            return;
        }
        self.chosen = true;
        self.current = match hit {
            Hit::Switch(i) => {
                self.rows[i].hidden = !self.rows[i].hidden;
                self.details.index = None;
                i
            }
            Hit::Row(i) => {
                if activate && !self.rows[i].hidden {
                    self.pressed = Some(self.rows[i].source);
                }
                i
            }
            Hit::ShowAll => self.current,
            Hit::Previous => self.current.saturating_sub(n),
            Hit::Next => (self.current + n).min(self.rows.len() - 1),
        };
        if self.current >= n {
            self.preview = false;
        }
        self.hover = None;
    }
    fn row_id(&self, i: usize) -> WidgetId {
        self.row_ids.derived(i as u32)
    }
    fn paint_row(&self, c: &mut Canvas<'_>, i: usize, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        if self.legend_enabled {
            self.paint_key(c, i, r, t);
        }
        let r = self.content(r);
        let row = &self.rows[i];
        let s = t.spacing;
        let p = &t.palette;
        let active = self.current == i && (self.chosen || ctx.is_focus_visible(self.id()));
        let hit = Some(Hit::Row(i));
        let bg = if self.down == hit {
            p.press
        } else if self.hover == hit {
            p.hover
        } else if active {
            p.selected
        } else {
            p.surface
        };
        c.fill_rounded_rect(r, CornerRadii::all(t.radii.md), bg);
        if active {
            c.fill_rounded_rect(
                Rect::new(r.x, r.y + s.s2, s.s1, (r.height - 2. * s.s2).max(0.)),
                CornerRadii::all(s.s0_5),
                p.accent_ink,
            );
        }
        let mut inner = r.inset(Insets::symmetric(
            s.s3,
            if self.ribbons.is_some() {
                (r.height - font::line_height(t.type_scale.copy)).max(0.) / 2.
            } else {
                s.s1_5
            },
        ));
        if let Some(flow) = row.mark.as_ref().and_then(|m| m.flow()) {
            c.fill_circle(
                Point::new(inner.x + s.s1, inner.center().y),
                s.s1,
                data_color(t, flow.color),
            );
            inner.x += s.s4;
            inner.width = (inner.width - s.s4).max(0.);
        }
        let size = t.type_scale.copy;
        let text = row.summary(&self.numbers);
        let weight = FontWeight::SemiBold;
        let w = font::measure_text(&text, size, weight)
            .width
            .min(inner.width * 0.7);
        let h = font::line_height(size).min(inner.height);
        label(
            c,
            Rect::new(inner.x, inner.y, (inner.width - w - s.s2).max(0.), h),
            &row.name,
            size,
            p.text,
            false,
        );
        line_label(
            c,
            Rect::new(inner.right() - w, inner.y, w, h),
            &text,
            size,
            weight,
            if active { p.accent_ink } else { p.text },
            false,
        );
        if row.hidden {
            return;
        }
        if let Some(mark) = &row.mark {
            let y = inner.y + h + s.s1;
            let mut r = Rect::new(inner.x, y, inner.width, (inner.bottom() - y).max(0.));
            if self.note_width {
                let width = (s.s8 * 3.).min(r.width * 0.42);
                let note = Rect::new(r.right() - width, r.y, width, r.height);
                r.width = (r.width - width - s.s2).max(0.);
                if mark.gap() == Some(0.) {
                    let mid = Point::new(note.right() - s.s2, note.center().y);
                    let a = Point::new(mid.x - s.s1, mid.y);
                    let b = Point::new(mid.x, mid.y + s.s1);
                    c.draw_line(a, b, s.s0_5, p.muted);
                    c.draw_line(b, Point::new(mid.x + s.s2, mid.y - s.s1), s.s0_5, p.muted);
                } else {
                    let text = mark.note(&self.numbers);
                    let w = font::measure_text(&text, t.type_scale.label, FontWeight::Medium)
                        .width
                        .min(note.width);
                    label(
                        c,
                        Rect::new(note.right() - w, note.y, w, note.height),
                        &text,
                        t.type_scale.label,
                        p.muted,
                        false,
                    );
                }
            }
            if !r.is_empty() {
                mark.draw(
                    c,
                    Plot {
                        r,
                        t,
                        ink: data_color(t, 0),
                    },
                );
            }
        }
    }
}
impl Widget for SeriesChart {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let width = if c.max_width.is_finite() {
            c.max_width
        } else {
            s.s8 * 14.
        };
        let height = if self.ready() {
            let n = self.shown() as f32;
            self.header(ctx) + n * self.height(ctx) + (n - 1.) * s.touch_gap
        } else {
            self.state_height(width, ctx.theme)
        };
        c.constrain(Size::new(width, height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        self.control.bounds = r;
        if !self.ready() {
            return self.state_node(r, t);
        }
        let s = t.spacing;
        let gap = s.touch_gap;
        self.key_width = if self.legend_enabled {
            ctx.control_height()
        } else {
            0.
        };
        self.key_offset = if self.legend_enabled {
            self.key_width + gap
        } else {
            0.
        };
        let y = r.y + self.header(ctx);
        let room = (r.bottom() - y).max(0.);
        let count = self
            .shown()
            .max(1)
            .min((((room + gap) / (self.height(ctx) + gap)).floor() as usize).max(1));
        self.first = self.current / count * count;
        let n = count.min(self.rows.len() - self.first);
        let h = ((room + gap) / count.min(self.rows.len().max(1)) as f32 - gap)
            .min(self.height(ctx) + s.s4)
            .max(0.);
        let (y, h) = if self.ribbons.is_some() {
            let row = ctx.control_height().min(h);
            let height = (h - row) * n as f32;
            self.ribbons = Some(Rect::new(r.x, y, r.width, (height - gap).max(0.)));
            (y + height, row)
        } else {
            (y, h)
        };
        self.visible = (0..n)
            .map(|j| Rect::new(r.x, y + j as f32 * (h + gap), r.width, h))
            .collect();
        let size = ctx.control_height();
        self.pages = if self.preview {
            let width = (font::measure_text("Show all", t.type_scale.copy, FontWeight::Medium)
                .width
                + s.s6)
                .min(r.width);
            [Rect::new(r.right() - width, r.y, width, size), Rect::ZERO]
        } else if count < self.rows.len() && r.width >= 2. * size + gap {
            [
                Rect::new(r.right() - 2. * size - gap, r.y, size, size),
                Rect::new(r.right() - size, r.y, size, size),
            ]
        } else {
            [Rect::ZERO; 2]
        };
        let row = &self.rows[self.current];
        let sem = Semantics::new(AccessRole::Table)
            .named(&self.title)
            .described(self.caption())
            .with_text_value(format!("{}, {}", row.name, row.summary(&self.numbers)))
            .with_actions(&[
                AccessActionKind::Focus,
                AccessActionKind::Press,
                AccessActionKind::Increment,
                AccessActionKind::Decrement,
            ]);
        let mut root = LayoutNode::new(self.id(), "SeriesChart", WidgetRole::Control, r)
            .with_interactive(n > 0)
            .with_semantics(sem)
            .with_contrast(t.palette.text, t.palette.surface, false);
        if self.preview {
            root.children.push(
                LayoutNode::new(self.show_id, "Show all", WidgetRole::Control, self.pages[0])
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named("Show all")
                            .described("Show all routes with Page Down")
                            .with_actions(&[AccessActionKind::Press]),
                    ),
            );
        }
        for i in self.page() {
            let row = &self.rows[i];
            let bounds = self.visible[i - self.first];
            let mut node =
                LayoutNode::new(self.row_id(i), "Measurement", WidgetRole::Container, bounds)
                    .with_semantics(
                        Semantics::new(AccessRole::Row)
                            .named(&row.name)
                            .with_text_value(self.spoken(i))
                            .selected(self.chosen && i == self.current)
                            .with_place(i + 1, self.rows.len())
                            .with_actions(if self.cursor.is_some() {
                                &[
                                    AccessActionKind::Focus,
                                    AccessActionKind::Press,
                                    AccessActionKind::Increment,
                                    AccessActionKind::Decrement,
                                ]
                            } else {
                                &[AccessActionKind::Focus, AccessActionKind::Press]
                            }),
                    );
            if self.legend_enabled {
                node.children.push(
                    LayoutNode::new(
                        self.key_id(i),
                        "Series visibility",
                        WidgetRole::Control,
                        self.key_bounds(bounds),
                    )
                    .with_semantics(
                        Semantics::new(AccessRole::Checkbox)
                            .named(&row.name)
                            .checked(!row.hidden)
                            .with_actions(&[AccessActionKind::Press]),
                    ),
                );
            }
            let bounds = self.content(bounds);
            let cells = if row.hidden {
                vec!["Hidden".into()]
            } else {
                row.mark.as_ref().map_or_else(
                    || vec!["No data".into()],
                    |m| {
                        m.fields(&self.numbers)
                            .into_iter()
                            .map(|(k, v)| format!("{k} {v}").trim().to_owned())
                            .collect()
                    },
                )
            };
            let width = bounds.width / (cells.len() + 1) as f32;
            for (j, name) in std::iter::once(row.name.clone()).chain(cells).enumerate() {
                let cell = Rect::new(bounds.x + j as f32 * width, bounds.y, width, bounds.height);
                node.children.push(
                    LayoutNode::new(self.id(), "Value", WidgetRole::Container, cell)
                        .with_semantics(Semantics::new(AccessRole::Cell).named(name)),
                );
            }
            root.children.push(node);
        }
        self.layout_details(&mut root, t);
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let r = self.control.bounds;
        c.push_clip(r);
        let w = if self.pages[0].is_empty() {
            r.width
        } else {
            (self.pages[0].x - r.x - s.s2).max(0.)
        };
        let h = self.title_height(t);
        if self.title_shown {
            line_label(
                c,
                Rect::new(r.x, r.y, w, h - s.s1),
                &self.title,
                self.title_size(t),
                FontWeight::SemiBold,
                p.text,
                false,
            );
        }
        if !self.ready() {
            self.paint_state(c, ctx, h);
            c.pop_clip();
            return;
        }
        let detail = if self.cursor.is_some() || self.pages[0].is_empty() {
            self.caption()
        } else {
            let count = format!(
                "{}–{} of {}",
                self.first + 1,
                self.page().end,
                self.rows.len()
            );
            let full = format!("{count} · {}", self.legend);
            if font::measure_text(&full, t.type_scale.label, FontWeight::Medium).width <= w {
                full
            } else {
                count
            }
        };
        // Alone, this line stands in the middle of the buttons beside it.
        let beside = if self.title_shown {
            0.
        } else {
            ((self.pages[0].height - font::line_height(t.type_scale.label)) * 0.5).max(0.)
        };
        label(
            c,
            Rect::new(
                r.x,
                r.y + h + beside,
                w,
                font::line_height(t.type_scale.label),
            ),
            &detail,
            t.type_scale.label,
            p.muted,
            false,
        );
        for (j, b) in self.pages.iter().enumerate() {
            if b.is_empty() {
                continue;
            }
            if self.preview {
                c.fill_rounded_rect(
                    *b,
                    CornerRadii::all(t.radii.control()),
                    if self.down == Some(Hit::ShowAll) {
                        p.press
                    } else if self.hover == Some(Hit::ShowAll) {
                        p.hover
                    } else {
                        p.surface_sunken
                    },
                );
                label(c, *b, "Show all", t.type_scale.copy, p.text, true);
                continue;
            }
            let hit = if j == 0 { Hit::Previous } else { Hit::Next };
            let enabled = self.hit(b.center()).is_some();
            c.fill_rounded_rect(
                *b,
                CornerRadii::all(t.radii.control()),
                if self.down == Some(hit) {
                    p.press
                } else if self.hover == Some(hit) {
                    p.hover
                } else {
                    p.surface_sunken
                },
            );
            let mid = b.center();
            let dx = if j == 0 { -s.s0_5 } else { s.s0_5 };
            for dy in [-s.s1, s.s1] {
                c.draw_line(
                    Point::new(mid.x - dx, mid.y + dy),
                    Point::new(mid.x + dx, mid.y),
                    s.s0_5,
                    if enabled { p.text } else { p.border_strong },
                );
            }
        }
        if let Some(area) = self.ribbons.filter(|r| !r.is_empty()) {
            self.draw_flows(c, ctx, area);
        }
        for i in self.page() {
            self.paint_row(c, i, self.visible[i - self.first], ctx);
        }
        c.pop_clip();
        self.paint_details(c, ctx);
        self.control.focus(c, ctx);
        if ctx.is_focused(self.id()) {
            if let Some(b) = self
                .current
                .checked_sub(self.first)
                .and_then(|j| self.visible.get(j))
                .copied()
            {
                c.mark_focus(b);
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.ready() {
            return EventResponse::IGNORED;
        }
        let previous_tip = self.details.index;
        match e {
            Event::PointerMove(pos)
                if !e
                    .pointer_info()
                    .is_some_and(|info| info.kind == crate::input::PointerKind::Touch) =>
            {
                self.details.index = match self.hit(*pos) {
                    Some(Hit::Row(i)) => Some(i),
                    _ => None,
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.details.index = match self.hit(*pos) {
                    Some(Hit::Row(i)) => Some(i),
                    _ => None,
                }
            }
            Event::FocusLost => self.details.index = None,
            Event::KeyDown {
                key: Key::Escape, ..
            } if previous_tip.is_some() => {
                self.details.index = None;
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        let old = (
            self.down,
            self.hover,
            self.sample(),
            self.cursor.as_ref().is_some_and(trends::Cursor::live),
        );
        if let Some(cursor) = &self.cursor {
            match e {
                Event::PointerMove(pos)
                | Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    ..
                } if matches!(self.hit(*pos), Some(Hit::Row(_))) => {
                    let plot = self
                        .content(self.control.bounds)
                        .inset(Insets::symmetric(ctx.theme.spacing.s3, 0.));
                    cursor.seek((pos.x - plot.x) / plot.width);
                }
                Event::FocusLost => cursor.reset(),
                Event::PointerMove(_)
                    if !e
                        .pointer_info()
                        .is_some_and(|info| info.kind == crate::input::PointerKind::Touch)
                        && !self.chosen =>
                {
                    cursor.reset()
                }
                Event::KeyDown {
                    key: Key::ArrowLeft | Key::ArrowRight,
                    ..
                } if ctx.is_focused(self.id()) => {
                    self.details.index = Some(self.current);
                    cursor.step(matches!(
                        e,
                        Event::KeyDown {
                            key: Key::ArrowRight,
                            ..
                        }
                    ));
                    return EventResponse::HANDLED_REPAINT;
                }
                _ => {}
            }
        }
        let (mut response, click) = self.control.handle(e, ctx);
        match e {
            Event::PointerDown {
                button: MouseButton::Left,
                pos,
                ..
            } => self.down = self.hit(*pos),
            Event::PointerMove(pos) => self.hover = self.hit(*pos),
            Event::PointerUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                if let Some(hit) = self
                    .down
                    .take()
                    .filter(|h| click && self.hit(*pos) == Some(*h))
                {
                    self.action(hit, true);
                }
            }
            Event::FocusLost => {
                self.down = None;
                self.hover = None;
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let last = self.rows.len() - 1;
                let hit = match key {
                    Key::ArrowDown | Key::ArrowRight => Hit::Row((self.current + 1).min(last)),
                    Key::ArrowUp | Key::ArrowLeft => Hit::Row(self.current.saturating_sub(1)),
                    Key::PageUp => Hit::Previous,
                    Key::PageDown if self.preview => Hit::ShowAll,
                    Key::PageDown => Hit::Next,
                    Key::Home => Hit::Row(0),
                    Key::End => Hit::Row(last),
                    Key::Character(' ') if self.legend_enabled => Hit::Switch(self.current),
                    Key::Enter if self.rows[self.current].hidden => Hit::Switch(self.current),
                    Key::Enter | Key::Character(' ') => Hit::Row(self.current),
                    _ => return EventResponse::IGNORED,
                };
                self.action(hit, click);
                self.details.index = (!matches!(hit, Hit::Switch(_))).then_some(self.current);
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        response.needs_repaint |= previous_tip != self.details.index;
        response.needs_repaint |= old
            != (
                self.down,
                self.hover,
                self.sample(),
                self.cursor.as_ref().is_some_and(trends::Cursor::live),
            );
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if !self.ready() {
            return EventResponse::IGNORED;
        }
        if let Some(cursor) = &self.cursor {
            if matches!(a, AccessAction::Increment | AccessAction::Decrement)
                && self.page().any(|i| self.row_id(i) == target)
            {
                cursor.step(*a == AccessAction::Increment);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        if self.legend_enabled && *a == AccessAction::Press {
            if let Some(i) = self.page().find(|&i| self.key_id(i) == target) {
                self.action(Hit::Switch(i), false);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        if self.preview && target == self.show_id && *a == AccessAction::Press {
            self.action(Hit::ShowAll, true);
            return EventResponse::HANDLED_REPAINT;
        }
        let dest = if target == self.id() {
            match a {
                AccessAction::Increment => Some((self.current + 1).min(self.rows.len() - 1)),
                AccessAction::Decrement => Some(self.current.saturating_sub(1)),
                AccessAction::Press | AccessAction::Focus => Some(self.current),
                _ => None,
            }
        } else if matches!(a, AccessAction::Press | AccessAction::Focus) {
            self.page().find(|i| self.row_id(*i) == target)
        } else {
            None
        };
        if let Some(i) = dest {
            self.action(Hit::Row(i), *a == AccessAction::Press);
            EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            }
        } else {
            crate::widget::keyboard_action(self, target, a, ctx)
        }
    }
}

/// A common linear axis, including for data on both sides of zero.
#[derive(Clone, Copy)]
struct Scale(f64, f64);
impl Scale {
    fn new(values: impl Iterator<Item = f64>) -> Self {
        values
            .filter(|v| v.is_finite())
            .fold(Self(f64::INFINITY, f64::NEG_INFINITY), |Self(lo, hi), v| {
                Self(lo.min(v), hi.max(v))
            })
    }
    fn at(self, v: f64) -> f32 {
        let Self(lo, hi) = self;
        if hi <= lo {
            return 0.5;
        }
        let k = if (hi - lo).is_finite() { 1. } else { 0.5 };
        ((v * k - lo * k) / (hi * k - lo * k)) as f32
    }
}
impl Numbers {
    fn signed(&self, v: f64) -> String {
        let value = self.value(v);
        if !self.csv && v > 0. && v.is_finite() {
            format!("+{value}")
        } else {
            value
        }
    }
}
