//! The Excalidraw scene document: elements, app state and files, read and written losslessly.
use crate::ipc::{JsonValue, parse_json, to_json_string};

/// What an element is. Unknown types (frames, embeds) are kept and not drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Rectangle.
    Rectangle,
    /// Diamond.
    Diamond,
    /// Ellipse.
    Ellipse,
    /// Arrow.
    Arrow,
    /// Line.
    Line,
    /// Freehand stroke.
    Freedraw,
    /// Text.
    Text,
    /// Picture.
    Image,
    /// Any other Excalidraw element type, by name.
    Other(String),
}

impl Kind {
    fn parse(name: &str) -> Self {
        match name {
            "rectangle" => Self::Rectangle,
            "diamond" => Self::Diamond,
            "ellipse" => Self::Ellipse,
            "arrow" => Self::Arrow,
            "line" => Self::Line,
            "freedraw" => Self::Freedraw,
            "text" => Self::Text,
            "image" => Self::Image,
            other => Self::Other(other.to_owned()),
        }
    }
    /// The type name in the file format.
    pub fn name(&self) -> &str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Diamond => "diamond",
            Self::Ellipse => "ellipse",
            Self::Arrow => "arrow",
            Self::Line => "line",
            Self::Freedraw => "freedraw",
            Self::Text => "text",
            Self::Image => "image",
            Self::Other(n) => n,
        }
    }
    /// Whether the element is a polyline: line, arrow or freehand stroke.
    pub fn is_linear(&self) -> bool {
        matches!(self, Self::Arrow | Self::Line | Self::Freedraw)
    }
    /// Whether the element is a closed shape that can hold text.
    pub fn is_container(&self) -> bool {
        matches!(self, Self::Rectangle | Self::Diamond | Self::Ellipse)
    }
}

/// Interior fill pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillStyle {
    /// Parallel hatching.
    Hachure,
    /// Hatching in two directions.
    CrossHatch,
    /// Opaque.
    Solid,
    /// Zig-zag hatching.
    Zigzag,
}

/// Line pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrokeStyle {
    /// Continuous.
    Solid,
    /// Dashes.
    Dashed,
    /// Dots.
    Dotted,
}

/// A connection from a linear element's end to a shape.
#[derive(Clone, Debug, PartialEq)]
pub struct Binding {
    /// The shape's id.
    pub element_id: String,
    /// Position along the shape's edge, -1 to 1.
    pub focus: f64,
    /// Distance kept from the shape.
    pub gap: f64,
    /// Exact attachment point as fractions of the shape, when stored.
    pub fixed_point: Option<(f64, f64)>,
}

/// One element of a scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    /// Unique id.
    pub id: String,
    /// What it is.
    pub kind: Kind,
    /// Left edge in scene units.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Rotation about the centre, radians.
    pub angle: f64,
    /// Stroke colour (`#rrggbb` or `transparent`).
    pub stroke_color: String,
    /// Fill colour.
    pub background_color: String,
    /// Fill pattern.
    pub fill_style: FillStyle,
    /// Stroke width.
    pub stroke_width: f64,
    /// Stroke pattern.
    pub stroke_style: StrokeStyle,
    /// 0 architect, 1 artist, 2 cartoonist.
    pub roughness: f64,
    /// Opacity, 0 to 100.
    pub opacity: f64,
    /// Corner rounding: `Some(type)` (1 legacy, 2 proportional, 3 adaptive) or none.
    pub roundness: Option<(u8, Option<f64>)>,
    /// Seed of the hand-drawn jitter.
    pub seed: i64,
    /// Edit counter.
    pub version: u64,
    /// Random edit stamp.
    pub version_nonce: i64,
    /// Deleted (kept for merging).
    pub is_deleted: bool,
    /// Groups, innermost first.
    pub group_ids: Vec<String>,
    /// Containing frame.
    pub frame_id: Option<String>,
    /// Elements attached to this one: `(id, type)`.
    pub bound_elements: Vec<(String, String)>,
    /// Last change, milliseconds since the epoch.
    pub updated: f64,
    /// Hyperlink.
    pub link: Option<String>,
    /// Locked against editing.
    pub locked: bool,
    /// Fractional z-index.
    pub index: Option<String>,
    /// Points relative to `(x, y)` of a linear element.
    pub points: Vec<(f64, f64)>,
    /// Start connection.
    pub start_binding: Option<Binding>,
    /// End connection.
    pub end_binding: Option<Binding>,
    /// Arrowhead at the start.
    pub start_arrowhead: Option<String>,
    /// Arrowhead at the end.
    pub end_arrowhead: Option<String>,
    /// Elbow routing.
    pub elbowed: bool,
    /// Pen pressures of a freehand stroke.
    pub pressures: Vec<f64>,
    /// Whether pressure is simulated from speed.
    pub simulate_pressure: bool,
    /// Text content.
    pub text: String,
    /// Font size.
    pub font_size: f64,
    /// Font family number.
    pub font_family: u32,
    /// `left`, `center` or `right`.
    pub text_align: String,
    /// `top`, `middle` or `bottom`.
    pub vertical_align: String,
    /// Shape the text is bound inside.
    pub container_id: Option<String>,
    /// Line height multiplier.
    pub line_height: f64,
    /// Image file id.
    pub file_id: Option<String>,
    /// Image mirroring.
    pub scale: (f64, f64),
    /// Properties this model does not interpret, kept in order.
    pub extra: Vec<(String, JsonValue)>,
}

