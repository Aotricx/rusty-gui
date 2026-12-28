use super::{
    photo_look::{between, smaller},
    *,
};
use std::collections::VecDeque;

/// Which part of a photo is kept, and how it is turned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhotoCrop {
    /// Quarter turns to the right, from 0 to 3.
    pub turns: u8,
    /// Left and right are swapped, after the turns.
    pub mirror: bool,
    /// How far a tilted horizon is put straight, in degrees from −45 to 45.
    pub straighten: f32,
    /// The part that is kept, before it had to shrink for a tilted picture. All of the turned
    /// photo is `Rect::new(0., 0., 1., 1.)`.
    pub frame: Rect,
}
impl Default for PhotoCrop {
    fn default() -> Self {
        Self {
            turns: 0,
            mirror: false,
            straighten: 0.,
            frame: Rect::new(0., 0., 1., 1.),
        }
    }
}
impl PhotoCrop {
    /// How large the turned photo is, from the size of the file.
    fn base(&self, w: f32, h: f32) -> Size {
        if self.turns % 2 == 1 {
            Size::new(h, w)
        } else {
            Size::new(w, h)
        }
    }
    /// The frame around the middle of the photo, in its pixels, small enough that no empty corner
    /// is in it.
    fn fitted(&self, base: Size) -> Rect {
        let f = self.frame;
        let whole = Rect::new(
            (f.x - 0.5) * base.width,
            (f.y - 0.5) * base.height,
            f.width * base.width,
            f.height * base.height,
        );
        let (sin, cos) = self.straighten.to_radians().sin_cos();
        let (hw, hh) = (base.width * 0.5 + 0.01, base.height * 0.5 + 0.01);
        let o = whole.center();
        let fits = |k: f32| {
            let (w, h) = (whole.width * 0.5 * k, whole.height * 0.5 * k);
            [(-w, -h), (w, -h), (-w, h), (w, h)].iter().all(|(x, y)| {
                let (x, y) = (o.x + x, o.y + y);
                (x * cos + y * sin).abs() <= hw && (y * cos - x * sin).abs() <= hh
            })
        };
        let mut k = 1.;
        if !fits(1.) {
            let (mut low, mut high) = (0., 1.);
            for _ in 0..20 {
                let middle = (low + high) * 0.5;
                if fits(middle) {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            k = low;
        }
        let size = Size::new(whole.width * k, whole.height * k);
        Rect::new(
            o.x - size.width * 0.5,
            o.y - size.height * 0.5,
            size.width,
            size.height,
        )
    }
}

/// What a [`PhotoStage`] shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PhotoMode {
    /// The photo as it will be. Closer with two fingers or a double press.
    #[default]
    Look,
    /// The whole photo with a frame to pull and a rule to put it straight.
    Crop,
    /// The photo as it was beside what it is now, with a line to pull.
    Compare,
}

/// The words of a [`PhotoStage`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageWords {
    /// The name of the photo.
    pub name: String,
    /// The tools: crop, compare, turn, mirror, start again, back, again.
    pub tools: [String; 7],
    /// The shapes of the frame: free, as the photo.
    pub shapes: [String; 2],
    /// The sides and corners of the frame: left, top, right, bottom, and the four corners from
    /// the top left on.
    pub sides: [String; 8],
    /// The frame as a whole.
    pub frame: String,
    /// The rule that puts it straight.
    pub straighten: String,
    /// The line between then and now, and the two words beside it.
    pub compare: [String; 3],
}
impl Default for StageWords {
    fn default() -> Self {
        Self {
            name: "Photo".into(),
            tools: [
                "Crop",
                "Compare with the original",
                "Turn right",
                "Mirror",
                "Start again",
                "Undo",
                "Redo",
            ]
            .map(Into::into),
            shapes: ["Free", "Original"].map(Into::into),
            sides: [
                "Left edge",
                "Top edge",
                "Right edge",
                "Bottom edge",
                "Top left corner",
                "Top right corner",
                "Bottom right corner",
                "Bottom left corner",
            ]
            .map(Into::into),
            frame: "Frame".into(),
            straighten: "Straighten".into(),
            compare: ["Line between before and after", "Before", "After"].map(Into::into),
        }
    }
}

const CROP: usize = 0;
const COMPARE: usize = 1;
const TURN: usize = 2;
const MIRROR: usize = 3;
const AGAIN: usize = 4;
const UNDO: usize = 5;
const REDO: usize = 6;
const SHAPE: usize = 10;
const SIDE: usize = 20;
const FRAME: usize = 30;
const RULE: usize = 31;
const LINE: usize = 32;
const PHOTO: usize = 33;
/// The shapes a frame can have beside free and that of the photo.
const SHAPES: [(&str, f32); 4] = [
    ("1:1", 1.),
    ("4:3", 4. / 3.),
    ("16:9", 16. / 9.),
    ("4:5", 0.8),
];

