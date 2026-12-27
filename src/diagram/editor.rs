//! The diagram editor state machine: tools, selection, gestures, text editing, snapping,
//! bindings, undo, clipboard and drawing of the overlay. [`DiagramProgram`] plugs it
//! into [`crate::graphics::VectorCanvas`].

use super::fonts::DiagramFont;
use super::geom::{self, hit, local_box, pivot, raw_bounds, rot, union_bounds};
use super::history::{History, Snapshot};
use super::images::{self, Loaded};
use super::render::{
    ImageCache, ShapeCache, draw_element_cached, draw_label_gap, in_view, measure_text_block,
    parse_color, themed,
};
use super::rough::P;
use super::scene::{
    Binding, Element, ElementKind, FileEntry, MAX_POINTS, Roundness, Scene, SceneError,
};
use crate::clipboard::{Clipboard, MemoryClipboard};
use crate::graphics::{
    CanvasEventContext, CanvasProgram, CursorIcon, EventStatus, Fill, Frame, Geometry, LineCap,
    LineJoin, PathBuilder, Stroke, Transform2D,
};
use crate::theme::ThemeMode;
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

mod arrange;
mod crop;
mod elbow;
mod find;
mod holder;
mod text;
pub use arrange::Align;
pub(super) use find::Ask;
pub use find::link_marks;
use text::TextEdit;

use crate::{
    Canvas, Color, DragPhase, DropPayload, Event, ImeEvent, Key, Modifiers, MouseButton, Point,
    Rect, Size, Theme,
};

/// The active tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Select, move, resize and rotate (V).
    Select,
    /// Pan the canvas (H).
    Hand,
    /// Rectangle (R).
    Rectangle,
    /// Diamond (D).
    Diamond,
    /// Ellipse (O).
    Ellipse,
    /// Arrow (A).
    Arrow,
    /// Line (L).
    Line,
    /// Freehand pen (P).
    Freedraw,
    /// Text (T).
    Text,
    /// Insert an image (9).
    Image,
    /// Named frame that holds shapes (F).
    Frame,
    /// Point without changing the drawing (K).
    Laser,
    /// Eraser (E).
    Eraser,
}
impl Tool {
    /// Every tool in toolbar order.
    pub const ALL: [Tool; 13] = [
        Tool::Select,
        Tool::Hand,
        Tool::Rectangle,
        Tool::Diamond,
        Tool::Ellipse,
        Tool::Arrow,
        Tool::Line,
        Tool::Freedraw,
        Tool::Text,
        Tool::Image,
        Tool::Frame,
        Tool::Eraser,
        Tool::Laser,
    ];
    /// Human-readable name.
    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Selection",
            Tool::Hand => "Hand",
            Tool::Rectangle => "Rectangle",
            Tool::Diamond => "Diamond",
            Tool::Ellipse => "Ellipse",
            Tool::Arrow => "Arrow",
            Tool::Line => "Line",
            Tool::Freedraw => "Draw",
            Tool::Text => "Text",
            Tool::Image => "Image",
            Tool::Frame => "Frame",
            Tool::Eraser => "Eraser",
            Tool::Laser => "Laser pointer",
        }
    }
    /// The Excalidraw shortcut key.
    pub fn shortcut(self) -> char {
        match self {
            Tool::Select => 'v',
            Tool::Hand => 'h',
            Tool::Rectangle => 'r',
            Tool::Diamond => 'd',
            Tool::Ellipse => 'o',
            Tool::Arrow => 'a',
            Tool::Line => 'l',
            Tool::Freedraw => 'p',
            Tool::Text => 't',
            Tool::Image => '9',
            Tool::Frame => 'f',
            Tool::Eraser => 'e',
            Tool::Laser => 'k',
        }
    }
    /// The tool for a shortcut letter or digit.
    pub fn from_key(c: char) -> Option<Tool> {
        let c = c.to_ascii_lowercase();
        Some(match c {
            'v' | '1' => Tool::Select,
            'h' => Tool::Hand,
            'r' | '2' => Tool::Rectangle,
            'd' | '3' => Tool::Diamond,
            'o' | '4' => Tool::Ellipse,
            'a' | '5' => Tool::Arrow,
            'l' | '6' => Tool::Line,
            'p' | '7' => Tool::Freedraw,
            't' | '8' => Tool::Text,
            '9' => Tool::Image,
            'f' => Tool::Frame,
            'e' | '0' => Tool::Eraser,
            'k' => Tool::Laser,
            _ => return None,
        })
    }
}

/// Notifications for the owner of the editor.
#[derive(Clone, Debug, PartialEq)]
pub enum DiagramMessage {
    /// The scene changed (an edit was committed, or undo/redo ran): save it.
    Changed,
    /// The selection changed.
    SelectionChanged,
    /// The tool changed.
    ToolChanged(Tool),
    /// A person wants to open the page or write to the address a shape leads to. It is an
    /// `http`, `https` or `mailto` address.
    OpenLink(String),
    /// The image tool was used at this scene point: pick a file and call
    /// [`DiagramState::insert_image`].
    ImageRequested(Point),
    /// A picked or dropped picture was not inserted; the text says why.
    ImageFailed(String),
    /// Pasted or dropped scene content was not added.
    SceneRejected(SceneError),
}

/// Style applied to new elements and to the selection.
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    /// Stroke color.
    pub stroke_color: String,
    /// Fill color.
    pub background_color: String,
    /// Fill pattern.
    pub fill_style: String,
    /// Stroke width.
    pub stroke_width: f64,
    /// `solid`, `dashed` or `dotted`.
    pub stroke_style: String,
    /// Sketchiness 0 to 2.
    pub roughness: f64,
    /// Opacity 0 to 100.
    pub opacity: f64,
    /// Rounded corners (shapes) or curved lines.
    pub rounded: bool,
    /// Text size.
    pub font_size: f64,
    /// Letters of text.
    pub font: DiagramFont,
    /// `left`, `center` or `right`.
    pub text_align: String,
    /// Where text sits in a shape: `top`, `middle` or `bottom`.
    pub vertical_align: String,
    /// How arrows run.
    pub arrow: ArrowKind,
    /// What an arrow starts with.
    pub start_arrowhead: Option<String>,
    /// What an arrow ends with.
    pub end_arrowhead: Option<String>,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            stroke_color: "#1e1e1e".into(),
            background_color: "transparent".into(),
            fill_style: "hachure".into(),
            stroke_width: 2.,
            stroke_style: "solid".into(),
            roughness: 1.,
            opacity: 100.,
            rounded: true,
            font_size: 20.,
            font: DiagramFont::Hand,
            text_align: "left".into(),
            vertical_align: "middle".into(),
            arrow: ArrowKind::Round,
            start_arrowhead: None,
            end_arrowhead: Some("arrow".into()),
        }
    }
}

/// How an arrow runs from one point to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowKind {
    /// Straight, with sharp corners.
    Sharp,
    /// In a curve.
    Round,
    /// Level and upright only, around the shapes it joins.
    Elbow,
}
impl ArrowKind {
    /// How `e` runs.
    pub fn of(e: &Element) -> Self {
        match (e.elbowed, e.roundness.is_some()) {
            (true, _) => Self::Elbow,
            (_, true) => Self::Round,
            _ => Self::Sharp,
        }
    }
    fn wear(self, e: &mut Element) {
        e.elbowed = self == Self::Elbow;
        if !e.elbowed {
            e.extras.retain(|(key, _)| key != "fixedSegments");
        }
        e.roundness = (self == Self::Round).then_some(Roundness {
            kind: 2,
            value: None,
        });
    }
}

/// One style change.
#[derive(Clone, Debug, PartialEq)]
pub enum StyleProp {
    /// Stroke color.
    StrokeColor(String),
    /// Fill color.
    Background(String),
    /// Fill pattern.
    FillStyle(String),
    /// Stroke width.
    StrokeWidth(f64),
    /// Dash style.
    StrokeStyle(String),
    /// Sketchiness.
    Roughness(f64),
    /// Opacity.
    Opacity(f64),
    /// Rounded or sharp.
    Rounded(bool),
    /// Text size.
    FontSize(f64),
    /// Letters of text.
    Font(DiagramFont),
    /// `left`, `center` or `right`.
    TextAlign(String),
    /// `top`, `middle` or `bottom` in a shape.
    VerticalAlign(String),
    /// How arrows run.
    Arrow(ArrowKind),
    /// What arrows start with: `arrow`, `triangle`, `circle`, `bar`, `diamond`, or nothing.
    StartArrowhead(Option<String>),
    /// What arrows end with.
    EndArrowhead(Option<String>),
}

/// Stacking command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZOrder {
    /// To the top.
    Front,
    /// One step up.
    Forward,
    /// One step down.
    Backward,
    /// To the bottom.
    Back,
}

/// A selection handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// Top-left corner.
    NW,
    /// Top edge.
    N,
    /// Top-right corner.
    NE,
    /// Right edge.
    E,
    /// Bottom-right corner.
    SE,
    /// Bottom edge.
    S,
    /// Bottom-left corner.
    SW,
    /// Left edge.
    W,
    /// Rotation handle above the box.
    Rotate,
}
impl Handle {
    const RESIZE: [Handle; 8] = [
        Handle::NW,
        Handle::N,
        Handle::NE,
        Handle::E,
        Handle::SE,
        Handle::S,
        Handle::SW,
        Handle::W,
    ];
    fn dir(self) -> (f64, f64) {
        match self {
            Handle::NW => (-1., -1.),
            Handle::N => (0., -1.),
            Handle::NE => (1., -1.),
            Handle::E => (1., 0.),
            Handle::SE => (1., 1.),
            Handle::S => (0., 1.),
            Handle::SW => (-1., 1.),
            Handle::W => (-1., 0.),
            Handle::Rotate => (0., -1.),
        }
    }
}

/// A snapping guide in scene units: a vertical (`x`) or horizontal (`y`) line.
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    /// `true` for a vertical line at `at`.
    pub vertical: bool,
    /// Coordinate of the line.
    pub at: f64,
    /// Extent along the line.
    pub span: (f64, f64),
}

#[derive(Clone, Debug)]
enum Interaction {
    None,
    Pan {
        from: Point,
        scroll: P,
    },
    Marquee {
        from: P,
        to: P,
        base: Vec<String>,
    },
    Move {
        from: P,
        originals: Vec<(String, f64, f64)>,
        bounds: (f64, f64, f64, f64),
        moved: bool,
        toggle: Option<String>,
    },
    Resize {
        handle: Handle,
        originals: Vec<Element>,
        frame: OrientedBox,
        pad: f64,
    },
    Rotate {
        originals: Vec<Element>,
        center: P,
        start: f64,
    },
    /// An edge of the part of a picture that shows is pulled, or the picture behind it.
    Crop {
        handle: Option<Handle>,
        original: Box<Element>,
        frame: OrientedBox,
        pad: f64,
        from: P,
    },
    Create {
        id: String,
        from: P,
    },
    Draw {
        id: String,
    },
    Vertex {
        id: String,
        index: usize,
    },
    /// A new point that begins to exist once it is pulled away.
    Bend {
        id: String,
        index: usize,
        from: Option<P>,
    },
    Multi {
        id: String,
    },
    Laser,
    Erase,
}

#[derive(Clone, Copy, Debug)]
struct OrientedBox {
    center: P,
    w: f64,
    h: f64,
    angle: f64,
}

struct Handled {
    status: bool,
    redraw: bool,
}
const HANDLED: Handled = Handled {
    status: true,
    redraw: true,
};
const IGNORED: Handled = Handled {
    status: false,
    redraw: false,
};

/// Everything the editor remembers between events.
pub struct DiagramState {
    scene: Scene,
    tool: Tool,
    tool_locked: bool,
    selection: Vec<String>,
    scroll: P,
    zoom: f64,
    style: Style,
    view: Size,
    interaction: Interaction,
    before: Option<Snapshot>,
    history: History,
    /// The elements of the latest snapshot, which the next one shares.
    last_snapshot: Vec<Arc<Element>>,
    guides: Vec<Guide>,
    images: ImageCache,
    /// Bumps whenever `images` changes.
    images_revision: u64,
    inbox: images::Inbox,
    /// Sketch geometry reused between redraws.
    shapes: RefCell<ShapeCache>,
    /// The host paints the caret itself, so blinking does not redraw the scene.
    host_caret: bool,
    text: Option<TextEdit>,
    pointer: Point,
    // Canvas positions and remaining life. Never part of a scene or undo step.
    trail: std::collections::VecDeque<(Point, f32)>,
    space: bool,
    clipboard: Box<dyn Clipboard>,
    outbox: Vec<DiagramMessage>,
    rng: u64,
    erasing: Vec<String>,
    snap_objects: bool,
    touch: bool,
    caret_on: bool,
    hover: Option<String>,
    revision: u64,
    drag_mods: Modifiers,
    copied_style: Option<Style>,
    /// The picture whose edges the handles move.
    cropping: Option<String>,
    /// What the widget is to ask next.
    asks: Option<Ask>,
}
impl Default for DiagramState {
    fn default() -> Self {
        Self {
            scene: Scene::default(),
            tool: Tool::Select,
            tool_locked: false,
            selection: Vec::new(),
            scroll: (0., 0.),
            zoom: 1.,
            style: Style::default(),
            view: Size::new(800., 600.),
            interaction: Interaction::None,
            before: None,
            history: History::default(),
            last_snapshot: Vec::new(),
            guides: Vec::new(),
            images: ImageCache::new(),
            images_revision: 0,
            inbox: images::Inbox::default(),
            shapes: RefCell::default(),
            host_caret: false,
            text: None,
            pointer: Point::ZERO,
            trail: Default::default(),
            space: false,
            clipboard: Box::new(MemoryClipboard::new()),
            outbox: Vec::new(),
            rng: time_seed(),
            erasing: Vec::new(),
            snap_objects: true,
            touch: false,
            caret_on: true,
            hover: None,
            revision: 0,
            drag_mods: Modifiers::default(),
            copied_style: None,
            cropping: None,
            asks: None,
        }
    }
}

const HANDLE_PAD: f64 = 6.;
const ROTATE_GAP: f64 = 22.;
const SNAP_PX: f64 = 8.;

fn is_cmd(m: Modifiers) -> bool {
    m.meta || m.ctrl
}
fn pt(p: P) -> Point {
    Point::new(p.0 as f32, p.1 as f32)
}
fn same(a: &[String], b: &[String]) -> bool {
    let b_set: HashSet<&String> = b.iter().collect();
    a.len() == b.len() && a.iter().all(|x| b_set.contains(x))
}

