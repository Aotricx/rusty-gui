//! Layered frames on hosts that composite on the CPU.
//!
//! A window that separates its backdrop from the foreground (see [`crate::Canvas::begin_backdrop`])
//! lets a host redraw an animated backdrop without repainting the widgets over it.
//! [`CpuBackdrop`] is the [`BackdropSink`] of a host without a GPU compositor: it records the
//! backdrop calls of a layered frame, draws them into a pixmap when they change, and
//! [`composite_bgra`] lays the foreground over that pixmap for just the pixels a frame touches.

use std::sync::Arc;

use crate::color::Color;
use crate::geometry::{CornerRadii, Rect};
use crate::paint::{BackdropSink, Pixmap};
use crate::scene::ImageData;

/// Pictures kept between frames, so an unchanged backdrop picture is not copied again.
const KEPT_PICTURES: usize = 3;

/// One recorded backdrop call.
enum Op {
    #[cfg(any(target_os = "linux", windows))]
    Scene,
    Fill(Rect, CornerRadii, Color),
    Image {
        data: Arc<ImageData>,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    },
}

/// Records the backdrop of layered frames and draws it on the CPU.
///
/// The desktop host may supply a single GL-rendered layer before the usual fills and images.
#[derive(Default)]
pub struct CpuBackdrop {
    ops: Vec<Op>,
    #[cfg(any(target_os = "linux", windows))]
    scene: (Option<u64>, Vec<u8>),
    pictures: Vec<(u64, Arc<ImageData>)>,
}

impl CpuBackdrop {
    /// An empty backdrop.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Draws the recorded backdrop over an opaque black window into `target`, which must be the
    /// window's size and scale.
    pub fn render(&self, target: &mut Pixmap) {
        #[cfg(not(any(target_os = "linux", windows)))]
        let ops = self.ops.as_slice();
        #[cfg(any(target_os = "linux", windows))]
        let mut ops = self.ops.as_slice();
        #[cfg(any(target_os = "linux", windows))]
        if let [Op::Scene, rest @ ..] = ops {
            let data = &self.scene.1;
            if data.len() == target.data.len() {
                target.data.copy_from_slice(data);
                ops = rest;
            }
        }
        let mut canvas = target.canvas();
        if ops.len() == self.ops.len() {
            canvas.clear(Color::BLACK);
        }
        for op in ops {
            match op {
                #[cfg(any(target_os = "linux", windows))]
                Op::Scene => {}
                Op::Fill(rect, radii, color) => canvas.fill_rounded_rect(*rect, *radii, *color),
                Op::Image {
                    data,
                    mapping,
                    rect,
                    radii,
                    opacity,
                } => canvas.draw_image(data, *mapping, *rect, *radii, *opacity),
            }
        }
    }
}

impl BackdropSink for CpuBackdrop {
    #[cfg(any(target_os = "linux", windows))]
    fn gl_scene(&mut self, scene: &super::GlScene<'_>) -> bool {
        let (key, buf) = &mut self.scene;
        let id = scene.key().finish();
        if *key != Some(id) {
            *key = None;
            if !crate::platform::gl_scene::render(scene, buf) {
                return false;
            }
            *key = Some(id);
        }
        // This opaque, window-sized image replaces any base colour.
        self.ops.clear();
        self.ops.push(Op::Scene);
        true
    }

    fn begin(&mut self) {
        self.ops.clear();
    }

    fn fill(&mut self, rect: Rect, radii: CornerRadii, color: Color) {
        self.ops.push(Op::Fill(rect, radii, color));
    }

    fn image(
        &mut self,
        data: &ImageData,
        mapping: Rect,
        rect: Rect,
        radii: CornerRadii,
        opacity: f32,
    ) {
        let id = data.texture_id().0;
        let shared = match self.pictures.iter().find(|(k, _)| *k == id) {
            Some((_, kept)) => kept.clone(),
            None => {
                if self.pictures.len() >= KEPT_PICTURES {
                    self.pictures.remove(0);
                }
                let copy = Arc::new(data.clone());
                self.pictures.push((id, copy.clone()));
                copy
            }
        };
        self.ops.push(Op::Image {
            data: shared,
            mapping,
            rect,
            radii,
            opacity,
        });
    }
}

