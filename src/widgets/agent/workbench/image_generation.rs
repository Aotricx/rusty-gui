//! [`ImageGeneration`]: a picture that comes into being, from a rough field to its variants.
use super::super::common::{Chrome, Doc, Metrics, Model, Shell, Stop, metrics, model_widget};
use super::{
    MAX_TEXT, announce, bar, bounded, button_row, count, one_line, percent, target_gap, unit,
    width_of,
};
use crate::{
    AccessRole, AccessValue, Canvas, CornerRadii, Event, EventResponse, FontWeight, IconName, Key,
    Point, Rect, Semantics, Theme, UiContext, font, scene::ImageData, theme_presets::data_color,
    widgets::ButtonVariant,
};
use std::{collections::VecDeque, sync::Arc};

/// Variants shown at once.
const MAX_VARIANTS: usize = 8;
/// Time from the first rough picture to the sharp one.
const REVEAL_MS: f32 = 960.;
/// Edge lengths of the rough versions, from coarse to fine.
const ROUGH: [u32; 4] = [4, 10, 24, 56];
/// Tiles along the longer edge while there is no picture yet.
const TILES: usize = 16;
/// One slow round of light over the tiles.
const SWEEP_MS: f32 = 3200.;

const STAGE: u64 = 1;
const STOP: u64 = 2;
const RETRY: u64 = 3;
const USE: u64 = 4;
const MORE: u64 = 5;
const PROMPT: u64 = 6;
const PROGRESS: u64 = 7;
const NEWS: u64 = 8;
const VARIANT: u64 = 100;

/// How far a generated picture is.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageGenerationState {
    /// Waiting for its turn.
    Waiting,
    /// Being drawn, with the finished share between 0 and 1.
    Drawing(f32),
    /// The pictures are ready.
    Done,
    /// The person stopped it.
    Stopped,
    /// It failed, with the reason to show.
    Failed(String),
}

/// Something an [`ImageGeneration`] asks the application to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageGenerationEvent {
    /// Stop drawing.
    Stop,
    /// Draw again from the same prompt.
    Retry,
    /// Another variant is shown.
    Selected(usize),
    /// Take this variant.
    Use(usize),
    /// Draw variations of this variant.
    MoreLike(usize),
}

/// A finished picture with its rough versions, made once when it arrives.
#[derive(Debug)]
struct Picture {
    full: Arc<ImageData>,
    rough: Vec<Arc<ImageData>>,
}

/// A picture being generated: a field of tiles that fills with the progress, then the picture
/// itself, going from coarse to sharp, and then its variants to choose from.
///
/// The number of filled tiles is the progress, so the state can be read from a still image too.
/// Pass the model's own previews with [`set_preview`](Self::set_preview) when it sends any.
///
/// ```
/// use rusty_gui::{prelude::*, scene::ImageData};
/// let mut image = ImageGeneration::new("A lighthouse at dusk").with_steps(30);
/// image.set_state(ImageGenerationState::Drawing(0.0));
/// image.set_progress(0.4);
/// if let Some(pixels) = ImageData::new(2, 2, vec![200; 16]) {
///     image.finish(vec![pixels.into()]);
/// }
/// while let Some(event) = image.take_event() {
///     // Stop, Retry, Selected, Use, MoreLike.
/// #   let _ = event;
/// }
/// ```
#[derive(Debug)]
pub struct ImageGeneration {
    shell: Shell,
    prompt: String,
    details: String,
    aspect: f32,
    steps: u32,
    state: ImageGenerationState,
    preview: Option<Picture>,
    pictures: Vec<Picture>,
    selected: usize,
    /// Progress as drawn; it glides to the reported one.
    shown: f32,
    sweep: f32,
    /// Milliseconds since the pictures arrived.
    reveal: f32,
    events: VecDeque<ImageGenerationEvent>,
}

