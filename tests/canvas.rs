//! Retained drawing and legacy host integration.
use rusty_gui::{
    Color, Event, Key, MouseButton, Point, Rect, Size, Theme, Widget, graphics::*,
    platform::headless::HeadlessHost, scene::SceneBuilder,
};
use std::sync::Arc;

#[test]
fn cache_reuses_and_invalidates_all_inputs() {
    let cache = GeometryCache::new();
    let size = Size::new(32., 24.);
    let mut key = CacheKey::new(size, 10, 0, 0);
    let mut prev = cache.draw(key, |_| {});
    for _ in 0..20 {
        assert!(Arc::ptr_eq(
            &prev,
            &cache.draw(key, |_| panic!("rebuilt on hit"))
        ));
    }
    for i in 0..4 {
        match i {
            0 => key.size.width += 1.,
            1 => key.scale_factor_tenths = 20,
            2 => key.theme_revision += 1,
            _ => key.content_revision += 1,
        }
        let next = cache.draw(key, |_| {});
        assert!(!Arc::ptr_eq(&next, &prev));
        prev = next;
    }
    assert_eq!(prev.image().width(), 66);
    cache.clear();
    assert!(!Arc::ptr_eq(&prev, &cache.draw(key, |_| {})));
    assert_eq!((cache.hits(), cache.misses()), (20, 6));
}

#[test]
fn clips_follow_transforms_and_restore_on_exit() {
    let mut frame = Frame::new(Size::new(32., 32.), 2.);
    let path = PathBuilder::new()
        .rect(Rect::new(-30., -30., 60., 60.))
        .build();
    frame.with_transform(
        Transform2D::rotate(std::f32::consts::FRAC_PI_4).then(Transform2D::translate(12., 4.)),
        |f| {
            f.with_clip(Rect::new(0., 0., 10., 10.), |f| {
                f.fill(&path, Fill::new(Color::WHITE))
            });
        },
    );
    frame.with_clip(Rect::new(1., 1., 1., 1.), |f| {
        f.fill(&path, Fill::new(Color::BLACK))
    });
    let g = frame.into_geometry();
    let mut pix = rusty_gui::Pixmap::new(32, 32, 2.);
    g.paint(&mut pix.canvas(), Point::ZERO);
    assert_eq!(pix.pixel(24, 18), Color::WHITE);
    assert_eq!(pix.pixel(12, 10).a, 0);
    assert_eq!(pix.pixel(2, 2), Color::BLACK);
    assert_eq!(pix.data, g.image().rgba());
    let mut scene = SceneBuilder::new();
    scene.image(g.as_image(Point::ZERO));
    assert_eq!(scene.finish().commands.len(), 1);
}

struct Pen;
impl CanvasProgram<usize> for Pen {
    type State = Vec<Point>;
    fn update(
        &self,
        state: &mut Self::State,
        e: &Event,
        _: Rect,
        ctx: &mut CanvasEventContext<'_, usize>,
    ) -> EventStatus {
        match e {
            Event::PointerDown { pos, .. } => state.push(*pos),
            Event::PointerMove(pos) if ctx.is_captured() => state.push(*pos),
            Event::PointerUp { .. } => ctx.publish(state.len()),
            Event::KeyDown {
                key: Key::Escape, ..
            } => state.clear(),
            _ => return EventStatus::Ignored,
        }
        EventStatus::Captured
    }
    fn draw(&self, state: &Self::State, f: &mut Frame, t: &Theme, _: Rect) {
        if let Some(p) = state.first() {
            let mut b = PathBuilder::new();
            b.move_to(*p);
            for q in &state[1..] {
                b.line_to(*q);
            }
            f.stroke(&b.build(), Stroke::new(t.focus_width, t.palette.text));
        }
    }
}

#[test]
fn captured_drag_crosses_bounds_keyboard_clears_and_probes_pass() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h =
                HeadlessHost::new(VectorCanvas::new(Pen), theme.clone(), 180, 120, 2., compact);
            assert!(h.audit().is_empty());
            let start = h.layout().bounds;
            let pos = Point::new(start.x + 5., start.y + 10.);
            let end = Point::new(190., pos.y);
            assert!(
                !h.dispatch(&Event::PointerDown {
                    pos: end,
                    button: MouseButton::Left,
                    modifiers: Default::default()
                })
                .handled
            );
            assert!(
                h.dispatch(&Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Default::default()
                })
                .needs_repaint
            );
            assert_eq!(h.focused, Some(h.widget.id()));
            assert!(h.dispatch(&Event::PointerMove(end)).handled);
            h.dispatch(&Event::PointerUp {
                pos: end,
                button: MouseButton::Left,
                modifiers: Default::default(),
            });
            assert_eq!(h.widget.take_messages(), vec![2]);
            assert!(!h.dispatch(&Event::PointerMove(pos)).handled);
            assert_eq!(
                h.render().pixel(120, (2. * pos.y) as u32),
                theme.palette.text
            );
            assert_eq!(h.render().pixel(350, (2. * pos.y) as u32), theme.palette.bg);
            assert_eq!(h.widget.cache().hits(), 1);
            h.dispatch(&Event::KeyDown {
                keypad: false,
                key: Key::Escape,
                modifiers: Default::default(),
            });
            assert_eq!(h.render().pixel(120, (2. * pos.y) as u32), theme.palette.bg);
            assert!(h.audit().is_empty());
        }
    }
}

