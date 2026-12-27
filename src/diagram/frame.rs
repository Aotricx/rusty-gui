//! Named frames: what lies in one is cut off at its edges and moves along with it.

use super::render::themed;
use super::scene::{Element, ElementKind, Scene};
use crate::graphics::{CanvasText, Frame, PathBuilder, Stroke};
use crate::ipc::JsonValue;
use crate::{Color, FontWeight, Point, Rect, font};

/// The line and the name of a frame, as Excalidraw draws them.
pub(super) const LINE: Color = Color::rgb(0xbb, 0xbb, 0xbb);
pub(super) const NAME: Color = Color::rgb(0x99, 0x99, 0x99);
pub(super) const NAME_SIZE: f64 = 14.;
pub(super) const RADIUS: f64 = 8.;
/// From the bottom of the name to the frame.
const NAME_GAP: f64 = 5.;

/// The name of a frame.
pub(super) fn name(e: &Element) -> &str {
    let given = e.extras.iter().find(|(k, _)| k == "name");
    given
        .and_then(|(_, v)| v.as_str())
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Frame")
}
pub(super) fn set_name(e: &mut Element, name: &str) {
    e.extras.retain(|(k, _)| k != "name");
    let name = match name.trim() {
        "" => JsonValue::Null,
        n => JsonValue::String(n.to_owned()),
    };
    e.extras.push(("name".into(), name));
}
/// Where the name stands: above the top left corner, no wider than the frame.
pub(super) fn name_box(e: &Element) -> Rect {
    let size = NAME_SIZE as f32;
    let wide = font::measure_text(name(e), size, FontWeight::Regular).width;
    let height = font::line_height(size);
    Rect::new(
        e.x as f32,
        (e.y - NAME_GAP) as f32 - height,
        wide.min(e.width as f32),
        height,
    )
}
fn area(e: &Element) -> Rect {
    Rect::new(e.x as f32, e.y as f32, e.width as f32, e.height as f32)
}
/// Draws the outline and the name.
pub(super) fn draw(f: &mut Frame, e: &Element, dark: bool) {
    let alpha = (e.opacity / 100.) as f32;
    let path = PathBuilder::new()
        .rounded_rect(area(e), RADIUS as f32)
        .build();
    f.stroke(&path, Stroke::new(2., themed(LINE, dark).with_alpha(alpha)));
    let place = name_box(e);
    if place.width <= 0. {
        return;
    }
    let ink = themed(NAME, dark).with_alpha(alpha);
    f.with_clip(place, |f| {
        f.text(CanvasText::new(
            name(e),
            Point::new(place.x, place.y),
            NAME_SIZE as f32,
            FontWeight::Regular,
            ink,
        ));
    });
}
/// Draws `e` with `draw`, cut off at the edges of the frame it lies in.
pub(super) fn within(f: &mut Frame, scene: &Scene, e: &Element, draw: impl FnOnce(&mut Frame)) {
    match around(scene, e) {
        Some(frame) => f.with_clip(area(frame), draw),
        None => draw(f),
    }
}
/// The frame `e` lies in.
pub(super) fn around<'a>(scene: &'a Scene, e: &Element) -> Option<&'a Element> {
    let frame = scene.element(e.frame_id.as_ref()?)?;
    (frame.kind == ElementKind::Frame && !frame.is_deleted).then_some(frame)
}
