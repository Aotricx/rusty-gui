//! The Excalidraw scene document: `{type, version, source, elements, appState, files}`.
//!
//! Every field the editor does not interpret is kept verbatim in an `extras` list on the
//! element, the app state, the file entry or the scene, so a scene that passes through the
//! editor never loses data written by another Excalidraw build.

use crate::ipc::{JsonValue, parse_json, to_json_string};
use std::fmt;
use std::sync::Arc;

use crate::scene::ImageData;

/// Errors raised while reading a scene document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SceneError {
    /// The text is not valid JSON.
    Json,
    /// The JSON is not an Excalidraw scene or clipboard document.
    NotAScene,
    /// The text is larger than [`MAX_SCENE_BYTES`].
    TooLarge,
    /// An element has more points than the editor keeps. The scene is refused rather
    /// than shortened, so saving it cannot lose strokes.
    TooManyPoints,
}
impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json => f.write_str("the text is not valid JSON"),
            Self::NotAScene => f.write_str("the JSON is not an Excalidraw scene"),
            Self::TooLarge => f.write_str("the scene is too large"),
            Self::TooManyPoints => write!(f, "a stroke has more than {MAX_POINTS} points"),
        }
    }
}
impl std::error::Error for SceneError {}

/// Largest scene text [`Scene::parse`] accepts, embedded images included.
pub const MAX_SCENE_BYTES: usize = 128 * 1024 * 1024;

// Scene text is shared between members, so it is hostile input. These limits are applied
// once, while reading it, so every consumer sees sane values.
/// Largest magnitude of a coordinate, size or point, in scene units.
const MAX_COORD: f64 = 1e6;
/// Most points (and pressures) one element keeps.
pub(super) const MAX_POINTS: usize = 20_000;

fn coord(v: f64) -> f64 {
    v.clamp(-MAX_COORD, MAX_COORD)
}

/// Shape of an element. Unknown types survive a round trip as [`ElementKind::Other`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ElementKind {
    /// Rectangle (optionally rounded).
    Rectangle,
    /// Diamond (rhombus).
    Diamond,
    /// Ellipse.
    Ellipse,
    /// Arrow with optional arrowheads and bindings.
    Arrow,
    /// Open polyline.
    Line,
    /// Freehand stroke.
    Freedraw,
    /// Text block.
    Text,
    /// Bitmap referencing an entry of `files`.
    Image,
    /// Named frame.
    Frame,
    /// Any other type string (kept, drawn as a dashed box).
    Other(String),
}
impl ElementKind {
    /// The Excalidraw `type` string.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Diamond => "diamond",
            Self::Ellipse => "ellipse",
            Self::Arrow => "arrow",
            Self::Line => "line",
            Self::Freedraw => "freedraw",
            Self::Text => "text",
            Self::Image => "image",
            Self::Frame => "frame",
            Self::Other(s) => s,
        }
    }
    /// Parses an Excalidraw `type` string.
    pub fn parse(s: &str) -> Self {
        match s {
            "rectangle" => Self::Rectangle,
            "diamond" => Self::Diamond,
            "ellipse" => Self::Ellipse,
            "arrow" => Self::Arrow,
            "line" => Self::Line,
            "freedraw" => Self::Freedraw,
            "text" => Self::Text,
            "image" => Self::Image,
            "frame" => Self::Frame,
            other => Self::Other(other.to_owned()),
        }
    }
    /// Whether the element is defined by a `points` list.
    pub fn is_linear(&self) -> bool {
        matches!(self, Self::Arrow | Self::Line | Self::Freedraw)
    }
    /// Whether an arrow can attach to the element.
    pub fn is_bindable(&self) -> bool {
        matches!(
            self,
            Self::Rectangle
                | Self::Diamond
                | Self::Ellipse
                | Self::Text
                | Self::Image
                | Self::Frame
        )
    }
}

/// Corner rounding of a shape or curvature of a line.
#[derive(Clone, Debug, PartialEq)]
pub struct Roundness {
    /// Excalidraw roundness type (1 legacy, 2 proportional, 3 adaptive).
    pub kind: i64,
    /// Optional explicit radius.
    pub value: Option<f64>,
}