const CROP_SIGN: Glyph = Glyph::Lines("M7 2.5V17H21.5M2.5 7H17V21.5");
const COMPARE_SIGN: Glyph = Glyph::Lines("M4 5H20V19H4ZM12 3V21M12 9L4.5 16.5M12 13.5L7 18.5");
const TURN_SIGN: Glyph = Glyph::Lines(
    "M5 11H15V20H5ZM9 7C10 4.8 12 3.8 14 3.8C17.2 3.8 19.6 6.2 19.6 9.4V12M17 9.8L19.6 12.4L22.2 9.8",
);
const MIRROR_SIGN: Glyph = Glyph::Lines("M12 3V21M9 7V17H3ZM15 7V17H21Z");

/// A photo to work on: crop it with a frame, put the horizon straight, turn and mirror it, look
/// closer, and pull a line between what it was and what it is.
///
/// Colors come from a [`PhotoLook`]. Nothing is changed in the picture that was given:
/// [`result`](Self::result) makes the finished one.
///
/// ```
/// use rusty_gui::prelude::*;
/// use rusty_gui::scene::ImageData;
/// use std::sync::Arc;
/// let photo = Arc::new(ImageData::from_solid(40, 30, Color::rgb(120, 90, 60)));
/// let mut stage = PhotoStage::new(photo);
/// stage.set_crop(PhotoCrop { turns: 1, ..PhotoCrop::default() });
/// let done = stage.result(None);
/// assert_eq!((done.width(), done.height()), (30, 40));
/// ```
pub struct PhotoStage {
    id: WidgetId,
    photo: Arc<ImageData>,
    /// The photo small enough to work with at once, turned, and the same developed.
    small: Arc<ImageData>,
    plain: Arc<ImageData>,
    shown: Arc<ImageData>,
    look: PhotoLook,
    crop: PhotoCrop,
    steps: Steps<PhotoCrop>,
    mode: PhotoMode,
    /// 0 is free, 1 the shape of the photo, the rest are in `SHAPES`.
    shape: usize,
    words: StageWords,
    high: f32,
    split: f32,
    zoom: f32,
    /// Where the middle of the view is, from the middle of the photo, in parts of its size.
    pan: (f32, f32),
    controls: Controls,
    tools: Tools,
    pull: Option<(PhotoCrop, Point, f32, (f32, f32))>,
    changes: VecDeque<PhotoCrop>,
    field: Rect,
    /// How many points one pixel of the photo takes, and where its middle is.
    scale: f32,
    middle: Point,
}
impl PhotoStage {
    /// A stage with this photo.
    #[must_use]
    pub fn new(photo: Arc<ImageData>) -> Self {
        let small = smaller(&photo, 1400);
        Self {
            id: WidgetId::next(),
            plain: small.clone(),
            shown: small.clone(),
            small,
            photo,
            look: PhotoLook::default(),
            crop: PhotoCrop::default(),
            steps: Steps::new(),
            mode: PhotoMode::default(),
            shape: 0,
            words: StageWords::default(),
            high: 360.,
            split: 0.5,
            zoom: 1.,
            pan: (0., 0.),
            controls: Controls::default(),
            tools: Tools::default(),
            pull: None,
            changes: VecDeque::new(),
            field: Rect::ZERO,
            scale: 1.,
            middle: Point::ZERO,
        }
    }
    /// How high the field for the photo is, 360 when nothing is said.
    #[must_use]
    pub fn with_height(mut self, height: f32) -> Self {
        self.high = height.max(80.);
        self
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: StageWords) -> Self {
        self.words = words;
        self
    }
    /// Another photo. The crop and the colors stay.
    pub fn set_photo(&mut self, photo: Arc<ImageData>) {
        self.small = smaller(&photo, 1400);
        self.photo = photo;
        self.turned();
    }
    /// The colors it is shown in.
    pub fn set_look(&mut self, look: PhotoLook) {
        if look != self.look {
            self.look = look;
            self.develop();
        }
    }
    /// The colors it is shown in.
    #[must_use]
    pub fn look(&self) -> &PhotoLook {
        &self.look
    }
    /// The photo in its colors, small and whole, as for a [`ToneHistogram`].
    #[must_use]
    pub fn shown(&self) -> &Arc<ImageData> {
        &self.shown
    }
    /// What is kept of the photo.
    #[must_use]
    pub fn crop(&self) -> PhotoCrop {
        self.crop
    }
    /// Keeps this part of the photo.
    pub fn set_crop(&mut self, crop: PhotoCrop) {
        let before = self.crop;
        let good = |v: f32| if v.is_finite() { v } else { 0. };
        let f = crop.frame;
        let (x, y) = (good(f.x).clamp(0., 0.98), good(f.y).clamp(0., 0.98));
        self.crop = PhotoCrop {
            turns: crop.turns % 4,
            mirror: crop.mirror,
            straighten: good(crop.straighten).clamp(-45., 45.),
            frame: Rect::new(
                x,
                y,
                good(f.width).clamp(0.02, 1. - x),
                good(f.height).clamp(0.02, 1. - y),
            ),
        };
        if (before.turns, before.mirror) != (self.crop.turns, self.crop.mirror) {
            self.turned();
        }
    }
    /// What it shows.
    #[must_use]
    pub fn mode(&self) -> PhotoMode {
        self.mode
    }
    /// Shows something else.
    pub fn set_mode(&mut self, mode: PhotoMode) {
        self.mode = mode;
        (self.zoom, self.pan) = (1., (0., 0.));
    }
    /// The next crop a person made.
    pub fn take_change(&mut self) -> Option<PhotoCrop> {
        self.changes.pop_front()
    }
    step_methods!(crop);

