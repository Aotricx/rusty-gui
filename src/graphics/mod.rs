//! Retained vector drawing in logical pixels, with analytical CPU rasterization.
mod path;
mod raster;
mod transform;
pub use path::{
    Fill, FillRule, LineCap, LineJoin, Path, PathBuilder, PathCommand, Polyline, Stroke,
};
pub(crate) use raster::{contour_rows, pen_contours, polygon_runs};
pub use raster::{fill_path, stroke_path};
pub use transform::Transform2D;
mod cache;
mod frame;
pub use cache::{CacheKey, GeometryCache};
pub use frame::{CanvasText, Frame, Geometry, ImageInstance};
mod canvas_widget;
pub use canvas_widget::{CanvasEventContext, CanvasProgram, CursorIcon, EventStatus, VectorCanvas};
