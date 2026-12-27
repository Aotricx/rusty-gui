//! [`DiagramEditor`]: the canvas plus toolbar, property panel and view controls.

use super::editor::{
    Align, DiagramMessage, DiagramProgram, DiagramState, Layers, Style, StyleProp, Tool, ZOrder,
};
use super::render::{parse_color, themed};
use super::scene::{Element, ElementKind, Scene};
use crate::event::{DialogOutcome, DialogRequestId};
use crate::graphics::{
    Fill, Frame, Geometry, LineCap, LineJoin, Path, PathBuilder, Stroke, Transform2D, VectorCanvas,
};
use crate::platform::WindowHandle;
use crate::platform::dialogs::{FileDialog, FileFilter};
use crate::theme::ThemeMode;
use crate::{
    Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight, Key, LayoutNode,
    MouseButton, OverlapPolicy, Point, Rect, Size, UiContext, Widget, WidgetId, WidgetRole,
};
use std::cell::RefCell;

mod ask;
mod more;
pub use ask::{paint_link_address, paint_link_mark};
use more::{Over, Paint, Sign};

/// A line from one unit-square point to another.
type Segment = ((f32, f32), (f32, f32));

/// Stroke colors offered by the panel.
pub const STROKE_COLORS: [&str; 5] = ["#1e1e1e", "#e03131", "#2f9e44", "#1971c2", "#f08c00"];
/// Fill colors offered by the panel.
pub const BACKGROUND_COLORS: [&str; 6] = [
    "transparent",
    "#ffc9c9",
    "#b2f2bb",
    "#a5d8ff",
    "#ffec99",
    "#e9ecef",
];
/// Spoken names of [`STROKE_COLORS`].
const STROKE_NAMES: [&str; 5] = ["black", "red", "green", "blue", "orange"];
/// Spoken names of [`BACKGROUND_COLORS`].
const BACKGROUND_NAMES: [&str; 6] = [
    "transparent",
    "light red",
    "light green",
    "light blue",
    "light yellow",
    "light gray",
];

#[derive(Clone, Debug, PartialEq)]
enum Action {
    Tool(Tool),
    Undo,
    Redo,
    ZoomOut,
    ZoomIn,
    ZoomReset,
    ZoomFit,
    Style(StyleProp),
    Order(ZOrder),
    Duplicate,
    Delete,
    Group,
    Ungroup,
    Align(Align),
    Distribute(bool),
    Flip(bool),
    Lock,
    Color(Paint),
    Properties,
}

#[derive(Clone, Debug, PartialEq)]
enum Glyph {
    Sliders,
    Tool(Tool),
    Undo,
    Redo,
    Minus,
    Plus,
    Fit,
    Text(String),
    Width(f32),
    Dash(u8),
    Rough(u8),
    Fill(u8),
    Sharp,
    Round,
    Order(ZOrder),
    Duplicate,
    Trash,
    Group,
    Ungroup,
    Swatch(String),
    Sign(Sign),
}

#[derive(Clone, Debug, PartialEq)]
struct Item {
    rect: Rect,
    action: Action,
    label: String,
    glyph: Glyph,
    selected: bool,
    enabled: bool,
    /// `false` while the item is scrolled out of its panel.
    shown: bool,
}

#[derive(Clone, Debug)]
struct Panel {
    name: &'static str,
    rect: Rect,
    items: Vec<Item>,
    /// How far the panel can scroll; zero when everything fits.
    max_scroll: f32,
    /// How far it is scrolled.
    scroll: f32,
}

struct Metrics {
    size: f32,
    gap: f32,
    pad: f32,
    margin: f32,
}

fn metrics(ctx: &UiContext<'_>) -> Metrics {
    let t = ctx.theme;
    Metrics {
        size: ctx.control_height(),
        gap: if ctx.compact {
            t.spacing.touch_gap
        } else {
            t.spacing.s1
        },
        pad: t.spacing.s1_5,
        margin: t.spacing.s2,
    }
}

fn current_style(st: &DiagramState) -> Style {
    let first = st.selection().first().and_then(|id| st.scene().element(id));
    first.map_or_else(
        || st.style().clone(),
        |e| Style::of(e, st.label_of(e), st.style()),
    )
}

/// Lays `items` out in rows of at most `cols`, returning the height used.
fn place_row(items: &mut [Item], origin: Point, m: &Metrics, cols: usize) -> f32 {
    let mut rows = 0;
    for (i, it) in items.iter_mut().enumerate() {
        let (c, r) = (i % cols, i / cols);
        it.rect = Rect::new(
            origin.x + c as f32 * (m.size + m.gap),
            origin.y + r as f32 * (m.size + m.gap),
            m.size,
            m.size,
        );
        rows = r + 1;
    }
    rows as f32 * (m.size + m.gap) - if rows > 0 { m.gap } else { 0. }
}

fn tool_item(t: Tool, sel: Tool) -> Item {
    Item {
        rect: Rect::ZERO,
        action: Action::Tool(t),
        label: format!("{} ({})", t.label(), t.shortcut().to_ascii_uppercase()),
        glyph: Glyph::Tool(t),
        selected: t == sel,
        enabled: true,
        shown: true,
    }
}
fn item(action: Action, label: &str, glyph: Glyph, selected: bool, enabled: bool) -> Item {
    Item {
        rect: Rect::ZERO,
        action,
        label: label.to_owned(),
        glyph,
        selected,
        enabled,
        shown: true,
    }
}