impl ImageGeneration {
    /// Shows that a picture of `prompt` was asked for.
    #[must_use]
    pub fn new(prompt: impl AsRef<str>) -> Self {
        Self {
            shell: Shell::new(),
            prompt: bounded(prompt.as_ref(), MAX_TEXT),
            details: String::new(),
            aspect: 1.,
            steps: 0,
            state: ImageGenerationState::Waiting,
            preview: None,
            pictures: Vec::new(),
            selected: 0,
            shown: 0.,
            sweep: 0.,
            reveal: 0.,
            events: VecDeque::new(),
        }
    }
    /// Width divided by height of the coming picture, kept between 1:3 and 3:1.
    #[must_use]
    pub fn with_aspect(mut self, aspect: f32) -> Self {
        self.aspect = if aspect.is_finite() {
            aspect.clamp(1. / 3., 3.)
        } else {
            1.
        };
        self
    }
    /// Number of steps, to say "Step 12 of 30" instead of a percentage.
    #[must_use]
    pub fn with_steps(mut self, steps: u32) -> Self {
        self.steps = steps;
        self
    }
    /// A line about size, seed or model.
    #[must_use]
    pub fn with_details(mut self, details: impl AsRef<str>) -> Self {
        self.details = one_line(details.as_ref());
        self
    }
    /// Starts in another state.
    #[must_use]
    pub fn with_state(mut self, state: ImageGenerationState) -> Self {
        self.set_state(state);
        self.shown = self.progress();
        self
    }
    /// Starts with a rough picture the model already sent.
    #[must_use]
    pub fn with_preview(mut self, image: Arc<ImageData>) -> Self {
        self.set_preview(image);
        self
    }
    /// Starts with finished pictures, for one from the history. They are there at once, while
    /// [`finish`](Self::finish) lets them appear.
    #[must_use]
    pub fn with_pictures(mut self, images: Vec<Arc<ImageData>>) -> Self {
        self.finish(images);
        self.reveal = REVEAL_MS;
        self
    }
    /// Changes the state. Drawing again forgets the earlier pictures. `Done` without a picture is
    /// a failure; [`finish`](Self::finish) hands the pictures over.
    pub fn set_state(&mut self, state: ImageGenerationState) {
        self.state = match state {
            ImageGenerationState::Drawing(f) => {
                self.pictures.clear();
                self.preview = None;
                self.shown = self.shown.min(unit(f));
                ImageGenerationState::Drawing(unit(f))
            }
            ImageGenerationState::Failed(why) => {
                ImageGenerationState::Failed(bounded(&why, MAX_TEXT))
            }
            // There is nothing to use, whatever the state says.
            ImageGenerationState::Done if self.pictures.is_empty() => nothing_came(),
            other => other,
        };
    }
    /// Reports the finished share. It never goes back within one attempt.
    pub fn set_progress(&mut self, progress: f32) {
        if let ImageGenerationState::Drawing(f) = &mut self.state {
            *f = f.max(unit(progress));
        }
    }
    /// Shows a rough picture while the final one is still being drawn.
    pub fn set_preview(&mut self, image: Arc<ImageData>) {
        self.preview = (!image.is_empty()).then(|| Picture {
            full: image,
            rough: Vec::new(),
        });
    }
    /// Shows the finished pictures, at most eight.
    pub fn finish(&mut self, images: Vec<Arc<ImageData>>) {
        self.pictures = images
            .into_iter()
            .filter(|i| !i.is_empty())
            .take(MAX_VARIANTS)
            .map(|full| Picture {
                rough: ROUGH.iter().filter_map(|n| shrink(&full, *n)).collect(),
                full,
            })
            .collect();
        self.preview = None;
        self.selected = 0;
        self.reveal = 0.;
        self.state = if self.pictures.is_empty() {
            nothing_came()
        } else {
            ImageGenerationState::Done
        };
    }
    /// The reported progress between 0 and 1.
    #[must_use]
    pub fn progress(&self) -> f32 {
        match self.state {
            ImageGenerationState::Drawing(f) => f,
            ImageGenerationState::Done => 1.,
            _ => 0.,
        }
    }
    /// The current state.
    #[must_use]
    pub fn state(&self) -> &ImageGenerationState {
        &self.state
    }
    /// Index of the variant shown.
    #[must_use]
    pub fn selected(&self) -> usize {
        self.selected
    }
    /// The next thing the person asked for.
    pub fn take_event(&mut self) -> Option<ImageGenerationEvent> {
        self.events.pop_front()
    }