impl Element {
    /// A new element with Excalidraw's defaults.
    pub fn new(id: String, kind: Kind, x: f64, y: f64, seed: i64) -> Self {
        Self {
            id,
            kind,
            x,
            y,
            width: 0.,
            height: 0.,
            angle: 0.,
            stroke_color: "#1e1e1e".into(),
            background_color: "transparent".into(),
            fill_style: FillStyle::Solid,
            stroke_width: 2.,
            stroke_style: StrokeStyle::Solid,
            roughness: 1.,
            opacity: 100.,
            roundness: None,
            seed,
            version: 1,
            version_nonce: seed.wrapping_mul(31) & 0x7fff_ffff,
            is_deleted: false,
            group_ids: Vec::new(),
            frame_id: None,
            bound_elements: Vec::new(),
            updated: 1.,
            link: None,
            locked: false,
            index: None,
            points: Vec::new(),
            start_binding: None,
            end_binding: None,
            start_arrowhead: None,
            end_arrowhead: None,
            elbowed: false,
            pressures: Vec::new(),
            simulate_pressure: false,
            text: String::new(),
            font_size: 20.,
            font_family: 5,
            text_align: "left".into(),
            vertical_align: "top".into(),
            container_id: None,
            line_height: 1.25,
            file_id: None,
            scale: (1., 1.),
            extra: Vec::new(),
        }
    }
    /// Marks the element as changed.
    pub fn touch(&mut self) {
        self.version += 1;
        self.version_nonce = (self.version_nonce.wrapping_mul(48271) + 7) & 0x7fff_ffff;
    }
    /// Sets a property this model keeps verbatim.
    pub fn set_extra(&mut self, key: &str, value: JsonValue) {
        match self.extra.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => self.extra.push((key.to_owned(), value)),
        }
    }
    /// Reads a property this model keeps verbatim.
    pub fn extra(&self, key: &str) -> Option<&JsonValue> {
        self.extra.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
}

/// A whole document.
#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    /// Elements in z-order, back to front. Deleted ones stay.
    pub elements: Vec<Element>,
    /// The app state object, kept whole.
    pub app_state: Vec<(String, JsonValue)>,
    /// Image files by id, kept as stored.
    pub files: Vec<(String, JsonValue)>,
    /// `source` of the document.
    pub source: String,
}

impl Default for Scene {
    fn default() -> Self {
        Self { elements: Vec::new(), app_state: Vec::new(), files: Vec::new(), source: "https://excalidraw.com".into() }
    }
}

/// Why a scene could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneError(pub String);

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid scene: {}", self.0)
    }
}
impl std::error::Error for SceneError {}

fn num(v: &JsonValue, key: &str) -> Option<f64> {
    v.get(key).and_then(JsonValue::as_f64)
}
fn text(v: &JsonValue, key: &str) -> Option<String> {
    v.get(key).and_then(JsonValue::as_str).map(str::to_owned)
}
fn flag(v: &JsonValue, key: &str) -> Option<bool> {
    v.get(key).and_then(JsonValue::as_bool)
}
fn pair(v: &JsonValue) -> Option<(f64, f64)> {
    let a = v.as_array()?;
    Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
}
fn binding(v: Option<&JsonValue>) -> Option<Binding> {
    let v = v?;
    Some(Binding {
        element_id: text(v, "elementId")?,
        focus: num(v, "focus").unwrap_or(0.),
        gap: num(v, "gap").unwrap_or(0.),
        fixed_point: v.get("fixedPoint").and_then(pair),
    })
}

