//! Pixel regressions for tiled, incremental and interactive CPU replay.
//! Native readback uses the private Metal backend's companion unit test.
use rusty_gui::{
    Color, CornerRadii, Pixmap, Point, Rect,
    renderer::{CpuRenderer, CpuSurface, Renderer},
    scene::{Damage, DamageTracker, ImageData, ImagePrim, Quad, SceneBuilder, Shadow},
};
use std::sync::Arc;

#[test]
fn clipped_transformed_media_matches_replay_and_incremental() {
    let rgba = (0..128 * 128)
        .flat_map(|i| {
            [
                if (i + i / 128) % 2 == 0 { 255 } else { 0 },
                i as u8,
                (i / 128) as u8,
                (i * 53) as u8,
            ]
        })
        .collect();
    let data = Arc::new(ImageData::new(128, 128, rgba).unwrap());
    let scene = |x| {
        let mut b = SceneBuilder::with_background(Color::WHITE);
        b.with_transform(Point::new(x, 9.5), |b| {
            b.with_clip(Rect::new(2., 1., 140., 121.), |b| {
                let r = Rect::new(5.25, 8., 128., 110.);
                let radii = CornerRadii {
                    top_left: 24.,
                    bottom_right: 16.,
                    ..CornerRadii::ZERO
                };
                b.shadow(Shadow::custom(
                    r,
                    radii,
                    Point::new(2., 2.),
                    7.,
                    1.,
                    Color::BLACK,
                ));
                b.image(ImagePrim::new(r, radii, 0.8, data.clone()));
                b.quad(Quad::filled(
                    Rect::new(70., 54., 33., 10.),
                    CornerRadii::ZERO,
                    Color::WHITE,
                ));
            })
        });
        b.finish()
    };
    for scale in [1., 1.5, 2.] {
        let mut cpu = CpuRenderer::with_tile_size(32);
        let mut inc = CpuSurface::new(250, 160, scale);
        let mut tracker = DamageTracker::new();
        for s in [scene(10.), scene(22.5)] {
            let mut full = CpuSurface::new(250, 160, scale);
            cpu.render(&mut inc, &s, &tracker.compute(&s)).unwrap();
            cpu.render(&mut full, &s, &Damage::Full).unwrap();
            let mut direct = Pixmap::new(250, 160, scale);
            CpuRenderer::replay_to_canvas(&s, &mut direct.canvas());
            assert!(full.pixmap.data == inc.pixmap.data);
            assert!(direct.data == full.pixmap.data, "replay at {scale}");
        }
    }
}
#[test]
fn transparent_texels_cannot_tint_edges_or_clear_outside_clip() {
    let mut b = SceneBuilder::new();
    let data = ImageData::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 0]).unwrap();
    b.image(ImagePrim::new(
        Rect::new(0., 0., 3., 1.),
        CornerRadii::ZERO,
        1.,
        Arc::new(data),
    ));
    let mut dst = Pixmap::new(4, 1, 1.);
    let mut c = dst.canvas();
    c.clear(Color::WHITE);
    c.push_clip(Rect::new(1., 0., 2., 1.));
    CpuRenderer::replay_to_canvas(&b.finish(), &mut c);
    assert_eq!(dst.pixel(0, 0), Color::WHITE);
    assert_eq!(dst.pixel(1, 0), Color::rgba(255, 0, 0, 128));
    assert_eq!(dst.pixel(2, 0), Color::TRANSPARENT);
}
#[test]
fn oversized_solid_does_not_panic() {
    let _ = ImageData::from_solid(u32::MAX, u32::MAX, Color::WHITE);
}