fn build_chrome(
    bounds: Rect,
    st: &DiagramState,
    ctx: &UiContext<'_>,
    panel_open: bool,
    scroll: f32,
) -> Vec<Panel> {
    let m = metrics(ctx);
    let mut out = Vec::new();
    // Toolbar.
    let avail = bounds.width - 2. * m.margin - 2. * m.pad;
    let cols =
        (((avail + m.gap) / (m.size + m.gap)).floor() as usize).clamp(1, Tool::ALL.len() + 1);
    // A phone has two rows for the tools. There, a frame is put around shapes from their menu.
    let mut tools: Vec<Item> = Tool::ALL
        .iter()
        .filter(|&&t| t != Tool::Frame || !ctx.compact || st.tool() == Tool::Frame)
        .map(|&t| tool_item(t, st.tool()))
        .collect();
    tools.push(item(
        Action::Properties,
        "Properties",
        Glyph::Sliders,
        panel_open,
        true,
    ));
    let count = tools.len();
    let rows = count.div_ceil(cols);
    let w = cols as f32 * m.size + (cols - 1) as f32 * m.gap + 2. * m.pad;
    let h = rows as f32 * m.size + (rows - 1) as f32 * m.gap + 2. * m.pad;
    let tb = Rect::new(
        bounds.x + ((bounds.width - w) / 2.).max(0.),
        bounds.y + m.margin,
        w,
        h,
    );
    place_row(&mut tools, Point::new(tb.x + m.pad, tb.y + m.pad), &m, cols);
    out.push(Panel {
        name: "Tools",
        rect: tb,
        items: tools,
        max_scroll: 0.,
        scroll: 0.,
    });

    // Bottom bar.
    let zoom = format!("{}%", (st.zoom() * 100.).round() as i64);
    let mut bar = vec![
        item(Action::Undo, "Undo", Glyph::Undo, false, st.can_undo()),
        item(Action::Redo, "Redo", Glyph::Redo, false, st.can_redo()),
        item(Action::ZoomOut, "Zoom out", Glyph::Minus, false, true),
        item(
            Action::ZoomReset,
            "Reset zoom",
            Glyph::Text(zoom),
            false,
            true,
        ),
        item(Action::ZoomIn, "Zoom in", Glyph::Plus, false, true),
        item(Action::ZoomFit, "Zoom to fit", Glyph::Fit, false, true),
    ];
    // A narrow phone has less room for the percentage, or none.
    let room = bounds.width - 2. * (m.margin + m.pad) - 5. * (m.size + m.gap);
    let wide = room.min(m.size * 1.6);
    let mut bw = 5. * m.size + wide + 5. * m.gap + 2. * m.pad;
    if wide < m.size {
        bar.retain(|i| i.action != Action::ZoomReset);
        bw -= wide + m.gap;
    }
    let bh = m.size + 2. * m.pad;
    let br = Rect::new(
        bounds.x + m.margin,
        bounds.bottom() - m.margin - bh,
        bw.min(bounds.width - 2. * m.margin),
        bh,
    );
    let mut x = br.x + m.pad;
    for it in bar.iter_mut() {
        let w = if it.action == Action::ZoomReset {
            wide
        } else {
            m.size
        };
        it.rect = Rect::new(x, br.y + m.pad, w, m.size);
        x += w + m.gap;
    }
    let bar_top = br.y;

    // Property panel.
    let drawing = !matches!(
        st.tool(),
        Tool::Select | Tool::Hand | Tool::Laser | Tool::Eraser | Tool::Image | Tool::Frame
    );
    if panel_open && (!st.selection().is_empty() || drawing) {
        let style = current_style(st);
        let sel: Vec<&Element> = st
            .selection()
            .iter()
            .filter_map(|id| st.scene().element(id))
            .collect();
        let all = |kind: ElementKind, tool: Tool| {
            if sel.is_empty() {
                st.tool() == tool
            } else {
                sel.iter().all(|e| e.kind == kind)
            }
        };
        let only_text = all(ElementKind::Text, Tool::Text);
        let only_arrows = all(ElementKind::Arrow, Tool::Arrow);
        let arrows = only_arrows || sel.iter().any(|e| e.kind == ElementKind::Arrow);
        let writing = only_text
            || sel
                .iter()
                .any(|e| e.kind == ElementKind::Text || st.label_of(e).is_some());
        let pcols = (((bounds.width - 2. * m.margin - 2. * m.pad + m.gap) / (m.size + m.gap))
            .floor() as usize)
            .clamp(1, 7);
        let mut rows: Vec<(String, Vec<Item>)> = Vec::new();
        let on = |b: bool| b;
        let mut strokes: Vec<Item> = STROKE_COLORS
            .iter()
            .zip(STROKE_NAMES)
            .map(|(c, name)| {
                item(
                    Action::Style(StyleProp::StrokeColor((*c).into())),
                    &format!("Stroke {name}"),
                    Glyph::Swatch((*c).into()),
                    on(style.stroke_color.eq_ignore_ascii_case(c)),
                    true,
                )
            })
            .collect();
        strokes.push(item(
            Action::Color(Paint::Stroke),
            "Another stroke color",
            Glyph::Sign(Sign::Any(style.stroke_color.clone())),
            false,
            true,
        ));
        rows.push(("Stroke".into(), strokes));
        if !only_text {
            let mut fills: Vec<Item> = BACKGROUND_COLORS
                .iter()
                .zip(BACKGROUND_NAMES)
                .map(|(c, name)| {
                    item(
                        Action::Style(StyleProp::Background((*c).into())),
                        &format!("Background {name}"),
                        Glyph::Swatch((*c).into()),
                        style.background_color.eq_ignore_ascii_case(c),
                        true,
                    )
                })
                .collect();
            let any = item(
                Action::Color(Paint::Fill),
                "Another background color",
                Glyph::Sign(Sign::Any(style.background_color.clone())),
                false,
                true,
            );
            // On a narrow phone it goes to the row below, which has room for it.
            let below = pcols <= fills.len();
            if !below {
                fills.push(any.clone());
            }
            rows.push(("Background".into(), fills));
            let fills = [
                ("hachure", "Hachure fill", 0u8),
                ("cross-hatch", "Cross-hatch fill", 1),
                ("solid", "Solid fill", 2),
            ];
            let mut r: Vec<Item> = fills
                .iter()
                .map(|(k, l, g)| {
                    item(
                        Action::Style(StyleProp::FillStyle((*k).into())),
                        l,
                        Glyph::Fill(*g),
                        style.fill_style == *k,
                        true,
                    )
                })
                .collect();
            if !only_arrows {
                r.push(item(
                    Action::Style(StyleProp::Rounded(false)),
                    "Sharp edges",
                    Glyph::Sharp,
                    !style.rounded,
                    true,
                ));
                r.push(item(
                    Action::Style(StyleProp::Rounded(true)),
                    "Round edges",
                    Glyph::Round,
                    style.rounded,
                    true,
                ));
            }
            if below {
                r.push(any);
            }
            rows.push(("Fill".into(), r));
            let mut r: Vec<Item> = [
                (1., "Thin stroke"),
                (2., "Bold stroke"),
                (4., "Extra bold stroke"),
            ]
            .iter()
            .map(|(w, l)| {
                item(
                    Action::Style(StyleProp::StrokeWidth(*w)),
                    l,
                    Glyph::Width(*w as f32),
                    (style.stroke_width - w).abs() < 0.01,
                    true,
                )
            })
            .collect();
            r.extend(
                [
                    ("solid", "Solid line", 0u8),
                    ("dashed", "Dashed line", 1),
                    ("dotted", "Dotted line", 2),
                ]
                .iter()
                .map(|(k, l, g)| {
                    item(
                        Action::Style(StyleProp::StrokeStyle((*k).into())),
                        l,
                        Glyph::Dash(*g),
                        style.stroke_style == *k,
                        true,
                    )
                }),
            );
            rows.push(("Stroke".into(), r));
            rows.push((
                "Sloppiness".into(),
                [(0., "Architect"), (1., "Artist"), (2., "Cartoonist")]
                    .iter()
                    .enumerate()
                    .map(|(i, (v, l))| {
                        item(
                            Action::Style(StyleProp::Roughness(*v)),
                            l,
                            Glyph::Rough(i as u8),
                            (style.roughness - v).abs() < 0.01,
                            true,
                        )
                    })
                    .collect(),
            ));
        }
        if arrows {
            rows.extend(
                more::arrow_rows(&style)
                    .into_iter()
                    .map(|r| (String::new(), r)),
            );
        }
        if writing {
            rows.extend(
                more::text_rows(st, &style)
                    .into_iter()
                    .map(|r| (String::new(), r)),
            );
            rows.push((
                "Size".into(),
                [
                    (16., "Small"),
                    (20., "Medium"),
                    (28., "Large"),
                    (36., "Extra large"),
                ]
                .iter()
                .map(|(v, l)| {
                    item(
                        Action::Style(StyleProp::FontSize(*v)),
                        &format!("Text size {l}"),
                        Glyph::Text(format!("{}", *v as i64)),
                        (style.font_size - v).abs() < 0.5,
                        true,
                    )
                })
                .collect(),
            ));
        }
        rows.push((
            "Opacity".into(),
            [0., 25., 50., 75., 100.]
                .iter()
                .map(|v| {
                    item(
                        Action::Style(StyleProp::Opacity(*v)),
                        &format!("Opacity {v}%"),
                        Glyph::Text(format!("{}", *v as i64)),
                        (style.opacity - v).abs() < 0.5,
                        true,
                    )
                })
                .collect(),
        ));
        if !st.selection().is_empty() {
            rows.push((
                "Arrange".into(),
                vec![
                    item(
                        Action::Order(ZOrder::Back),
                        "Send to back",
                        Glyph::Order(ZOrder::Back),
                        false,
                        true,
                    ),
                    item(
                        Action::Order(ZOrder::Backward),
                        "Send backward",
                        Glyph::Order(ZOrder::Backward),
                        false,
                        true,
                    ),
                    item(
                        Action::Order(ZOrder::Forward),
                        "Bring forward",
                        Glyph::Order(ZOrder::Forward),
                        false,
                        true,
                    ),
                    item(
                        Action::Order(ZOrder::Front),
                        "Bring to front",
                        Glyph::Order(ZOrder::Front),
                        false,
                        true,
                    ),
                ],
            ));
            let sign = |action, label: &str, sign, enabled| {
                item(action, label, Glyph::Sign(sign), false, enabled)
            };
            let things = st.arrangeable();
            if things > 1 {
                rows.push(("Line up".into(), more::align_row()));
            }
            let mut turn = vec![
                sign(
                    Action::Flip(true),
                    "Flip left to right",
                    Sign::Mirror(true),
                    true,
                ),
                sign(
                    Action::Flip(false),
                    "Flip top to bottom",
                    Sign::Mirror(false),
                    true,
                ),
            ];
            if things > 2 {
                turn.push(sign(
                    Action::Distribute(true),
                    "Same room side by side",
                    Sign::Spread(true),
                    true,
                ));
                turn.push(sign(
                    Action::Distribute(false),
                    "Same room one below the other",
                    Sign::Spread(false),
                    true,
                ));
            }
            turn.push(sign(Action::Lock, "Lock", Sign::Lock, true));
            rows.push(("Flip".into(), turn));
            rows.push((
                "Actions".into(),
                vec![
                    item(
                        Action::Duplicate,
                        "Duplicate",
                        Glyph::Duplicate,
                        false,
                        true,
                    ),
                    item(Action::Delete, "Delete", Glyph::Trash, false, true),
                    item(
                        Action::Group,
                        "Group",
                        Glyph::Group,
                        false,
                        st.selection().len() > 1,
                    ),
                    item(
                        Action::Ungroup,
                        "Ungroup",
                        Glyph::Ungroup,
                        false,
                        sel.iter().any(|e| !e.group_ids.is_empty()),
                    ),
                ],
            ));
        }
        // Nothing but these does something to a frame, and to a picture.
        let only = |kind: ElementKind| !sel.is_empty() && sel.iter().all(|e| e.kind == kind);
        if only(ElementKind::Frame) {
            rows.retain(|(n, _)| matches!(n.as_str(), "Line up" | "Actions"));
        } else if only(ElementKind::Image) {
            rows.retain(|(n, _)| {
                matches!(
                    n.as_str(),
                    "Opacity" | "Arrange" | "Line up" | "Flip" | "Actions"
                )
            });
        }
        let mut top = tb.bottom() + m.margin;
        let mut room = bar_top - m.margin - top - 2. * m.pad;
        let columns = pcols.max(1);
        let height = |n: usize| n.div_ceil(columns) as f32 * (m.size + m.gap) - m.gap;
        let content: f32 = rows
            .iter()
            .map(|(_, r)| height(r.len()) + m.gap)
            .sum::<f32>()
            - m.gap;
        if ctx.compact {
            // The drawing stays in sight above it, and the thumb reaches it.
            let lines = (bounds.height * 0.42 / (m.size + m.gap)).floor().max(1.);
            room = room.min(lines * (m.size + m.gap) - m.gap);
            top = bar_top - m.margin - content.min(room) - 2. * m.pad;
        }
        let max_scroll = (content - room).max(0.);
        let scroll = scroll.clamp(0., max_scroll);
        let view_top = top + m.pad;
        let view_bottom = view_top + content.min(room);
        let mut y = view_top - scroll;
        let mut placed: Vec<Item> = Vec::new();
        let mut width = 0f32;
        for (_, mut r) in rows {
            let n = r.len().min(columns);
            place_row(
                &mut r,
                Point::new(bounds.x + m.margin + m.pad, y),
                &m,
                columns,
            );
            for it in &mut r {
                it.shown = it.rect.y >= view_top - 0.5 && it.rect.bottom() <= view_bottom + 0.5;
            }
            width = width.max(n as f32 * m.size + (n - 1) as f32 * m.gap);
            y += height(r.len()) + m.gap;
            placed.extend(r);
        }
        if room >= m.size && !placed.is_empty() {
            let rect = Rect::new(
                bounds.x + m.margin,
                top,
                width + 2. * m.pad,
                content.min(room) + 2. * m.pad,
            );
            out.push(Panel {
                name: "Properties",
                rect,
                items: placed,
                max_scroll,
                scroll,
            });
        }
    }
    out.push(Panel {
        name: "View",
        rect: br,
        items: bar,
        max_scroll: 0.,
        scroll: 0.,
    });
    out
}

