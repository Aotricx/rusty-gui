//! Cutting a picture to the part that matters.

use super::super::crop::Crop;
use super::super::geom::rot;
use super::super::rough::P;
use super::super::scene::{Element, ElementKind};
use super::{DiagramState, Handle, OrientedBox, Tool};

/// The smallest part that stays, in scene units.
const LEAST: f64 = 8.;

impl DiagramState {
    fn picture_selected(&self) -> Option<&Element> {
        match self.selected_elements().as_slice() {
            [e] if e.kind == ElementKind::Image && !e.locked => Some(e),
            _ => None,
        }
    }
    /// Whether the selection is a picture that can be cropped.
    pub fn can_crop(&self) -> bool {
        self.picture_selected()
            .is_some_and(|e| self.part_of(e).is_some())
    }
    /// Whether the selection is a picture of which only a part shows.
    pub fn is_cropped(&self) -> bool {
        self.picture_selected()
            .is_some_and(|e| Crop::of(e).is_some())
    }
    /// The picture that is being cropped.
    pub fn cropping(&self) -> Option<&str> {
        self.cropping.as_deref()
    }
    /// Lets the handles of the selected picture move its edges, and a pull move the picture
    /// behind them.
    pub fn begin_crop(&mut self) -> bool {
        if !self.can_crop() {
            return false;
        }
        let id = self.picture_selected().map(|e| e.id.clone());
        self.set_tool(Tool::Select);
        self.cropping = id;
        true
    }
    /// Goes back to moving and resizing.
    pub fn end_crop(&mut self) {
        self.cropping = None;
    }
    /// Shows the whole picture again, at the size it has now.
    pub fn uncrop(&mut self) {
        let Some(e) = self.picture_selected().cloned() else {
            return;
        };
        let Some(c) = Crop::of(&e) else { return };
        let [x, y, w, h] = c.whole(&e);
        let center = rot((x + w / 2., y + h / 2.), e.center(), e.angle);
        self.edit(|s| {
            if let Some(e) = s.scene.element_mut(&e.id) {
                Crop::wear(None, e);
                (e.width, e.height) = (w, h);
                (e.x, e.y) = (center.0 - w / 2., center.1 - h / 2.);
                e.touch();
            }
        });
    }
    /// The part of its picture `e` shows, which may be all of it.
    fn part_of(&self, e: &Element) -> Option<Crop> {
        Crop::of(e).or_else(|| {
            let data = self.images.get(e.file_id.as_ref()?)?;
            let (w, h) = (f64::from(data.width()), f64::from(data.height()));
            (w > 0. && h > 0. && e.width > 0. && e.height > 0.).then_some(Crop {
                x: 0.,
                y: 0.,
                width: w,
                height: h,
                natural_width: w,
                natural_height: h,
            })
        })
    }
    /// The cropped picture as a whole, to be seen faintly behind its part.
    pub(super) fn behind_crop(&self, e: &Element) -> Option<Element> {
        if self.cropping.as_ref() != Some(&e.id) {
            return None;
        }
        let [x, y, w, h] = self.part_of(e)?.whole(e);
        let center = rot((x + w / 2., y + h / 2.), e.center(), e.angle);
        let mut all = e.clone();
        Crop::wear(None, &mut all);
        (all.width, all.height) = (w, h);
        (all.x, all.y) = (center.0 - w / 2., center.1 - h / 2.);
        all.opacity *= 0.3;
        Some(all)
    }
    /// Pulls an edge of the part of `o` to `p`, no further than the picture goes.
    pub(super) fn crop_to(&mut self, handle: Handle, o: &Element, b: OrientedBox, pad: f64, p: P) {
        let Some(part) = self.part_of(o) else { return };
        let c = b.center;
        let local = rot(p, c, -b.angle);
        let [x, y, w, h] = part.whole(o);
        let (left, top) = (x - c.0, y - c.1);
        let (right, bottom) = (left + w, top + h);
        let (mut l, mut r) = (-o.width / 2., o.width / 2.);
        let (mut t, mut d) = (-o.height / 2., o.height / 2.);
        let (hx, hy) = handle.dir();
        let (at_x, at_y) = (local.0 - c.0 - hx * pad, local.1 - c.1 - hy * pad);
        if hx > 0. {
            r = at_x.min(right).max(l + LEAST.min(w));
        } else if hx < 0. {
            l = at_x.max(left).min(r - LEAST.min(w));
        }
        if hy > 0. {
            d = at_y.min(bottom).max(t + LEAST.min(h));
        } else if hy < 0. {
            t = at_y.max(top).min(d - LEAST.min(h));
        }
        let shares = [(l - left) / w, (t - top) / h, (r - l) / w, (d - t) / h];
        let middle = rot((c.0 + (l + r) / 2., c.1 + (t + d) / 2.), c, b.angle);
        if let Some(e) = self.scene.element_mut(&o.id) {
            (e.width, e.height) = (r - l, d - t);
            (e.x, e.y) = (middle.0 - e.width / 2., middle.1 - e.height / 2.);
            show(e, &part, shares);
        }
        self.update_bindings(std::slice::from_ref(&o.id));
    }
    /// Moves the picture behind the part of `o` by `by`, which stays where it is.
    pub(super) fn slide_picture(&mut self, o: &Element, by: P) {
        let Some(part) = self.part_of(o) else { return };
        let [x, y, w, h] = part.whole(o);
        let by = rot(by, (0., 0.), -o.angle);
        let (sw, sh) = (o.width / w, o.height / h);
        let shares = [
            ((o.x - x - by.0) / w).min(1. - sw).max(0.),
            ((o.y - y - by.1) / h).min(1. - sh).max(0.),
            sw,
            sh,
        ];
        if let Some(e) = self.scene.element_mut(&o.id) {
            show(e, &part, shares);
        }
    }
}

/// Lets `e` show the part that begins at the first two shares of what is seen, with the size of
/// the last two.
fn show(e: &mut Element, was: &Crop, [x, y, w, h]: [f64; 4]) {
    let x = if e.scale.0 < 0. { 1. - x - w } else { x };
    let y = if e.scale.1 < 0. { 1. - y - h } else { y };
    let all = w > 0.999 && h > 0.999;
    let crop = Crop {
        x: x.max(0.) * was.natural_width,
        y: y.max(0.) * was.natural_height,
        width: w.min(1.) * was.natural_width,
        height: h.min(1.) * was.natural_height,
        ..*was
    };
    Crop::wear((!all).then_some(crop), e);
    e.touch();
}