/// Writes the foreground `fg` (straight alpha) composited over the opaque `backdrop` into `out`
/// as opaque BGRA, for each physical pixel rectangle `(x, y, width, height)` of `rects`.
///
/// Both pixmaps and `out` are the same size; rectangles are clipped to it.
pub fn composite_bgra(
    backdrop: &Pixmap,
    fg: &Pixmap,
    rects: &[(u32, u32, u32, u32)],
    out: &mut [u8],
) {
    let (w, h) = (fg.width as usize, fg.height as usize);
    if (backdrop.width, backdrop.height) != (fg.width, fg.height) || out.len() != w * h * 4 {
        return;
    }
    for &(rx, ry, rw, rh) in rects {
        let x0 = (rx as usize).min(w);
        let x1 = (rx as usize).saturating_add(rw as usize).min(w);
        for y in (ry as usize).min(h)..(ry as usize).saturating_add(rh as usize).min(h) {
            let row = y * w * 4;
            let span = row + x0 * 4..row + x1 * 4;
            let (Some(src), Some(bd), Some(dst)) = (
                fg.data.get(span.clone()),
                backdrop.data.get(span.clone()),
                out.get_mut(span),
            ) else {
                continue;
            };
            for ((s, b), d) in src
                .chunks_exact(4)
                .zip(bd.chunks_exact(4))
                .zip(dst.chunks_exact_mut(4))
            {
                let a = u32::from(s[3]);
                let blend = |f: u8, back: u8| -> u8 {
                    ((u32::from(f) * a + u32::from(back) * (255 - a) + 127) / 255) as u8
                };
                d.copy_from_slice(&match a {
                    255 => [s[2], s[1], s[0], 255],
                    0 => [b[2], b[1], b[0], 255],
                    _ => [blend(s[2], b[2]), blend(s[1], b[1]), blend(s[0], b[0]), 255],
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::{Canvas, FrameDamage, FramePainter};

    fn picture(shade: u8) -> ImageData {
        ImageData::from_solid(16, 10, Color::rgb(shade, 60, 90))
    }

    fn window(c: &mut Canvas<'_>, img: &ImageData, hover: bool) {
        let all = Rect::new(0.0, 0.0, 240.0, 120.0);
        c.begin_backdrop();
        c.fill_rect(all, Color::rgb(10, 10, 14));
        c.draw_image(img, all, all, CornerRadii::ZERO, 1.0);
        c.fill_rect(all, Color::rgba(10, 10, 14, 170));
        c.begin_foreground();
        c.fill_rounded_rect(
            Rect::new(20.0, 20.0, 90.0, 30.0),
            CornerRadii::all(6.0),
            if hover {
                Color::rgba(200, 40, 40, 200)
            } else {
                Color::rgba(40, 40, 200, 120)
            },
        );
        c.draw_text(
            "layers",
            crate::Point::new(26.0, 60.0),
            14.0,
            crate::FontWeight::Regular,
            Color::WHITE,
        );
    }

    /// What a plain full repaint would show, as opaque BGRA.
    fn reference(img: &ImageData, hover: bool) -> Vec<u8> {
        let mut p = Pixmap::new(240, 120, 1.0);
        {
            let mut c = p.canvas();
            window(&mut c, img, hover);
        }
        p.data
            .chunks_exact(4)
            .flat_map(|px| [px[2], px[1], px[0], px[3]])
            .collect()
    }

    fn close(a: &[u8], b: &[u8]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 2)
    }

    #[test]
    fn a_layered_frame_composites_to_a_full_repaint_and_a_hover_touches_a_few_pixels()
    -> Result<(), &'static str> {
        let mut painter = FramePainter::new();
        let mut sink = CpuBackdrop::new();
        let mut fg = Pixmap::new(240, 120, 1.0);
        let mut backdrop = Pixmap::new(240, 120, 1.0);
        let mut out = vec![0u8; 240 * 120 * 4];
        let (a, b) = (picture(40), picture(200));

        let first = painter
            .paint_layered(&mut fg, &mut sink, |c| window(c, &a, false))
            .ok_or("expected layered frame")?;
        assert!(first.backdrop_changed);
        sink.render(&mut backdrop);
        composite_bgra(
            &backdrop,
            &fg,
            &first.damage.pixel_rects(240, 120, 1.0),
            &mut out,
        );
        assert!(close(&out, &reference(&a, false)), "first frame");

        // A new backdrop picture: no widget repaints, every pixel is composited again.
        let moved = painter
            .paint_layered(&mut fg, &mut sink, |c| window(c, &b, false))
            .ok_or("expected layered frame")?;
        assert!(moved.backdrop_changed);
        assert_eq!(moved.damage, FrameDamage::None);
        sink.render(&mut backdrop);
        composite_bgra(&backdrop, &fg, &[(0, 0, 240, 120)], &mut out);
        assert!(close(&out, &reference(&b, false)), "new backdrop");

        // A hover: only the damaged rectangles are composited, and that is enough.
        let hover = painter
            .paint_layered(&mut fg, &mut sink, |c| window(c, &b, true))
            .ok_or("expected layered frame")?;
        assert!(!hover.backdrop_changed);
        let rects = hover.damage.pixel_rects(240, 120, 1.0);
        let touched: u32 = rects.iter().map(|r| r.2 * r.3).sum();
        assert!(touched > 0 && touched < 240 * 120 / 2, "{touched}");
        composite_bgra(&backdrop, &fg, &rects, &mut out);
        assert!(close(&out, &reference(&b, true)), "hover frame");
        Ok(())
    }

    #[test]
    fn an_unchanged_picture_is_kept_not_copied_again() {
        let mut sink = CpuBackdrop::new();
        let img = picture(77);
        let all = Rect::new(0.0, 0.0, 10.0, 10.0);
        sink.begin();
        sink.image(&img, all, all, CornerRadii::ZERO, 1.0);
        let first = match &sink.ops[0] {
            Op::Image { data, .. } => data.clone(),
            _ => panic!("expected an image"),
        };
        sink.begin();
        sink.image(&img, all, all, CornerRadii::ZERO, 1.0);
        let again = match &sink.ops[0] {
            Op::Image { data, .. } => data.clone(),
            _ => panic!("expected an image"),
        };
        assert!(Arc::ptr_eq(&first, &again));
    }

    #[test]
    fn compositing_ignores_mismatched_buffers_and_clips_rectangles() {
        let backdrop = Pixmap::new(8, 4, 1.0);
        let fg = Pixmap::new(8, 4, 1.0);
        let mut small = vec![7u8; 16];
        composite_bgra(&backdrop, &fg, &[(0, 0, 8, 4)], &mut small);
        assert!(small.iter().all(|b| *b == 7), "wrong size: untouched");
        let mut out = vec![7u8; 8 * 4 * 4];
        composite_bgra(
            &backdrop,
            &fg,
            &[(6, 3, 100, 100), (50, 50, 4, 4)],
            &mut out,
        );
        assert_eq!(&out[(3 * 8 + 6) * 4..][..4], [0, 0, 0, 255]);
        assert_eq!(out[0], 7, "outside every rectangle");
    }
}

#[cfg(all(test, any(target_os = "linux", windows)))]
#[test]
#[ignore = "needs an offscreen OpenGL device"]
fn gl_scene_moves_under_six_panes_without_repainting_widgets() -> Result<(), &'static str> {
    use crate::paint::{FrameDamage, FramePainter};
    crate::platform::gl_scene::allow_test_renderer();
    let mut sink = CpuBackdrop::new();
    let panes: Vec<_> = (0..6)
        .map(|i| {
            (
                Rect::new(i as f32 * 40. + 2., 5., 36., 110.),
                CornerRadii::all(5.),
            )
        })
        .collect();
    let mut painter = FramePainter::new();
    let mut fg = Pixmap::new(240, 120, 2.);
    let mut out = fg.clone();
    let bounds = Rect::new(0., 0., 240., 120.);
    let source = "uniform vec2 extent; uniform float moment; out vec4 c;
    void main(){c=vec4(step(2.,mod(gl_FragCoord.x,4.)),gl_FragCoord.y/extent.y,moment,1.);}";
    for time in [0.25, 0.75] {
        let frame = painter
            .paint_layered(&mut fg, &mut sink, |canvas| {
                canvas.begin_backdrop();
                assert!(canvas.backdrop_gl_scene(
                    source,
                    bounds,
                    time,
                    false,
                    (&[], None),
                    (50, &panes)
                ));
                canvas.begin_foreground();
                canvas.fill_rect(Rect::new(5., 5., 10., 10.), Color::BLACK);
            })
            .ok_or("missing layered frame")?;
        assert!(frame.backdrop_changed);
        if time > 0.5 {
            assert_eq!(frame.damage, FrameDamage::None);
        }
        sink.render(&mut out);
        assert_eq!(out.data[0], 0);
        assert!(out.data[1] > 250);
        assert!((out.data[2] as f32 - time * 255.).abs() < 2.);
        for i in 0..6 {
            let at = 4 * (480 * 120 + i * 80 + 40);
            assert!((50..210).contains(&out.data[at]));
            assert!((out.data[at + 2] as f32 - time * 255.).abs() < 10.);
        }
    }
    Ok(())
}