/// Link between an arrow end and a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// Id of the bound element.
    pub element_id: String,
    /// Excalidraw focus value (kept for compatibility).
    pub focus: f64,
    /// Distance kept between the arrow tip and the shape outline.
    pub gap: f64,
    /// Unknown members.
    pub extras: Vec<(String, JsonValue)>,
}

/// One drawable object of the scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// Unique id.
    pub id: String,
    /// Shape type.
    pub kind: ElementKind,
    /// Left of the unrotated box (scene units).
    pub x: f64,
    /// Top of the unrotated box.
    pub y: f64,
    /// Width of the unrotated box.
    pub width: f64,
    /// Height of the unrotated box.
    pub height: f64,
    /// Clockwise rotation about the box center, in radians.
    pub angle: f64,
    /// Stroke color (`#rrggbb`, `#rrggbbaa` or `transparent`).
    pub stroke_color: String,
    /// Fill color.
    pub background_color: String,
    /// `hachure`, `cross-hatch`, `solid` or `zigzag`.
    pub fill_style: String,
    /// Stroke width.
    pub stroke_width: f64,
    /// `solid`, `dashed` or `dotted`.
    pub stroke_style: String,
    /// Sketchiness, 0 (architect) to 2 (cartoonist).
    pub roughness: f64,
    /// Opacity from 0 to 100.
    pub opacity: f64,
    /// Group ids, innermost first.
    pub group_ids: Vec<String>,
    /// Owning frame.
    pub frame_id: Option<String>,
    /// Corner rounding.
    pub roundness: Option<Roundness>,
    /// Seed of the deterministic sketch generator.
    pub seed: u32,
    /// Edit counter.
    pub version: u32,
    /// Random value bumped on every edit.
    pub version_nonce: u32,
    /// Fractional z-index string.
    pub index: Option<String>,
    /// Deleted elements stay in the document.
    pub is_deleted: bool,
    /// Elements attached to this one, as `(id, type)`.
    pub bound_elements: Vec<(String, String)>,
    /// Hyperlink.
    pub link: Option<String>,
    /// Locked elements cannot be selected on the canvas.
    pub locked: bool,
    /// Points relative to `(x, y)` for lines, arrows and freedraw.
    pub points: Vec<(f64, f64)>,
    /// Freedraw pressures.
    pub pressures: Vec<f64>,
    /// Freedraw: derive pressure from speed.
    pub simulate_pressure: bool,
    /// Arrow start binding.
    pub start_binding: Option<Binding>,
    /// Arrow end binding.
    pub end_binding: Option<Binding>,
    /// Arrowhead at the start (`arrow`, `triangle`, `bar`, `dot`, `circle`, ...).
    pub start_arrowhead: Option<String>,
    /// Arrowhead at the end.
    pub end_arrowhead: Option<String>,
    /// An arrow that runs level and upright only.
    pub elbowed: bool,
    /// Text content (wrapped).
    pub text: String,
    /// Font size.
    pub font_size: f64,
    /// Excalidraw font family number.
    pub font_family: i64,
    /// `left`, `center` or `right`.
    pub text_align: String,
    /// `top` or `middle`.
    pub vertical_align: String,
    /// Container shape for bound text.
    pub container_id: Option<String>,
    /// Text before wrapping.
    pub original_text: String,
    /// Line height multiplier.
    pub line_height: f64,
    /// Key into `files`.
    pub file_id: Option<String>,
    /// `pending`, `saved` or `error`.
    pub status: Option<String>,
    /// Image flip factors.
    pub scale: (f64, f64),
    /// Unknown members, written back unchanged.
    pub extras: Vec<(String, JsonValue)>,
}