/// A complete diagram editing surface.
pub struct DiagramEditor {
    id: WidgetId,
    canvas: VectorCanvas<DiagramProgram, DiagramMessage>,
    bounds: Rect,
    layers: RefCell<Layers>,
    hover: Option<Action>,
    pressed: Option<Action>,
    focus: Option<Action>,
    /// Scroll offset of the property panel.
    scroll: f32,
    caret_off: bool,
    panel: Option<bool>,
    reduced: bool,
    blink_ms: f32,
    messages: Vec<DiagramMessage>,
    over: Over,
    window: Option<WindowHandle>,
    pending_image: Option<(DialogRequestId, Point)>,
}
impl Default for DiagramEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl DiagramEditor {
    /// An editor with an empty scene.
    pub fn new() -> Self {
        let mut canvas = VectorCanvas::new(DiagramProgram);
        canvas.state_mut().set_host_caret();
        Self {
            id: WidgetId::next(),
            canvas,
            bounds: Rect::ZERO,
            layers: RefCell::default(),
            hover: None,
            pressed: None,
            focus: None,
            scroll: 0.,
            caret_off: false,
            panel: None,
            reduced: false,
            blink_ms: 0.,
            messages: Vec::new(),
            over: Over::default(),
            window: None,
            pending_image: None,
        }
    }
    /// Lets the image tool open the native file picker on `window`; without a window the
    /// tool only publishes [`DiagramMessage::ImageRequested`].
    pub fn with_window(mut self, window: WindowHandle) -> Self {
        self.window = Some(window);
        self
    }
    /// An editor showing `scene`.
    pub fn with_scene(scene: Scene) -> Self {
        let mut e = Self::new();
        e.canvas.state_mut().load(scene);
        e
    }
    /// The editor state.
    pub fn state(&self) -> &DiagramState {
        self.canvas.state()
    }
    /// Mutable access to the state (the canvas redraws).
    pub fn state_mut(&mut self) -> &mut DiagramState {
        self.canvas.state_mut()
    }
    /// Takes the notifications raised since the last call.
    pub fn take_messages(&mut self) -> Vec<DiagramMessage> {
        let mut out = std::mem::take(&mut self.messages);
        out.extend(self.canvas.take_messages());
        out.extend(self.canvas.state_mut().drain_messages());
        out
    }
    /// Screen rectangle (window coordinates) of the toolbar button for `tool`, if shown.
    pub fn tool_button_rect(&self, ctx: &UiContext<'_>, tool: Tool) -> Option<Rect> {
        self.chrome(ctx)
            .into_iter()
            .flat_map(|p| p.items)
            .find(|i| i.shown && i.action == Action::Tool(tool))
            .map(|i| i.rect)
    }
    /// Window rectangle of the control labelled `label` (for example `Undo`).
    pub fn button_rect(&self, ctx: &UiContext<'_>, label: &str) -> Option<Rect> {
        self.chrome(ctx)
            .into_iter()
            .flat_map(|p| p.items)
            .find(|i| i.shown && i.label == label)
            .map(|i| i.rect)
    }