const KNOWN: &[&str] = &[
    "id", "type", "x", "y", "width", "height", "angle", "strokeColor", "backgroundColor", "fillStyle", "strokeWidth", "strokeStyle", "roughness", "opacity", "roundness", "seed", "version", "versionNonce", "isDeleted", "groupIds", "frameId", "boundElements", "updated", "link", "locked", "index", "points", "startBinding", "endBinding", "startArrowhead", "endArrowhead", "elbowed", "pressures", "simulatePressure", "text", "fontSize", "fontFamily", "textAlign", "verticalAlign", "containerId", "lineHeight", "fileId", "scale",
];

fn element(v: &JsonValue) -> Option<Element> {
    let kind = Kind::parse(v.get("type")?.as_str()?);
    let seed = num(v, "seed").unwrap_or(1.) as i64;
    let mut e = Element::new(text(v, "id")?, kind, num(v, "x").unwrap_or(0.), num(v, "y").unwrap_or(0.), seed);
    e.width = num(v, "width").unwrap_or(0.);
    e.height = num(v, "height").unwrap_or(0.);
    e.angle = num(v, "angle").unwrap_or(0.);
    e.stroke_color = text(v, "strokeColor").unwrap_or(e.stroke_color);
    e.background_color = text(v, "backgroundColor").unwrap_or(e.background_color);
    e.fill_style = match text(v, "fillStyle").as_deref() {
        Some("hachure") => FillStyle::Hachure,
        Some("cross-hatch") => FillStyle::CrossHatch,
        Some("zigzag") => FillStyle::Zigzag,
        _ => FillStyle::Solid,
    };
    e.stroke_width = num(v, "strokeWidth").unwrap_or(2.);
    e.stroke_style = match text(v, "strokeStyle").as_deref() {
        Some("dashed") => StrokeStyle::Dashed,
        Some("dotted") => StrokeStyle::Dotted,
        _ => StrokeStyle::Solid,
    };
    e.roughness = num(v, "roughness").unwrap_or(1.);
    e.opacity = num(v, "opacity").unwrap_or(100.);
    e.roundness = v.get("roundness").and_then(|r| Some((num(r, "type")? as u8, num(r, "value"))));
    e.version = num(v, "version").unwrap_or(1.) as u64;
    e.version_nonce = num(v, "versionNonce").unwrap_or(0.) as i64;
    e.is_deleted = flag(v, "isDeleted").unwrap_or(false);
    e.group_ids = v.get("groupIds").and_then(JsonValue::as_array).map(|a| a.iter().filter_map(|g| g.as_str().map(str::to_owned)).collect()).unwrap_or_default();
    e.frame_id = text(v, "frameId");
    e.bound_elements = v.get("boundElements").and_then(JsonValue::as_array).map(|a| a.iter().filter_map(|b| Some((text(b, "id")?, text(b, "type")?))).collect()).unwrap_or_default();
    e.updated = num(v, "updated").unwrap_or(1.);
    e.link = text(v, "link");
    e.locked = flag(v, "locked").unwrap_or(false);
    e.index = text(v, "index");
    e.points = v.get("points").and_then(JsonValue::as_array).map(|a| a.iter().filter_map(pair).collect()).unwrap_or_default();
    e.start_binding = binding(v.get("startBinding"));
    e.end_binding = binding(v.get("endBinding"));
    e.start_arrowhead = text(v, "startArrowhead");
    e.end_arrowhead = text(v, "endArrowhead");
    e.elbowed = flag(v, "elbowed").unwrap_or(false);
    e.pressures = v.get("pressures").and_then(JsonValue::as_array).map(|a| a.iter().filter_map(JsonValue::as_f64).collect()).unwrap_or_default();
    e.simulate_pressure = flag(v, "simulatePressure").unwrap_or(false);
    e.text = text(v, "text").unwrap_or_default();
    e.font_size = num(v, "fontSize").unwrap_or(20.);
    e.font_family = num(v, "fontFamily").unwrap_or(5.) as u32;
    e.text_align = text(v, "textAlign").unwrap_or(e.text_align);
    e.vertical_align = text(v, "verticalAlign").unwrap_or(e.vertical_align);
    e.container_id = text(v, "containerId");
    e.line_height = num(v, "lineHeight").unwrap_or(1.25);
    e.file_id = text(v, "fileId");
    e.scale = v.get("scale").and_then(pair).unwrap_or((1., 1.));
    if let JsonValue::Object(members) = v {
        e.extra = members.iter().filter(|(k, _)| !KNOWN.contains(&k.as_str())).cloned().collect();
    }
    Some(e)
}