impl Element {
    /// A new element with Excalidraw's defaults.
    pub fn new(id: impl Into<String>, kind: ElementKind, seed: u32) -> Self {
        let text = kind == ElementKind::Text;
        Self {
            id: id.into(),
            kind,
            x: 0.,
            y: 0.,
            width: 0.,
            height: 0.,
            angle: 0.,
            stroke_color: "#1e1e1e".into(),
            background_color: "transparent".into(),
            fill_style: "solid".into(),
            stroke_width: 2.,
            stroke_style: "solid".into(),
            roughness: 1.,
            opacity: 100.,
            group_ids: Vec::new(),
            frame_id: None,
            roundness: None,
            seed: seed.max(1),
            version: 1,
            version_nonce: seed.wrapping_mul(2654435761),
            index: None,
            is_deleted: false,
            bound_elements: Vec::new(),
            link: None,
            locked: false,
            points: Vec::new(),
            pressures: Vec::new(),
            simulate_pressure: true,
            start_binding: None,
            end_binding: None,
            start_arrowhead: None,
            end_arrowhead: None,
            elbowed: false,
            text: String::new(),
            font_size: 20.,
            font_family: 5,
            text_align: "left".into(),
            vertical_align: if text { "top" } else { "middle" }.into(),
            container_id: None,
            original_text: String::new(),
            line_height: 1.25,
            file_id: None,
            status: None,
            scale: (1., 1.),
            extras: Vec::new(),
        }
    }

    /// Center of the unrotated box.
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.width / 2., self.y + self.height / 2.)
    }

    /// Records an edit: bumps `version` and `version_nonce`.
    pub fn touch(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.version_nonce = self
            .version_nonce
            .wrapping_mul(1664525)
            .wrapping_add(1013904223);
    }

    /// Tight box around the points of a linear element, relative to `(x, y)`.
    pub fn points_bounds(&self) -> (f64, f64, f64, f64) {
        let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(px, py) in &self.points {
            b = (b.0.min(px), b.1.min(py), b.2.max(px), b.3.max(py));
        }
        if self.points.is_empty() {
            (0., 0., 0., 0.)
        } else {
            b
        }
    }

    /// Resets `width`/`height` to the extent of the points (linear elements).
    pub fn fit_to_points(&mut self) {
        let (x0, y0, x1, y1) = self.points_bounds();
        self.width = x1 - x0;
        self.height = y1 - y0;
    }
}

/// The persisted part of Excalidraw's `appState`.
#[derive(Clone, Debug, PartialEq)]
pub struct AppState {
    /// Canvas background (`#ffffff` shows as the theme surface).
    pub view_background_color: String,
    /// Grid spacing when the grid is on.
    pub grid_size: Option<f64>,
    /// Stored horizontal scroll.
    pub scroll_x: Option<f64>,
    /// Stored vertical scroll.
    pub scroll_y: Option<f64>,
    /// Stored zoom factor (`zoom.value`).
    pub zoom: Option<f64>,
    /// Unknown members.
    pub extras: Vec<(String, JsonValue)>,
}
impl Default for AppState {
    fn default() -> Self {
        Self {
            view_background_color: "#ffffff".into(),
            grid_size: None,
            scroll_x: None,
            scroll_y: None,
            zoom: None,
            extras: Vec::new(),
        }
    }
}

/// One entry of `files`: an embedded bitmap as a data URL.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    /// Key used by `Element::file_id`.
    pub id: String,
    /// MIME type, e.g. `image/png`.
    pub mime_type: String,
    /// `data:<mime>;base64,<payload>`.
    pub data_url: String,
    /// Creation time in milliseconds.
    pub created: Option<f64>,
    /// Unknown members.
    pub extras: Vec<(String, JsonValue)>,
}
impl FileEntry {
    /// Decodes the embedded bitmap with the library's own decoders.
    pub fn decode(&self) -> Option<Arc<ImageData>> {
        let (_, payload) = self.data_url.split_once(',')?;
        let bytes = base64_decode(payload)?;
        crate::image::decode(&bytes).ok().map(Arc::new)
    }
    /// Wraps encoded image bytes (PNG, JPEG, BMP or PPM) into an entry.
    pub fn from_bytes(id: impl Into<String>, mime: &str, bytes: &[u8]) -> Self {
        Self {
            id: id.into(),
            mime_type: mime.into(),
            data_url: format!("data:{mime};base64,{}", base64_encode(bytes)),
            created: None,
            extras: Vec::new(),
        }
    }
}

