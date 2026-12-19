//! A window backdrop drawn by a GPU shader: the canvas offers it to the host's sink and tells the
//! window whether the host took it, so the window paints its CPU fallback only when it did not.

use rusty_gui::paint::{BackdropSink, FrameDamage, FramePainter, GpuScene};
use rusty_gui::prelude::*;
use rusty_gui::scene::ImageData;

const SCENE: GpuScene = GpuScene {
    id: "test-scene",
    msl: "float3 scene_pixel(float2 frag, float2 size, float time) { return float3(frag / size, time); }",
};

#[derive(Default)]
struct Sink {
    takes_scenes: bool,
    scenes: Vec<(String, Rect, f32)>,
    images: usize,
}

impl BackdropSink for Sink {
    fn begin(&mut self) {
        self.scenes.clear();
        self.images = 0;
    }
    fn fill(&mut self, _: Rect, _: CornerRadii, _: Color) {}
    fn image(&mut self, _: &ImageData, _: Rect, _: Rect, _: CornerRadii, _: f32) {
        self.images += 1;
    }
    fn scene(&mut self, scene: &GpuScene, rect: Rect, time: f32) -> bool {
        if self.takes_scenes {
            self.scenes.push((scene.id.to_string(), rect, time));
        }
        self.takes_scenes
    }
}

#[allow(clippy::expect_used)] // Malformed test fixtures should fail immediately.
fn picture() -> ImageData {
    ImageData::new(2, 2, vec![30; 16]).expect("image")
}

/// A window: the backdrop (the scene, else a picture), then a hover-sensitive foreground.
fn window(c: &mut Canvas<'_>, time: f32, hover: bool, took: &mut Vec<bool>) {
    let all = Rect::new(0.0, 0.0, 200.0, 100.0);
    c.begin_backdrop();
    let gpu = c.backdrop_scene(&SCENE, all, time);
    took.push(gpu);
    if !gpu {
        c.draw_image(&picture(), all, all, CornerRadii::ZERO, 1.0);
    }
    c.begin_foreground();
    c.fill_rounded_rect(
        Rect::new(10.0, 10.0, 60.0, 20.0),
        CornerRadii::all(4.0),
        if hover {
            Color::rgb(200, 40, 40)
        } else {
            Color::rgb(40, 40, 200)
        },
    );
}

#[test]
fn a_plain_canvas_does_not_take_a_scene() {
    let mut p = Pixmap::new(200, 100, 1.0);
    let mut c = p.canvas();
    assert!(!c.backdrop_scene(&SCENE, Rect::new(0.0, 0.0, 200.0, 100.0), 1.0));
}

#[test]
fn a_sink_that_takes_the_scene_makes_the_window_skip_its_fallback() {
    let mut painter = FramePainter::new();
    let mut sink = Sink {
        takes_scenes: true,
        ..Sink::default()
    };
    let mut fg = Pixmap::new(200, 100, 1.0);
    let mut took = Vec::new();
    let frame = painter
        .paint_layered(&mut fg, &mut sink, |c| window(c, 1.0, false, &mut took))
        .expect("layered");
    assert!(frame.backdrop_changed);
    // Every pass of the frame (tracking and each repaint) saw the same answer.
    assert!(took.iter().all(|t| *t), "{took:?}");
    assert_eq!(sink.images, 0, "no CPU picture when the GPU draws");
    assert_eq!(sink.scenes.len(), 1);
    assert_eq!(sink.scenes[0].0, "test-scene");
    assert_eq!(sink.scenes[0].2, 1.0);
}

#[test]
fn a_new_scene_time_changes_only_the_backdrop() {
    let mut painter = FramePainter::new();
    let mut sink = Sink {
        takes_scenes: true,
        ..Sink::default()
    };
    let mut fg = Pixmap::new(200, 100, 1.0);
    let mut took = Vec::new();
    painter.paint_layered(&mut fg, &mut sink, |c| window(c, 1.0, false, &mut took));
    let same = painter
        .paint_layered(&mut fg, &mut sink, |c| window(c, 1.0, false, &mut took))
        .expect("layered");
    assert!(!same.backdrop_changed, "the same time is the same backdrop");
    assert_eq!(same.damage, FrameDamage::None);
    let later = painter
        .paint_layered(&mut fg, &mut sink, |c| window(c, 1.1, false, &mut took))
        .expect("layered");
    assert!(later.backdrop_changed);
    assert_eq!(
        later.damage,
        FrameDamage::None,
        "a moving scene repaints no widgets"
    );
    let hover = painter
        .paint_layered(&mut fg, &mut sink, |c| window(c, 1.1, true, &mut took))
        .expect("layered");
    assert!(!hover.backdrop_changed);
    assert!(matches!(hover.damage, FrameDamage::Regions(_)));
}

#[test]
fn a_sink_that_declines_gets_the_fallback_picture() {
    let mut painter = FramePainter::new();
    let mut sink = Sink::default();
    let mut fg = Pixmap::new(200, 100, 1.0);
    let mut took = Vec::new();
    let frame = painter
        .paint_layered(&mut fg, &mut sink, |c| window(c, 1.0, false, &mut took))
        .expect("layered");
    assert!(frame.backdrop_changed);
    assert!(took.iter().all(|t| !*t), "{took:?}");
    assert_eq!(sink.images, 1, "the CPU picture went to the sink");
}

#[test]
fn a_scene_renders_on_the_gpu_where_there_is_one() {
    let Some(rgba) = SCENE.render_rgba(8, 4, 0.5) else {
        // No GPU scene host on this platform, or no device on this machine.
        return;
    };
    assert_eq!(rgba.len(), 8 * 4 * 4);
    // Row 0 is the top: GLSL-style y runs up, so the top-left pixel has the largest green.
    assert_eq!(rgba[..4], [16, 223, 128, 255]);
    let bottom_right = &rgba[(3 * 8 + 7) * 4..][..4];
    assert_eq!(bottom_right, [239, 32, 128, 255]);
}
