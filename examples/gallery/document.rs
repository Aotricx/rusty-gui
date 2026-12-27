//! A small locally painted page standing in for decoded attachment pixels.
use rusty_gui::{prelude::*, scene::ImageData};

pub fn sample(t: &Theme) -> DocumentFrame {
    let s = t.spacing;
    let p = &t.palette;
    let r = Rect::new(0., 0., s.s8 * 10., s.s8 * 4.);
    let mut frame =
        DocumentFrame::new("Soundings").with_fallback("North pier 4 m, inlet 7 m, lagoon 3 m.");
    let pixels = render_to_pixmap(r, 4., |c| {
        c.fill_rect(r, p.surface_sunken);
        for (i, (label, depth)) in [("North pier", 4.), ("Inlet", 7.), ("Lagoon", 3.)]
            .into_iter()
            .enumerate()
        {
            let y = s.s4 + i as f32 * s.s8;
            c.draw_text(
                &format!("{label}  {depth} m"),
                Point::new(s.s4, y + s.s1),
                t.type_scale.copy,
                FontWeight::Medium,
                p.text,
            );
            c.fill_rounded_rect(
                Rect::new(s.s8 * 4., y + s.s2, depth * s.s6, s.s3),
                CornerRadii::all(t.radii.xs),
                p.muted,
            );
        }
    });
    if let Some(data) = pixels.and_then(|map| ImageData::new(map.width, map.height, map.data)) {
        frame.set_frame(1, data.into(), Size::new(r.width, r.height));
        frame.set_metrics(0., 0.);
        frame.set_selection(Some(Rect::new(s.s2, s.s4 + s.s8, r.width - s.s4, s.s8)));
    }
    frame
}
