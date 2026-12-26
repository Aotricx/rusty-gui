//! A hand-drawn diagram editor compatible with Excalidraw scenes.
//!
//! * [`Scene`] reads and writes Excalidraw's JSON (`elements`, `appState`, `files`) and
//!   keeps every member it does not understand.
//! * [`rough`] generates rough.js-style geometry from each element's `seed`.
//! * [`DiagramEditor`] is the widget: a [`crate::graphics::VectorCanvas`] running
//!   [`DiagramProgram`], plus a toolbar, a property panel and view controls.
//! * [`export_png`] and [`export_svg`] export the drawing.

mod crop;
pub mod editor;
pub mod export;
mod fonts;
mod frame;
pub mod freehand;
mod geom;
pub mod history;
mod images;
pub mod render;
pub mod rough;
pub mod scene;
pub mod shape;
mod widget;

pub use crop::Crop;
pub use editor::{
    Align, ArrowKind, DiagramMessage, DiagramProgram, DiagramState, Guide, Handle, Style,
    StyleProp, Tool, ZOrder, link_marks,
};
pub use export::{ExportOptions, decode_images, export_png, export_svg};
pub use fonts::{DiagramFont, prepare_fonts};
pub use history::{History, Snapshot};
pub use render::{ImageCache, draw_element, draw_scene, element_bounds, scene_bounds};
pub use scene::{
    AppState, Binding, Element, ElementKind, FileEntry, MAX_SCENE_BYTES, Roundness, Scene,
    SceneError,
};
pub use widget::{
    BACKGROUND_COLORS, DiagramEditor, STROKE_COLORS, paint_link_address, paint_link_mark,
};
