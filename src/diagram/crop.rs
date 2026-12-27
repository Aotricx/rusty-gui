//! The part of a picture that an image element shows.

use super::scene::Element;
use crate::ipc::JsonValue;
use crate::scene::ImageData;

/// A part of a picture, in pixels of the whole picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    /// Left of the part.
    pub x: f64,
    /// Top of the part.
    pub y: f64,
    /// Width of the part.
    pub width: f64,
    /// Height of the part.
    pub height: f64,
    /// Width of the whole picture.
    pub natural_width: f64,
    /// Height of the whole picture.
    pub natural_height: f64,
}

const NAMES: [&str; 6] = ["x", "y", "width", "height", "naturalWidth", "naturalHeight"];

impl Crop {
    /// What `e` shows of its picture. `None` for all of it.
    pub fn of(e: &Element) -> Option<Self> {
        let (_, v) = e.extras.iter().find(|(k, _)| k == "crop")?;
        let mut n = [0.; 6];
        for (slot, name) in n.iter_mut().zip(NAMES) {
            *slot = v.get(name).and_then(JsonValue::as_f64)?;
        }
        let [x, y, width, height, natural_width, natural_height] = n;
        let sound = n.iter().all(|v| v.is_finite())
            && width > 0.
            && height > 0.
            && natural_width > 0.
            && natural_height > 0.
            && x > -1.
            && y > -1.
            && x + width <= natural_width + 1.
            && y + height <= natural_height + 1.;
        sound.then_some(Self {
            x,
            y,
            width,
            height,
            natural_width,
            natural_height,
        })
    }
    /// The part as shares of the whole picture: left, top, width and height.
    pub(super) fn shares(&self) -> [f64; 4] {
        [
            self.x / self.natural_width,
            self.y / self.natural_height,
            self.width / self.natural_width,
            self.height / self.natural_height,
        ]
    }
    /// Lets `e` show `crop` of its picture, or all of it.
    pub(super) fn wear(crop: Option<Self>, e: &mut Element) {
        e.extras.retain(|(k, _)| k != "crop");
        if let Some(c) = crop {
            let values = [
                c.x,
                c.y,
                c.width,
                c.height,
                c.natural_width,
                c.natural_height,
            ];
            let members = NAMES
                .iter()
                .zip(values)
                .map(|(k, v)| ((*k).to_owned(), JsonValue::Number(v)));
            e.extras
                .push(("crop".into(), JsonValue::Object(members.collect())));
        }
    }
    /// The box of the whole picture when the part fills the box of `e`: left, top, width, height.
    pub(super) fn whole(&self, e: &Element) -> [f64; 4] {
        let [x, y, w, h] = self.shares();
        let (width, height) = (e.width / w, e.height / h);
        // A mirrored picture has its left part at the right.
        let x = if e.scale.0 < 0. { 1. - x - w } else { x };
        let y = if e.scale.1 < 0. { 1. - y - h } else { y };
        [e.x - x * width, e.y - y * height, width, height]
    }
    /// Cuts the part out of `data`.
    pub(super) fn cut(&self, data: &ImageData) -> Option<ImageData> {
        let (dw, dh) = (data.width() as usize, data.height() as usize);
        let [x, y, w, h] = self.shares();
        let start = |v: f64, side: usize| ((v * side as f64).round().max(0.) as usize).min(side);
        let (x0, y0) = (start(x, dw), start(y, dh));
        let (x1, y1) = (start(x + w, dw), start(y + h, dh));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let px = data.rgba();
        let mut out = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
        for row in y0..y1 {
            out.extend_from_slice(px.get((row * dw + x0) * 4..(row * dw + x1) * 4)?);
        }
        ImageData::new((x1 - x0) as u32, (y1 - y0) as u32, out)
    }
}