fn n(v: f64) -> JsonValue {
    JsonValue::Number(v)
}
fn s(v: &str) -> JsonValue {
    JsonValue::String(v.to_owned())
}
fn opt(v: &Option<String>) -> JsonValue {
    v.as_deref().map_or(JsonValue::Null, s)
}
fn pt(p: (f64, f64)) -> JsonValue {
    JsonValue::Array(vec![n(p.0), n(p.1)])
}
fn bind(b: &Option<Binding>) -> JsonValue {
    let Some(b) = b else { return JsonValue::Null };
    let mut m = vec![("elementId".to_owned(), s(&b.element_id)), ("focus".to_owned(), n(b.focus)), ("gap".to_owned(), n(b.gap))];
    if let Some(p) = b.fixed_point {
        m.push(("fixedPoint".to_owned(), pt(p)));
    }
    JsonValue::Object(m)
}

impl Element {
    /// The element as stored in a scene file.
    pub fn to_json(&self) -> JsonValue {
        let mut m: Vec<(String, JsonValue)> = Vec::new();
        let mut put = |k: &str, v: JsonValue| m.push((k.to_owned(), v));
        put("id", s(&self.id));
        put("type", s(self.kind.name()));
        put("x", n(self.x));
        put("y", n(self.y));
        put("width", n(self.width));
        put("height", n(self.height));
        put("angle", n(self.angle));
        put("strokeColor", s(&self.stroke_color));
        put("backgroundColor", s(&self.background_color));
        put("fillStyle", s(match self.fill_style {
            FillStyle::Hachure => "hachure",
            FillStyle::CrossHatch => "cross-hatch",
            FillStyle::Solid => "solid",
            FillStyle::Zigzag => "zigzag",
        }));
        put("strokeWidth", n(self.stroke_width));
        put("strokeStyle", s(match self.stroke_style {
            StrokeStyle::Solid => "solid",
            StrokeStyle::Dashed => "dashed",
            StrokeStyle::Dotted => "dotted",
        }));
        put("roughness", n(self.roughness));
        put("opacity", n(self.opacity));
        put("groupIds", JsonValue::Array(self.group_ids.iter().map(|g| s(g)).collect()));
        put("frameId", opt(&self.frame_id));
        put("index", opt(&self.index));
        put("roundness", match self.roundness {
            None => JsonValue::Null,
            Some((t, v)) => {
                let mut r = vec![("type".to_owned(), n(f64::from(t)))];
                if let Some(v) = v {
                    r.push(("value".to_owned(), n(v)));
                }
                JsonValue::Object(r)
            }
        });
        put("seed", n(self.seed as f64));
        put("version", n(self.version as f64));
        put("versionNonce", n(self.version_nonce as f64));
        put("isDeleted", JsonValue::Bool(self.is_deleted));
        put("boundElements", if self.bound_elements.is_empty() { JsonValue::Null } else {
            JsonValue::Array(self.bound_elements.iter().map(|(id, t)| JsonValue::Object(vec![("id".into(), s(id)), ("type".into(), s(t))])).collect())
        });
        put("updated", n(self.updated));
        put("link", opt(&self.link));
        put("locked", JsonValue::Bool(self.locked));
        if self.kind.is_linear() {
            put("points", JsonValue::Array(self.points.iter().map(|p| pt(*p)).collect()));
        }
        if self.kind == Kind::Freedraw {
            put("pressures", JsonValue::Array(self.pressures.iter().map(|p| n(*p)).collect()));
            put("simulatePressure", JsonValue::Bool(self.simulate_pressure));
        }
        if matches!(self.kind, Kind::Arrow | Kind::Line) {
            put("startBinding", bind(&self.start_binding));
            put("endBinding", bind(&self.end_binding));
            put("startArrowhead", opt(&self.start_arrowhead));
            put("endArrowhead", opt(&self.end_arrowhead));
        }
        if self.kind == Kind::Arrow {
            put("elbowed", JsonValue::Bool(self.elbowed));
        }
        if self.kind == Kind::Text {
            put("text", s(&self.text));
            put("fontSize", n(self.font_size));
            put("fontFamily", n(f64::from(self.font_family)));
            put("textAlign", s(&self.text_align));
            put("verticalAlign", s(&self.vertical_align));
            put("containerId", opt(&self.container_id));
            put("lineHeight", n(self.line_height));
        }
        if self.kind == Kind::Image {
            put("fileId", opt(&self.file_id));
            put("scale", pt(self.scale));
        }
        m.extend(self.extra.iter().cloned());
        JsonValue::Object(m)
    }
}