#[test]
fn nested_mirrored_clip_and_rerasterization_preserve_area() {
    use rusty_gui::scene::ImageData;
    let mut f = Frame::new(Size::new(12., 12.), 1.);
    f.with_clip(Rect::new(2.5, 1., 8., 9.), |f| {
        f.with_transform(
            Transform2D::scale(-1., 1.).then(Transform2D::translate(12., 0.)),
            |f| {
                f.with_clip(Rect::new(6., 0., 6., 12.), |f| {
                    f.image(ImageInstance {
                        bounds: Rect::new(0., 0., 12., 12.),
                        data: Arc::new(ImageData::from_solid(1, 1, Color::WHITE)),
                    });
                });
            },
        );
    });
    let g = f.into_geometry();
    let a = g.image();
    assert!(Arc::ptr_eq(&a, &g.rasterize(1.)));
    let alpha = |i: &ImageData, x: usize, y: usize| i.rgba()[(y * i.width() as usize + x) * 4 + 3];
    assert_eq!(alpha(&a, 2, 4), 128);
    assert_eq!(alpha(&a, 6, 4), 0);
    let b = g.rasterize(2.);
    assert_eq!(alpha(&b, 4, 8), 0);
    assert_eq!(alpha(&b, 5, 8), 255);
    assert_eq!(alpha(&b, 11, 8), 255);
    assert_eq!(alpha(&b, 12, 8), 0);
}

#[test]
fn host_repaints_at_exact_fractional_scale_and_on_theme_change() {
    let mut h = HeadlessHost::new(
        VectorCanvas::new(Pen),
        Theme::default_dark(),
        180,
        120,
        1.25,
        false,
    );
    h.widget
        .state_mut()
        .extend([Point::new(0., 8.), Point::new(120., 8.)]);
    assert_eq!(h.render().pixel(80, 40), h.theme.palette.text);
    h.theme = Theme::default_light();
    assert_eq!(h.render().pixel(80, 40), h.theme.palette.text);
    h.scale_factor = 1.28;
    h.render();
    h.width += 10;
    h.render();
    assert_eq!(h.widget.cache().misses(), 4);
}

#[test]
fn empty_images_and_oversized_frames_are_no_ops() {
    use rusty_gui::scene::ImageData;
    let mut frame = Frame::new(Size::new(4., 4.), 1.);
    for (w, h) in [(0, 1), (1, 0), (0, 0)] {
        let data = Arc::new(ImageData::new(w, h, vec![]).unwrap());
        frame.image(ImageInstance {
            bounds: Rect::new(0., 0., 4., 4.),
            data,
        });
    }
    frame.image(ImageInstance {
        bounds: Rect::ZERO,
        data: Arc::new(ImageData::from_solid(1, 1, Color::WHITE)),
    });
    assert_eq!(frame.into_geometry().image().rgba(), [0; 64]);
    assert!(
        Frame::new(Size::new(32769., 1.), 1.)
            .into_geometry()
            .image()
            .is_empty()
    );
}

#[test]
fn huge_text_rasterizes_only_what_shows() {
    let run = |text: String, size: f32| {
        CanvasText::new(
            text,
            Point::new(10., 10.),
            size,
            rusty_gui::FontWeight::Regular,
            Color::WHITE,
        )
    };
    let mut frame = Frame::new(Size::new(800., 600.), 2.);
    frame.with_clip(Rect::new(0., 0., 800., 600.), |f| {
        f.text(run("H".into(), 1e6));
        f.text(run("m".repeat(1 << 16), 16.));
        f.text(run("never".into(), f32::NAN));
    });
    frame.rotate(0.3);
    frame.text(run("m".repeat(1 << 16), 1e6));
    let image = frame.into_geometry().image();
    assert!(image.rgba().chunks_exact(4).any(|p| p[3] != 0));
}

#[test]
fn text_magnified_eight_times_is_rasterized_at_its_final_size() {
    if !rusty_gui::font::has_system_truetype() {
        return;
    }
    let size = Size::new(200., 100.);
    let draw = |zoom: f32| {
        let mut frame = Frame::new(size, 2.);
        frame.with_transform(Transform2D::scale(zoom, zoom), |f| {
            f.text(CanvasText::new(
                "Ho",
                Point::new(80. / zoom, 16. / zoom),
                32. / zoom,
                rusty_gui::FontWeight::Regular,
                Color::WHITE,
            ));
        });
        frame.into_geometry().image()
    };
    let (direct, zoomed) = (draw(1.), draw(8.));
    let inked = direct.rgba().chunks_exact(4).filter(|p| p[3] > 0).count();
    let differing = direct
        .rgba()
        .chunks_exact(4)
        .zip(zoomed.rgba().chunks_exact(4))
        .filter(|(a, b)| a[3].abs_diff(b[3]) > 64)
        .count();
    assert!(
        inked > 0 && differing * 25 < inked,
        "{differing} of {inked}"
    );
}

#[test]
fn the_far_edges_belong_to_the_neighbour() {
    let mut h = HeadlessHost::new(
        VectorCanvas::new(Pen),
        Theme::default_dark(),
        180,
        120,
        2.,
        false,
    );
    let bounds = h.layout().bounds;
    for pos in [
        Point::new(bounds.right(), bounds.y + 1.),
        Point::new(bounds.x + 1., bounds.bottom()),
    ] {
        let press = Event::PointerDown {
            pos,
            button: MouseButton::Left,
            modifiers: Default::default(),
        };
        assert!(!h.dispatch(&press).handled, "{pos:?}");
    }
}