    fn chrome(&self, ctx: &UiContext<'_>) -> Vec<Panel> {
        build_chrome(
            self.bounds,
            self.canvas.state(),
            ctx,
            self.panel.unwrap_or(!ctx.compact),
            self.scroll,
        )
    }
    fn canvas_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: if ctx.is_focused(self.id) && self.focus.is_none() {
                Some(self.canvas.id())
            } else {
                None
            },
            ..*ctx
        }
    }
    fn item_at(&self, panels: &[Panel], p: Point) -> Option<Item> {
        panels
            .iter()
            .flat_map(|g| g.items.iter())
            .find(|i| i.shown && i.rect.contains_half_open(p))
            .cloned()
    }
    fn over_chrome(panels: &[Panel], p: Point) -> bool {
        panels.iter().any(|g| g.rect.contains_half_open(p))
    }
    /// The controls keyboard focus walks, scrolled-away ones included.
    fn focusable(panels: &[Panel]) -> impl Iterator<Item = &Item> {
        panels
            .iter()
            .flat_map(|p| p.items.iter())
            .filter(|i| i.enabled)
    }
    /// The control that carries the focus ring and that Enter activates.
    fn focused<'a>(&self, panels: &'a [Panel]) -> Option<&'a Item> {
        let action = self.focus.as_ref()?;
        Self::focusable(panels).find(|i| i.action == *action)
    }
    /// Scrolls the panel holding the focused control until it is in view.
    fn reveal_focus(&mut self, panels: &[Panel], pad: f32) {
        let Some(action) = &self.focus else { return };
        for p in panels {
            let Some(i) = p.items.iter().find(|i| i.action == *action) else {
                continue;
            };
            let (top, bottom) = (p.rect.y + pad, p.rect.bottom() - pad);
            if p.max_scroll > 0. && !i.shown {
                let by = if i.rect.y < top {
                    i.rect.y - top
                } else {
                    i.rect.bottom() - bottom
                };
                self.scroll = (p.scroll + by).clamp(0., p.max_scroll);
            }
        }
    }

    fn blinking(&self) -> bool {
        self.canvas.state().editing_text().is_some() && !self.reduced
    }

    fn activate(&mut self, a: &Action, ctx: &UiContext<'_>) {
        if *a == Action::Properties {
            self.panel = Some(!self.panel.unwrap_or(!ctx.compact));
            return;
        }
        if let Action::Color(paint) = a {
            self.pick(*paint);
            return;
        }
        let s = self.canvas.state_mut();
        match a {
            Action::Tool(t) => s.set_tool(*t),
            Action::Undo => s.undo(),
            Action::Redo => s.redo(),
            Action::ZoomOut => s.zoom_by(1. / 1.2),
            Action::ZoomIn => s.zoom_by(1.2),
            Action::ZoomReset => s.zoom_reset(),
            Action::ZoomFit => s.zoom_to_fit(),
            Action::Style(p) => s.apply_style(p.clone()),
            Action::Order(o) => s.reorder(*o),
            Action::Duplicate => s.duplicate(),
            Action::Delete => s.delete_selection(),
            Action::Group => s.group(),
            Action::Ungroup => s.ungroup(),
            Action::Align(how) => s.align(*how),
            Action::Distribute(beside) => s.distribute(*beside),
            Action::Flip(across) => s.flip(*across),
            Action::Lock => s.lock_selection(),
            Action::Color(_) | Action::Properties => {}
        }
        self.messages
            .extend(self.canvas.state_mut().drain_messages());
    }
}