impl Scene {
    /// Reads a scene file, or the clipboard flavor `excalidraw/clipboard`.
    pub fn parse(source: &str) -> Result<Self, SceneError> {
        let root = parse_json(source).map_err(|e| SceneError(e.to_string()))?;
        let kind = root.get("type").and_then(JsonValue::as_str).unwrap_or("excalidraw");
        if !kind.starts_with("excalidraw") {
            return Err(SceneError(format!("type `{kind}`")));
        }
        let elements = root.get("elements").and_then(JsonValue::as_array).ok_or_else(|| SceneError("no elements".into()))?;
        let object = |key: &str| match root.get(key) {
            Some(JsonValue::Object(m)) => m.clone(),
            _ => Vec::new(),
        };
        Ok(Self {
            elements: elements.iter().filter_map(element).collect(),
            app_state: object("appState"),
            files: object("files"),
            source: text(&root, "source").unwrap_or_else(|| "https://excalidraw.com".into()),
        })
    }
    /// The scene file contents.
    pub fn to_json(&self) -> String {
        let root = JsonValue::Object(vec![
            ("type".into(), s("excalidraw")),
            ("version".into(), n(2.)),
            ("source".into(), s(&self.source)),
            ("elements".into(), JsonValue::Array(self.elements.iter().map(Element::to_json).collect())),
            ("appState".into(), JsonValue::Object(self.app_state.clone())),
            ("files".into(), JsonValue::Object(self.files.clone())),
        ]);
        to_json_string(&root)
    }
    /// The elements that are not deleted.
    pub fn visible(&self) -> impl Iterator<Item = &Element> {
        self.elements.iter().filter(|e| !e.is_deleted)
    }
    /// The element with `id`.
    pub fn get(&self, id: &str) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }
    /// The canvas background (`viewBackgroundColor`), white when unset.
    pub fn background(&self) -> String {
        self.app_state.iter().find(|(k, _)| k == "viewBackgroundColor").and_then(|(_, v)| v.as_str()).unwrap_or("#ffffff").to_owned()
    }
    /// Sets the canvas background.
    pub fn set_background(&mut self, color: &str) {
        match self.app_state.iter_mut().find(|(k, _)| k == "viewBackgroundColor") {
            Some(slot) => slot.1 = s(color),
            None => self.app_state.push(("viewBackgroundColor".into(), s(color))),
        }
    }
    /// Grid spacing when the scene stores one.
    pub fn grid_size(&self) -> Option<f64> {
        self.app_state.iter().find(|(k, _)| k == "gridSize").and_then(|(_, v)| v.as_f64()).filter(|g| *g > 0.)
    }
    /// The `data:` URL of an image file.
    pub fn file_data_url(&self, id: &str) -> Option<&str> {
        self.files.iter().find(|(k, _)| k == id).and_then(|(_, v)| v.get("dataURL")).and_then(JsonValue::as_str)
    }
    /// Adds an image file.
    pub fn add_file(&mut self, id: &str, mime: &str, data_url: &str) {
        let v = JsonValue::Object(vec![("mimeType".into(), s(mime)), ("id".into(), s(id)), ("dataURL".into(), s(data_url)), ("created".into(), n(1.)), ("lastRetrieved".into(), n(1.))]);
        match self.files.iter_mut().find(|(k, _)| k == id) {
            Some(slot) => slot.1 = v,
            None => self.files.push((id.to_owned(), v)),
        }
    }
}