    /// The finished photo: cropped, straight and in its colors. No side is longer than `most`
    /// pixels when that is given.
    #[must_use]
    pub fn result(&self, most: Option<u32>) -> ImageData {
        let base = self
            .crop
            .base(self.photo.width() as f32, self.photo.height() as f32);
        let frame = self.crop.fitted(base);
        let long = frame.width.max(frame.height).max(1.);
        let k = most.map_or(1., |m| (m.max(1) as f32 / long).min(1.));
        // A smaller picture begins from a smaller one, or fine lines would flicker in it.
        let step = (1. / k).floor().max(1.) as u32;
        let from = smaller(
            &self.photo,
            self.photo.width().max(self.photo.height()).div_ceil(step),
        );
        let ratio = from.width() as f32 / self.photo.width() as f32;
        let from = turned(&from, self.crop.turns, self.crop.mirror);
        let (w, h) = (
            (frame.width * k).round().max(1.) as u32,
            (frame.height * k).round().max(1.) as u32,
        );
        let (sin, cos) = self.crop.straighten.to_radians().sin_cos();
        let (ox, oy) = (from.width() as f32 * 0.5, from.height() as f32 * 0.5);
        let plain = self.crop.straighten == 0. && k == 1.;
        let picture = paint_pixels(w, h, |x, y| {
            let x = frame.x + (x as f32 + 0.5) / k;
            let y = frame.y + (y as f32 + 0.5) / k;
            let (px, py) = (x * cos + y * sin, y * cos - x * sin);
            let (px, py) = (ox + px * ratio, oy + py * ratio);
            if plain {
                // Pixel by pixel, so that nothing gets softer.
                between(&from, (px - 0.5).round() + 0.5, (py - 0.5).round() + 0.5)
            } else {
                between(&from, px, py)
            }
        });
        self.look.apply(&picture)
    }
    fn restored(&mut self) {
        self.pull = None;
        self.turned();
        self.changes.push_back(self.crop);
    }
    fn turned(&mut self) {
        self.plain = turned(&self.small, self.crop.turns, self.crop.mirror);
        self.develop();
    }
    fn develop(&mut self) {
        self.shown = if self.look == PhotoLook::default() {
            self.plain.clone()
        } else {
            Arc::new(self.look.apply(&self.plain))
        };
    }
    fn base(&self) -> Size {
        let (w, h) = (self.photo.width() as f32, self.photo.height() as f32);
        self.crop.base(w, h)
    }
    fn done(&mut self, before: PhotoCrop) {
        if self.steps.keep(before, &self.crop) {
            self.changes.clear();
            self.changes.push_back(self.crop);
        }
    }
    /// How wide the frame is for its height, when that is held.
    fn aspect(&self) -> Option<f32> {
        let base = self.base();
        match self.shape {
            0 => None,
            1 => Some(base.width / base.height.max(1.)),
            n => SHAPES.get(n - 2).map(|s| s.1),
        }
    }
    /// The largest frame of the chosen shape around the middle of the one there is.
    fn shape_frame(&mut self) {
        let Some(aspect) = self.aspect() else { return };
        let base = self.base();
        let own = aspect * base.height / base.width.max(1.);
        let (w, h) = if own <= 1. { (own, 1.) } else { (1., 1. / own) };
        let o = self.crop.frame.center();
        let x = (o.x - w * 0.5).clamp(0., 1. - w);
        let y = (o.y - h * 0.5).clamp(0., 1. - h);
        self.crop.frame = Rect::new(x, y, w, h);
    }
    /// A side or a corner of the frame goes along: `at` is how far, in parts of the photo.
    fn pull_side(&mut self, from: Rect, side: usize, (dx, dy): (f32, f32)) {
        let base = self.base();
        let least = |whole: f32| (24. / self.scale.max(1e-3) / whole.max(1.)).clamp(0.02, 1.);
        let (mw, mh) = (least(base.width), least(base.height));
        let (mut l, mut t, mut r, mut b) = (from.x, from.y, from.right(), from.bottom());
        let (left, top) = (matches!(side, 0 | 4 | 7), matches!(side, 1 | 4 | 5));
        let (right, bottom) = (matches!(side, 2 | 5 | 6), matches!(side, 3 | 6 | 7));
        if left {
            l = (l + dx).clamp(0., r - mw);
        }
        if right {
            r = (r + dx).clamp(l + mw, 1.);
        }
        if top {
            t = (t + dy).clamp(0., b - mh);
        }
        if bottom {
            b = (b + dy).clamp(t + mh, 1.);
        }
        if let Some(aspect) = self.aspect() {
            // The side that was pulled leads, and the frame stays inside.
            let own = aspect * base.height / base.width.max(1.);
            let (mut w, mut h) = (r - l, b - t);
            if side == 1 || side == 3 {
                w = h * own;
            } else {
                h = w / own;
            }
            let (ax, ay) = (
                if left { from.right() } else { from.x },
                if top { from.bottom() } else { from.y },
            );
            let room_w = if left { ax } else { 1. - ax };
            let room_h = if top { ay } else { 1. - ay };
            let k = (room_w / w).min(room_h / h).min(1.);
            (w, h) = (w * k, h * k);
            l = if left { ax - w } else { ax };
            t = if top { ay - h } else { ay };
            (r, b) = (l + w, t + h);
        }
        self.crop.frame = Rect::new(l, t, r - l, b - t);
    }
    fn move_frame(&mut self, from: Rect, dx: f32, dy: f32) {
        let x = (from.x + dx).clamp(0., 1. - from.width);
        let y = (from.y + dy).clamp(0., 1. - from.height);
        self.crop.frame = Rect::new(x, y, from.width, from.height);
    }
    /// The view stays on the photo.
    fn hold(&mut self) {
        self.zoom = self.zoom.clamp(1., 12.);
        let most = 0.5 - 0.5 / self.zoom;
        self.pan.0 = self.pan.0.clamp(-most, most);
        self.pan.1 = self.pan.1.clamp(-most, most);
    }
    fn zoom_at(&mut self, by: f32, at: Point) {
        let base = self.kept();
        let own = |zoom: f32| Size::new(base.width * zoom, base.height * zoom);
        let (o, old) = (self.field.center(), own(self.zoom));
        let zoom = (self.zoom * by).clamp(1., 12.);
        let new = own(zoom);
        self.pan.0 += (at.x - o.x) * (1. / old.width - 1. / new.width);
        self.pan.1 += (at.y - o.y) * (1. / old.height - 1. / new.height);
        self.zoom = zoom;
        self.hold();
    }
    /// How large the cropped photo is on the stage at its smallest.
    fn kept(&self) -> Size {
        let frame = self.crop.fitted(self.base());
        let k = self.fit(Size::new(frame.width, frame.height));
        Size::new((frame.width * k).max(1.), (frame.height * k).max(1.))
    }
    fn fit(&self, size: Size) -> f32 {
        let r = self.field;
        (r.width / size.width.max(1.)).min(r.height / size.height.max(1.))
    }
    fn act(&mut self, act: Act, ctx: &UiContext<'_>) {
        let before = self.crop;
        let base = self.base();
        match act {
            Act::Press(key @ (CROP | COMPARE)) => {
                let to = if key == CROP {
                    PhotoMode::Crop
                } else {
                    PhotoMode::Compare
                };
                self.set_mode(if self.mode == to { PhotoMode::Look } else { to });
            }
            Act::Press(TURN) => {
                self.crop.turns = (self.crop.turns + 1) % 4;
                let f = self.crop.frame;
                self.crop.frame = Rect::new(1. - f.bottom(), f.x, f.height, f.width);
                self.turned();
                self.shape_frame();
            }
            Act::Press(MIRROR) => {
                self.crop.mirror = !self.crop.mirror;
                self.crop.straighten = -self.crop.straighten;
                let f = self.crop.frame;
                self.crop.frame = Rect::new(1. - f.right(), f.y, f.width, f.height);
                self.turned();
            }
            Act::Press(AGAIN) => {
                self.shape = 0;
                self.set_crop(PhotoCrop::default());
            }
            Act::Press(UNDO) => {
                self.undo();
                return;
            }
            Act::Press(REDO) => {
                self.redo();
                return;
            }
            Act::Press(key) if (SHAPE..SIDE).contains(&key) => {
                self.shape = key - SHAPE;
                self.shape_frame();
            }
            Act::Drag(LINE, at) => {
                let shown = self.shown_rect();
                self.split = ((at.x - shown.x) / shown.width.max(1.)).clamp(0., 1.);
                return;
            }
            Act::Step(LINE, by) => self.split = (self.split + by as f32 * 0.02).clamp(0., 1.),
            Act::End(LINE, last) => self.split = f32::from(u8::from(last)),
            Act::Set(LINE, v) => self.split = (v as f32).clamp(0., 1.),
            Act::Drag(key, at) => {
                let now = (self.crop, at, self.crop.straighten, self.pan);
                let (was, from, angle, pan) = *self.pull.get_or_insert(now);
                let (dx, dy) = (at.x - from.x, at.y - from.y);
                if key == RULE {
                    let to = angle - dx / ctx.theme.spacing.s2 * 0.5;
                    let to = (to * 10.).round() / 10.;
                    self.crop.straighten = if to.abs() < 0.25 {
                        0.
                    } else {
                        to.clamp(-45., 45.)
                    };
                } else if key == PHOTO {
                    let size = self.kept();
                    self.pan = (
                        pan.0 - dx / (size.width * self.zoom),
                        pan.1 - dy / (size.height * self.zoom),
                    );
                    self.hold();
                } else {
                    let by = (dx / self.scale / base.width, dy / self.scale / base.height);
                    if key == FRAME {
                        self.move_frame(was.frame, by.0, by.1);
                    } else {
                        // What a tilted photo leaves of the frame is what the hand has.
                        let f = was.fitted(base);
                        let from = Rect::new(
                            f.x / base.width + 0.5,
                            f.y / base.height + 0.5,
                            f.width / base.width,
                            f.height / base.height,
                        );
                        self.pull_side(from, key - SIDE, by);
                    }
                }
                return;
            }
            Act::Drop(_) => {
                if let Some((was, ..)) = self.pull.take() {
                    self.done(was);
                }
                return;
            }
            Act::Undo(_) => {
                if let Some((was, _, _, pan)) = self.pull.take() {
                    (self.crop, self.pan) = (was, pan);
                }
                return;
            }
            Act::Step(RULE, by) => {
                let by = if by.abs() > 1. { by } else { by * 0.5 };
                self.crop.straighten = (self.crop.straighten + by as f32).clamp(-45., 45.);
            }
            Act::End(RULE, last) => self.crop.straighten = if last { 45. } else { -45. },
            Act::Set(RULE, v) => self.crop.straighten = (v as f32).clamp(-45., 45.),
            Act::Step(key, by) if (SIDE..FRAME).contains(&key) => {
                let by = by as f32 * 0.01;
                self.pull_side(before.frame, key - SIDE, (by, by));
            }
            _ => return,
        }
        self.done(before);
    }
    /// Where the kept part of the photo lies on the stage when it is not cropped.
    fn shown_rect(&self) -> Rect {
        let size = self.kept();
        let (w, h) = (size.width * self.zoom, size.height * self.zoom);
        let o = self.field.center();
        Rect::new(
            o.x - w * (0.5 + self.pan.0),
            o.y - h * (0.5 + self.pan.1),
            w,
            h,
        )
    }
    /// The frame on the stage while it is cropped.
    fn frame_rect(&self) -> Rect {
        let f = self.crop.fitted(self.base());
        let (k, o) = (self.scale, self.middle);
        Rect::new(o.x + f.x * k, o.y + f.y * k, f.width * k, f.height * k)
    }
    fn tool_list(&self) -> Vec<Tool> {
        let w = &self.words.tools;
        let cropping = self.mode == PhotoMode::Crop;
        let mut all = vec![
            Tool::new(CROP, CROP_SIGN, &w[0], true).on(cropping),
            Tool::new(COMPARE, COMPARE_SIGN, &w[1], true).on(self.mode == PhotoMode::Compare),
        ];
        if cropping {
            all.push(Tool::new(TURN, TURN_SIGN, &w[2], true).apart());
            all.push(Tool::new(MIRROR, MIRROR_SIGN, &w[3], true));
        }
        let changed = self.crop != PhotoCrop::default();
        all.push(Tool::new(AGAIN, Glyph::Icon(IconName::Refresh), &w[4], changed).apart());
        all.push(Tool::new(
            UNDO,
            Glyph::Icon(IconName::Undo),
            &w[5],
            self.can_undo(),
        ));
        all.push(Tool::new(
            REDO,
            Glyph::Icon(IconName::Redo),
            &w[6],
            self.can_redo(),
        ));
        all
    }
    /// The rows below the photo while it is cropped: shapes, degrees and rule.
    fn below(&self, ctx: &UiContext<'_>) -> f32 {
        if self.mode != PhotoMode::Crop {
            return 0.;
        }
        let s = ctx.theme.spacing;
        let words = font::line_height(ctx.theme.type_scale.label);
        s.s3 + target(ctx) + s.s2 + words + target(ctx).max(s.s8)
    }
    fn paint_photo(&self, c: &mut Canvas<'_>, picture: &Arc<ImageData>, k: f32, o: Point) {
        let base = self.base();
        let size = Size::new(base.width * k, base.height * k);
        let r = Rect::new(
            o.x - size.width * 0.5,
            o.y - size.height * 0.5,
            size.width,
            size.height,
        );
        let angle = self.crop.straighten.to_radians();
        if angle == 0. {
            c.draw_shared_image(picture, r, r, CornerRadii::ZERO, 1.);
        } else if c.browser_draws() {
            c.turn(picture, r, crate::Transform2D::rotate_about(angle, o), 1.);
        } else {
            c.draw_rotated(r, o, angle, 1., |c| {
                c.draw_shared_image(picture, r, r, CornerRadii::ZERO, 1.);
            });
        }
    }
    fn paint_crop(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.paint_photo(c, &self.shown, self.scale, self.middle);
        let (all, f) = (self.field, self.frame_rect());
        let shade = p.bg.with_alpha(0.72);
        for r in [
            Rect::new(all.x, all.y, all.width, f.y - all.y),
            Rect::new(all.x, f.bottom(), all.width, all.bottom() - f.bottom()),
            Rect::new(all.x, f.y, f.x - all.x, f.height),
            Rect::new(f.right(), f.y, all.right() - f.right(), f.height),
        ] {
            if !r.is_empty() {
                c.fill_rect(r, shade);
            }
        }
        let (white, dark) = (Color::WHITE, Color::BLACK.with_alpha(0.35));
        let fine = if self.pull.is_some() { 6 } else { 3 };
        for i in 1..fine {
            let (x, y) = (
                (f.x + f.width * i as f32 / fine as f32).round(),
                (f.y + f.height * i as f32 / fine as f32).round(),
            );
            let faint = white.with_alpha(0.45);
            c.fill_rect(Rect::new(x, f.y, 1., f.height), faint);
            c.fill_rect(Rect::new(f.x, y, f.width, 1.), faint);
        }
        c.stroke_rounded_rect(f.inflate(1.), CornerRadii::ZERO, 1., dark);
        c.stroke_rounded_rect(f, CornerRadii::ZERO, 1., white);
        let (long, wide) = (s.s5.min(f.width * 0.3).min(f.height * 0.3), s.s1 * 0.9);
        let corners = [
            (f.x, f.y, 1., 1.),
            (f.right(), f.y, -1., 1.),
            (f.right(), f.bottom(), -1., -1.),
            (f.x, f.bottom(), 1., -1.),
        ];
        for (x, y, dx, dy) in corners {
            let o = Point::new(x - dx * wide * 0.3, y - dy * wide * 0.3);
            let way = [
                Point::new(o.x + dx * long, o.y),
                o,
                Point::new(o.x, o.y + dy * long),
            ];
            trace(c, &way, wide + 2., dark);
            trace(c, &way, wide, white);
        }
        let o = f.center();
        for (x, y, dx, dy) in [
            (f.x, o.y, 0., 1.),
            (o.x, f.y, 1., 0.),
            (f.right(), o.y, 0., 1.),
            (o.x, f.bottom(), 1., 0.),
        ] {
            let half = long * 0.5;
            let (a, b) = (
                Point::new(x - dx * half, y - dy * half),
                Point::new(x + dx * half, y + dy * half),
            );
            c.draw_line(a, b, wide + 2., dark);
            c.draw_line(a, b, wide, white);
        }
        let look = self.controls.look(self.id, FRAME, ctx);
        ring(c, f, CornerRadii::ZERO, look, t);
        for side in 0..8 {
            let look = self.controls.look(self.id, SIDE + side, ctx);
            if look.focus {
                let r = around(self.corner(f, side), s.s5);
                ring(c, r, CornerRadii::all(s.s1), look, t);
            }
        }
    }
    fn corner(&self, f: Rect, side: usize) -> Point {
        let o = f.center();
        [
            Point::new(f.x, o.y),
            Point::new(o.x, f.y),
            Point::new(f.right(), o.y),
            Point::new(o.x, f.bottom()),
            Point::new(f.x, f.y),
            Point::new(f.right(), f.y),
            Point::new(f.right(), f.bottom()),
            Point::new(f.x, f.bottom()),
        ][side]
    }
    fn paint_look(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.shown_rect();
        let Some(clip) = r.intersection(&self.field) else {
            return;
        };
        let frame = self.crop.fitted(self.base());
        let k = r.width / frame.width.max(1.);
        let o = Point::new(r.x - frame.x * k, r.y - frame.y * k);
        c.push_clip(clip);
        self.paint_photo(c, &self.shown, k, o);
        c.pop_clip();
        if self.mode != PhotoMode::Compare {
            return;
        }
        let x = r.x + r.width * self.split;
        let left = Rect::new(
            clip.x,
            clip.y,
            (x - clip.x).clamp(0., clip.width),
            clip.height,
        );
        c.push_clip(left);
        self.paint_photo(c, &self.plain, k, o);
        c.pop_clip();
        let size = t.type_scale.label;
        let high = font::line_height(size) + s.s1;
        for (n, words) in self.words.compare[1..].iter().enumerate() {
            let wide = font::measure_text(words, size, FontWeight::SemiBold)
                .width
                .ceil()
                + s.s4;
            let at = if n == 0 {
                clip.x + s.s2
            } else {
                clip.right() - s.s2 - wide
            };
            let at = Rect::new(at, clip.y + s.s2, wide, high);
            let free = if n == 0 {
                at.right() < x - s.s2
            } else {
                at.x > x + s.s2
            };
            if free {
                c.fill_rounded_rect(at, CornerRadii::all(high * 0.5), p.surface.with_alpha(0.88));
                line_label(c, at, words, size, FontWeight::SemiBold, p.text, true);
            }
        }
        let line = Rect::new(x - 1., clip.y, 2., clip.height);
        c.fill_rect(line.inflate(0.75), Color::BLACK.with_alpha(0.3));
        c.fill_rect(line, Color::WHITE);
        let look = self.controls.look(self.id, LINE, ctx);
        let o = Point::new(x, clip.center().y);
        let grip = around(o, s.s8);
        let round = CornerRadii::all(s.s4);
        c.draw_elevation_shadow(grip, round, 2, t.mode);
        c.fill_circle(o, s.s4, Color::WHITE);
        let ink = Color::rgb(40, 40, 44);
        for d in [-1., 1.] {
            let x = o.x + d * s.s1_5;
            let way = [
                Point::new(x - d * s.s0_5, o.y - s.s1),
                Point::new(x + d * s.s0_5, o.y),
                Point::new(x - d * s.s0_5, o.y + s.s1),
            ];
            trace(c, &way, 1.75, ink);
        }
        ring(c, grip, round, look, t);
    }
}
/// The picture turned to the right by quarters and then mirrored.
fn turned(from: &Arc<ImageData>, turns: u8, mirror: bool) -> Arc<ImageData> {
    if turns % 4 == 0 && !mirror {
        return from.clone();
    }
    let (w, h) = (from.width(), from.height());
    let (nw, nh) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    let rgba = from.rgba();
    paint_pixels(nw, nh, |x, y| {
        let x = if mirror { nw - 1 - x } else { x };
        let (sx, sy) = match turns % 4 {
            0 => (x, y),
            1 => (y, h - 1 - x),
            2 => (w - 1 - x, h - 1 - y),
            _ => (w - 1 - y, x),
        };
        let at = (sy as usize * w as usize + sx as usize) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    })
}
impl Widget for PhotoStage {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 28.);
        let tools = Tools::height(&self.tool_list(), wide, ctx);
        c.constrain(Size::new(wide, tools + s.s2 + self.high + self.below(ctx)))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (p, s) = (&ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        let list = self.tool_list();
        let tools = Rect::new(r.x, r.y, r.width, Tools::height(&list, r.width, ctx));
        let mut row = std::mem::take(&mut self.tools);
        row.lay(list, tools, &mut self.controls, ctx);
        self.tools = row;
        let top = tools.bottom() + s.s2;
        let below = self.below(ctx);
        self.field = Rect::new(r.x, top, r.width, (r.bottom() - below - top).max(1.));
        let least = target(ctx);
        match self.mode {
            PhotoMode::Look => {
                self.hold();
                if self.zoom > 1.001 {
                    let text = format!("{:.0} %", self.zoom * 100.);
                    let deed = Deed::Turn([f64::from(self.zoom), 1., 12., 0.5], text);
                    self.controls
                        .add(PHOTO, self.field, self.words.name.as_str(), deed, true);
                    self.controls.grip(self.field);
                }
            }
            PhotoMode::Compare => {
                let shown = self.shown_rect();
                let x = shown.x + shown.width * self.split;
                let side = least.max(s.s8);
                let at = Rect::new(x - side * 0.5, self.field.y, side, self.field.height);
                let text = format!("{:.0} %", self.split * 100.);
                let deed = Deed::Turn([f64::from(self.split), 0., 1., 0.02], text);
                self.controls
                    .add(LINE, at, self.words.compare[0].as_str(), deed, true);
                self.controls.grip(at);
            }
            PhotoMode::Crop => {
                // The whole photo stays in view, also when it is tilted.
                let base = self.base();
                let room = self.field.inset(Insets::all(s.s4));
                let k = (room.width / base.width.max(1.)).min(room.height / base.height.max(1.));
                self.scale = k;
                self.middle = self.field.center();
                let f = self.frame_rect();
                for side in [4, 5, 6, 7, 0, 1, 2, 3] {
                    let o = self.corner(f, side);
                    let at = around(o, least.max(s.s8));
                    let at = match side {
                        0 | 2 => Rect::new(at.x, f.y, at.width, f.height.max(least)),
                        1 | 3 => Rect::new(f.x, at.y, f.width.max(least), at.height),
                        _ => at,
                    };
                    let at = at.intersection(&self.field.inflate(s.s2)).unwrap_or(at);
                    let part = [
                        self.crop.frame.x,
                        self.crop.frame.y,
                        self.crop.frame.right(),
                        self.crop.frame.bottom(),
                    ];
                    let v = part[if side < 4 {
                        side
                    } else {
                        [0, 2, 2, 0][side - 4]
                    }];
                    let deed =
                        Deed::Turn([f64::from(v), 0., 1., 0.01], format!("{:.0} %", v * 100.));
                    let name = self.words.sides[side].as_str();
                    self.controls.add(SIDE + side, at, name, deed, true);
                    self.controls.grip(at);
                }
                let v = self.crop.frame.x;
                let deed = Deed::Turn([f64::from(v), 0., 1., 0.01], format!("{:.0} %", v * 100.));
                let at = reach(f, least);
                self.controls
                    .add(FRAME, at, self.words.frame.as_str(), deed, true);
                self.controls.grip(at);
                self.lay_below(r, ctx);
            }
        }
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p) = (ctx.theme, &ctx.theme.palette);
        self.tools.paint(c, self.id, &self.controls, ctx);
        c.fill_rounded_rect(self.field, CornerRadii::all(t.radii.md), p.surface_sunken);
        c.push_clip(self.field);
        if self.mode == PhotoMode::Crop {
            self.paint_crop(c, ctx);
        } else {
            self.paint_look(c, ctx);
        }
        c.pop_clip();
        if self.mode != PhotoMode::Crop {
            return;
        }
        let size = t.type_scale.label;
        for n in 0..SHAPES.len() + 2 {
            if !self.controls.has(SHAPE + n) {
                continue;
            }
            let r = self.controls.rect(SHAPE + n);
            let look = self.controls.look(self.id, SHAPE + n, ctx);
            let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
            let on = n == self.shape;
            if on {
                c.fill_rounded_rect(r, round, p.selected);
                c.stroke_rounded_rect(r, round, t.border_width(), p.border_strong);
            } else if look.hover || look.press {
                c.fill_rounded_rect(r, round, plate(look, p.surface, t));
            }
            ring(c, r, round, look, t);
            let ink = if on { p.text } else { p.muted };
            line_label(
                c,
                r,
                self.shape_name(n),
                size,
                FontWeight::Medium,
                ink,
                true,
            );
        }
        let r = self.controls.rect(RULE);
        let words = font::line_height(size);
        let now = self.crop.straighten;
        let sign = if now > 0. {
            "+"
        } else if now < 0. {
            "−"
        } else {
            ""
        };
        let at = Rect::new(r.x, r.y - words, r.width, words);
        let said = format!("{sign}{:.1}°", now.abs());
        line_label(c, at, &said, size, FontWeight::SemiBold, p.text, true);
        let look = self.controls.look(self.id, RULE, ctx);
        rule(c, r, [now, -45., 45., 0.5], look, t);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        let near = |p: Point| self.mode == PhotoMode::Look && self.field.contains_half_open(p);
        match *e {
            Event::Magnify { pos, delta } if near(pos) => {
                self.zoom_at((1. + delta).max(0.1), pos);
                return DONE;
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if near(pos) => {
                if modifiers.primary() || modifiers.ctrl {
                    self.zoom_at((-delta_y * 0.01).exp2(), pos);
                    return DONE;
                }
                if self.zoom > 1. {
                    let (was, size) = (self.pan, self.kept());
                    self.pan.0 += delta_x / (size.width * self.zoom);
                    self.pan.1 += delta_y / (size.height * self.zoom);
                    self.hold();
                    return if was == self.pan {
                        EventResponse::IGNORED
                    } else {
                        DONE
                    };
                }
                return EventResponse::IGNORED;
            }
            Event::MultiClick { pos, count: 2, .. } => {
                if near(pos) {
                    let by = if self.zoom > 1.001 { 0.01 } else { 2.5 };
                    self.pull = None;
                    self.zoom_at(by, pos);
                    return DONE;
                }
                if self.controls.at(pos) == Some(RULE) {
                    let before = self.pull.take().map_or(self.crop, |p| p.0);
                    self.crop.straighten = 0.;
                    self.done(before);
                    return DONE;
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                if let Some(back) = undo_key(e) {
                    let done = if back { self.undo() } else { self.redo() };
                    return if done { DONE } else { EventResponse::IGNORED };
                }
                let on = self.controls.focused();
                if let (Some(on), Some((dx, dy))) = (on, arrow(key)) {
                    let (dx, dy) = (dx as f32, dy as f32);
                    if (SIDE..=FRAME).contains(&on) {
                        let before = self.crop;
                        let by = (dx * 0.01, dy * 0.01);
                        if on == FRAME {
                            self.move_frame(before.frame, by.0, by.1);
                        } else {
                            self.pull_side(before.frame, on - SIDE, by);
                        }
                        self.done(before);
                        return DONE;
                    }
                    if on == PHOTO {
                        self.pan.0 += dx * 0.1 / self.zoom;
                        self.pan.1 += dy * 0.1 / self.zoom;
                        self.hold();
                        return DONE;
                    }
                }
            }
            _ => {}
        }
        let (response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response
    }
    craft_access!();
}
impl PhotoStage {
    fn shape_name(&self, n: usize) -> &str {
        if n < 2 {
            &self.words.shapes[n]
        } else {
            SHAPES.get(n - 2).map_or("", |s| s.0)
        }
    }
    fn lay_below(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let size = t.type_scale.label;
        let (gap, high) = (if ctx.compact { s.touch_gap } else { s.s1 }, target(ctx));
        let wide = |n: usize| {
            let words = font::measure_text(self.shape_name(n), size, FontWeight::Medium).width;
            (words.ceil() + s.s3 * 2.).max(high)
        };
        let all: Vec<f32> = (0..SHAPES.len() + 2).map(wide).collect();
        // What does not fit in one line is left out from the end.
        let mut count = all.len();
        let sum = |n: usize| all[..n].iter().sum::<f32>() + gap * n.saturating_sub(1) as f32;
        while count > 1 && sum(count) > r.width {
            count -= 1;
        }
        let y = self.field.bottom() + s.s3;
        let mut x = r.center().x - sum(count) * 0.5;
        for (n, wide) in all.into_iter().take(count).enumerate() {
            let at = Rect::new(x, y, wide, high);
            let name = self.shape_name(n).to_owned();
            self.controls
                .add(SHAPE + n, at, name, Deed::Pick(n == self.shape), true);
            x += wide + gap;
        }
        let high = high.max(s.s8);
        let wide = r.width.min(s.s8 * 14.);
        let at = Rect::new(r.center().x - wide * 0.5, r.bottom() - high, wide, high);
        let v = self.crop.straighten;
        let deed = Deed::Turn([f64::from(v), -45., 45., 0.5], format!("{v:.1}°"));
        self.controls
            .add(RULE, at, self.words.straighten.as_str(), deed, true);
        self.controls.grip(at);
    }
}