// ---------------------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------------------
impl DiagramState {
    /// Replaces the scene (clears undo history, selection and any gesture).
    pub fn load(&mut self, scene: Scene) {
        self.scene = scene;
        self.history.clear();
        self.last_snapshot.clear();
        self.selection.clear();
        self.interaction = Interaction::None;
        self.text = None;
        self.before = None;
        self.cropping = None;
        // A new inbox drops whatever was still loading for the previous scene.
        self.images.clear();
        self.images_revision += 1;
        self.inbox = images::Inbox::default();
        self.shapes = RefCell::default();
        let files = images::referenced(&self.scene.files, self.scene.elements.iter());
        images::load_scene(&self.inbox, files, images::IMAGE_BUDGET);
        let a = &self.scene.app_state;
        self.zoom = a.zoom.unwrap_or(1.).clamp(0.1, 30.);
        self.scroll = (a.scroll_x.unwrap_or(0.), a.scroll_y.unwrap_or(0.));
        self.revision += 1;
    }
    /// The current scene.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    /// The scene as JSON text, with the current view stored in `appState`.
    pub fn to_json(&self) -> String {
        let mut s = self.scene.clone();
        s.app_state.scroll_x = Some(self.scroll.0);
        s.app_state.scroll_y = Some(self.scroll.1);
        s.app_state.zoom = Some(self.zoom);
        s.to_json_string()
    }
    /// Bumps whenever the scene content changes.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// The active tool.
    pub fn tool(&self) -> Tool {
        self.tool
    }
    /// Whether the tool stays active after drawing (Q).
    pub fn tool_locked(&self) -> bool {
        self.tool_locked
    }
    /// Selected element ids.
    pub fn selection(&self) -> &[String] {
        &self.selection
    }
    /// Zoom factor.
    pub fn zoom(&self) -> f64 {
        self.zoom
    }
    /// Scroll offset in scene units (`screen = (scene + scroll) * zoom`).
    pub fn scroll(&self) -> (f64, f64) {
        self.scroll
    }
    /// The style used for new elements.
    pub fn style(&self) -> &Style {
        &self.style
    }
    /// The guides shown while snapping.
    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }
    /// Whether undo is available.
    pub fn can_undo(&self) -> bool {
        self.history.can_undo()
    }
    /// Whether redo is available.
    pub fn can_redo(&self) -> bool {
        self.history.can_redo()
    }
    /// Id of the text element being edited.
    pub fn editing_text(&self) -> Option<&str> {
        self.text.as_ref().map(|t| t.id.as_str())
    }
    /// Grid spacing when the grid is on.
    pub fn grid(&self) -> Option<f64> {
        let off = self
            .scene
            .app_state
            .extras
            .iter()
            .any(|(k, v)| k == "gridModeEnabled" && v.as_bool() == Some(false));
        self.scene.app_state.grid_size.filter(|_| !off)
    }
    /// Whether pictures are still being read or decoded. Call [`Self::poll_images`] to
    /// show the ones that have arrived.
    pub fn images_loading(&self) -> bool {
        Arc::strong_count(&self.inbox) > 1 || images::ready(&self.inbox)
    }
    pub(crate) fn images_ready(&self) -> bool {
        images::ready(&self.inbox)
    }
    /// Shows the pictures that have finished loading.
    pub fn poll_images(&mut self) {
        for item in images::take(&self.inbox) {
            match item {
                Loaded::Scene(id, data) => {
                    if data.rgba().len() <= self.image_room() {
                        self.images.insert(id, data);
                        self.images_revision += 1;
                    }
                }
                Loaded::Picked { bytes, data, at } => {
                    if !self.insert_decoded(&bytes, data, Some(at)) {
                        self.fail_image("The picture does not fit in the image memory limit");
                    }
                }
                Loaded::Failed(why) => self.fail_image(&why),
            }
        }
    }
    /// Blocks until every picture has loaded (snapshots and tests).
    pub fn wait_for_images(&mut self) {
        while self.images_loading() {
            self.poll_images();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }
    /// Uses `clipboard` for copy, cut and paste.
    pub fn set_clipboard(&mut self, clipboard: Box<dyn Clipboard>) {
        self.clipboard = clipboard;
    }
    /// Takes the pending notifications.
    pub fn drain_messages(&mut self) -> Vec<DiagramMessage> {
        std::mem::take(&mut self.outbox)
    }
    pub(crate) fn set_touch(&mut self, touch: bool) {
        self.touch = touch;
    }
    pub(crate) fn set_view(&mut self, size: Size) {
        self.view = size;
    }
    pub(crate) fn view_size(&self) -> Size {
        self.view
    }
    pub(crate) fn touch(&self) -> bool {
        self.touch
    }
    pub(crate) fn set_host_caret(&mut self) {
        self.host_caret = true;
    }
    /// Screen position of the text caret, for IME candidate windows.
    pub fn caret_screen_rect(&self) -> Option<Rect> {
        let (top, bottom) = self.caret_ends()?;
        let (a, b) = (self.to_screen(top), self.to_screen(bottom));
        Some(Rect::new(
            a.x.min(b.x),
            a.y.min(b.y),
            (a.x - b.x).abs().max(1.),
            (a.y - b.y).abs().max(1.),
        ))
    }

    /// Screen point of a scene point.
    pub fn to_screen(&self, p: P) -> Point {
        Point::new(
            ((p.0 + self.scroll.0) * self.zoom) as f32,
            ((p.1 + self.scroll.1) * self.zoom) as f32,
        )
    }
    /// Scene point under a screen point.
    pub fn to_scene(&self, p: Point) -> P {
        (
            f64::from(p.x) / self.zoom - self.scroll.0,
            f64::from(p.y) / self.zoom - self.scroll.1,
        )
    }

    /// Switches tool, committing text and dropping the selection for drawing tools.
    pub fn set_tool(&mut self, tool: Tool) {
        self.commit_text();
        if self.tool != tool {
            self.trail.clear();
            if matches!(self.interaction, Interaction::Laser) {
                self.interaction = Interaction::None;
            }
            self.tool = tool;
            self.outbox.push(DiagramMessage::ToolChanged(tool));
        }
        if tool != Tool::Select && tool != Tool::Hand {
            self.set_selection(Vec::new());
        }
    }
    /// Replaces the selection (groups expand to all members).
    pub fn set_selection(&mut self, ids: Vec<String>) {
        let ids = self.expand_groups(ids);
        if !same(&ids, &self.selection) {
            self.selection = ids;
            self.outbox.push(DiagramMessage::SelectionChanged);
            self.cropping = None;
        }
    }
    /// Selects every visible element.
    pub fn select_all(&mut self) {
        let ids = self
            .scene
            .visible()
            .filter(|e| !e.locked && e.container_id.is_none())
            .map(|e| e.id.clone())
            .collect();
        self.set_selection(ids);
    }

    /// Sets the zoom keeping the scene point under `anchor` (screen) fixed.
    pub fn zoom_at(&mut self, anchor: Point, zoom: f64) {
        let z = zoom.clamp(0.1, 30.);
        let s = self.to_scene(anchor);
        self.zoom = z;
        self.scroll = (f64::from(anchor.x) / z - s.0, f64::from(anchor.y) / z - s.1);
    }
    /// Scrolls the view by a screen offset.
    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.scroll = (
            self.scroll.0 + f64::from(dx) / self.zoom,
            self.scroll.1 + f64::from(dy) / self.zoom,
        );
    }
    /// Zooms around the center of the view.
    pub fn zoom_by(&mut self, factor: f64) {
        let c = Point::new(self.view.width / 2., self.view.height / 2.);
        self.zoom_at(c, self.zoom * factor);
    }
    /// Sets 100% zoom around the view center.
    pub fn zoom_reset(&mut self) {
        let c = Point::new(self.view.width / 2., self.view.height / 2.);
        self.zoom_at(c, 1.);
    }
    /// Fits the selection (or everything) in view.
    pub fn zoom_to_fit(&mut self) {
        let b = if self.selection.is_empty() {
            union_bounds(self.scene.visible())
        } else {
            union_bounds(
                self.scene
                    .visible()
                    .filter(|e| self.selection.contains(&e.id)),
            )
        };
        let Some((x0, y0, x1, y1)) = b else {
            self.zoom = 1.;
            self.scroll = (0., 0.);
            return;
        };
        let margin = 48.;
        let (w, h) = ((x1 - x0).max(1.), (y1 - y0).max(1.));
        let (vw, vh) = (f64::from(self.view.width), f64::from(self.view.height));
        let z = ((vw - 2. * margin) / w)
            .min((vh - 2. * margin) / h)
            .clamp(0.1, 1.);
        self.zoom = z;
        self.scroll = (
            vw / (2. * z) - (x0 + x1) / 2.,
            vh / (2. * z) - (y0 + y1) / 2.,
        );
    }
    /// Turns the grid on (20 units) or off.
    pub fn toggle_grid(&mut self) {
        let on = self.grid().is_none();
        let app = &mut self.scene.app_state;
        if on {
            app.extras.retain(|(k, _)| k != "gridModeEnabled");
            app.grid_size = app.grid_size.or(Some(20.));
        } else {
            app.grid_size = None;
        }
    }
    /// Turns snapping to other elements on or off.
    pub fn set_snap_to_objects(&mut self, on: bool) {
        self.snap_objects = on;
    }
    /// Whether moved shapes snap to the edges and middles of others.
    pub fn snaps_to_objects(&self) -> bool {
        self.snap_objects
    }

    /// Applies a style change to the selection and to the defaults for new elements.
    pub fn apply_style(&mut self, prop: StyleProp) {
        match &prop {
            StyleProp::StrokeColor(c) => self.style.stroke_color = c.clone(),
            StyleProp::Background(c) => self.style.background_color = c.clone(),
            StyleProp::FillStyle(c) => self.style.fill_style = c.clone(),
            StyleProp::StrokeWidth(w) => self.style.stroke_width = *w,
            StyleProp::StrokeStyle(s) => self.style.stroke_style = s.clone(),
            StyleProp::Roughness(r) => self.style.roughness = *r,
            StyleProp::Opacity(o) => self.style.opacity = *o,
            StyleProp::Rounded(r) => self.style.rounded = *r,
            StyleProp::FontSize(s) => self.style.font_size = *s,
            StyleProp::Font(f) => self.style.font = *f,
            StyleProp::TextAlign(a) => self.style.text_align.clone_from(a),
            StyleProp::VerticalAlign(a) => self.style.vertical_align.clone_from(a),
            StyleProp::Arrow(a) => self.style.arrow = *a,
            StyleProp::StartArrowhead(h) => self.style.start_arrowhead.clone_from(h),
            StyleProp::EndArrowhead(h) => self.style.end_arrowhead.clone_from(h),
        }
        if self.selection.is_empty() {
            return;
        }
        let ids = self.with_bound_text(&self.selection.clone());
        self.edit(|s| {
            let mut turned = Vec::new();
            for id in &ids {
                let Some(e) = s.scene.element_mut(id) else {
                    continue;
                };
                let text = e.kind == ElementKind::Text;
                let arrow = e.kind == ElementKind::Arrow;
                match &prop {
                    StyleProp::StrokeColor(c) => e.stroke_color = c.clone(),
                    StyleProp::Background(c) if !text => e.background_color = c.clone(),
                    StyleProp::FillStyle(c) if !text => e.fill_style = c.clone(),
                    StyleProp::StrokeWidth(w) if !text => e.stroke_width = *w,
                    StyleProp::StrokeStyle(v) if !text => e.stroke_style = v.clone(),
                    StyleProp::Roughness(r) if !text => e.roughness = *r,
                    StyleProp::Opacity(o) => e.opacity = *o,
                    StyleProp::Rounded(r) if !text && !arrow => {
                        e.roundness = if *r {
                            Some(Roundness {
                                kind: if e.kind.is_linear() { 2 } else { 3 },
                                value: None,
                            })
                        } else {
                            None
                        };
                    }
                    StyleProp::FontSize(v) if text => e.font_size = *v,
                    StyleProp::Font(f) if text => e.font_family = f.family(),
                    StyleProp::TextAlign(a) if text => e.text_align.clone_from(a),
                    // Text of its own has no room around it.
                    StyleProp::VerticalAlign(a) if text && e.container_id.is_some() => {
                        e.vertical_align.clone_from(a);
                    }
                    StyleProp::Arrow(kind) if arrow => {
                        if ArrowKind::of(e) == *kind {
                            continue;
                        }
                        let was = e.elbowed;
                        kind.wear(e);
                        // The corners an elbow arrow found belong to nobody.
                        if was && e.points.len() > 2 {
                            e.points = vec![e.points[0], e.points[e.points.len() - 1]];
                            e.fit_to_points();
                        }
                        turned.push(id.clone());
                    }
                    StyleProp::StartArrowhead(h) if arrow => e.start_arrowhead.clone_from(h),
                    StyleProp::EndArrowhead(h) if arrow => e.end_arrowhead.clone_from(h),
                    _ => continue,
                }
                e.touch();
            }
            for id in &turned {
                s.run_anew(id);
            }
            for id in &ids {
                s.refit_text(id);
            }
        });
    }

    /// Moves the selection to another place in the stacking order.
    pub fn reorder(&mut self, how: ZOrder) {
        if self.selection.is_empty() {
            return;
        }
        let sel = self.with_bound_text(&self.selection.clone());
        self.edit(|s| {
            let els = &mut s.scene.elements;
            let is = |e: &Element| sel.contains(&e.id);
            match how {
                ZOrder::Front | ZOrder::Back => {
                    let (a, b): (Vec<Element>, Vec<Element>) =
                        std::mem::take(els).into_iter().partition(|e| is(e));
                    *els = if how == ZOrder::Front {
                        b.into_iter().chain(a).collect()
                    } else {
                        a.into_iter().chain(b).collect()
                    };
                }
                ZOrder::Forward => {
                    for i in (0..els.len()).rev() {
                        if !is(&els[i]) {
                            continue;
                        }
                        if let Some(j) = (i + 1..els.len()).find(|&j| !els[j].is_deleted) {
                            if !is(&els[j]) {
                                els.swap(i, j);
                            }
                        }
                    }
                }
                ZOrder::Backward => {
                    for i in 0..els.len() {
                        if !is(&els[i]) {
                            continue;
                        }
                        if let Some(j) = (0..i).rev().find(|&j| !els[j].is_deleted) {
                            if !is(&els[j]) {
                                els.swap(i, j);
                            }
                        }
                    }
                }
            }
        });
    }

    /// Groups the selection.
    pub fn group(&mut self) {
        if self.selection.len() < 2 {
            return;
        }
        let gid = self.new_id();
        let sel = self.selection.clone();
        self.edit(|s| {
            for id in &sel {
                if let Some(e) = s.scene.element_mut(id) {
                    e.group_ids.push(gid.clone());
                    e.touch();
                }
            }
        });
    }
    /// Dissolves the outermost group of the selection.
    pub fn ungroup(&mut self) {
        let outer: Vec<String> = self
            .selection
            .iter()
            .filter_map(|id| self.scene.element(id)?.group_ids.last().cloned())
            .collect();
        if outer.is_empty() {
            return;
        }
        let sel = self.selection.clone();
        self.edit(|s| {
            for e in s.scene.elements.iter_mut() {
                if let Some(at) = e.group_ids.iter().rposition(|g| outer.contains(g)) {
                    if sel.contains(&e.id) || e.group_ids[at..].len() == 1 {
                        e.group_ids.remove(at);
                        e.touch();
                    }
                }
            }
        });
    }
    /// Deletes the selection.
    pub fn delete_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let ids = self.with_bound_text(&self.selection.clone());
        self.edit(|s| s.delete_ids(&ids));
        self.set_selection(Vec::new());
    }
    /// Duplicates the selection 10 units down and right and selects the copies.
    pub fn duplicate(&mut self) {
        let sel = self.with_bound_text(&self.selection.clone());
        if sel.is_empty() {
            return;
        }
        let copies = self.clone_elements(&sel, (10., 10.));
        let ids: Vec<String> = copies
            .iter()
            .filter(|e| e.container_id.is_none() && e.frame_id.is_none())
            .map(|e| e.id.clone())
            .collect();
        self.edit(|s| {
            s.scene.elements.extend(copies);
            s.settle_frames(&ids);
        });
        self.set_selection(ids);
    }
    /// Moves the selection by a scene offset (arrow keys).
    pub fn nudge(&mut self, dx: f64, dy: f64) {
        let ids = self.with_bound_text(&self.selection.clone());
        if ids.is_empty() {
            return;
        }
        self.edit(|s| {
            for id in &ids {
                if let Some(e) = s.scene.element_mut(id) {
                    e.x += dx;
                    e.y += dy;
                    e.touch();
                }
            }
            s.update_bindings(&ids);
            s.settle_frames(&ids);
        });
    }

    /// Steps back one edit.
    pub fn undo(&mut self) {
        self.commit_text();
        let cur = self.snapshot();
        if let Some(prev) = self.history.undo(cur) {
            self.restore(prev);
        }
    }
    /// Steps forward one edit.
    pub fn redo(&mut self) {
        self.commit_text();
        let cur = self.snapshot();
        if let Some(next) = self.history.redo(cur) {
            self.restore(next);
        }
    }

    /// Adds an image (PNG, JPEG, BMP or PPM bytes) centered at `at` (scene units, or the
    /// view center). Returns `false` when the bytes cannot be decoded.
    pub fn insert_image(&mut self, bytes: &[u8], at: Option<Point>) -> bool {
        let Ok(data) = crate::image::decode(bytes) else {
            return false;
        };
        self.insert_decoded(bytes, Arc::new(data), at)
    }

    /// Reads and decodes picked or dropped files off the UI thread, then inserts them
    /// at `at`. Failures arrive as [`DiagramMessage::ImageFailed`].
    pub(super) fn load_image_files(&mut self, paths: Vec<std::path::PathBuf>, at: Point) {
        images::load_files(&self.inbox, paths, at);
        // Without threads the results are already here.
        #[cfg(target_arch = "wasm32")]
        self.poll_images();
    }

    fn image_room(&self) -> usize {
        let used: usize = self.images.values().map(|d| d.rgba().len()).sum();
        images::IMAGE_BUDGET.saturating_sub(used)
    }

    fn fail_image(&mut self, why: &str) {
        self.outbox
            .push(DiagramMessage::ImageFailed(why.to_owned()));
    }

    fn insert_decoded(
        &mut self,
        bytes: &[u8],
        data: Arc<crate::scene::ImageData>,
        at: Option<Point>,
    ) -> bool {
        if data.rgba().len() > self.image_room() {
            return false;
        }
        let mime = if bytes.starts_with(&[0x89, b'P']) {
            "image/png"
        } else if bytes.starts_with(&[0xff, 0xd8]) {
            "image/jpeg"
        } else if bytes.starts_with(b"GIF8") {
            "image/gif"
        } else if bytes.starts_with(b"BM") {
            "image/bmp"
        } else {
            "image/x-portable-pixmap"
        };
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for b in bytes {
            hash = (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
        }
        let file_id = format!("{hash:016x}");
        let (w, h) = (f64::from(data.width()), f64::from(data.height()));
        let k = (400. / w.max(h)).min(1.);
        let (w, h) = (w * k, h * k);
        let c = match at {
            Some(p) => (f64::from(p.x), f64::from(p.y)),
            None => self.to_scene(Point::new(self.view.width / 2., self.view.height / 2.)),
        };
        let mut e = self.make_element(ElementKind::Image, (c.0 - w / 2., c.1 - h / 2.));
        e.width = w;
        e.height = h;
        e.file_id = Some(file_id.clone());
        e.status = Some("saved".into());
        e.roundness = None;
        e.fill_style = "solid".into();
        let id = e.id.clone();
        self.images.insert(file_id.clone(), data);
        self.images_revision += 1;
        self.edit(|s| {
            if !s.scene.files.iter().any(|f| f.id == file_id) {
                s.scene
                    .files
                    .push(FileEntry::from_bytes(file_id.clone(), mime, bytes));
            }
            s.scene.elements.push(e);
            s.settle_frames(std::slice::from_ref(&id));
        });
        self.set_selection(vec![id]);
        self.tool = Tool::Select;
        true
    }

    /// Replaces the content with the elements of a copied scene (Excalidraw clipboard
    /// JSON or a scene document), as "New from clipboard" does.
    pub fn paste_scene(&mut self, text: &str, at: Option<P>) -> bool {
        let scene = match Scene::parse(text) {
            Ok(scene) => scene,
            Err(why @ (SceneError::TooLarge | SceneError::TooManyPoints)) => {
                self.outbox.push(DiagramMessage::SceneRejected(why));
                return false;
            }
            Err(_) => return false,
        };
        let ids: Vec<String> = scene
            .elements
            .iter()
            .filter(|e| !e.is_deleted)
            .map(|e| e.id.clone())
            .collect();
        if ids.is_empty() {
            return false;
        }
        let (dx, dy) = match (at, union_bounds(scene.visible())) {
            (Some(p), Some(b)) => (p.0 - (b.0 + b.2) / 2., p.1 - (b.1 + b.3) / 2.),
            _ => (10., 10.),
        };
        let mut pictures = images::referenced(&scene.files, scene.elements.iter());
        pictures.retain(|f| !self.images.contains_key(&f.id));
        images::load_scene(&self.inbox, pictures, self.image_room());
        let holder = std::mem::replace(&mut self.scene.elements, scene.elements);
        let copies = self.clone_elements(&ids, (dx, dy));
        self.scene.elements = holder;
        let files = scene.files;
        let sel: Vec<String> = copies
            .iter()
            .filter(|e| e.container_id.is_none() && e.frame_id.is_none())
            .map(|e| e.id.clone())
            .collect();
        self.edit(|s| {
            s.scene.elements.extend(copies);
            for f in files {
                if !s.scene.files.iter().any(|x| x.id == f.id) {
                    s.scene.files.push(f);
                }
            }
            s.settle_frames(&sel);
        });
        self.set_selection(sel);
        true
    }
}

