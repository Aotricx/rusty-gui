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
    fn textured_scene(
        &mut self,
        scene: &GpuScene,
        rect: Rect,
        time: f32,
        images: &[&ImageData],
    ) -> bool {
        assert_eq!(images.len(), 2);
        self.scene(scene, rect, time)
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

const WASH: GpuScene = GpuScene {
    id: "wash",
    msl: "float3 scene_pixel(float2 frag, float2 size, float time, texture2d<float> paint, texture2d<float> mask) {
        constexpr sampler s(coord::normalized, filter::nearest);
        return paint.sample(s,frag/size).rgb * mask.sample(s,frag/size).g;
    }",
};

#[test]
fn paint_and_mask_reach_metal_in_order() {
    if SCENE.render_rgba(1, 1, 0.).is_none() {
        return;
    }
    let paint = ImageData::new(1, 1, vec![120, 60, 20, 255]).expect("paint");
    let mask = ImageData::new(1, 1, vec![0, 128, 0, 255]).expect("mask");
    let pixel = WASH
        .render_textured_rgba(1, 1, 0., &[&paint, &mask])
        .expect("shader");
    assert_eq!(pixel, [60, 30, 10, 255]);
}

#[test]
fn a_changed_texture_repaints_just_the_scene_and_other_hosts_keep_the_fallback() {
    let mut painter = FramePainter::new();
    let mut sink = Sink {
        takes_scenes: true,
        ..Sink::default()
    };
    let mut fg = Pixmap::new(200, 100, 1.);
    let all = Rect::new(0., 0., 200., 100.);
    let a = picture();
    let b = ImageData::new(1, 1, vec![255; 4]).expect("mask");
    let mut draw = |images: &[&ImageData], taken: bool| {
        painter
            .paint_layered(&mut fg, &mut sink, |c| {
                c.begin_backdrop();
                assert_eq!(c.backdrop_textured_scene(&WASH, all, 0., images), taken);
                c.begin_foreground();
            })
            .expect("layered")
    };
    assert!(draw(&[&a, &b], true).backdrop_changed);
    assert!(!draw(&[&a, &b], true).backdrop_changed);
    let changed = draw(&[&b, &a], true);
    assert!(changed.backdrop_changed);
    assert_eq!(changed.damage, FrameDamage::None);
    draw(&[&a, &a, &a], false);
    let large = ImageData::new(8193, 1, vec![255; 8193 * 4]).expect("wide");
    draw(&[&large], false);
    let mut c = fg.canvas();
    c.begin_backdrop();
    if !c.backdrop_textured_scene(&WASH, all, 0., &[&a, &b]) {
        c.fill_rect(all, Color::rgb(120, 60, 20));
    }
    c.begin_foreground();
    assert_eq!(
        c.read_pixel(Point::new(1., 1.)),
        Some(Color::rgb(120, 60, 20))
    );
}

#[test]
fn the_portable_recording_contains_the_painted_picture() {
    let mut scene = rusty_gui::scene::SceneBuilder::new();
    let mut canvas = Canvas::record(&mut scene, 200., 100.);
    let r = Rect::new(0., 0., 200., 100.);
    canvas.begin_backdrop();
    let input = picture();
    if !canvas.backdrop_textured_scene(&WASH, r, 1., &[&input, &input]) {
        canvas.draw_image(&input, r, r, CornerRadii::ZERO, 1.);
    }
    canvas.begin_foreground();
    assert_eq!(canvas.recorded_commands(), Some(1));
}