/// A complete scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Elements in z-order, bottom first.
    pub elements: Vec<Element>,
    /// Persisted app state.
    pub app_state: AppState,
    /// Embedded images.
    pub files: Vec<FileEntry>,
    /// The `type` member (`excalidraw`, or `excalidraw/clipboard` for copied scenes).
    pub doc_type: String,
    /// Unknown top-level members (`source`, `version`, ...).
    pub extras: Vec<(String, JsonValue)>,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            elements: Vec::new(),
            app_state: AppState::default(),
            files: Vec::new(),
            doc_type: "excalidraw".into(),
            extras: Vec::new(),
        }
    }
}

struct Fields(Vec<(String, JsonValue)>);
impl Fields {
    fn take(&mut self, key: &str) -> Option<JsonValue> {
        let at = self.0.iter().position(|(k, _)| k == key)?;
        Some(self.0.remove(at).1)
    }
    fn num(&mut self, key: &str, default: f64) -> f64 {
        self.take(key)
            .and_then(|v| v.as_f64())
            .filter(|v| v.is_finite())
            .unwrap_or(default)
    }
    fn string(&mut self, key: &str, default: &str) -> String {
        match self.take(key) {
            Some(JsonValue::String(s)) => s,
            _ => default.to_owned(),
        }
    }
    fn opt_string(&mut self, key: &str) -> Option<String> {
        match self.take(key) {
            Some(JsonValue::String(s)) => Some(s),
            _ => None,
        }
    }
    fn boolean(&mut self, key: &str, default: bool) -> bool {
        self.take(key).and_then(|v| v.as_bool()).unwrap_or(default)
    }
}
fn fields(v: &JsonValue) -> Option<Fields> {
    match v {
        JsonValue::Object(o) => Some(Fields(o.clone())),
        _ => None,
    }
}
fn num_list(v: Option<JsonValue>) -> Vec<f64> {
    match v {
        Some(JsonValue::Array(a)) => a.iter().filter_map(JsonValue::as_f64).collect(),
        _ => Vec::new(),
    }
}
fn string_list(v: Option<JsonValue>) -> Vec<String> {
    match v {
        Some(JsonValue::Array(a)) => a
            .iter()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}
fn binding(v: Option<JsonValue>) -> Option<Binding> {
    let mut f = fields(&v?)?;
    Some(Binding {
        element_id: f.opt_string("elementId")?,
        focus: coord(f.num("focus", 0.)),
        gap: coord(f.num("gap", 0.)),
        extras: f.0,
    })
}
fn num(n: f64) -> JsonValue {
    JsonValue::Number(n)
}
fn text(s: &str) -> JsonValue {
    JsonValue::String(s.to_owned())
}
fn opt_text(s: &Option<String>) -> JsonValue {
    s.as_deref().map_or(JsonValue::Null, text)
}
fn binding_json(b: &Option<Binding>) -> JsonValue {
    match b {
        None => JsonValue::Null,
        Some(b) => {
            let mut o = vec![
                ("elementId".to_owned(), text(&b.element_id)),
                ("focus".to_owned(), num(b.focus)),
                ("gap".to_owned(), num(b.gap)),
            ];
            o.extend(b.extras.iter().cloned());
            JsonValue::Object(o)
        }
    }
}

impl Element {
    /// Reads one element object. Returns `None` for non-objects or objects without an id.
    pub fn from_json(v: &JsonValue) -> Option<Self> {
        let mut f = fields(v)?;
        let id = f.opt_string("id")?;
        let kind = ElementKind::parse(&f.string("type", "rectangle"));
        let mut e = Element::new(id, kind, 1);
        f.take("id");
        f.take("type");
        e.x = coord(f.num("x", 0.));
        e.y = coord(f.num("y", 0.));
        e.width = coord(f.num("width", 0.));
        e.height = coord(f.num("height", 0.));
        e.angle = f.num("angle", 0.);
        e.stroke_color = f.string("strokeColor", "#1e1e1e");
        e.background_color = f.string("backgroundColor", "transparent");
        e.fill_style = f.string("fillStyle", "solid");
        e.stroke_width = f.num("strokeWidth", 2.).clamp(0., 100.);
        e.stroke_style = f.string("strokeStyle", "solid");
        e.roughness = f.num("roughness", 1.).clamp(0., 10.);
        e.opacity = f.num("opacity", 100.).clamp(0., 100.);
        e.group_ids = string_list(f.take("groupIds"));
        e.frame_id = f.opt_string("frameId");
        e.roundness = f.take("roundness").and_then(|r| {
            let mut r = fields(&r)?;
            let kind = r.take("type")?.as_i64()?;
            Some(Roundness {
                kind,
                value: r
                    .take("value")
                    .and_then(|v| v.as_f64())
                    .filter(|v| v.is_finite())
                    .map(|v| v.clamp(0., MAX_COORD)),
            })
        });
        e.seed = f.num("seed", 1.) as u32;
        e.version = f.num("version", 1.) as u32;
        e.version_nonce = f.num("versionNonce", 0.) as u32;
        e.index = f.opt_string("index");
        e.is_deleted = f.boolean("isDeleted", false);
        e.bound_elements = match f.take("boundElements") {
            Some(JsonValue::Array(a)) => a
                .iter()
                .filter_map(|b| {
                    Some((
                        b.get("id")?.as_str()?.to_owned(),
                        b.get("type")?.as_str()?.to_owned(),
                    ))
                })
                .collect(),
            _ => Vec::new(),
        };
        e.link = f.opt_string("link");
        e.locked = f.boolean("locked", false);
        if let Some(JsonValue::Array(a)) = f.take("points") {
            e.points = a
                .iter()
                .filter_map(|p| Some((p.index(0)?.as_f64()?, p.index(1)?.as_f64()?)))
                .filter(|p| p.0.is_finite() && p.1.is_finite())
                .take(MAX_POINTS)
                .map(|p| (coord(p.0), coord(p.1)))
                .collect();
        }
        e.pressures = num_list(f.take("pressures"));
        e.pressures.truncate(MAX_POINTS);
        for p in &mut e.pressures {
            *p = p.clamp(0., 1.);
        }
        e.simulate_pressure = f.boolean("simulatePressure", true);
        e.start_binding = binding(f.take("startBinding"));
        e.end_binding = binding(f.take("endBinding"));
        e.start_arrowhead = f.opt_string("startArrowhead");
        e.end_arrowhead = f.opt_string("endArrowhead");
        e.elbowed = f.boolean("elbowed", false) && e.kind == ElementKind::Arrow;
        e.text = f.string("text", "");
        e.font_size = f.num("fontSize", 20.).clamp(1., 2000.);
        e.font_family = f.num("fontFamily", 5.) as i64;
        e.text_align = f.string("textAlign", "left");
        e.vertical_align = f.string("verticalAlign", "top");
        e.container_id = f.opt_string("containerId");
        e.original_text = f.string("originalText", &e.text);
        e.line_height = f.num("lineHeight", 1.25).clamp(0.1, 10.);
        e.file_id = f.opt_string("fileId");
        e.status = f.opt_string("status");
        if let Some(s) = f.take("scale") {
            let factor = |i| {
                let v = s.index(i).and_then(|v| v.as_f64());
                v.filter(|v| v.is_finite()).unwrap_or(1.).clamp(-1e3, 1e3)
            };
            e.scale = (factor(0), factor(1));
        }
        e.extras = f.0;
        Some(e)
    }

    /// Writes the element in Excalidraw's member order.
    pub fn to_json(&self) -> JsonValue {
        let mut o: Vec<(String, JsonValue)> = Vec::new();
        let mut put = |k: &str, v: JsonValue| o.push((k.to_owned(), v));
        put("id", text(&self.id));
        put("type", text(self.kind.as_str()));
        put("x", num(self.x));
        put("y", num(self.y));
        put("width", num(self.width));
        put("height", num(self.height));
        put("angle", num(self.angle));
        put("strokeColor", text(&self.stroke_color));
        put("backgroundColor", text(&self.background_color));
        put("fillStyle", text(&self.fill_style));
        put("strokeWidth", num(self.stroke_width));
        put("strokeStyle", text(&self.stroke_style));
        put("roughness", num(self.roughness));
        put("opacity", num(self.opacity));
        put(
            "groupIds",
            JsonValue::Array(self.group_ids.iter().map(|g| text(g)).collect()),
        );
        put("frameId", opt_text(&self.frame_id));
        put(
            "roundness",
            match &self.roundness {
                None => JsonValue::Null,
                Some(r) => {
                    let mut m = vec![("type".to_owned(), num(r.kind as f64))];
                    if let Some(v) = r.value {
                        m.push(("value".to_owned(), num(v)));
                    }
                    JsonValue::Object(m)
                }
            },
        );
        put("seed", num(self.seed as f64));
        put("version", num(self.version as f64));
        put("versionNonce", num(self.version_nonce as f64));
        put("index", opt_text(&self.index));
        put("isDeleted", JsonValue::Bool(self.is_deleted));
        put(
            "boundElements",
            if self.bound_elements.is_empty() {
                JsonValue::Null
            } else {
                JsonValue::Array(
                    self.bound_elements
                        .iter()
                        .map(|(id, t)| {
                            JsonValue::Object(vec![
                                ("id".into(), text(id)),
                                ("type".into(), text(t)),
                            ])
                        })
                        .collect(),
                )
            },
        );
        put("link", opt_text(&self.link));
        put("locked", JsonValue::Bool(self.locked));
        if self.kind.is_linear() {
            put(
                "points",
                JsonValue::Array(
                    self.points
                        .iter()
                        .map(|&(x, y)| JsonValue::Array(vec![num(x), num(y)]))
                        .collect(),
                ),
            );
        }
        match self.kind {
            ElementKind::Freedraw => {
                put(
                    "pressures",
                    JsonValue::Array(self.pressures.iter().map(|&p| num(p)).collect()),
                );
                put("simulatePressure", JsonValue::Bool(self.simulate_pressure));
            }
            ElementKind::Arrow | ElementKind::Line => {
                put("startBinding", binding_json(&self.start_binding));
                put("endBinding", binding_json(&self.end_binding));
                put("startArrowhead", opt_text(&self.start_arrowhead));
                put("endArrowhead", opt_text(&self.end_arrowhead));
                if self.kind == ElementKind::Arrow {
                    put("elbowed", JsonValue::Bool(self.elbowed));
                }
            }
            ElementKind::Text => {
                put("text", text(&self.text));
                put("fontSize", num(self.font_size));
                put("fontFamily", num(self.font_family as f64));
                put("textAlign", text(&self.text_align));
                put("verticalAlign", text(&self.vertical_align));
                put("containerId", opt_text(&self.container_id));
                put("originalText", text(&self.original_text));
                put("lineHeight", num(self.line_height));
            }
            ElementKind::Image => {
                put("fileId", opt_text(&self.file_id));
                put("status", opt_text(&self.status));
                put(
                    "scale",
                    JsonValue::Array(vec![num(self.scale.0), num(self.scale.1)]),
                );
            }
            _ => {}
        }
        // Unknown members that shadow a known one would duplicate it; skip those.
        let known: Vec<String> = o.iter().map(|(k, _)| k.clone()).collect();
        for (k, v) in &self.extras {
            if !known.contains(k) {
                o.push((k.clone(), v.clone()));
            }
        }
        JsonValue::Object(o)
    }
}

impl Scene {
    /// Parses scene or clipboard JSON text.
    pub fn parse(source: &str) -> Result<Self, SceneError> {
        if source.len() > MAX_SCENE_BYTES {
            return Err(SceneError::TooLarge);
        }
        let v = parse_json(source).map_err(|_| SceneError::Json)?;
        Self::from_json(&v)
    }

    /// Reads a scene from a parsed document.
    pub fn from_json(v: &JsonValue) -> Result<Self, SceneError> {
        let mut f = fields(v).ok_or(SceneError::NotAScene)?;
        let doc_type = f.string("type", "excalidraw");
        if !doc_type.starts_with("excalidraw") {
            return Err(SceneError::NotAScene);
        }
        let Some(JsonValue::Array(items)) = f.take("elements") else {
            return Err(SceneError::NotAScene);
        };
        let too_long = |item: &JsonValue| {
            ["points", "pressures"].iter().any(
                |key| matches!(item.get(key), Some(JsonValue::Array(a)) if a.len() > MAX_POINTS),
            )
        };
        if items.iter().any(too_long) {
            return Err(SceneError::TooManyPoints);
        }
        let elements = items.iter().filter_map(Element::from_json).collect();
        let mut app = AppState::default();
        if let Some(mut a) = f.take("appState").as_ref().and_then(fields) {
            app.view_background_color = a.string("viewBackgroundColor", "#ffffff");
            let finite = |v: Option<f64>| v.filter(|v| v.is_finite());
            app.grid_size = finite(a.take("gridSize").and_then(|v| v.as_f64()))
                .filter(|&g| g > 0.)
                .map(|g| g.clamp(1., 1000.));
            app.scroll_x = finite(a.take("scrollX").and_then(|v| v.as_f64())).map(coord);
            app.scroll_y = finite(a.take("scrollY").and_then(|v| v.as_f64())).map(coord);
            app.zoom = finite(
                a.take("zoom")
                    .and_then(|z| z.get("value").and_then(JsonValue::as_f64)),
            )
            .map(|z| z.clamp(0.1, 30.));
            app.extras = a.0;
        }
        let mut files = Vec::new();
        if let Some(JsonValue::Object(entries)) = f.take("files") {
            for (key, value) in entries {
                let Some(mut e) = fields(&value) else {
                    continue;
                };
                files.push(FileEntry {
                    id: e.opt_string("id").unwrap_or(key),
                    mime_type: e.string("mimeType", "application/octet-stream"),
                    data_url: e.string("dataURL", ""),
                    created: e.take("created").and_then(|v| v.as_f64()),
                    extras: e.0,
                });
            }
        }
        Ok(Self {
            elements,
            app_state: app,
            files,
            doc_type,
            extras: f.0,
        })
    }

    /// Builds the scene document.
    pub fn to_json(&self) -> JsonValue {
        let mut doc = vec![("type".to_owned(), text(&self.doc_type))];
        if !self.extras.iter().any(|(k, _)| k == "version") {
            doc.push(("version".into(), num(2.)));
        }
        doc.extend(self.extras.iter().cloned());
        doc.push((
            "elements".into(),
            JsonValue::Array(self.elements.iter().map(Element::to_json).collect()),
        ));
        let a = &self.app_state;
        let mut app = vec![(
            "viewBackgroundColor".to_owned(),
            text(&a.view_background_color),
        )];
        app.push(("gridSize".into(), a.grid_size.map_or(JsonValue::Null, num)));
        if let Some(x) = a.scroll_x {
            app.push(("scrollX".into(), num(x)));
        }
        if let Some(y) = a.scroll_y {
            app.push(("scrollY".into(), num(y)));
        }
        if let Some(z) = a.zoom {
            app.push((
                "zoom".into(),
                JsonValue::Object(vec![("value".into(), num(z))]),
            ));
        }
        app.extend(a.extras.iter().cloned());
        doc.push(("appState".into(), JsonValue::Object(app)));
        let files = self
            .files
            .iter()
            .map(|f| {
                let mut e = vec![
                    ("mimeType".to_owned(), text(&f.mime_type)),
                    ("id".into(), text(&f.id)),
                    ("dataURL".into(), text(&f.data_url)),
                ];
                if let Some(c) = f.created {
                    e.push(("created".into(), num(c)));
                }
                e.extend(f.extras.iter().cloned());
                (f.id.clone(), JsonValue::Object(e))
            })
            .collect();
        doc.push(("files".into(), JsonValue::Object(files)));
        JsonValue::Object(doc)
    }

    /// Serializes the scene as compact JSON text.
    pub fn to_json_string(&self) -> String {
        to_json_string(&self.to_json())
    }

    /// Finds an element by id.
    pub fn element(&self, id: &str) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    /// Finds an element by id for editing.
    pub fn element_mut(&mut self, id: &str) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    /// Elements that are not deleted, in z-order.
    pub fn visible(&self) -> impl Iterator<Item = &Element> {
        self.elements.iter().filter(|e| !e.is_deleted)
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Standard base64 with padding.
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Decodes standard (or URL-safe) base64, ignoring whitespace and padding.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}