fn time_seed() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x2545_F491_4F6C_DD1D);
    // `SystemTime::now` panics on wasm32-unknown-unknown.
    #[cfg(target_arch = "wasm32")]
    let n = (crate::platform::portable::local_days() as u64).wrapping_mul(0x2545_F491_4F6C_DD1D)
        ^ crate::platform::portable::now_ms().to_bits();
    (n ^ 0x9E37_79B9_7F4A_7C15).max(1)
}

/// Makes the generated ids reproducible (tests, recordings, snapshots).
impl DiagramState {
    /// Seeds the generator of element ids and sketch seeds.
    pub fn seed_ids(&mut self, seed: u64) {
        self.rng = seed.max(1);
    }
}

// ---------------------------------------------------------------------------------------
// Internals: history, ids, elements
// ---------------------------------------------------------------------------------------
impl DiagramState {
    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn new_id(&mut self) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
        loop {
            let mut id = String::with_capacity(21);
            let mut r = self.next_rand();
            for i in 0..21 {
                if i == 10 {
                    r = self.next_rand();
                }
                id.push(A[(r & 63) as usize] as char);
                r >>= 6;
            }
            if self.scene.element(&id).is_none() {
                return id;
            }
        }
    }
    fn new_seed(&mut self) -> u32 {
        ((self.next_rand() >> 16) as u32 & 0x7fff_ffff).max(1)
    }

    fn snapshot(&mut self) -> Snapshot {
        let s = Snapshot::sharing(
            &self.scene.elements,
            self.selection.clone(),
            &self.last_snapshot,
        );
        self.last_snapshot.clone_from(&s.elements);
        s
    }
    fn restore(&mut self, s: Snapshot) {
        self.scene.elements = s.elements.iter().map(|e| (**e).clone()).collect();
        self.last_snapshot = s.elements;
        self.selection = s
            .selection
            .into_iter()
            .filter(|id| self.scene.element(id).is_some_and(|e| !e.is_deleted))
            .collect();
        self.text = None;
        self.cropping = None;
        self.interaction = Interaction::None;
        self.revision += 1;
        self.outbox.push(DiagramMessage::Changed);
        self.outbox.push(DiagramMessage::SelectionChanged);
    }
    fn checkpoint(&mut self) {
        if self.before.is_none() {
            self.before = Some(self.snapshot());
        }
    }
    fn finish(&mut self) {
        if let Some(b) = self.before.take() {
            let same = b.elements.len() == self.scene.elements.len()
                && b.elements
                    .iter()
                    .zip(&self.scene.elements)
                    .all(|(old, new)| **old == *new);
            if !same {
                self.history.record(b);
                self.revision += 1;
                self.outbox.push(DiagramMessage::Changed);
            }
        }
    }
    fn edit(&mut self, f: impl FnOnce(&mut Self)) {
        let own = self.before.is_none();
        self.checkpoint();
        f(self);
        if own {
            self.finish();
        }
    }

    /// The selection with the text in its shapes and all that lies in its frames: what a copy or
    /// an export of the selection holds.
    pub fn selection_with_contents(&self) -> Vec<String> {
        self.with_bound_text(&self.selection)
    }
    /// `ids` with the text in those shapes, and with all that lies in those frames.
    fn with_bound_text(&self, ids: &[String]) -> Vec<String> {
        let ids = self.with_contents(ids);
        let mut out = ids.clone();
        for e in self.scene.visible() {
            if e.kind == ElementKind::Text
                && e.container_id.as_ref().is_some_and(|c| ids.contains(c))
                && !out.contains(&e.id)
            {
                out.push(e.id.clone());
            }
        }
        out
    }
    fn expand_groups(&self, ids: Vec<String>) -> Vec<String> {
        let mut by_id: HashMap<&str, &Element> = HashMap::new();
        let mut members: HashMap<&str, Vec<&str>> = HashMap::new();
        for e in &self.scene.elements {
            by_id.entry(e.id.as_str()).or_insert(e);
            if !e.is_deleted && e.container_id.is_none() {
                for g in &e.group_ids {
                    members.entry(g.as_str()).or_default().push(e.id.as_str());
                }
            }
        }
        let mut out: Vec<String> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut expanded: HashSet<&str> = HashSet::new();
        for id in ids {
            let Some(e) = by_id.get(id.as_str()) else {
                continue;
            };
            let id = e.container_id.clone().unwrap_or(id);
            let Some(e) = by_id.get(id.as_str()) else {
                continue;
            };
            if let Some(g) = e.group_ids.last() {
                if expanded.insert(g.as_str()) {
                    for &m in members.get(g.as_str()).into_iter().flatten() {
                        if seen.insert(m.to_owned()) {
                            out.push(m.to_owned());
                        }
                    }
                }
            } else if seen.insert(id.clone()) {
                out.push(id);
            }
        }
        out
    }

    fn make_element(&mut self, kind: ElementKind, at: P) -> Element {
        let (id, seed) = (self.new_id(), self.new_seed());
        let st = self.style.clone();
        let mut e = Element::new(id, kind.clone(), seed);
        e.x = at.0;
        e.y = at.1;
        e.stroke_color = st.stroke_color;
        e.opacity = st.opacity;
        if kind != ElementKind::Text {
            e.background_color = st.background_color;
            e.fill_style = st.fill_style;
            e.stroke_width = st.stroke_width;
            e.stroke_style = st.stroke_style;
            e.roughness = st.roughness;
        } else {
            e.font_size = st.font_size;
            e.font_family = st.font.family();
            e.text_align = st.text_align;
        }
        if st.rounded {
            e.roundness = match kind {
                ElementKind::Rectangle | ElementKind::Diamond => Some(Roundness {
                    kind: 3,
                    value: None,
                }),
                ElementKind::Line => Some(Roundness {
                    kind: 2,
                    value: None,
                }),
                _ => None,
            };
        }
        if kind == ElementKind::Arrow {
            st.arrow.wear(&mut e);
            e.start_arrowhead = st.start_arrowhead;
            e.end_arrowhead = st.end_arrowhead;
        }
        if kind.is_linear() {
            e.points = vec![(0., 0.)];
        }
        if kind == ElementKind::Frame {
            // It looks the same whatever the next shape will look like.
            e.stroke_color = "#bbb".into();
            e.background_color = "transparent".into();
            (e.stroke_width, e.roughness, e.opacity) = (2., 0., 100.);
            e.stroke_style = "solid".into();
        }
        e
    }

    fn clone_elements(&mut self, ids: &[String], offset: P) -> Vec<Element> {
        let src: Vec<Element> = self
            .scene
            .elements
            .iter()
            .filter(|e| ids.contains(&e.id) && !e.is_deleted)
            .cloned()
            .collect();
        let mut map: Vec<(String, String)> = Vec::new();
        let mut groups: Vec<(String, String)> = Vec::new();
        for e in &src {
            let n = self.new_id();
            map.push((e.id.clone(), n));
            for g in &e.group_ids {
                if !groups.iter().any(|(o, _)| o == g) {
                    let gn = self.new_id();
                    groups.push((g.clone(), gn));
                }
            }
        }
        let remap = |id: &str| map.iter().find(|(o, _)| o == id).map(|(_, n)| n.clone());
        let mut out = Vec::new();
        for mut e in src {
            let new_id = remap(&e.id).unwrap_or_default();
            e.id = new_id;
            e.seed = self.new_seed();
            e.x += offset.0;
            e.y += offset.1;
            e.group_ids = e
                .group_ids
                .iter()
                .filter_map(|g| groups.iter().find(|(o, _)| o == g).map(|(_, n)| n.clone()))
                .collect();
            e.bound_elements = e
                .bound_elements
                .iter()
                .filter_map(|(b, t)| Some((remap(b)?, t.clone())))
                .collect();
            e.container_id = e.container_id.as_deref().and_then(remap);
            e.frame_id = e.frame_id.as_deref().and_then(remap);
            e.index = None;
            for slot in [&mut e.start_binding, &mut e.end_binding] {
                *slot = slot.take().and_then(|mut b| {
                    b.element_id = remap(&b.element_id)?;
                    Some(b)
                });
            }
            e.version = 1;
            out.push(e);
        }
        out
    }

    fn delete_ids(&mut self, ids: &[String]) {
        for e in self.scene.elements.iter_mut() {
            if ids.contains(&e.id) {
                e.is_deleted = true;
                e.touch();
            }
        }
        for e in self.scene.elements.iter_mut() {
            if e.is_deleted {
                continue;
            }
            e.bound_elements.retain(|(b, _)| !ids.contains(b));
            for slot in [&mut e.start_binding, &mut e.end_binding] {
                if slot.as_ref().is_some_and(|b| ids.contains(&b.element_id)) {
                    *slot = None;
                }
            }
        }
    }

    /// Re-attaches arrows to moved or resized shapes and re-centers their text.
    fn update_bindings(&mut self, changed: &[String]) {
        let texts: Vec<String> = self
            .scene
            .visible()
            .filter(|e| {
                e.kind == ElementKind::Text
                    && e.container_id.as_ref().is_some_and(|c| changed.contains(c))
            })
            .map(|e| e.id.clone())
            .collect();
        for t in texts {
            self.refit_text(&t);
        }
        let arrows: Vec<String> = self
            .scene
            .visible()
            .filter(|e| {
                e.kind == ElementKind::Arrow
                    && [&e.start_binding, &e.end_binding]
                        .iter()
                        .any(|b| b.as_ref().is_some_and(|b| changed.contains(&b.element_id)))
            })
            .map(|e| e.id.clone())
            .collect();
        for a in &arrows {
            self.retarget_arrow(a, changed);
        }
        let labels = self.with_bound_text(&arrows);
        for id in labels.iter().filter(|id| !arrows.contains(id)) {
            self.refit_text(id);
        }
    }

    fn retarget_arrow(&mut self, id: &str, only: &[String]) {
        let Some(arrow) = self.scene.element(id).cloned() else {
            return;
        };
        if arrow.elbowed {
            self.reroute(id);
            return;
        }
        let mut abs: Vec<P> = arrow
            .points
            .iter()
            .map(|&(x, y)| (arrow.x + x, arrow.y + y))
            .collect();
        if abs.len() < 2 {
            return;
        }
        let n = abs.len();
        for (end, binding) in [(0usize, &arrow.start_binding), (n - 1, &arrow.end_binding)] {
            let Some(b) = binding else { continue };
            if !only.contains(&b.element_id) {
                continue;
            }
            let Some(shape) = self.scene.element(&b.element_id) else {
                continue;
            };
            let toward = if end == 0 { abs[1] } else { abs[n - 2] };
            abs[end] = geom::edge_point(shape, toward, b.gap);
        }
        if let Some(e) = self.scene.element_mut(id) {
            set_linear_points(e, &abs);
        }
    }

    fn bind_endpoint(&mut self, arrow_id: &str, is_end: bool, p: P) {
        let tol = 12. / self.zoom;
        let target = self
            .scene
            .elements
            .iter()
            .rev()
            .find(|e| {
                !e.is_deleted
                    && e.kind.is_bindable()
                    // An arrow in a frame meets what is in it, not the frame.
                    && e.kind != ElementKind::Frame
                    && e.container_id.is_none()
                    && e.id != arrow_id
                    && geom::near_shape(e, p, tol)
            })
            .map(|e| e.id.clone());
        let old = self.scene.element(arrow_id).and_then(|a| {
            if is_end {
                a.end_binding.clone()
            } else {
                a.start_binding.clone()
            }
        });
        if let Some(o) = old {
            if let Some(s) = self.scene.element_mut(&o.element_id) {
                s.bound_elements.retain(|(b, _)| b != arrow_id);
            }
        }
        let binding = target.as_ref().map(|t| Binding {
            element_id: t.clone(),
            focus: 0.,
            gap: 4.,
            extras: Vec::new(),
        });
        if let Some(a) = self.scene.element_mut(arrow_id) {
            if is_end {
                a.end_binding = binding
            } else {
                a.start_binding = binding
            }
        }
        if let Some(t) = target {
            if let Some(s) = self.scene.element_mut(&t) {
                s.bound_elements.push((arrow_id.to_owned(), "arrow".into()));
            }
            self.hold(arrow_id, is_end, p);
            self.retarget_arrow(arrow_id, std::slice::from_ref(&t));
        }
    }
    /// An arrow that runs another way now meets its shapes anew.
    fn run_anew(&mut self, id: &str) {
        let Some(e) = self.scene.element(id) else {
            return;
        };
        let abs: Vec<P> = e.points.iter().map(|p| (e.x + p.0, e.y + p.1)).collect();
        let shapes: Vec<String> = [&e.start_binding, &e.end_binding]
            .into_iter()
            .flatten()
            .map(|b| b.element_id.clone())
            .collect();
        if let (Some(&a), Some(&b)) = (abs.first(), abs.last()) {
            self.hold(id, false, a);
            self.hold(id, true, b);
        }
        if shapes.is_empty() {
            self.reroute(id);
        } else {
            self.retarget_arrow(id, &shapes);
        }
    }

    fn unbind_arrows_not_in(&mut self, moving: &[String]) {
        let arrows: Vec<String> = self
            .scene
            .visible()
            .filter(|e| e.kind == ElementKind::Arrow && moving.contains(&e.id))
            .map(|e| e.id.clone())
            .collect();
        for id in arrows {
            for is_end in [false, true] {
                let b = self.scene.element(&id).and_then(|a| {
                    if is_end {
                        a.end_binding.clone()
                    } else {
                        a.start_binding.clone()
                    }
                });
                if let Some(b) = b {
                    if !moving.contains(&b.element_id) {
                        if let Some(s) = self.scene.element_mut(&b.element_id) {
                            s.bound_elements.retain(|(x, _)| x != &id);
                        }
                        if let Some(a) = self.scene.element_mut(&id) {
                            if is_end {
                                a.end_binding = None
                            } else {
                                a.start_binding = None
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Whether point `i` of a line can be moved. An elbow arrow finds its corners itself.
fn is_handle(e: &Element, i: usize) -> bool {
    !e.elbowed || i == 0 || i + 1 == e.points.len()
}

/// Stores absolute points on a linear element, moving its origin to the first point.
fn set_linear_points(e: &mut Element, abs: &[P]) {
    let Some(&(ox, oy)) = abs.first() else { return };
    e.x = ox;
    e.y = oy;
    e.points = abs.iter().map(|&(x, y)| (x - ox, y - oy)).collect();
    e.fit_to_points();
    e.touch();
}

// ---------------------------------------------------------------------------------------
// Selection frame, hit testing
// ---------------------------------------------------------------------------------------
impl DiagramState {
    fn selected_elements(&self) -> Vec<&Element> {
        let ids: HashSet<&str> = self.selection.iter().map(String::as_str).collect();
        self.scene
            .visible()
            .filter(|e| ids.contains(e.id.as_str()))
            .collect()
    }
    fn selection_box(&self) -> Option<OrientedBox> {
        let sel = self.selected_elements();
        match sel.as_slice() {
            [] => None,
            [e] if e.kind.is_linear() => None,
            [e] => Some(OrientedBox {
                center: pivot(e),
                w: e.width.max(1.),
                h: e.height.max(1.),
                angle: e.angle,
            }),
            many => {
                let (x0, y0, x1, y1) = union_bounds(many.iter().copied())?;
                Some(OrientedBox {
                    center: ((x0 + x1) / 2., (y0 + y1) / 2.),
                    w: (x1 - x0).max(1.),
                    h: (y1 - y0).max(1.),
                    angle: 0.,
                })
            }
        }
    }
    fn handle_point(&self, b: &OrientedBox, h: Handle) -> P {
        let pad = HANDLE_PAD / self.zoom;
        let (dx, dy) = h.dir();
        let off = if h == Handle::Rotate {
            (0., -(b.h / 2. + pad + ROTATE_GAP / self.zoom))
        } else {
            (dx * (b.w / 2. + pad), dy * (b.h / 2. + pad))
        };
        rot((b.center.0 + off.0, b.center.1 + off.1), b.center, b.angle)
    }
    /// Whether the selection has a handle to turn it.
    fn turns(&self) -> bool {
        let sel = self.selected_elements();
        self.cropping.is_none() && !sel.iter().any(|e| e.kind == ElementKind::Frame)
    }
    fn hit_handle(&self, pos: Point) -> Option<Handle> {
        let b = self.selection_box()?;
        let r = if self.touch { 14. } else { 9. };
        let edges = |h: &Handle| self.turns() || *h != Handle::Rotate;
        let near = |h: Handle| {
            let s = self.to_screen(self.handle_point(&b, h));
            (s.x - pos.x).abs() <= r && (s.y - pos.y).abs() <= r
        };
        if edges(&Handle::Rotate) && near(Handle::Rotate) {
            return Some(Handle::Rotate);
        }
        Handle::RESIZE.into_iter().find(|&h| near(h))
    }
    fn hit_vertex(&self, pos: Point) -> Option<(String, usize)> {
        let sel = self.selected_elements();
        let [e] = sel.as_slice() else { return None };
        if !e.kind.is_linear() || e.kind == ElementKind::Freedraw {
            return None;
        }
        let r = if self.touch { 14. } else { 8. };
        let c = pivot(e);
        for (i, &(px, py)) in e.points.iter().enumerate().rev() {
            if !is_handle(e, i) {
                continue;
            }
            let s = self.to_screen(rot((e.x + px, e.y + py), c, e.angle));
            if (s.x - pos.x).abs() <= r && (s.y - pos.y).abs() <= r {
                return Some((e.id.clone(), i));
            }
        }
        None
    }
    /// Where a single line or arrow can be bent: the middle of each part that is long enough to
    /// have room for it, with the place of the new point.
    fn bends(&self) -> Vec<(usize, P)> {
        let sel = self.selected_elements();
        let [e] = sel.as_slice() else { return vec![] };
        if !e.kind.is_linear() || e.kind == ElementKind::Freedraw {
            return vec![];
        }
        // The label of a straight arrow is there already.
        if e.points.len() == 2 && e.bound_elements.iter().any(|(_, t)| t == "text") {
            return vec![];
        }
        let c = pivot(e);
        let parts = e.points.windows(2).enumerate();
        parts
            .filter(|(i, _)| !e.elbowed || (*i > 0 && i + 2 < e.points.len()))
            .filter(|(_, w)| (w[0].0 - w[1].0).hypot(w[0].1 - w[1].1) * self.zoom > 48.)
            .map(|(i, w)| {
                let at = (e.x + (w[0].0 + w[1].0) / 2., e.y + (w[0].1 + w[1].1) / 2.);
                (i + 1, rot(at, c, e.angle))
            })
            .collect()
    }
    fn hit_bend(&self, pos: Point) -> Option<(String, usize)> {
        let r = if self.touch { 14. } else { 8. };
        let id = self.selection.first()?;
        self.bends().into_iter().find_map(|(index, p)| {
            let s = self.to_screen(p);
            let near = (s.x - pos.x).abs() <= r && (s.y - pos.y).abs() <= r;
            near.then(|| (id.clone(), index))
        })
    }
    fn hit_test(&self, p: P) -> Option<String> {
        let tol = if self.touch { 10. } else { 5. } / self.zoom;
        self.scene
            .elements
            .iter()
            .rev()
            .find(|e| !e.is_deleted && !e.locked && hit(e, p, tol))
            .map(|e| e.container_id.clone().unwrap_or_else(|| e.id.clone()))
    }

    fn snap(&mut self, p: P, skip: &[String]) -> P {
        self.guides.clear();
        let mut p = p;
        if let Some(g) = self.grid() {
            p = ((p.0 / g).round() * g, (p.1 / g).round() * g);
        }
        if !self.snap_objects {
            return p;
        }
        let thr = SNAP_PX / self.zoom;
        let mut bx: Option<(f64, f64)> = None;
        let mut by: Option<(f64, f64)> = None;
        for e in self.scene.visible().filter(|e| !skip.contains(&e.id)) {
            let b = raw_bounds(e);
            for x in [b.0, (b.0 + b.2) / 2., b.2] {
                if (x - p.0).abs() < thr && bx.is_none_or(|(d, _)| (x - p.0).abs() < d) {
                    bx = Some(((x - p.0).abs(), x));
                }
            }
            for y in [b.1, (b.1 + b.3) / 2., b.3] {
                if (y - p.1).abs() < thr && by.is_none_or(|(d, _)| (y - p.1).abs() < d) {
                    by = Some(((y - p.1).abs(), y));
                }
            }
        }
        if let Some((_, x)) = bx {
            p.0 = x;
            self.guides.push(Guide {
                vertical: true,
                at: x,
                span: (p.1 - 40., p.1 + 40.),
            });
        }
        if let Some((_, y)) = by {
            p.1 = y;
            self.guides.push(Guide {
                vertical: false,
                at: y,
                span: (p.0 - 40., p.0 + 40.),
            });
        }
        p
    }

    /// Snaps a moving box (`x0, y0, x1, y1`) to the grid and to other elements; returns the
    /// extra shift to apply.
    fn snap_move(&mut self, b: (f64, f64, f64, f64), skip: &[String]) -> P {
        self.guides.clear();
        let thr = SNAP_PX / self.zoom;
        let xs = [b.0, (b.0 + b.2) / 2., b.2];
        let ys = [b.1, (b.1 + b.3) / 2., b.3];
        let mut best: (Option<f64>, Option<f64>) = (None, None);
        let mut at: (f64, f64) = (0., 0.);
        if let Some(g) = self.grid() {
            let d = (b.0 / g).round() * g - b.0;
            if d.abs() < thr {
                best.0 = Some(d);
                at.0 = b.0 + d;
            }
            let d = (b.1 / g).round() * g - b.1;
            if d.abs() < thr {
                best.1 = Some(d);
                at.1 = b.1 + d;
            }
        }
        if self.snap_objects {
            for e in self.scene.visible().filter(|e| !skip.contains(&e.id)) {
                let o = raw_bounds(e);
                for t in [o.0, (o.0 + o.2) / 2., o.2] {
                    for x in xs {
                        let d = t - x;
                        if d.abs() < thr && best.0.is_none_or(|c| d.abs() < c.abs()) {
                            best.0 = Some(d);
                            at.0 = t;
                        }
                    }
                }
                for t in [o.1, (o.1 + o.3) / 2., o.3] {
                    for y in ys {
                        let d = t - y;
                        if d.abs() < thr && best.1.is_none_or(|c| d.abs() < c.abs()) {
                            best.1 = Some(d);
                            at.1 = t;
                        }
                    }
                }
            }
        }
        let (dx, dy) = (best.0.unwrap_or(0.), best.1.unwrap_or(0.));
        if best.0.is_some() {
            self.guides.push(Guide {
                vertical: true,
                at: at.0,
                span: (b.1 + dy - 30., b.3 + dy + 30.),
            });
        }
        if best.1.is_some() {
            self.guides.push(Guide {
                vertical: false,
                at: at.1,
                span: (b.0 + dx - 30., b.2 + dx + 30.),
            });
        }
        (dx, dy)
    }
}

// ---------------------------------------------------------------------------------------
// Gestures
// ---------------------------------------------------------------------------------------
impl DiagramState {
    pub(super) fn fading(&self) -> bool {
        self.trail.len() > usize::from(matches!(self.interaction, Interaction::Laser))
    }

    pub(super) fn fade(&mut self, dt: f32, reduced: bool) -> bool {
        if !self.fading() {
            return false;
        }
        let held = matches!(self.interaction, Interaction::Laser);
        let count = self.trail.len() - usize::from(held);
        for (_, life) in self.trail.iter_mut().take(count) {
            *life -= if reduced { 1. } else { dt / 240. };
        }
        self.trail.retain(|(_, life)| *life > 0.);
        true
    }

    fn pointer_down(&mut self, pos: Point, button: MouseButton, m: Modifiers) -> Handled {
        self.pointer = pos;
        self.drag_mods = m;
        let p = self.to_scene(pos);
        if let Interaction::Multi { id } = self.interaction.clone() {
            if button == MouseButton::Left {
                self.multi_add_point(&id, p);
                return HANDLED;
            }
        }
        if self.text.is_some() && button == MouseButton::Left && self.text_down(p, m.shift) {
            return HANDLED;
        }
        self.commit_text();
        if button == MouseButton::Middle
            || (button == MouseButton::Left && (self.space || self.tool == Tool::Hand))
        {
            self.interaction = Interaction::Pan {
                from: pos,
                scroll: self.scroll,
            };
            return HANDLED;
        }
        if button != MouseButton::Left {
            return IGNORED;
        }
        match self.tool {
            Tool::Select => self.select_down(pos, p, m),
            Tool::Hand => {}
            Tool::Rectangle
            | Tool::Diamond
            | Tool::Ellipse
            | Tool::Arrow
            | Tool::Line
            | Tool::Frame => {
                self.checkpoint();
                let kind = match self.tool {
                    Tool::Rectangle => ElementKind::Rectangle,
                    Tool::Diamond => ElementKind::Diamond,
                    Tool::Ellipse => ElementKind::Ellipse,
                    Tool::Arrow => ElementKind::Arrow,
                    Tool::Frame => ElementKind::Frame,
                    _ => ElementKind::Line,
                };
                let at = self.snap(p, &[]);
                let e = self.make_element(kind.clone(), at);
                let id = e.id.clone();
                self.scene.elements.push(e);
                if kind == ElementKind::Arrow {
                    self.bind_endpoint(&id, false, at);
                }
                self.interaction = Interaction::Create { id, from: at };
            }
            Tool::Freedraw => {
                self.checkpoint();
                let e = self.make_element(ElementKind::Freedraw, p);
                let id = e.id.clone();
                self.scene.elements.push(e);
                self.interaction = Interaction::Draw { id };
            }
            Tool::Text => {
                let hit = self
                    .hit_test(p)
                    .and_then(|id| self.scene.element(&id).cloned());
                match hit {
                    Some(e) if e.kind == ElementKind::Text => self.edit_text_of(&e.id),
                    _ => self.begin_text(p, None),
                }
            }
            Tool::Image => {
                self.outbox.push(DiagramMessage::ImageRequested(pt(p)));
                self.set_tool(Tool::Select);
            }
            Tool::Laser => {
                self.trail.clear();
                self.trail.push_back((pos, 1.));
                self.interaction = Interaction::Laser;
            }
            Tool::Eraser => {
                self.checkpoint();
                self.erasing.clear();
                self.erase_at(p);
                self.interaction = Interaction::Erase;
            }
        }
        HANDLED
    }

    fn erase_at(&mut self, p: P) {
        if let Some(id) = self.hit_test(p) {
            for m in self.expand_groups(vec![id]) {
                if !self.erasing.contains(&m) {
                    self.erasing.push(m);
                }
            }
        }
    }

    fn select_down(&mut self, pos: Point, p: P, m: Modifiers) {
        if self.crop_down(pos, p) {
            return;
        }
        if let Some(to) = self.hit_link(pos) {
            self.outbox.push(DiagramMessage::OpenLink(to));
            return;
        }
        if let Some(h) = self.hit_handle(pos) {
            let Some(b) = self.selection_box() else {
                return;
            };
            let ids = self.selection.clone();
            let originals: Vec<Element> = self
                .scene
                .visible()
                .filter(|e| ids.contains(&e.id))
                .cloned()
                .collect();
            self.checkpoint();
            self.interaction = if h == Handle::Rotate {
                Interaction::Rotate {
                    originals,
                    center: b.center,
                    start: (p.1 - b.center.1).atan2(p.0 - b.center.0),
                }
            } else {
                Interaction::Resize {
                    handle: h,
                    originals,
                    frame: b,
                    pad: HANDLE_PAD / self.zoom,
                }
            };
            return;
        }
        if let Some((id, index)) = self.hit_vertex(pos) {
            self.checkpoint();
            self.interaction = Interaction::Vertex { id, index };
            return;
        }
        if let Some((id, index)) = self.hit_bend(pos) {
            self.checkpoint();
            self.interaction = Interaction::Bend {
                id,
                index,
                from: Some(p),
            };
            return;
        }
        match self.hit_test(p) {
            Some(id) => {
                let group = self.expand_groups(vec![id.clone()]);
                let mut toggle = None;
                if m.shift {
                    if self.selection.contains(&id) {
                        toggle = Some(id);
                    } else {
                        let mut s = self.selection.clone();
                        s.extend(group);
                        self.set_selection(s);
                    }
                } else if !self.selection.contains(&id) {
                    self.set_selection(group);
                }
                self.checkpoint();
                if m.alt {
                    let ids = self.with_bound_text(&self.selection.clone());
                    let copies = self.clone_elements(&ids, (0., 0.));
                    let sel: Vec<String> = copies
                        .iter()
                        .filter(|e| e.container_id.is_none() && e.frame_id.is_none())
                        .map(|e| e.id.clone())
                        .collect();
                    self.scene.elements.extend(copies);
                    self.set_selection(sel);
                }
                let ids = self.with_bound_text(&self.selection.clone());
                let originals = ids
                    .iter()
                    .filter_map(|i| self.scene.element(i))
                    .map(|e| (e.id.clone(), e.x, e.y))
                    .collect();
                let bounds = union_bounds(self.scene.visible().filter(|e| ids.contains(&e.id)))
                    .unwrap_or((0., 0., 0., 0.));
                self.interaction = Interaction::Move {
                    from: p,
                    originals,
                    bounds,
                    moved: false,
                    toggle,
                };
            }
            None => {
                let base = if m.shift {
                    self.selection.clone()
                } else {
                    Vec::new()
                };
                if !m.shift {
                    self.set_selection(Vec::new());
                }
                self.interaction = Interaction::Marquee {
                    from: p,
                    to: p,
                    base,
                };
            }
        }
    }

    fn pointer_move(&mut self, pos: Point, m: Modifiers) -> Handled {
        self.pointer = pos;
        let p = self.to_scene(pos);
        if self.text_drag(p) {
            return HANDLED;
        }
        match self.interaction.clone() {
            Interaction::None => {
                let hover = if self.tool == Tool::Select && self.text.is_none() {
                    self.hit_test(p)
                } else {
                    None
                };
                if hover != self.hover {
                    self.hover = hover;
                    return HANDLED;
                }
                IGNORED
            }
            Interaction::Pan { from, scroll } => {
                self.scroll = (
                    scroll.0 + f64::from(pos.x - from.x) / self.zoom,
                    scroll.1 + f64::from(pos.y - from.y) / self.zoom,
                );
                HANDLED
            }
            Interaction::Marquee { from, base, .. } => {
                let r = (
                    from.0.min(p.0),
                    from.1.min(p.1),
                    from.0.max(p.0),
                    from.1.max(p.1),
                );
                let mut ids = base.clone();
                for e in self
                    .scene
                    .visible()
                    .filter(|e| !e.locked && e.container_id.is_none())
                {
                    let b = raw_bounds(e);
                    if b.0 >= r.0 && b.1 >= r.1 && b.2 <= r.2 && b.3 <= r.3 {
                        ids.push(e.id.clone());
                    }
                }
                self.interaction = Interaction::Marquee { from, to: p, base };
                self.set_selection(ids);
                HANDLED
            }
            Interaction::Move {
                from,
                originals,
                bounds,
                moved,
                toggle,
            } => {
                let ids: Vec<String> = originals.iter().map(|o| o.0.clone()).collect();
                let mut d = (p.0 - from.0, p.1 - from.1);
                if !moved && (d.0.abs() + d.1.abs()) * self.zoom < 2. {
                    return IGNORED;
                }
                if !moved {
                    self.unbind_arrows_not_in(&ids);
                }
                if m.shift {
                    if d.0.abs() > d.1.abs() {
                        d.1 = 0.
                    } else {
                        d.0 = 0.
                    }
                }
                let moved_box = (
                    bounds.0 + d.0,
                    bounds.1 + d.1,
                    bounds.2 + d.0,
                    bounds.3 + d.1,
                );
                let s = self.snap_move(moved_box, &ids);
                d = (d.0 + s.0, d.1 + s.1);
                for (id, x, y) in &originals {
                    if let Some(e) = self.scene.element_mut(id) {
                        e.x = x + d.0;
                        e.y = y + d.1;
                    }
                }
                self.update_bindings(&ids);
                self.interaction = Interaction::Move {
                    from,
                    originals,
                    bounds,
                    moved: true,
                    toggle,
                };
                HANDLED
            }
            Interaction::Crop {
                handle,
                original,
                frame,
                pad,
                from,
            } => {
                match handle {
                    Some(h) => self.crop_to(h, &original, frame, pad, p),
                    None => self.slide_picture(&original, (p.0 - from.0, p.1 - from.1)),
                }
                HANDLED
            }
            Interaction::Resize {
                handle,
                originals,
                frame,
                pad,
            } => {
                self.resize_to(handle, &originals, frame, pad, p, m);
                HANDLED
            }
            Interaction::Rotate {
                originals,
                center,
                start,
            } => {
                self.rotate_to(&originals, center, start, p, m);
                HANDLED
            }
            Interaction::Create { id, from } => {
                let to = self.snap(p, std::slice::from_ref(&id));
                self.create_to(&id, from, to, m);
                HANDLED
            }
            Interaction::Draw { id } => {
                if let Some(e) = self.scene.element_mut(&id) {
                    let (ex, ey) = (e.x, e.y);
                    let last = e.points.last().copied().unwrap_or((0., 0.));
                    let np = (p.0 - ex, p.1 - ey);
                    if (np.0 - last.0).hypot(np.1 - last.1) * self.zoom >= 1.5 {
                        // A full stroke only moves its end, so it can still be reloaded.
                        if e.points.len() >= MAX_POINTS {
                            e.points.pop();
                        }
                        e.points.push(np);
                        e.fit_to_points();
                    }
                }
                HANDLED
            }
            Interaction::Bend { id, index, from } => {
                if from.is_some_and(|from| (p.0 - from.0).hypot(p.1 - from.1) * self.zoom < 3.) {
                    return IGNORED;
                }
                if let Some(e) = self.scene.element_mut(&id) {
                    let q = rot(p, pivot(e), -e.angle);
                    let mut abs: Vec<P> =
                        e.points.iter().map(|&(x, y)| (e.x + x, e.y + y)).collect();
                    if e.elbowed {
                        // Slide this run perpendicular to itself, leaving both ends attached.
                        let a = index - 1;
                        if abs[a].0 == abs[index].0 {
                            abs[a].0 = q.0;
                            abs[index].0 = q.0;
                        } else {
                            abs[a].1 = q.1;
                            abs[index].1 = q.1;
                        }
                        set_linear_points(e, &abs);
                        elbow::fix(e, Some(index));
                        self.update_bindings(std::slice::from_ref(&id));
                        self.interaction = Interaction::Bend {
                            id,
                            index,
                            from: None,
                        };
                        return HANDLED;
                    }
                    abs.insert(index.min(abs.len()), q);
                    set_linear_points(e, &abs);
                }
                self.interaction = Interaction::Vertex { id, index };
                HANDLED
            }
            Interaction::Vertex { id, index } => {
                let q = self.snap(p, std::slice::from_ref(&id));
                if let Some(e) = self.scene.element_mut(&id) {
                    let c = pivot(e);
                    let q = rot(q, c, -e.angle);
                    let mut abs: Vec<P> =
                        e.points.iter().map(|&(x, y)| (e.x + x, e.y + y)).collect();
                    if let Some(slot) = abs.get_mut(index) {
                        *slot = q;
                    }
                    set_linear_points(e, &abs);
                }
                self.reroute(&id);
                // A label stays in the middle.
                self.update_bindings(std::slice::from_ref(&id));
                HANDLED
            }
            Interaction::Multi { id } => {
                let q = self.snap(p, std::slice::from_ref(&id));
                if let Some(e) = self.scene.element_mut(&id) {
                    let (ex, ey) = (e.x, e.y);
                    if let Some(last) = e.points.last_mut() {
                        *last = (q.0 - ex, q.1 - ey);
                    }
                    e.fit_to_points();
                }
                HANDLED
            }
            Interaction::Laser => {
                if self.trail.len() >= 128 {
                    self.trail.pop_front();
                }
                self.trail.push_back((pos, 1.));
                HANDLED
            }
            Interaction::Erase => {
                self.erase_at(p);
                HANDLED
            }
        }
    }

    fn create_to(&mut self, id: &str, from: P, to: P, m: Modifiers) {
        let Some(e) = self.scene.element_mut(id) else {
            return;
        };
        let (mut dx, mut dy) = (to.0 - from.0, to.1 - from.1);
        if e.kind.is_linear() {
            if m.shift {
                let len = dx.hypot(dy);
                let a = (dy.atan2(dx) / (PI15)).round() * PI15;
                dx = len * a.cos();
                dy = len * a.sin();
            }
            if e.elbowed {
                // Its start may have moved to the side of a shape.
                e.points = vec![(0., 0.), (to.0 - e.x, to.1 - e.y)];
                self.reroute(id);
                return;
            }
            e.points = vec![(0., 0.), (dx, dy)];
            e.fit_to_points();
            return;
        }
        if m.shift {
            let s = dx.abs().max(dy.abs());
            dx = s * dx.signum();
            dy = s * dy.signum();
        }
        if m.alt {
            e.x = from.0 - dx.abs();
            e.y = from.1 - dy.abs();
            e.width = dx.abs() * 2.;
            e.height = dy.abs() * 2.;
        } else {
            e.x = from.0.min(from.0 + dx);
            e.y = from.1.min(from.1 + dy);
            e.width = dx.abs();
            e.height = dy.abs();
        }
    }

    fn multi_add_point(&mut self, id: &str, p: P) {
        let q = self.snap(p, std::slice::from_ref(&id.to_owned()));
        if let Some(e) = self.scene.element_mut(id) {
            let (ex, ey) = (e.x, e.y);
            if let Some(last) = e.points.last_mut() {
                *last = (q.0 - ex, q.1 - ey);
            }
            if e.points.len() < MAX_POINTS {
                e.points.push((q.0 - ex, q.1 - ey));
            }
            e.fit_to_points();
        }
    }

    fn finish_multi(&mut self) {
        let Interaction::Multi { id } = self.interaction.clone() else {
            return;
        };
        self.interaction = Interaction::None;
        if let Some(e) = self.scene.element_mut(&id) {
            // Drop the pending point and any duplicate left by the double click.
            e.points.pop();
            while e.points.len() > 2
                && e.points
                    .windows(2)
                    .last()
                    .is_some_and(|w| (w[0].0 - w[1].0).hypot(w[0].1 - w[1].1) < 1.)
            {
                e.points.pop();
            }
            e.fit_to_points();
        }
        self.finish_linear(&id);
    }

    fn finish_linear(&mut self, id: &str) {
        let long = self.scene.element(id).is_some_and(|e| {
            e.points.len() >= 2 && e.points.last().is_some_and(|l| l.0.hypot(l.1) > 0.5)
        });
        if !long {
            self.scene.elements.retain(|e| e.id != id);
            self.finish();
            return;
        }
        if self
            .scene
            .element(id)
            .is_some_and(|e| e.kind == ElementKind::Arrow)
        {
            let end = self
                .scene
                .element(id)
                .and_then(|e| e.points.last().map(|&(x, y)| (e.x + x, e.y + y)));
            if let Some(end) = end {
                self.bind_endpoint(id, true, end);
            }
            // Only now is it known where the start points to.
            let start = self
                .scene
                .element(id)
                .and_then(|e| e.start_binding.as_ref());
            if let Some(shape) = start.map(|b| b.element_id.clone()) {
                self.retarget_arrow(id, &[shape]);
            }
        }
        let id = id.to_owned();
        self.settle_frames(std::slice::from_ref(&id));
        self.set_selection(vec![id]);
        if !self.tool_locked {
            self.set_tool(Tool::Select);
        }
        self.finish();
    }

    fn pointer_up(&mut self, pos: Point) -> Handled {
        self.pointer = pos;
        let p = self.to_scene(pos);
        if self
            .text
            .as_mut()
            .is_some_and(|t| std::mem::take(&mut t.selecting))
        {
            return HANDLED;
        }
        let ix = std::mem::replace(&mut self.interaction, Interaction::None);
        self.guides.clear();
        match ix {
            Interaction::None => return IGNORED,
            Interaction::Bend { .. } => self.finish(),
            Interaction::Laser => {}
            Interaction::Pan { .. } | Interaction::Marquee { .. } => {}
            Interaction::Move { moved, toggle, .. } => {
                if !moved {
                    if let Some(id) = toggle {
                        let rest: Vec<String> = self
                            .selection
                            .iter()
                            .filter(|s| **s != id)
                            .cloned()
                            .collect();
                        self.selection.clear();
                        self.set_selection(rest);
                    }
                } else {
                    // What was pulled along in its frame stays there.
                    self.settle_frames(&self.selection.clone());
                }
                self.finish();
            }
            Interaction::Resize { .. } => {
                let ids = self.selection.clone();
                for id in &ids {
                    self.fill_frame(id);
                }
                self.settle_frames(&ids);
                self.finish();
            }
            Interaction::Rotate { .. } | Interaction::Crop { .. } => self.finish(),
            Interaction::Create { id, .. } => {
                let (small, linear, kind) =
                    self.scene
                        .element(&id)
                        .map_or((true, false, ElementKind::Rectangle), |e| {
                            (
                                e.width * self.zoom < 3. && e.height * self.zoom < 3.,
                                e.kind.is_linear(),
                                e.kind.clone(),
                            )
                        });
                if linear && small {
                    if let Some(e) = self.scene.element_mut(&id) {
                        e.points = vec![(0., 0.), (0., 0.)];
                    }
                    self.interaction = Interaction::Multi { id };
                    return HANDLED;
                }
                if small {
                    self.scene.elements.retain(|e| e.id != id);
                    self.finish();
                } else if linear {
                    self.finish_linear(&id);
                } else {
                    if kind == ElementKind::Frame {
                        self.fill_frame(&id);
                    } else {
                        self.settle_frames(std::slice::from_ref(&id));
                    }
                    self.set_selection(vec![id.clone()]);
                    if !self.tool_locked {
                        self.set_tool(Tool::Select);
                    }
                    self.finish();
                }
            }
            Interaction::Draw { id } => {
                if let Some(e) = self.scene.element_mut(&id) {
                    e.fit_to_points();
                    e.touch();
                }
                self.settle_frames(std::slice::from_ref(&id));
                self.finish();
            }
            Interaction::Vertex { id, index } => {
                let is_arrow = self
                    .scene
                    .element(&id)
                    .is_some_and(|e| e.kind == ElementKind::Arrow);
                let n = self.scene.element(&id).map_or(0, |e| e.points.len());
                if is_arrow && n >= 2 && (index == 0 || index == n - 1) {
                    let q = self.snap(p, std::slice::from_ref(&id));
                    self.guides.clear();
                    self.bind_endpoint(&id, index != 0, q);
                }
                self.finish();
            }
            Interaction::Multi { id } => {
                self.interaction = Interaction::Multi { id };
                return HANDLED;
            }
            Interaction::Erase => {
                let erased = std::mem::take(&mut self.erasing);
                let ids = self.with_bound_text(&erased);
                self.delete_ids(&ids);
                self.finish();
            }
        }
        HANDLED
    }

    fn resize_to(
        &mut self,
        handle: Handle,
        originals: &[Element],
        frame: OrientedBox,
        pad: f64,
        p: P,
        m: Modifiers,
    ) {
        let c = frame.center;
        let local = rot(p, c, -frame.angle);
        let (lx, ly) = (local.0 - c.0, local.1 - c.1);
        let (hx, hy) = handle.dir();
        let (w, h) = (frame.w, frame.h);
        let (mut l, mut r, mut t, mut b) = (-w / 2., w / 2., -h / 2., h / 2.);
        if hx > 0. {
            r = lx - pad;
        } else if hx < 0. {
            l = lx + pad;
        }
        if hy > 0. {
            b = ly - pad;
        } else if hy < 0. {
            t = ly + pad;
        }
        if m.alt {
            if hx > 0. {
                l = -r
            } else if hx < 0. {
                r = -l
            }
            if hy > 0. {
                t = -b
            } else if hy < 0. {
                b = -t
            }
        }
        let keep_ratio = (m.shift && hx != 0. && hy != 0.)
            || originals.iter().any(|e| e.kind == ElementKind::Image) && hx != 0. && hy != 0.;
        if keep_ratio {
            let s = ((r - l) / w).abs().max(((b - t) / h).abs());
            let (nw, nh) = (w * s, h * s);
            if m.alt {
                l = -nw / 2.;
                r = nw / 2.;
                t = -nh / 2.;
                b = nh / 2.;
            } else {
                if hx > 0. {
                    r = l + nw
                } else {
                    l = r - nw
                }
                if hy > 0. { b = t + nh } else { t = b - nh }
            }
        }
        if r - l < 1. {
            if hx > 0. { r = l + 1. } else { l = r - 1. }
        }
        if b - t < 1. {
            if hy > 0. { b = t + 1. } else { t = b - 1. }
        }
        let (nw, nh) = (r - l, b - t);
        let (sx, sy) = (nw / w, nh / h);
        let nc = rot((c.0 + (l + r) / 2., c.1 + (t + b) / 2.), c, frame.angle);
        let single = originals.len() == 1;
        let mut ids = Vec::new();
        for o in originals {
            ids.push(o.id.clone());
            let Some(e) = self.scene.element_mut(&o.id) else {
                continue;
            };
            if e.kind.is_linear() {
                let oc = pivot(o);
                let first = (o.x - c.0, o.y - c.1);
                let _ = oc;
                let scaled = (first.0 * sx, first.1 * sy);
                e.points = o.points.iter().map(|&(x, y)| (x * sx, y * sy)).collect();
                e.x = nc.0 + scaled.0;
                e.y = nc.1 + scaled.1;
                e.fit_to_points();
            } else {
                let oc = o.center();
                let rel = if single {
                    (0., 0.)
                } else {
                    (oc.0 - c.0, oc.1 - c.1)
                };
                e.width = o.width * sx;
                e.height = o.height * sy;
                if e.kind == ElementKind::Text {
                    e.font_size = (o.font_size * sy).max(4.);
                }
                e.x = nc.0 + rel.0 * sx - e.width / 2.;
                e.y = nc.1 + rel.1 * sy - e.height / 2.;
            }
            e.touch();
        }
        let texts: Vec<String> = ids
            .iter()
            .filter(|id| {
                self.scene
                    .element(id)
                    .is_some_and(|e| e.kind == ElementKind::Text)
            })
            .cloned()
            .collect();
        for t in &texts {
            if self
                .scene
                .element(t)
                .is_some_and(|e| e.container_id.is_none())
            {
                self.refit_text(t);
            }
        }
        self.update_bindings(&ids);
    }

    fn rotate_to(&mut self, originals: &[Element], center: P, start: f64, p: P, m: Modifiers) {
        let a = (p.1 - center.1).atan2(p.0 - center.0);
        let mut delta = a - start;
        if m.shift {
            let base = if originals.len() == 1 {
                originals[0].angle
            } else {
                0.
            };
            let snapped = ((base + delta) / PI15).round() * PI15;
            delta = snapped - base;
        }
        let mut ids = Vec::new();
        for o in originals {
            ids.push(o.id.clone());
            let Some(e) = self.scene.element_mut(&o.id) else {
                continue;
            };
            e.angle = (o.angle + delta).rem_euclid(std::f64::consts::TAU);
            if originals.len() > 1 {
                let oc = pivot(o);
                let nc = rot(oc, center, delta);
                e.x = o.x + (nc.0 - oc.0);
                e.y = o.y + (nc.1 - oc.1);
            }
            e.touch();
        }
        self.update_bindings(&ids);
    }

    /// What a second press on a shape does, or Enter: a picture is cropped, a frame gets a
    /// name, everything else text.
    fn open_up(&mut self, e: &Element) {
        match e.kind {
            ElementKind::Image => {
                self.begin_crop();
            }
            ElementKind::Frame => self.asks = Some(Ask::Name(e.id.clone())),
            _ => {
                self.label(e);
            }
        }
    }
    /// A press while a picture is cropped. `false` when it was beside the picture.
    fn crop_down(&mut self, pos: Point, p: P) -> bool {
        let Some(id) = self.cropping.clone() else {
            return false;
        };
        let handle = self.hit_handle(pos);
        let found = self.scene.element(&id).cloned();
        if let (Some(e), Some(frame)) = (found, self.selection_box()) {
            if handle.is_some() || hit(&e, p, 0.) {
                self.checkpoint();
                self.interaction = Interaction::Crop {
                    handle,
                    original: Box::new(e),
                    frame,
                    pad: HANDLE_PAD / self.zoom,
                    from: p,
                };
                return true;
            }
        }
        self.end_crop();
        false
    }

    fn double_click(&mut self, pos: Point) -> Handled {
        self.pointer = pos;
        let p = self.to_scene(pos);
        if matches!(self.interaction, Interaction::Multi { .. }) {
            self.finish_multi();
            return HANDLED;
        }
        self.interaction = Interaction::None;
        self.guides.clear();
        self.finish();
        if self.tool != Tool::Select {
            return IGNORED;
        }
        if let [e] = self.selected_elements().as_slice() {
            if e.kind == ElementKind::Line {
                let id = e.id.clone();
                let c = pivot(e);
                let local = rot(p, c, -e.angle);
                let abs: Vec<P> = e.points.iter().map(|&(x, y)| (e.x + x, e.y + y)).collect();
                for i in 0..abs.len().saturating_sub(1) {
                    if geom::seg_distance(local, abs[i], abs[i + 1]) * self.zoom < 8. {
                        let mut next = abs.clone();
                        next.insert(i + 1, local);
                        self.edit(|s| {
                            if let Some(e) = s.scene.element_mut(&id) {
                                set_linear_points(e, &next);
                            }
                        });
                        return HANDLED;
                    }
                }
            }
        }
        match self
            .hit_test(p)
            .and_then(|id| self.scene.element(&id).cloned())
        {
            Some(e) if e.kind == ElementKind::Text => self.edit_text_of(&e.id),
            Some(e) => {
                self.set_selection(vec![e.id.clone()]);
                self.open_up(&e);
            }
            None => self.begin_text(p, None),
        }
        HANDLED
    }

    fn wheel(&mut self, pos: Point, dx: f32, dy: f32, m: Modifiers) -> Handled {
        if is_cmd(m) {
            let f = (1. - f64::from(dy) * 0.01).clamp(0.5, 2.);
            self.zoom_at(pos, self.zoom * f);
        } else if m.shift {
            self.scroll.0 -= f64::from(if dx != 0. { dx } else { dy }) / self.zoom;
        } else {
            self.scroll.0 -= f64::from(dx) / self.zoom;
            self.scroll.1 -= f64::from(dy) / self.zoom;
        }
        HANDLED
    }
}

const PI15: f64 = std::f64::consts::PI / 12.;

// ---------------------------------------------------------------------------------------
// Keyboard, clipboard, files and event dispatch
// ---------------------------------------------------------------------------------------
impl DiagramState {
    pub(super) fn copy_selection(&mut self) -> bool {
        let ids = self.with_bound_text(&self.selection.clone());
        if ids.is_empty() {
            return false;
        }
        let elements: Vec<Element> = self
            .scene
            .visible()
            .filter(|e| ids.contains(&e.id))
            .cloned()
            .collect();
        let files = self
            .scene
            .files
            .iter()
            .filter(|f| elements.iter().any(|e| e.file_id.as_ref() == Some(&f.id)))
            .cloned()
            .collect();
        let doc = Scene {
            elements,
            files,
            doc_type: "excalidraw/clipboard".into(),
            ..Scene::default()
        };
        self.clipboard.write_text(&doc.to_json_string()).is_ok()
    }
    pub(super) fn paste(&mut self) {
        let at = self.to_scene(self.pointer);
        let center = self.to_scene(Point::new(self.view.width / 2., self.view.height / 2.));
        if let Ok(Some(text)) = self.clipboard.read_text() {
            let told = self.outbox.len();
            // A refused scene is reported, not pasted as a wall of JSON text.
            if self.paste_scene(&text, Some(center)) || self.outbox.len() > told {
                return;
            }
            if !text.trim().is_empty() {
                self.edit(|s| {
                    let mut e = s.make_element(ElementKind::Text, center);
                    e.text = text.clone();
                    e.original_text = text;
                    let (w, h) = measure_text_block(&e);
                    e.width = w;
                    e.height = h;
                    e.x -= w / 2.;
                    e.y -= h / 2.;
                    let id = e.id.clone();
                    s.scene.elements.push(e);
                    s.selection = vec![id];
                });
                self.outbox.push(DiagramMessage::SelectionChanged);
                return;
            }
        }
        if let Ok(Some(png)) = self.clipboard.read_image() {
            self.insert_image(&png, Some(pt(at)));
        }
    }

    fn key_down(&mut self, key: Key, m: Modifiers) -> Handled {
        if self.text.is_some() {
            return self.text_key(key, m);
        }
        let cmd = is_cmd(m);
        match key {
            Key::Escape => {
                if matches!(self.interaction, Interaction::Multi { .. }) {
                    self.finish_multi();
                } else if self.cropping.is_some() {
                    self.end_crop();
                } else if self.tool != Tool::Select {
                    self.set_tool(Tool::Select);
                } else {
                    self.set_selection(Vec::new());
                }
            }
            Key::Enter => {
                if matches!(self.interaction, Interaction::Multi { .. }) {
                    self.finish_multi();
                } else if let [e] = self.selected_elements().as_slice() {
                    let e = (*e).clone();
                    if self.cropping.is_some() {
                        self.end_crop();
                    } else if e.kind == ElementKind::Text {
                        self.edit_text_of(&e.id);
                    } else {
                        self.open_up(&e);
                    }
                }
            }
            Key::Delete | Key::Backspace => self.delete_selection(),
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                if cmd && m.shift && self.selection.len() > 1 =>
            {
                self.align(match key {
                    Key::ArrowLeft => Align::Left,
                    Key::ArrowRight => Align::Right,
                    Key::ArrowUp => Align::Top,
                    _ => Align::Bottom,
                });
            }
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                if self.selection.is_empty() {
                    return IGNORED;
                }
                let step = self.grid().unwrap_or(if m.shift { 10. } else { 1. });
                let (dx, dy) = match key {
                    Key::ArrowLeft => (-step, 0.),
                    Key::ArrowRight => (step, 0.),
                    Key::ArrowUp => (0., -step),
                    _ => (0., step),
                };
                self.nudge(dx, dy);
            }
            Key::Character(' ') if !cmd => self.space = true,
            Key::Character(c) if cmd => match c.to_ascii_lowercase() {
                'z' if m.shift => self.redo(),
                'z' => self.undo(),
                'y' => self.redo(),
                'a' => self.select_all(),
                'd' => self.duplicate(),
                'c' if m.alt => self.copy_style(),
                'v' if m.alt => self.paste_style(),
                // Without a selection the key is free for the owner of the editor.
                'l' if m.shift && !self.selection.is_empty() => self.lock_selection(),
                'f' if !m.shift => self.asks = Some(Ask::Find),
                'k' if !self.selection.is_empty() => self.asks = Some(Ask::Link),
                'g' if m.shift => self.ungroup(),
                'g' => self.group(),
                'c' => {
                    self.copy_selection();
                }
                'x' => {
                    if self.copy_selection() {
                        self.delete_selection();
                    }
                }
                'v' => self.paste(),
                '0' => self.zoom_reset(),
                '=' | '+' => self.zoom_by(1.1),
                '-' | '_' => self.zoom_by(1. / 1.1),
                '\'' => self.toggle_grid(),
                ']' | '}' => self.reorder(if m.shift {
                    ZOrder::Front
                } else {
                    ZOrder::Forward
                }),
                '[' | '{' => self.reorder(if m.shift {
                    ZOrder::Back
                } else {
                    ZOrder::Backward
                }),
                _ => return IGNORED,
            },
            Key::Character('h' | 'H') if m.shift && !self.selection.is_empty() => self.flip(true),
            Key::Character('v' | 'V') if m.shift && !self.selection.is_empty() => self.flip(false),
            Key::Character(c) if m.shift && (c == '!' || c == '1') => self.zoom_to_fit_all(),
            Key::Character(c) if m.shift && (c == '@' || c == '2') => self.zoom_to_fit(),
            Key::Character(c) if m.alt => {
                let _ = c;
                return IGNORED;
            }
            Key::Character(c) if c.eq_ignore_ascii_case(&'q') => {
                self.tool_locked = !self.tool_locked
            }
            Key::Character(c) => match Tool::from_key(c) {
                Some(t) if !m.shift => self.set_tool(t),
                _ => return IGNORED,
            },
            _ => return IGNORED,
        }
        HANDLED
    }

    pub(super) fn zoom_to_fit_all(&mut self) {
        let keep = std::mem::take(&mut self.selection);
        self.zoom_to_fit();
        self.selection = keep;
    }

    fn drop_files(&mut self, pos: Point, payload: &DropPayload) -> Handled {
        match payload {
            DropPayload::Png(bytes) => {
                if bytes.len() as u64 <= images::MAX_FILE_BYTES
                    && self.insert_image(bytes, Some(pt(self.to_scene(pos))))
                {
                    HANDLED
                } else {
                    self.fail_image("The dropped picture is too large or not supported");
                    IGNORED
                }
            }
            DropPayload::Files(paths) => {
                if paths.is_empty() {
                    return IGNORED;
                }
                self.load_image_files(paths.clone(), pt(self.to_scene(pos)));
                HANDLED
            }
            DropPayload::Picked(files) => {
                if files.is_empty() {
                    return IGNORED;
                }
                images::load_picked(&self.inbox, files.clone(), pt(self.to_scene(pos)));
                HANDLED
            }
            DropPayload::Text(text) => {
                if self.paste_scene(text, Some(self.to_scene(pos))) {
                    HANDLED
                } else {
                    IGNORED
                }
            }
        }
    }

    fn handle(&mut self, event: &Event) -> Handled {
        match event {
            Event::PointerDown {
                pos,
                button,
                modifiers,
            } => self.pointer_down(*pos, *button, *modifiers),
            Event::PointerMove(pos) => self.pointer_move(*pos, self.drag_mods),
            Event::PointerUp { pos, .. } => self.pointer_up(*pos),
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count: count @ (2 | 3),
                ..
            } => {
                let at = self.to_scene(*pos);
                if self.tool == Tool::Laser {
                    return self.pointer_down(*pos, MouseButton::Left, Modifiers::default());
                }
                if self.text.is_some() && self.text_press_again(at, *count == 3) {
                    HANDLED
                } else if *count == 2 {
                    self.double_click(*pos)
                } else {
                    IGNORED
                }
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } => self.wheel(*pos, *delta_x, *delta_y, *modifiers),
            Event::KeyDown { key, modifiers, .. } => self.key_down(*key, *modifiers),
            Event::KeyUp {
                key: Key::Character(' '),
                ..
            } => {
                self.space = false;
                IGNORED
            }
            Event::TextInput(s) if self.text.is_some() => {
                self.text_insert(s);
                HANDLED
            }
            Event::Ime(ime) if self.text.is_some() => {
                match ime {
                    ImeEvent::Preedit { text, .. } => {
                        if let Some(t) = &mut self.text {
                            t.preedit = if text.is_empty() {
                                None
                            } else {
                                Some(text.clone())
                            };
                        }
                    }
                    ImeEvent::Commit { text, .. } => self.text_insert(text),
                    ImeEvent::Start => {}
                    ImeEvent::End | ImeEvent::Cancel => {
                        if let Some(t) = &mut self.text {
                            t.preedit = None;
                        }
                    }
                }
                HANDLED
            }
            Event::FileDrop {
                phase: DragPhase::Drop,
                pos,
                payload: Some(payload),
            } => self.drop_files(*pos, payload),
            Event::FocusLost => {
                self.space = false;
                self.commit_text();
                if !matches!(self.interaction, Interaction::None) {
                    self.interaction = Interaction::None;
                    self.erasing.clear();
                    self.finish();
                }
                HANDLED
            }
            _ => IGNORED,
        }
    }
}

// ---------------------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------------------
fn rect_path(r: Rect) -> crate::graphics::Path {
    PathBuilder::new().rect(r).build()
}

impl DiagramState {
    fn canvas_color(&self, theme: &Theme) -> Color {
        let bg = &self.scene.app_state.view_background_color;
        if bg.eq_ignore_ascii_case("#ffffff")
            || bg.eq_ignore_ascii_case("#fff")
            || bg == "transparent"
        {
            theme.palette.bg
        } else {
            themed(parse_color(bg), theme.mode == ThemeMode::Dark)
        }
    }

    fn draw(&self, frame: &mut Frame, theme: &Theme, bounds: Rect) {
        let elements = self.shown_elements(bounds);
        self.draw_scene_layer(frame, theme, bounds, &elements);
        frame.with_clip(bounds, |frame| self.draw_overlay(frame, theme));
    }

    /// The elements on screen as they are to be drawn (erasing and input method text
    /// applied).
    fn shown_elements(&self, bounds: Rect) -> Vec<Cow<'_, Element>> {
        // The part of the scene on screen.
        let seen = (
            f64::from(bounds.x) / self.zoom - self.scroll.0,
            f64::from(bounds.y) / self.zoom - self.scroll.1,
            f64::from(bounds.right()) / self.zoom - self.scroll.0,
            f64::from(bounds.bottom()) / self.zoom - self.scroll.1,
        );
        let mut out = Vec::new();
        let composed = self.composed();
        for e in self.scene.visible() {
            let mut e = Cow::Borrowed(e);
            if self.erasing.contains(&e.id) {
                e.to_mut().opacity *= 0.25;
            }
            if let Some((shown, _)) = composed.as_ref().filter(|(c, _)| c.id == e.id) {
                e = shown.clone();
            }
            if let Some(all) = self.behind_crop(&e) {
                out.push(Cow::Owned(all));
            }
            if in_view(&e, seen) {
                out.push(e);
            }
        }
        out
    }

    /// Canvas background, grid and elements: everything below the selection overlay.
    fn draw_scene_layer(
        &self,
        frame: &mut Frame,
        theme: &Theme,
        bounds: Rect,
        elements: &[Cow<'_, Element>],
    ) {
        let dark = theme.mode == ThemeMode::Dark;
        let canvas = self.canvas_color(theme);
        frame.fill(&rect_path(bounds), Fill::new(canvas));
        self.draw_grid(frame, theme, bounds);
        let view = Transform2D::translate(self.scroll.0 as f32, self.scroll.1 as f32)
            .then(Transform2D::scale(self.zoom as f32, self.zoom as f32));
        let mut shapes = self.shapes.borrow_mut();
        shapes.prune(&self.scene);
        frame.with_clip(bounds, |frame| {
            frame.with_transform(view, |f| {
                for e in elements {
                    let cache = Some(&mut *shapes);
                    super::frame::within(f, &self.scene, e, |f| {
                        draw_label_gap(f, &self.scene, e, canvas);
                        draw_element_cached(f, e, &self.images, dark, canvas, cache);
                    });
                }
            });
        });
    }

    fn marquee(&self) -> Option<(P, P)> {
        match &self.interaction {
            Interaction::Marquee { from, to, .. } => Some((*from, *to)),
            _ => None,
        }
    }

    /// Paints the editor's two cached layers at `bounds`. The scene is rasterized again
    /// only when what it shows changes, so hovering and selecting leave it alone.
    pub(super) fn paint_layers(
        &self,
        layers: &mut Layers,
        canvas: &mut Canvas<'_>,
        theme: &Theme,
        bounds: Rect,
        scale: f32,
    ) {
        let local = Rect::from_origin_size(Point::ZERO, bounds.size());
        let origin = Point::new(bounds.x, bounds.y);
        let view = View {
            scroll: self.scroll,
            zoom: self.zoom,
            size: bounds.size(),
            scale,
        };

        let elements = self.shown_elements(local);
        let key = SceneKey {
            view,
            dark: theme.mode == ThemeMode::Dark,
            canvas: self.canvas_color(theme),
            grid: self.grid(),
            grid_color: theme.palette.border_subtle,
            images: self.images_revision,
            fonts: crate::font::generation(),
        };
        let fresh = layers.scene.as_ref().is_some_and(|(k, drawn, _)| {
            *k == key
                && drawn.len() == elements.len()
                && drawn.iter().zip(&elements).all(|(a, b)| *a == **b)
        });
        if !fresh {
            let mut frame = Frame::new(local.size(), scale);
            self.draw_scene_layer(&mut frame, theme, local, &elements);
            let drawn = elements.iter().map(|e| (**e).clone()).collect();
            layers.scene = Some((key, drawn, frame.into_geometry()));
            layers.scene_builds += 1;
        }
        if let Some((_, _, geometry)) = &layers.scene {
            geometry.paint(canvas, origin);
        }

        if let Some(&(head, life)) = self.trail.back() {
            let on = |p: Point| Point::new(p.x + origin.x, p.y + origin.y);
            let ink = theme.palette.danger;
            canvas.push_clip(bounds);
            if !theme.motion.reduced {
                for (&(a, fade), &(b, _)) in self.trail.iter().zip(self.trail.iter().skip(1)) {
                    canvas.draw_line(on(a), on(b), theme.spacing.s1 * fade, ink.with_alpha(fade));
                }
            }
            if !theme.motion.reduced || matches!(self.interaction, Interaction::Laser) {
                canvas.fill_circle(on(head), theme.spacing.s2, ink.with_alpha(life * 0.25));
                canvas.fill_circle(on(head), theme.spacing.s1, ink.with_alpha(life));
            }
            canvas.pop_clip();
        }

        let selected = self.selected_elements();
        let marquee = self.marquee();
        if selected.is_empty() && self.guides.is_empty() && marquee.is_none() {
            layers.overlay = None;
            return;
        }
        let key = OverlayKey {
            view,
            selected: selected.into_iter().cloned().collect(),
            guides: self.guides.clone(),
            marquee,
            touch: self.touch,
            accent: theme.palette.accent,
            surface: theme.palette.surface,
            radius: theme.radii.xs,
            marks: self.text_marks(),
            cropping: self.cropping.is_some(),
        };
        if layers.overlay.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut frame = Frame::new(local.size(), scale);
            frame.with_clip(local, |frame| self.draw_overlay(frame, theme));
            layers.overlay = Some((key, frame.into_geometry()));
        }
        if let Some((_, geometry)) = &layers.overlay {
            geometry.paint(canvas, origin);
        }
    }

    fn draw_grid(&self, frame: &mut Frame, theme: &Theme, bounds: Rect) {
        let Some(g) = self.grid() else { return };
        let step = (g * self.zoom) as f32;
        if step < 6. {
            return;
        }
        let color = theme.palette.border_subtle;
        let ox = ((self.scroll.0 * self.zoom) as f32).rem_euclid(step);
        let oy = ((self.scroll.1 * self.zoom) as f32).rem_euclid(step);
        let mut b = PathBuilder::new();
        let mut x = ox;
        while x < bounds.width {
            b.move_to(Point::new(x, 0.))
                .line_to(Point::new(x, bounds.height));
            x += step;
        }
        let mut y = oy;
        while y < bounds.height {
            b.move_to(Point::new(0., y))
                .line_to(Point::new(bounds.width, y));
            y += step;
        }
        frame.stroke(&b.build(), Stroke::new(1., color));
    }

    fn draw_overlay(&self, frame: &mut Frame, theme: &Theme) {
        let accent = theme.palette.accent;
        let line = Stroke {
            width: 1.5,
            color: accent,
            join: LineJoin::Round,
            cap: LineCap::Round,
        };
        // Guides.
        for g in &self.guides {
            let (a, b) = if g.vertical {
                (
                    self.to_screen((g.at, g.span.0)),
                    self.to_screen((g.at, g.span.1)),
                )
            } else {
                (
                    self.to_screen((g.span.0, g.at)),
                    self.to_screen((g.span.1, g.at)),
                )
            };
            frame.stroke(
                &PathBuilder::new().move_to(a).line_to(b).build(),
                Stroke::new(1., accent),
            );
        }
        for corners in self.text_marks() {
            let [a, b, c, d] = corners.map(|p| self.to_screen(p));
            let path = PathBuilder::new()
                .move_to(a)
                .line_to(b)
                .line_to(c)
                .line_to(d)
                .close()
                .build();
            frame.fill(&path, Fill::new(accent.with_alpha(0.28)));
        }
        // Selection outlines.
        let sel = self.selected_elements();
        for e in &sel {
            if e.kind.is_linear() && sel.len() == 1 {
                continue;
            }
            let c = pivot(e);
            let (x0, y0, x1, y1) = local_box(e);
            let pad = 3. / self.zoom;
            let corners = [
                (x0 - pad, y0 - pad),
                (x1 + pad, y0 - pad),
                (x1 + pad, y1 + pad),
                (x0 - pad, y1 + pad),
            ];
            let mut b = PathBuilder::new();
            for (i, q) in corners.iter().enumerate() {
                let s = self.to_screen(rot(*q, c, e.angle));
                if i == 0 {
                    b.move_to(s)
                } else {
                    b.line_to(s)
                };
            }
            frame.stroke(
                &b.close().build(),
                Stroke {
                    width: 1.,
                    color: accent.with_alpha(0.55),
                    ..line
                },
            );
        }
        if let Some(b) = self.selection_box() {
            let pad = HANDLE_PAD / self.zoom;
            let corners = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)].map(|(dx, dy)| {
                self.to_screen(rot(
                    (
                        b.center.0 + dx * (b.w / 2. + pad),
                        b.center.1 + dy * (b.h / 2. + pad),
                    ),
                    b.center,
                    b.angle,
                ))
            });
            let mut pb = PathBuilder::new();
            pb.move_to(corners[0])
                .line_to(corners[1])
                .line_to(corners[2])
                .line_to(corners[3])
                .close();
            frame.stroke(&pb.build(), line);
            let size = if self.touch { 12. } else { 8. };
            let turns = self.turns().then_some(Handle::Rotate);
            for h in Handle::RESIZE.into_iter().chain(turns) {
                let s = self.to_screen(self.handle_point(&b, h));
                if h == Handle::Rotate {
                    frame.fill(
                        &PathBuilder::new().circle(s, size / 2. + 1.).build(),
                        Fill::new(theme.palette.surface),
                    );
                    frame.stroke(&PathBuilder::new().circle(s, size / 2. + 1.).build(), line);
                } else {
                    let r = Rect::new(s.x - size / 2., s.y - size / 2., size, size);
                    let path = PathBuilder::new()
                        .rounded_rect(r, theme.radii.xs.min(2.))
                        .build();
                    frame.fill(&path, Fill::new(theme.palette.surface));
                    frame.stroke(&path, line);
                }
            }
        }
        // Vertex handles of a single line or arrow.
        if let [e] = sel.as_slice() {
            if e.kind.is_linear() && e.kind != ElementKind::Freedraw {
                let c = pivot(e);
                let r = if self.touch { 7. } else { 5. };
                for (_, p) in self.bends() {
                    let path = PathBuilder::new()
                        .circle(self.to_screen(p), r - 1.5)
                        .build();
                    frame.fill(&path, Fill::new(accent.with_alpha(0.45)));
                }
                for (i, &(px, py)) in e.points.iter().enumerate() {
                    if !is_handle(e, i) {
                        continue;
                    }
                    let s = self.to_screen(rot((e.x + px, e.y + py), c, e.angle));
                    let path = PathBuilder::new().circle(s, r).build();
                    frame.fill(&path, Fill::new(theme.palette.surface));
                    frame.stroke(&path, line);
                }
            }
        }
        // Marquee.
        if let Interaction::Marquee { from, to, .. } = &self.interaction {
            let (a, b) = (self.to_screen(*from), self.to_screen(*to));
            let r = Rect::new(
                a.x.min(b.x),
                a.y.min(b.y),
                (a.x - b.x).abs(),
                (a.y - b.y).abs(),
            );
            frame.fill(&rect_path(r), Fill::new(accent.with_alpha(0.12)));
            frame.stroke(&rect_path(r), Stroke::new(1., accent));
        }
        if self.caret_on && !self.host_caret {
            if let Some((a, b, color)) = self.caret_line(theme) {
                frame.stroke(
                    &PathBuilder::new().move_to(a).line_to(b).build(),
                    Stroke::new(1.5, color),
                );
            }
        }
    }

    /// Canvas-local ends and color of the text caret while text is edited.
    pub(crate) fn caret_line(&self, theme: &Theme) -> Option<(Point, Point, Color)> {
        let e = self.scene.element(&self.text.as_ref()?.id)?;
        let (top, bottom) = self.caret_ends()?;
        Some((
            self.to_screen(top),
            self.to_screen(bottom),
            themed(parse_color(&e.stroke_color), theme.mode == ThemeMode::Dark),
        ))
    }
}

#[derive(Clone, Copy, PartialEq)]
struct View {
    scroll: P,
    zoom: f64,
    size: Size,
    scale: f32,
}

#[derive(PartialEq)]
struct SceneKey {
    view: View,
    dark: bool,
    canvas: Color,
    grid: Option<f64>,
    grid_color: Color,
    images: u64,
    /// Text drawn before a font finished loading is drawn again.
    fonts: u64,
}

#[derive(PartialEq)]
struct OverlayKey {
    view: View,
    selected: Vec<Element>,
    guides: Vec<Guide>,
    marquee: Option<(P, P)>,
    touch: bool,
    accent: Color,
    surface: Color,
    radius: f32,
    marks: Vec<[P; 4]>,
    cropping: bool,
}

/// The rasterized layers of [`DiagramState::paint_layers`], with what each shows.
#[derive(Default)]
pub(super) struct Layers {
    scene: Option<(SceneKey, Vec<Element>, Geometry)>,
    overlay: Option<(OverlayKey, Geometry)>,
    /// The buttons of each panel on screen, drawn by the widget.
    pub(super) buttons: Vec<(super::widget::ButtonsKey, Geometry)>,
    /// How often the scene layer has been rasterized.
    pub(super) scene_builds: u64,
    /// How often the buttons of a panel have been rasterized.
    pub(super) chrome_builds: u64,
}

/// The [`CanvasProgram`] of the diagram editor.
#[derive(Clone, Copy, Debug, Default)]
pub struct DiagramProgram;

impl CanvasProgram<DiagramMessage> for DiagramProgram {
    type State = DiagramState;

    fn update(
        &self,
        st: &mut DiagramState,
        event: &Event,
        bounds: Rect,
        ctx: &mut CanvasEventContext<'_, DiagramMessage>,
    ) -> EventStatus {
        st.view = bounds.size();
        let r = st.handle(event);
        for m in st.drain_messages() {
            ctx.publish(m);
        }
        if r.redraw {
            ctx.request_redraw();
        }
        if r.status {
            EventStatus::Captured
        } else {
            EventStatus::Ignored
        }
    }

    fn draw(&self, st: &DiagramState, frame: &mut Frame, theme: &Theme, bounds: Rect) {
        st.draw(frame, theme, bounds);
    }

    fn cursor(&self, st: &DiagramState, point: Point) -> CursorIcon {
        match st.tool {
            Tool::Select => {
                if st.hit_handle(point).is_some()
                    || st.hover.is_some()
                    || st.hit_link(point).is_some()
                {
                    CursorIcon::Pointer
                } else {
                    CursorIcon::Default
                }
            }
            Tool::Hand => CursorIcon::Pointer,
            _ => CursorIcon::Crosshair,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(json: &str) -> DiagramState {
        let text = format!(r#"{{"type":"excalidraw","elements":[{json}]}}"#);
        let mut st = DiagramState::default();
        st.load(Scene::parse(&text).unwrap_or_default());
        st
    }

    #[test]
    fn a_pasted_scene_with_an_overlong_stroke_is_reported_not_truncated() {
        let points = vec!["[0,0]"; MAX_POINTS + 1].join(",");
        let text = format!(
            r#"{{"type":"excalidraw","elements":[{{"id":"a","type":"freedraw","points":[{points}]}}]}}"#
        );
        let mut st = DiagramState::default();
        assert!(!st.paste_scene(&text, None));
        assert!(st.scene().elements.is_empty());
        let told = DiagramMessage::SceneRejected(SceneError::TooManyPoints);
        assert!(st.drain_messages().contains(&told));
    }

    #[test]
    fn nudging_one_element_of_a_large_scene_does_not_copy_the_rest() {
        let points = vec!["[1,1]"; 2_000].join(",");
        let items: Vec<String> = (0..160)
            .map(|i| format!(r#"{{"id":"e{i}","type":"line","points":[{points}]}}"#))
            .collect();
        // About 5 MB of points.
        let mut st = boxes(&items.join(","));
        st.set_selection(vec!["e0".into()]);
        for _ in 0..200 {
            st.nudge(1., 0.);
        }
        let held = st.history.bytes();
        assert!(held < 20 * 1024 * 1024, "{held}");
        let mut undone = 0;
        while st.can_undo() {
            st.undo();
            undone += 1;
        }
        assert_eq!(undone, 200);
        assert_eq!(st.scene().elements[0].x, 0.);
    }

    #[test]
    fn off_screen_elements_are_not_drawn() {
        let st = boxes(
            r#"{"id":"near","x":10,"y":10,"width":50,"height":50},
               {"id":"far","x":90000,"y":90000,"width":50,"height":50}"#,
        );
        let bounds = Rect::new(0., 0., 800., 600.);
        let mut frame = Frame::new(bounds.size(), 1.);
        st.draw(&mut frame, &Theme::default_dark(), bounds);
        assert_eq!(
            st.shapes.borrow().len(),
            1,
            "only the near box was generated"
        );
    }

    #[test]
    fn selecting_a_large_group_is_fast() {
        let items: Vec<String> = (0..4000)
            .map(|i| format!(r#"{{"id":"e{i}","width":5,"height":5,"groupIds":["g"]}}"#))
            .collect();
        let mut st = boxes(&items.join(","));
        let start = std::time::Instant::now();
        st.select_all();
        assert_eq!(st.selection().len(), 4000);
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_stored_grid_that_is_switched_off_stays_off() {
        let text = r#"{"type":"excalidraw","elements":[],
            "appState":{"gridSize":20,"gridModeEnabled":false}}"#;
        let mut st = DiagramState::default();
        st.load(Scene::parse(text).unwrap_or_default());
        assert_eq!(st.grid(), None);
        st.toggle_grid();
        assert_eq!(st.grid(), Some(20.));
    }

    #[test]
    fn only_referenced_scene_pictures_are_loaded() {
        let png = crate::png::encode_png(4, 4, &[255; 64]);
        let mut scene = Scene::default();
        for id in ["used", "unused"] {
            scene
                .files
                .push(FileEntry::from_bytes(id, "image/png", &png));
        }
        let mut e = Element::new("i", ElementKind::Image, 1);
        e.file_id = Some("used".into());
        scene.elements.push(e);
        let mut st = DiagramState::default();
        st.load(scene);
        st.wait_for_images();
        assert_eq!(st.images.keys().collect::<Vec<_>>(), ["used"]);
    }

    #[test]
    fn a_dropped_file_that_is_no_picture_reports_why() {
        let mut st = DiagramState::default();
        st.load_image_files(vec![std::env::temp_dir()], Point::ZERO);
        st.wait_for_images();
        assert!(
            st.drain_messages()
                .iter()
                .any(|m| matches!(m, DiagramMessage::ImageFailed(_)))
        );
    }
}