    fn select(&mut self, i: usize) {
        if i < self.pictures.len() && i != self.selected {
            self.selected = i;
            // Someone who chooses has seen enough of the entrance.
            self.reveal = REVEAL_MS;
            self.events.push_back(ImageGenerationEvent::Selected(i));
        }
    }
    fn progress_text(&self) -> String {
        match self.state {
            ImageGenerationState::Waiting => "Waiting for its turn".into(),
            ImageGenerationState::Drawing(f) if self.steps > 0 => {
                let n = self.steps;
                format!("Step {} of {n}", ((f * n as f32).round() as u32).min(n))
            }
            ImageGenerationState::Drawing(f) => percent(f),
            ImageGenerationState::Done => "Done".into(),
            ImageGenerationState::Stopped => "Stopped".into(),
            ImageGenerationState::Failed(_) => "Failed".into(),
        }
    }
    /// What changed, for someone who does not see the picture. A stop and a failure have their
    /// own line.
    fn news(&self) -> Option<String> {
        match self.state {
            ImageGenerationState::Waiting => Some("Waiting to draw the picture".into()),
            ImageGenerationState::Drawing(_) => Some("The picture is being drawn".into()),
            ImageGenerationState::Done => {
                let n = self.pictures.len();
                Some(count(n, "picture is ready", "pictures are ready"))
            }
            _ => None,
        }
    }
    fn revealing(&self) -> bool {
        self.state == ImageGenerationState::Done && self.reveal < REVEAL_MS
    }

    fn stage(&self, d: &mut Doc, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let radii = CornerRadii::all(t.radii.md);
        d.rect(r, t.radii.md, Some(t.palette.surface_sunken), None);
        if let Some(pic) = self.pictures.get(self.selected) {
            let (layers, emerging) = reveal(
                pic,
                if t.motion.reduced {
                    REVEAL_MS
                } else {
                    self.reveal
                },
            );
            let fit = cover(pic.full.width(), pic.full.height(), r);
            d.draw(move |c, ctx| {
                if emerging {
                    paint_tiles(c, r, 1., None, false, ctx.theme);
                }
                for (image, opacity) in &layers {
                    c.draw_shared_image(image, fit, r, radii, *opacity);
                }
            });
        } else if let Some(pic) = &self.preview {
            let image = Arc::clone(&pic.full);
            let fit = cover(image.width(), image.height(), r);
            d.draw(move |c, _| c.draw_shared_image(&image, fit, r, radii, 1.));
        } else {
            let filled = if t.motion.reduced {
                self.progress()
            } else {
                self.shown
            };
            let sweep = (!t.motion.reduced
                && matches!(self.state, ImageGenerationState::Drawing(_)))
            .then_some(self.sweep);
            let dim = !matches!(self.state, ImageGenerationState::Drawing(_));
            d.draw(move |c, ctx| paint_tiles(c, r, filled, sweep, dim, ctx.theme));
        }
        // A hairline keeps a picture as pale as the card from running into it.
        d.rect(
            r,
            t.radii.md,
            None,
            Some((t.border_width(), t.palette.border_subtle)),
        );
    }
}

fn nothing_came() -> ImageGenerationState {
    ImageGenerationState::Failed("No picture came back.".into())
}

/// The layers of a picture that is getting sharper: the rough version it comes from and the finer
/// one that fades in over it. The roughest fades in over the tiles, which `true` asks for.
fn reveal(pic: &Picture, ms: f32) -> (Vec<(Arc<ImageData>, f32)>, bool) {
    if ms >= REVEAL_MS {
        return (vec![(Arc::clone(&pic.full), 1.)], false);
    }
    let all: Vec<&Arc<ImageData>> = pic.rough.iter().chain([&pic.full]).collect();
    let at = (ms / REVEAL_MS).max(0.) * all.len() as f32;
    let i = (at as usize).min(all.len() - 1);
    let f = crate::theme::Motion::ease_enter(at - i as f32);
    let mut out = Vec::new();
    if i > 0 {
        out.push((Arc::clone(all[i - 1]), 1.));
    }
    if f > 0. {
        out.push((Arc::clone(all[i]), f));
    }
    (out, i == 0)
}