impl Widget for DiagramEditor {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.canvas.measure(c, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        self.reduced = ctx.theme.motion.reduced;
        if self.canvas.state().view_size() != bounds.size() {
            self.canvas.state_mut().set_view(bounds.size());
        }
        if self.canvas.state().touch() != ctx.compact {
            self.canvas.state_mut().set_touch(ctx.compact);
        }
        let cn = self.canvas.layout(bounds, ctx);
        let mut children = vec![cn];
        for p in self.chrome(ctx) {
            let mut node = LayoutNode::new(self.id, p.name, WidgetRole::Surface, p.rect)
                .with_overlap_policy(OverlapPolicy::Forbid);
            for i in p.items.iter().filter(|i| i.shown) {
                let mut n = LayoutNode::new(self.id, i.label.clone(), WidgetRole::Control, i.rect)
                    .with_interactive(i.enabled);
                if matches!(i.action, Action::Group) {
                    n = n.with_semantics(
                        crate::Semantics::new(crate::AccessRole::Button)
                            .named("Group selected shapes"),
                    );
                }
                if i.enabled && !matches!(i.glyph, Glyph::Swatch(_)) {
                    let (fg, bg) = if i.selected {
                        (ctx.theme.palette.accent_text, ctx.theme.palette.accent)
                    } else {
                        (ctx.theme.palette.text, ctx.theme.palette.surface_overlay)
                    };
                    n = n.with_contrast(fg, bg, true);
                }
                node.children.push(n);
            }
            children.push(node);
        }
        children.extend(self.layout_over(ctx));
        let mut root = LayoutNode::new(self.id, "Diagram editor", WidgetRole::Container, bounds)
            .with_semantics(
                crate::Semantics::new(crate::AccessRole::Document).named("Diagram editor"),
            )
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_interactive(true);
        root.children = children;
        root
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        // The canvas widget handles input; its drawing is layered here instead.
        if !self.bounds.is_empty() {
            self.canvas.state().paint_layers(
                &mut self.layers.borrow_mut(),
                canvas,
                t,
                self.bounds,
                ctx.scale_factor,
            );
            if self.canvas_ctx(ctx).is_focus_visible(self.canvas.id()) {
                canvas.draw_focus_ring(
                    self.bounds,
                    CornerRadii::all(t.radii.xl),
                    t.focus_width,
                    t.focus_offset,
                    t.palette.focus,
                );
            }
        }
        // Painted over the cached drawing, so a blink leaves the scene raster alone.
        if !self.caret_off {
            if let Some((a, b, color)) = self.canvas.state().caret_line(t) {
                canvas.push_clip(self.bounds);
                // Turned text has a turned caret.
                let on = |p: Point| Point::new(self.bounds.x + p.x, self.bounds.y + p.y);
                canvas.draw_line(on(a), on(b), 1.5, color);
                canvas.pop_clip();
            }
        }
        canvas.push_clip(self.bounds);
        self.paint_links(canvas, ctx);
        canvas.pop_clip();
        let panels = self.chrome(ctx);
        let focused = self.focused(&panels).map(|i| &i.action);
        // Buttons still looking the same are not drawn again. Whatever is left here goes.
        let mut before = std::mem::take(&mut self.layers.borrow_mut().buttons);
        for p in &panels {
            let r = p.rect;
            let radius = CornerRadii::all(t.radii.lg);
            canvas.draw_elevation_shadow(r, radius, 1, t.mode);
            canvas.fill_rounded_rect(r, radius, t.palette.surface_overlay);
            canvas.stroke_rounded_rect(r, radius, 1., t.palette.border);
            let has = |a: &Option<Action>| {
                let shown = |i: &&Item| i.shown && Some(&i.action) == a.as_ref();
                p.items.iter().find(shown).map(|i| i.action.clone())
            };
            let key = ButtonsKey {
                rect: r,
                items: p.items.clone(),
                hover: has(&self.hover),
                pressed: has(&self.pressed),
                theme: t.clone(),
                scale: ctx.scale_factor,
                fonts: crate::font::generation(),
            };
            let layers = &mut *self.layers.borrow_mut();
            let kept = before.iter().position(|(k, _)| *k == key);
            let (key, geometry) = kept.map(|i| before.swap_remove(i)).unwrap_or_else(|| {
                layers.chrome_builds += 1;
                let geometry = draw_buttons(&key, t);
                (key, geometry)
            });
            geometry.paint(canvas, Point::new(r.x, r.y));
            layers.buttons.push((key, geometry));
            if p.max_scroll > 0. {
                // Scroll position, in the panel's right padding.
                let track = r.height - 2. * t.spacing.s1_5;
                let thumb = track * track / (track + p.max_scroll);
                let at = (track - thumb) * p.scroll / p.max_scroll;
                canvas.fill_rounded_rect(
                    Rect::new(
                        r.right() - t.spacing.s1,
                        r.y + t.spacing.s1_5 + at,
                        t.spacing.s0_5,
                        thumb,
                    ),
                    CornerRadii::all(t.spacing.s0_5 / 2.),
                    t.palette.border_strong,
                );
            }
            if ctx.is_focus_visible(self.id) {
                for it in p.items.iter().filter(|i| i.shown) {
                    if focused == Some(&it.action) {
                        canvas.draw_focus_ring(
                            it.rect,
                            CornerRadii::all(t.radii.sm),
                            t.focus_width,
                            t.focus_offset,
                            t.palette.focus,
                        );
                    }
                }
            }
        }
        self.paint_over(canvas, ctx);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Some(done) = self.over_event(event, ctx) {
            return done;
        }
        let panels = self.chrome(ctx);
        match event {
            Event::PointerMove(p) => {
                let hover = self.item_at(&panels, *p).map(|i| i.action);
                let over = Self::over_chrome(&panels, *p);
                if hover != self.hover {
                    self.hover = hover;
                    self.rest_anew();
                    return EventResponse {
                        handled: true,
                        needs_repaint: true,
                        cursor: Some(crate::input::CursorIcon::Pointer),
                        request_tick: self.resting(),
                        ..EventResponse::IGNORED
                    };
                }
                if over {
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if Self::over_chrome(&panels, *pos) => {
                self.focus = None;
                self.pressed = self
                    .item_at(&panels, *pos)
                    .filter(|i| i.enabled)
                    .map(|i| i.action);
                return EventResponse {
                    handled: true,
                    needs_repaint: true,
                    request_focus: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed.is_some() => {
                let was = self.pressed.take();
                if let (Some(a), Some(i)) = (was, self.item_at(&panels, *pos)) {
                    if i.action == a && i.enabled {
                        self.activate(&a, ctx);
                    }
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::Scroll { pos, delta_y, .. }
                if panels
                    .iter()
                    .any(|p| p.max_scroll > 0. && p.rect.contains_half_open(*pos)) =>
            {
                for p in panels.iter().filter(|p| p.max_scroll > 0.) {
                    self.scroll = (p.scroll + delta_y).clamp(0., p.max_scroll);
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::MultiClick { pos, .. } | Event::Scroll { pos, .. }
                if Self::over_chrome(&panels, *pos) =>
            {
                return EventResponse {
                    handled: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } if ctx.is_focused(self.id) && self.canvas.state().editing_text().is_none() => {
                let stops: Vec<&Item> = Self::focusable(&panels).collect();
                let total = stops.len();
                let at = stops
                    .iter()
                    .position(|i| Some(&i.action) == self.focus.as_ref());
                let next = match (at, modifiers.shift) {
                    (None, false) => Some(0),
                    (None, true) => total.checked_sub(1),
                    (Some(f), false) if f + 1 < total => Some(f + 1),
                    (Some(f), true) if f > 0 => Some(f - 1),
                    _ => None,
                };
                self.focus = next.and_then(|n| stops.get(n)).map(|i| i.action.clone());
                self.reveal_focus(&panels, ctx.theme.spacing.s1_5);
                return if self.focus.is_some() {
                    EventResponse::HANDLED_REPAINT
                } else {
                    EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    }
                };
            }
            Event::KeyDown { key, .. } if self.focus.is_some() && ctx.is_focused(self.id) => {
                let stops: Vec<&Item> = Self::focusable(&panels).collect();
                let at = stops
                    .iter()
                    .position(|i| Some(&i.action) == self.focus.as_ref());
                match key {
                    Key::Enter | Key::Character(' ') => {
                        if let Some(a) = at.map(|f| stops[f].action.clone()) {
                            self.activate(&a, ctx);
                        }
                    }
                    Key::ArrowRight | Key::ArrowDown | Key::ArrowLeft | Key::ArrowUp => {
                        let forward = matches!(key, Key::ArrowRight | Key::ArrowDown);
                        let next = at.map_or(0, |f| {
                            if forward {
                                (f + 1).min(stops.len().saturating_sub(1))
                            } else {
                                f.saturating_sub(1)
                            }
                        });
                        self.focus = stops.get(next).map(|i| i.action.clone());
                        self.reveal_focus(&panels, ctx.theme.spacing.s1_5);
                    }
                    Key::Escape => self.focus = None,
                    _ => return EventResponse::IGNORED,
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::Tick { dt_ms } => {
                let mut repaint = self
                    .canvas
                    .state_mut()
                    .fade(*dt_ms, ctx.theme.motion.reduced);
                if self.canvas.state().images_ready() {
                    let state = self.canvas.state_mut();
                    state.poll_images();
                    self.messages.extend(state.drain_messages());
                    repaint = true;
                }
                repaint |= self.rest(*dt_ms);
                let blinking = self.blinking();
                if blinking {
                    self.blink_ms += dt_ms;
                    // A host ticking at our 530 ms interval may arrive a little early.
                    if self.blink_ms >= 525. {
                        self.blink_ms = 0.;
                        self.caret_off = !self.caret_off;
                        repaint = true;
                    }
                }
                return EventResponse {
                    needs_repaint: repaint,
                    request_tick: self.wants_tick(),
                    ..EventResponse::IGNORED
                };
            }
            Event::FileDialog(done)
                if self
                    .pending_image
                    .as_ref()
                    .is_some_and(|(id, _)| *id == done.request) =>
            {
                let (_, at) = self
                    .pending_image
                    .take()
                    .unwrap_or((done.request, Point::ZERO));
                if let DialogOutcome::Picked(paths) = &done.outcome {
                    self.canvas.state_mut().load_image_files(paths.clone(), at);
                }
                self.messages
                    .extend(self.canvas.state_mut().drain_messages());
                return EventResponse {
                    request_tick: self.canvas.state().images_loading(),
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::FocusLost => {
                self.focus = None;
                self.pressed = None;
            }
            _ => {}
        }
        let cctx = self.canvas_ctx(ctx);
        let mut r = self.canvas.handle_event(event, &cctx);
        if matches!(
            event,
            Event::KeyDown { .. } | Event::PointerDown { .. } | Event::TextInput(_) | Event::Ime(_)
        ) {
            self.blink_ms = 0.;
            self.caret_off = false;
        }
        self.ask_next();
        let new = self.canvas.take_messages();
        for m in new {
            match (&m, &self.window) {
                (DiagramMessage::ImageRequested(at), Some(win)) => {
                    let dialog =
                        FileDialog::new()
                            .with_title("Insert image")
                            .with_filter(FileFilter::new(
                                "Images",
                                ["png", "jpg", "jpeg", "gif", "bmp", "ppm"],
                            ));
                    self.pending_image = Some((dialog.pick_file_async(win), *at));
                }
                _ => self.messages.push(m),
            }
        }
        if self.wants_tick() {
            r.request_tick = true;
        }
        if r.handled || std::mem::take(&mut self.over.link_moved) {
            r.needs_repaint = true;
        }
        r
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.is_asking() {
            return self.ask_caret(ctx);
        }
        self.canvas
            .state()
            .caret_screen_rect()
            .map(|r| Rect::new(r.x + self.bounds.x, r.y + self.bounds.y, r.width, r.height))
    }
    fn wants_tick(&self) -> bool {
        self.blinking()
            || self.resting()
            || self.canvas.state().images_loading()
            || self.canvas.state().fading()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.canvas.state().fading() {
            Some(16.)
        } else if self.canvas.state().images_loading() {
            Some(50.)
        } else if self.resting() {
            Some(100.)
        } else {
            self.blinking().then_some(530.)
        }
    }
}

// ---------------------------------------------------------------------------------------
// Drawing of the chrome
// ---------------------------------------------------------------------------------------
fn line_path(pts: &[(f32, f32)], r: Rect, close: bool) -> Path {
    let mut b = PathBuilder::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        let p = Point::new(r.x + x * r.width, r.y + y * r.height);
        if i == 0 {
            b.move_to(p)
        } else {
            b.line_to(p)
        };
    }
    if close {
        b.close();
    }
    b.build()
}

/// What the buttons of one panel look like.
#[derive(Clone, PartialEq)]
pub(super) struct ButtonsKey {
    rect: Rect,
    items: Vec<Item>,
    hover: Option<Action>,
    pressed: Option<Action>,
    theme: crate::Theme,
    scale: f32,
    fonts: u64,
}

fn draw_buttons(key: &ButtonsKey, t: &crate::Theme) -> Geometry {
    let r = key.rect;
    let mut frame = Frame::new(r.size(), key.scale);
    for it in key.items.iter().filter(|i| i.shown) {
        let local = Rect::new(
            it.rect.x - r.x,
            it.rect.y - r.y,
            it.rect.width,
            it.rect.height,
        );
        let hover = key.hover.as_ref() == Some(&it.action);
        let pressed = key.pressed.as_ref() == Some(&it.action);
        draw_item(&mut frame, it, local, t, hover, pressed);
    }
    frame.into_geometry()
}

fn draw_item(f: &mut Frame, it: &Item, r: Rect, t: &crate::Theme, hover: bool, pressed: bool) {
    let p = &t.palette;
    let radius = t.radii.sm;
    let swatch = matches!(it.glyph, Glyph::Swatch(_));
    let fill = if !it.enabled {
        None
    } else if it.selected && !swatch {
        Some(p.accent)
    } else if pressed {
        Some(p.press)
    } else if hover {
        Some(p.hover)
    } else {
        None
    };
    if let Some(c) = fill {
        f.fill(
            &PathBuilder::new().rounded_rect(r, radius).build(),
            Fill::new(c),
        );
    }
    let ink = if !it.enabled {
        p.muted.with_alpha(0.5)
    } else if it.selected && !swatch {
        p.accent_text
    } else {
        p.text
    };
    let inner = Rect::new(
        r.x + r.width * 0.25,
        r.y + r.height * 0.25,
        r.width * 0.5,
        r.height * 0.5,
    );
    let stroke = Stroke {
        width: 1.6,
        color: ink,
        join: LineJoin::Round,
        cap: LineCap::Round,
    };
    let dark = t.mode == ThemeMode::Dark;
    match &it.glyph {
        Glyph::Sliders => {
            for (y, k) in [(0.15, 0.3), (0.5, 0.7), (0.85, 0.45)] {
                f.stroke(
                    &line_path(&[(0., y), (1., y)], inner, false),
                    Stroke {
                        width: 1.3,
                        ..stroke
                    },
                );
                let c = Point::new(inner.x + k * inner.width, inner.y + y * inner.height);
                f.fill(&PathBuilder::new().circle(c, 2.4).build(), Fill::new(ink));
            }
        }
        Glyph::Swatch(c) => {
            let sw = Rect::new(
                r.x + r.width * 0.2,
                r.y + r.height * 0.2,
                r.width * 0.6,
                r.height * 0.6,
            );
            let path = PathBuilder::new().rounded_rect(sw, t.radii.xs).build();
            let col = themed(parse_color(c), dark);
            if col.a > 0 {
                f.fill(&path, Fill::new(col));
            }
            f.stroke(&path, Stroke::new(1., p.border_strong));
            if col.a == 0 {
                f.stroke(
                    &line_path(&[(0.05, 0.95), (0.95, 0.05)], sw, false),
                    Stroke::new(1., p.muted),
                );
            }
            if it.selected {
                let ring = Rect::new(r.x + 1., r.y + 1., r.width - 2., r.height - 2.);
                f.stroke(
                    &PathBuilder::new().rounded_rect(ring, radius).build(),
                    Stroke::new(2., p.accent),
                );
            }
        }
        Glyph::Text(s) => {
            let size = 12.;
            let w = crate::font::measure_text(s, size, FontWeight::Medium);
            f.text(crate::graphics::CanvasText::new(
                s.as_str(),
                Point::new(
                    r.x + (r.width - w.width) / 2.,
                    r.y + (r.height - w.height) / 2.,
                ),
                size,
                FontWeight::Medium,
                ink,
            ));
        }
        Glyph::Tool(tool) => draw_tool(f, *tool, inner, ink, stroke),
        Glyph::Undo | Glyph::Redo => {
            let flip = |x: f32| if it.glyph == Glyph::Redo { 1. - x } else { x };
            let path = line_path(
                &[(flip(0.3), 0.15), (flip(0.05), 0.45), (flip(0.3), 0.75)],
                inner,
                false,
            );
            f.stroke(&path, stroke);
            let mut b = PathBuilder::new();
            let q = |x: f32, y: f32| {
                Point::new(inner.x + flip(x) * inner.width, inner.y + y * inner.height)
            };
            b.move_to(q(0.05, 0.45))
                .line_to(q(0.65, 0.45))
                .cubic_to(q(1.05, 0.45), q(1.05, 1.0), q(0.65, 1.0))
                .line_to(q(0.4, 1.0));
            f.stroke(&b.build(), stroke);
        }
        Glyph::Minus => f.stroke(&line_path(&[(0.1, 0.5), (0.9, 0.5)], inner, false), stroke),
        Glyph::Plus => {
            f.stroke(&line_path(&[(0.1, 0.5), (0.9, 0.5)], inner, false), stroke);
            f.stroke(&line_path(&[(0.5, 0.1), (0.5, 0.9)], inner, false), stroke);
        }
        Glyph::Fit => {
            for (sx, sy) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
                let dx = if sx == 0. { 1. } else { -1. };
                let dy = if sy == 0. { 1. } else { -1. };
                f.stroke(
                    &line_path(
                        &[(sx + dx * 0.35, sy), (sx, sy), (sx, sy + dy * 0.35)],
                        inner,
                        false,
                    ),
                    stroke,
                );
            }
        }
        Glyph::Width(w) => f.stroke(
            &line_path(&[(0.0, 0.5), (1.0, 0.5)], inner, false),
            Stroke {
                width: *w * 0.9 + 0.6,
                ..stroke
            },
        ),
        Glyph::Dash(k) => {
            let pts: &[Segment] = match k {
                0 => &[((0., 0.5), (1., 0.5))],
                1 => &[
                    ((0., 0.5), (0.3, 0.5)),
                    ((0.4, 0.5), (0.7, 0.5)),
                    ((0.8, 0.5), (1., 0.5)),
                ],
                _ => &[
                    ((0., 0.5), (0.02, 0.5)),
                    ((0.25, 0.5), (0.27, 0.5)),
                    ((0.5, 0.5), (0.52, 0.5)),
                    ((0.75, 0.5), (0.77, 0.5)),
                    ((0.98, 0.5), (1., 0.5)),
                ],
            };
            for (a, b) in pts {
                f.stroke(&line_path(&[*a, *b], inner, false), stroke);
            }
        }
        Glyph::Rough(l) => {
            let amp = [0., 0.14, 0.3][(*l as usize).min(2)];
            let mut b = PathBuilder::new();
            let q = |x: f32, y: f32| {
                Point::new(
                    inner.x + x * inner.width,
                    inner.y + (0.5 + y) * inner.height,
                )
            };
            b.move_to(q(0., 0.));
            if *l == 0 {
                b.line_to(q(1., 0.));
            } else {
                b.cubic_to(q(0.2, -amp * 2.), q(0.35, amp * 2.), q(0.5, 0.))
                    .cubic_to(q(0.65, -amp * 2.), q(0.8, amp * 2.), q(1., 0.));
            }
            f.stroke(&b.build(), stroke);
        }
        Glyph::Fill(k) => {
            let sq = Rect::new(inner.x, inner.y, inner.width, inner.height);
            let path = PathBuilder::new().rounded_rect(sq, 2.).build();
            if *k == 2 {
                f.fill(&path, Fill::new(ink));
            } else {
                f.stroke(&path, Stroke::new(1.2, ink));
                let lines: &[Segment] = &[
                    ((0.1, 0.9), (0.9, 0.1)),
                    ((0.1, 0.55), (0.55, 0.1)),
                    ((0.45, 0.9), (0.9, 0.45)),
                ];
                f.with_clip(sq, |f| {
                    for (a, b) in lines {
                        f.stroke(&line_path(&[*a, *b], sq, false), Stroke::new(1.2, ink));
                    }
                    if *k == 1 {
                        for (a, b) in [
                            ((0.1, 0.1), (0.9, 0.9)),
                            ((0.1, 0.45), (0.55, 0.9)),
                            ((0.45, 0.1), (0.9, 0.55)),
                        ] {
                            f.stroke(&line_path(&[a, b], sq, false), Stroke::new(1.2, ink));
                        }
                    }
                });
            }
        }
        Glyph::Sign(sign) => more::draw_sign(f, sign, inner, ink, stroke, dark),
        Glyph::Sharp => f.stroke(
            &line_path(&[(0.1, 0.9), (0.1, 0.1), (0.9, 0.1)], inner, false),
            stroke,
        ),
        Glyph::Round => {
            let mut b = PathBuilder::new();
            let q =
                |x: f32, y: f32| Point::new(inner.x + x * inner.width, inner.y + y * inner.height);
            b.move_to(q(0.1, 0.9))
                .line_to(q(0.1, 0.5))
                .cubic_to(q(0.1, 0.25), q(0.25, 0.1), q(0.5, 0.1))
                .line_to(q(0.9, 0.1));
            f.stroke(&b.build(), stroke);
        }
        Glyph::Order(o) => {
            let back = Rect::new(
                inner.x,
                inner.y + inner.height * 0.25,
                inner.width * 0.7,
                inner.height * 0.7,
            );
            let front = Rect::new(
                inner.x + inner.width * 0.3,
                inner.y,
                inner.width * 0.7,
                inner.height * 0.7,
            );
            match o {
                ZOrder::Front | ZOrder::Back => {
                    let (lo, hi) = if *o == ZOrder::Front {
                        (back, front)
                    } else {
                        (front, back)
                    };
                    f.stroke(&PathBuilder::new().rect(lo).build(), Stroke::new(1.3, ink));
                    f.fill(&PathBuilder::new().rect(hi).build(), Fill::new(ink));
                }
                ZOrder::Forward => f.stroke(
                    &line_path(&[(0.1, 0.7), (0.5, 0.25), (0.9, 0.7)], inner, false),
                    stroke,
                ),
                ZOrder::Backward => f.stroke(
                    &line_path(&[(0.1, 0.3), (0.5, 0.75), (0.9, 0.3)], inner, false),
                    stroke,
                ),
            }
        }
        Glyph::Duplicate => {
            let a = Rect::new(
                inner.x,
                inner.y + inner.height * 0.25,
                inner.width * 0.75,
                inner.height * 0.75,
            );
            let b = Rect::new(
                inner.x + inner.width * 0.25,
                inner.y,
                inner.width * 0.75,
                inner.height * 0.75,
            );
            f.stroke(
                &PathBuilder::new().rounded_rect(a, 2.).build(),
                Stroke::new(1.4, ink),
            );
            f.stroke(
                &PathBuilder::new().rounded_rect(b, 2.).build(),
                Stroke::new(1.4, ink),
            );
        }
        Glyph::Trash => {
            f.stroke(&line_path(&[(0., 0.2), (1., 0.2)], inner, false), stroke);
            f.stroke(
                &line_path(
                    &[(0.15, 0.2), (0.22, 1.), (0.78, 1.), (0.85, 0.2)],
                    inner,
                    false,
                ),
                stroke,
            );
            f.stroke(
                &line_path(
                    &[(0.35, 0.2), (0.35, 0.), (0.65, 0.), (0.65, 0.2)],
                    inner,
                    false,
                ),
                stroke,
            );
        }
        Glyph::Group => {
            f.stroke(
                &PathBuilder::new().rect(inner).build(),
                Stroke::new(1.2, ink),
            );
            for (x, y) in [(0.15, 0.15), (0.55, 0.55)] {
                let s = Rect::new(
                    inner.x + x * inner.width,
                    inner.y + y * inner.height,
                    inner.width * 0.3,
                    inner.height * 0.3,
                );
                f.fill(&PathBuilder::new().rect(s).build(), Fill::new(ink));
            }
        }
        Glyph::Ungroup => {
            for (x, y) in [(0., 0.), (0.6, 0.6)] {
                let s = Rect::new(
                    inner.x + x * inner.width,
                    inner.y + y * inner.height,
                    inner.width * 0.4,
                    inner.height * 0.4,
                );
                f.stroke(&PathBuilder::new().rect(s).build(), Stroke::new(1.4, ink));
            }
        }
    }
}

fn draw_tool(f: &mut Frame, tool: Tool, r: Rect, ink: Color, stroke: Stroke) {
    let q = |x: f32, y: f32| Point::new(r.x + x * r.width, r.y + y * r.height);
    match tool {
        Tool::Select => {
            let p = line_path(
                &[
                    (0.15, 0.05),
                    (0.15, 0.85),
                    (0.35, 0.68),
                    (0.5, 0.98),
                    (0.65, 0.9),
                    (0.5, 0.62),
                    (0.75, 0.6),
                ],
                r,
                true,
            );
            f.fill(&p, Fill::new(ink));
            f.stroke(
                &p,
                Stroke {
                    width: 1.,
                    ..stroke
                },
            );
        }
        Tool::Hand => {
            for x in [0.3, 0.45, 0.6, 0.75] {
                f.stroke(
                    &line_path(&[(x, 0.55), (x, 0.1 + (x - 0.3) * 0.1)], r, false),
                    stroke,
                );
            }
            let mut b = PathBuilder::new();
            b.move_to(q(0.3, 0.55))
                .line_to(q(0.3, 0.7))
                .cubic_to(q(0.3, 1.0), q(0.75, 1.0), q(0.75, 0.7))
                .line_to(q(0.75, 0.55));
            f.stroke(&b.build(), stroke);
        }
        Tool::Rectangle => f.stroke(
            &PathBuilder::new()
                .rounded_rect(
                    Rect::new(r.x, r.y + r.height * 0.1, r.width, r.height * 0.8),
                    2.,
                )
                .build(),
            stroke,
        ),
        Tool::Diamond => f.stroke(
            &line_path(&[(0.5, 0.), (1., 0.5), (0.5, 1.), (0., 0.5)], r, true),
            stroke,
        ),
        Tool::Ellipse => {
            let c = r.center();
            f.with_transform(
                Transform2D::translate(-c.x, -c.y)
                    .then(Transform2D::scale(1., 0.8))
                    .then(Transform2D::translate(c.x, c.y)),
                |f| {
                    f.stroke(&PathBuilder::new().circle(c, r.width / 2.).build(), stroke);
                },
            );
        }
        Tool::Arrow => {
            f.stroke(&line_path(&[(0., 1.), (1., 0.)], r, false), stroke);
            f.stroke(
                &line_path(&[(0.45, 0.), (1., 0.), (1., 0.55)], r, false),
                stroke,
            );
        }
        Tool::Line => f.stroke(&line_path(&[(0., 1.), (1., 0.)], r, false), stroke),
        Tool::Freedraw => {
            let mut b = PathBuilder::new();
            b.move_to(q(0., 0.8))
                .cubic_to(q(0.3, 0.2), q(0.45, 1.1), q(0.7, 0.5))
                .cubic_to(q(0.8, 0.3), q(0.9, 0.25), q(1., 0.1));
            f.stroke(&b.build(), stroke);
        }
        Tool::Text => {
            f.stroke(&line_path(&[(0.1, 0.1), (0.9, 0.1)], r, false), stroke);
            f.stroke(&line_path(&[(0.5, 0.1), (0.5, 0.95)], r, false), stroke);
            f.stroke(&line_path(&[(0.35, 0.95), (0.65, 0.95)], r, false), stroke);
        }
        Tool::Image => {
            f.stroke(
                &PathBuilder::new()
                    .rounded_rect(
                        Rect::new(r.x, r.y + r.height * 0.1, r.width, r.height * 0.8),
                        2.,
                    )
                    .build(),
                stroke,
            );
            f.stroke(
                &line_path(
                    &[
                        (0.05, 0.8),
                        (0.35, 0.45),
                        (0.55, 0.65),
                        (0.7, 0.5),
                        (0.95, 0.8),
                    ],
                    r,
                    false,
                ),
                Stroke {
                    width: 1.3,
                    ..stroke
                },
            );
            f.fill(
                &PathBuilder::new().circle(q(0.72, 0.28), 1.6).build(),
                Fill::new(ink),
            );
        }
        Tool::Frame => {
            for v in [0.2, 0.8] {
                f.stroke(&line_path(&[(v, 0.), (v, 1.)], r, false), stroke);
                f.stroke(&line_path(&[(0., v), (1., v)], r, false), stroke);
            }
        }
        Tool::Laser => {
            f.stroke(&line_path(&[(0.05, 0.95), (0.6, 0.4)], r, false), stroke);
            f.fill(
                &PathBuilder::new()
                    .circle(
                        Point::new(r.x + r.width * 0.8, r.y + r.height * 0.2),
                        r.width * 0.18,
                    )
                    .build(),
                Fill::new(ink),
            );
        }
        Tool::Eraser => {
            let c = r.center();
            f.with_transform(Transform2D::rotate_about(-0.7, c), |f| {
                f.stroke(
                    &PathBuilder::new()
                        .rounded_rect(
                            Rect::new(
                                r.x + r.width * 0.05,
                                r.y + r.height * 0.3,
                                r.width * 0.9,
                                r.height * 0.4,
                            ),
                            2.,
                        )
                        .build(),
                    stroke,
                );
                f.stroke(
                    &line_path(&[(0.45, 0.3), (0.45, 0.7)], r, false),
                    Stroke {
                        width: 1.2,
                        ..stroke
                    },
                );
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::headless::HeadlessHost;
    use crate::{Modifiers, Theme};

    fn key(key: Key) -> Event {
        Event::KeyDown {
            key,
            modifiers: Modifiers::default(),
            keypad: false,
        }
    }

    #[test]
    fn hovering_and_selecting_do_not_redraw_the_scene() {
        let scene = Scene::parse(
            r##"{"type":"excalidraw","elements":[
                {"id":"a","x":400,"y":200,"width":120,"height":80,"backgroundColor":"#ffc9c9"},
                {"id":"b","x":640,"y":340,"width":100,"height":60}]}"##,
        )
        .unwrap_or_default();
        let editor = DiagramEditor::with_scene(scene);
        let mut host = HeadlessHost::new(editor, Theme::default_dark(), 1000, 640, 1., false);
        host.layout();
        let plain = host.render();
        let builds = host.widget.layers.borrow().scene_builds;
        assert!(builds > 0);
        host.dispatch(&Event::PointerMove(Point::new(460., 240.)));
        host.render();
        host.widget.state_mut().set_selection(vec!["a".into()]);
        let selected = host.render();
        assert_ne!(plain.data, selected.data, "the overlay shows the selection");
        host.widget.state_mut().set_selection(vec!["b".into()]);
        host.render();
        assert_eq!(host.widget.layers.borrow().scene_builds, builds);
        host.widget.state_mut().pan_by(10., 0.);
        host.render();
        assert_eq!(host.widget.layers.borrow().scene_builds, builds + 1);
    }

    #[test]
    fn a_blinking_caret_does_not_draw_the_tool_buttons_again() {
        let mut host = HeadlessHost::new(
            DiagramEditor::new(),
            Theme::default_dark(),
            1000,
            640,
            1.,
            false,
        );
        host.layout();
        host.widget.state_mut().set_tool(Tool::Text);
        let pos = Point::new(500., 320.);
        for event in [
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            },
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            },
        ] {
            host.dispatch(&event);
        }
        let solid = host.render();
        let builds = host.widget.layers.borrow().chrome_builds;
        assert!(builds > 0);
        host.step_tick(600.);
        assert_ne!(solid.data, host.render().data, "the caret blinks");
        assert_eq!(host.widget.layers.borrow().chrome_builds, builds);
        // A button that looks different is drawn again, and only its own panel.
        let tools = host.widget.chrome(&host.context());
        host.dispatch(&Event::PointerMove(tools[0].items[1].rect.center()));
        host.render();
        assert_eq!(host.widget.layers.borrow().chrome_builds, builds + 1);
    }

    #[test]
    fn the_focus_ring_only_visits_controls_that_enter_can_activate() {
        let editor = DiagramEditor::new();
        let id = editor.id;
        let mut host = HeadlessHost::new(editor, Theme::default_dark(), 1000, 640, 1., false);
        host.layout();
        host.focused = Some(id);
        let mut visited = 0;
        for _ in 0..24 {
            host.dispatch(&key(Key::Tab));
            let ctx = UiContext {
                theme: &Theme::default_dark(),
                compact: false,
                focused: Some(id),
                focus_visible: true,
                scale_factor: 1.,
            };
            let panels = host.widget.chrome(&ctx);
            if host.widget.focus.is_some() {
                let ringed = host.widget.focused(&panels);
                assert!(ringed.is_some_and(|i| i.enabled && i.shown));
                visited += 1;
            }
        }
        assert!(visited > 5, "Tab reached {visited} controls");
    }
}