/// Averages a picture down so its longer edge has `edge` pixels.
pub(super) fn shrink(image: &ImageData, edge: u32) -> Option<Arc<ImageData>> {
    let (w, h) = (image.width(), image.height());
    let long = w.max(h);
    if long <= edge || w == 0 || h == 0 {
        return None;
    }
    let size = |v: u32| (u64::from(v) * u64::from(edge) / u64::from(long)).max(1) as u32;
    let (nw, nh) = (size(w), size(h));
    let src = image.rgba();
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    // Which pixels go into one, at most 8 x 8 of them, so a large picture is quick to shrink.
    let taken = |i: u32, n: u32, of: u32| {
        let from = (u64::from(i) * u64::from(of) / u64::from(n)) as usize;
        let to = (u64::from(i + 1) * u64::from(of) / u64::from(n)) as usize;
        let to = to.max(from + 1);
        (from..to).step_by(((to - from) / 8).max(1))
    };
    let columns: Vec<_> = (0..nw).map(|x| taken(x, nw, w)).collect();
    for y in 0..nh {
        for across in &columns {
            let mut sum = [0_u32; 4];
            let mut n = 0;
            for py in taken(y, nh, h) {
                let row = py * w as usize;
                for px in across.clone() {
                    let i = (row + px) * 4;
                    let Some(&[r, g, b, a]) = src.get(i..i + 4) else {
                        continue;
                    };
                    let a = u32::from(a);
                    sum[0] += u32::from(r) * a;
                    sum[1] += u32::from(g) * a;
                    sum[2] += u32::from(b) * a;
                    sum[3] += a;
                    n += 1;
                }
            }
            for k in 0..3 {
                out.push((sum[k] / sum[3].max(1)).min(255) as u8);
            }
            out.push((sum[3] / n.max(1)).min(255) as u8);
        }
    }
    ImageData::new(nw, nh, out).map(Arc::new)
}

/// Where a `w` by `h` picture goes so that it fills `r`.
fn cover(w: u32, h: u32, r: Rect) -> Rect {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    let k = (r.width / w).max(r.height / h);
    let (fw, fh) = (w * k, h * k);
    Rect::new(r.center().x - fw * 0.5, r.center().y - fh * 0.5, fw, fh)
}

/// A value between 0 and 1 that looks random and is always the same for the same tile.
fn grain(x: usize, y: usize) -> f32 {
    let mut n = (x as u32)
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add((y as u32).wrapping_mul(0x85EB_CA77));
    n ^= n >> 15;
    n = n.wrapping_mul(0x2C1B_3C6D);
    n ^= n >> 12;
    n = n.wrapping_mul(0x297A_2D39);
    n ^= n >> 15;
    n as f32 / u32::MAX as f32
}

/// A field of tiles. Each has its own moment in the progress to take on color and size, so the
/// field condenses the way a picture comes out of noise.
fn paint_tiles(c: &mut Canvas<'_>, r: Rect, filled: f32, sweep: Option<f32>, dim: bool, t: &Theme) {
    let p = &t.palette;
    let pitch = (r.width.max(r.height) / TILES as f32).max(t.spacing.s2);
    let (cols, rows) = (
        (r.width / pitch).ceil() as usize,
        (r.height / pitch).ceil() as usize,
    );
    let (ox, oy) = (
        r.center().x - cols as f32 * pitch * 0.5,
        r.center().y - rows as f32 * pitch * 0.5,
    );
    let inks = [data_color(t, 6), data_color(t, 0), data_color(t, 2)];
    c.push_clip(r);
    for y in 0..rows {
        for x in 0..cols {
            let g = grain(x, y);
            let along = (x as f32 / cols as f32 + y as f32 / rows as f32) * 0.5;
            // Later toward the edges: the middle of the picture settles first.
            let (dx, dy) = (
                (x as f32 + 0.5) / cols as f32 - 0.5,
                (y as f32 + 0.5) / rows as f32 - 0.5,
            );
            let far = (dx.hypot(dy) / 0.71).min(1.);
            let due = (g * 0.6 + far * 0.4) * 0.92;
            let on = unit((filled - due) / 0.08);
            let glow = sweep.map_or(0., |s| {
                let d = (along - (s * 1.6 - 0.3)).abs() / 0.18;
                if d < 1. {
                    0.5 * (1. + (d * std::f32::consts::PI).cos())
                } else {
                    0.
                }
            });
            let at = Point::new(ox + (x as f32 + 0.5) * pitch, oy + (y as f32 + 0.5) * pitch);
            let hue = along * 2.;
            let i = (hue as usize).min(1);
            let ink = inks[i].mix(inks[i + 1], unit(hue - i as f32));
            let size = pitch * (0.16 + 0.10 * g + 0.52 * on + 0.10 * glow);
            let rest = p.border_strong.with_alpha(0.35 + 0.3 * glow);
            let color = if dim {
                p.border_strong.with_alpha(0.35)
            } else {
                rest.mix(ink.with_alpha(0.45 + 0.4 * g + 0.15 * glow), on)
            };
            let tile = Rect::new(at.x - size * 0.5, at.y - size * 0.5, size, size);
            c.fill_rounded_rect(tile, CornerRadii::all(size * 0.28), color);
        }
    }
    c.pop_clip();
}

impl Model for ImageGeneration {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "ImageGeneration"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named("Generated picture")
            .described(self.progress_text())
    }
    fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 13.
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        use ImageGenerationState as State;
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;

        // The picture, centered and never taller than a window can show.
        let aspect = self.pictures.get(self.selected).map_or(self.aspect, |p| {
            (p.full.width() as f32 / p.full.height().max(1) as f32).clamp(1. / 3., 3.)
        });
        let max_h = s.s8 * 15.;
        let sw = iw.min(max_h * aspect);
        let sh = sw / aspect;
        let stage = Rect::new(x + (iw - sw) * 0.5, y, sw, sh);
        self.stage(&mut d, stage, ctx);
        let about = match &self.state {
            State::Done => format!("Generated picture: {}", self.prompt),
            _ => format!("Picture in progress: {}", self.prompt),
        };
        d.stop(Stop::new(STAGE, stage, about).passive(AccessRole::Image));
        if let Some(says) = self.news() {
            announce(&mut d, NEWS, stage, &says);
        }
        y += sh + s.s3;

        // Variants.
        let n = self.pictures.len();
        if n > 1 {
            let gap = target_gap(ctx).max(s.s2);
            let side = ((iw - gap * (n - 1) as f32) / n as f32).clamp(m.row, s.s8 * 2.);
            let (rects, size) = super::super::kit::flow(
                Point::new(x, y),
                iw,
                side,
                gap,
                std::iter::repeat_n(side, n),
            );
            let total: f32 = size.width;
            let shift = (iw - total).max(0.) * 0.5;
            for (i, r) in rects.into_iter().enumerate() {
                let r = Rect::new(r.x + shift, r.y, r.width, r.height);
                let on = i == self.selected;
                let image = Arc::clone(&self.pictures[i].full);
                let fit = cover(image.width(), image.height(), r);
                let hot = self.shell.nav.hover == Some(VARIANT + i as u64);
                d.draw(move |c, ctx| {
                    let t = ctx.theme;
                    let radii = CornerRadii::all(t.radii.sm);
                    let inset = if on { t.spacing.s1 } else { 0. };
                    let inner = r.inflate(-inset);
                    c.draw_shared_image(&image, fit, inner, radii.inner(inset), 1.);
                    let (line, ink) = if on {
                        (t.focus_width, t.palette.text)
                    } else {
                        (t.border_width(), t.palette.control_border(hot))
                    };
                    c.stroke_rounded_rect(r, radii, line, ink);
                });
                d.stop(
                    Stop::new(VARIANT + i as u64, r, format!("Picture {} of {n}", i + 1))
                        .semantics(Semantics::new(AccessRole::Radio).checked(on))
                        .arrow(),
                );
            }
            y += size.height + s.s3;
        }

        // Progress.
        if matches!(self.state, State::Waiting | State::Drawing(_)) {
            let text = self.progress_text();
            let line = font::line_height(m.copy);
            let word = if self.state == State::Waiting {
                "Waiting"
            } else {
                "Drawing"
            };
            let row = Rect::new(x, y, iw, line + s.s1 + s.s1);
            let tw = width_of(&text, m.label, FontWeight::Medium);
            d.text(
                Rect::new(x, y, (iw - tw - s.s2).max(1.), line),
                word,
                m.copy,
                p.text,
            );
            d.text(Rect::new(x + iw - tw, y, tw, line), &text, m.label, p.muted);
            let track = Rect::new(x, y + line + s.s1, iw, s.s1);
            let f = if t.motion.reduced {
                self.progress()
            } else {
                self.shown
            };
            let ink = p.accent;
            d.draw(move |c, ctx| bar(c, track, f, ink, ctx.theme));
            d.stop(
                Stop::new(PROGRESS, row, word)
                    .passive(AccessRole::ProgressBar)
                    .semantics(Semantics::new(AccessRole::ProgressBar).with_value(
                        AccessValue::Number {
                            now: f64::from(self.progress()),
                            min: 0.,
                            max: 1.,
                            step: 0.,
                            text: Some(text),
                        },
                    )),
            );
            y += row.height + s.s3;
        }
        if let State::Stopped | State::Failed(_) = &self.state {
            let (icon, ink, text) = match &self.state {
                State::Failed(why) => (IconName::AlertCircle, p.danger, why.as_str()),
                _ => (IconName::Stop, p.muted, "Stopped before it was finished."),
            };
            d.icon(Rect::new(x, y + s.s0_5, m.icon, m.icon), icon, ink);
            let tx = x + m.icon + s.s2;
            let h = d.para(tx, y, (x + iw - tx).max(1.), text, m.copy, p.text);
            announce(&mut d, NEWS, Rect::new(x, y, iw, h), text);
            y += h + s.s3;
        }

        // What was asked for.
        let h = self.prompt_text(&mut d, x, y, iw, &m, ctx);
        y += h;
        if !self.details.is_empty() {
            let line = Rect::new(x, y + s.s1, iw, font::line_height(m.label));
            d.text(line, &self.details, m.label, p.muted);
            y = line.bottom();
        }
        y += s.s3;

        let actions: &[(u64, &str, ButtonVariant)] = match self.state {
            State::Waiting | State::Drawing(_) => &[(STOP, "Stop", ButtonVariant::Secondary)],
            State::Done => &[
                (USE, "Use this picture", ButtonVariant::Primary),
                (MORE, "More like this", ButtonVariant::Secondary),
                (RETRY, "Try again", ButtonVariant::Ghost),
            ],
            _ => &[(RETRY, "Try again", ButtonVariant::Secondary)],
        };
        let labels: Vec<&str> = actions.iter().map(|a| a.1).collect();
        let (rects, used) = button_row(x, y, iw, &labels, &m, ctx);
        for (r, (key, label, look)) in rects.into_iter().zip(actions) {
            d.stop(Stop::new(*key, r, *label).chrome(Chrome::Button(*look)));
        }
        y += used + m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, modifiers, .. } = e else {
            return None;
        };
        let at = self.shell.nav.focus_key(ctx, self.shell.id)?;
        if modifiers.alt || modifiers.ctrl || modifiers.meta || at < VARIANT {
            return None;
        }
        let i = (at - VARIANT) as usize;
        let last = self.pictures.len().saturating_sub(1);
        let to = match key {
            Key::ArrowRight | Key::ArrowDown => (i + 1).min(last),
            Key::ArrowLeft | Key::ArrowUp => i.saturating_sub(1),
            Key::Home => 0,
            Key::End => last,
            _ => return None,
        };
        self.select(to);
        self.shell.nav.focus_on(VARIANT + to as u64);
        Some(EventResponse::HANDLED_REPAINT)
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        let i = self.selected;
        match key {
            STOP => self.events.push_back(ImageGenerationEvent::Stop),
            RETRY => self.events.push_back(ImageGenerationEvent::Retry),
            USE => self.events.push_back(ImageGenerationEvent::Use(i)),
            MORE => self.events.push_back(ImageGenerationEvent::MoreLike(i)),
            VARIANT.. => self.select((key - VARIANT) as usize),
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        if !self.animating(ctx) || !dt_ms.is_finite() || dt_ms <= 0. {
            return EventResponse::IGNORED;
        }
        if self.revealing() {
            self.reveal = (self.reveal + dt_ms).min(REVEAL_MS);
        } else {
            self.sweep = (self.sweep + dt_ms / SWEEP_MS).fract();
            // Halfway to the reported value every normal step, without overshoot.
            let to = self.progress();
            let step = 1. - 0.5_f32.powf(dt_ms / ctx.theme.motion.normal_ms.max(1.));
            self.shown += (to - self.shown) * step;
            if (to - self.shown).abs() < 0.001 {
                self.shown = to;
            }
        }
        EventResponse {
            needs_repaint: true,
            ..EventResponse::IGNORED
        }
    }
    fn animating(&self, ctx: &UiContext<'_>) -> bool {
        !ctx.theme.motion.reduced
            && (matches!(self.state, ImageGenerationState::Drawing(_)) || self.revealing())
    }
}
model_widget!(ImageGeneration);

impl ImageGeneration {
    fn prompt_text(
        &self,
        d: &mut Doc,
        x: f32,
        y: f32,
        w: f32,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let lines = super::marked::line_count(&self.prompt, m.copy, w);
        let most = 4;
        let ink = ctx.theme.palette.text;
        let h = super::marked::marked(d, (x, y, w), &self.prompt, m.copy, ink, Vec::new(), most);
        d.stop(
            Stop::new(
                PROMPT,
                Rect::new(x, y, w, h.max(1.)),
                format!("Prompt: {}", self.prompt),
            )
            .passive(AccessRole::StaticText),
        );
        if lines > most {
            let line = Rect::new(x, y + h, w, font::line_height(m.label));
            let note = format!("and {} more lines", lines - most);
            d.text(line, &note, m.label, ctx.theme.palette.muted);
            return h + line.height;
        }
        h
    }
}
