//! A weekly training report. Drag across the chart or use arrows and Home/End.
use rusty_gui::{
    Color, Event, FontWeight, Insets, Key, MouseButton, Point, Rect, Theme, WindowConfig, font,
    graphics::*, platform::headless::HeadlessHost, run_window,
};
use std::f32::consts::{FRAC_PI_2, TAU};

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const RUN: [f32; 7] = [3.2, 6.8, 4.4, 9.2, 6.1, 10.5, 5.8];
const LAST: [f32; 7] = [1.5, 3.3, 2.8, 5.9, 3.4, 6.3, 4.0];

pub(crate) struct Report;
pub(crate) struct Selection(usize);
impl Default for Selection {
    fn default() -> Self {
        Self(5)
    }
}

fn label(
    f: &mut Frame,
    text: &str,
    center: Point,
    size: f32,
    weight: FontWeight,
    color: Color,
    align: f32,
) {
    let measured = font::measure_text(text, size, weight);
    f.text(CanvasText::new(
        text,
        Point::new(
            center.x - align * measured.width,
            center.y - measured.height / 2.,
        ),
        size,
        weight,
        color,
    ));
}
fn line(f: &mut Frame, a: Point, b: Point, width: f32, color: Color) {
    f.stroke(
        &PathBuilder::new().move_to(a).line_to(b).build(),
        Stroke::new(width, color),
    );
}
fn dot(f: &mut Frame, p: Point, r: f32, color: Color) {
    f.fill(&PathBuilder::new().circle(p, r).build(), Fill::new(color));
}
fn stroke(width: f32, color: Color) -> Stroke {
    Stroke {
        width,
        color,
        join: LineJoin::Round,
        cap: LineCap::Round,
    }
}

fn badge(f: &mut Frame, center: Point, r: f32, color: Color) {
    let mut b = PathBuilder::new();
    b.circle(center, r);
    for i in 0..10 {
        let a = i as f32 * TAU / 10. - FRAC_PI_2;
        let length = if i % 2 == 0 { 0.72 } else { 0.35 } * r;
        let p = Point::new(center.x + a.cos() * length, center.y + a.sin() * length);
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    f.fill(
        &b.close().build(),
        Fill {
            color,
            rule: FillRule::EvenOdd,
        },
    );
}

fn series(f: &mut Frame, t: &Theme, plot: Rect, data: [f32; 7], color: Color, selected: usize) {
    let s = t.spacing;
    let step = plot.width / 6.;
    let mut b = PathBuilder::new();
    let point = |i: usize| {
        Point::new(
            plot.x + i as f32 * step,
            plot.bottom() - data[i] / 12. * plot.height,
        )
    };
    b.move_to(point(0));
    for i in 1..7 {
        let (a, p) = (point(i - 1), point(i));
        let mid = (a.x + p.x) / 2.;
        b.cubic_to(Point::new(mid, a.y), Point::new(mid, p.y), p);
    }
    let mut area = b.clone();
    let curve = b.build();
    area.line_to(Point::new(plot.right(), plot.bottom()))
        .line_to(Point::new(plot.x, plot.bottom()))
        .close();
    f.fill(&area.build(), Fill::new(color.with_alpha(0.11)));
    f.stroke(&curve, stroke(t.focus_width, color));
    let p = point(selected);
    dot(f, p, s.s1_5, color);
    dot(f, p, s.s1, t.palette.surface);
}

fn chart(f: &mut Frame, t: &Theme, card: Rect, plot: Rect, selected: usize) {
    let (s, p, ty) = (t.spacing, t.palette, t.type_scale);
    let x = card.x + s.s6;
    let y = card.y + s.s8;
    label(
        f,
        "Distance",
        Point::new(x, y),
        ty.heading,
        FontWeight::SemiBold,
        p.text,
        0.,
    );
    label(
        f,
        &format!("{}   {:.1} km", DAYS[selected], RUN[selected]),
        Point::new(card.right() - s.s6, y),
        ty.copy_lg,
        FontWeight::Medium,
        p.accent_ink,
        1.,
    );
    let mut lx = x;
    for (name, color) in [("This week", p.accent_ink), ("Last week", p.muted)] {
        let cy = y + s.s8;
        dot(f, Point::new(lx + s.s1, cy), s.s1, color);
        lx += s.s4;
        label(
            f,
            name,
            Point::new(lx, cy),
            ty.copy,
            FontWeight::Regular,
            p.muted,
            0.,
        );
        lx += font::measure_text(name, ty.copy, FontWeight::Regular).width + s.s5;
    }
    for i in 0..=4 {
        let y = plot.bottom() - i as f32 * plot.height / 4.;
        line(
            f,
            Point::new(plot.x, y),
            Point::new(plot.right(), y),
            s.s0_5 / 2.,
            p.border_subtle,
        );
        label(
            f,
            &format!("{}", i * 3),
            Point::new(plot.x - s.s4, y),
            ty.label,
            FontWeight::Regular,
            p.muted,
            1.,
        );
    }
    for (i, day) in DAYS.iter().enumerate() {
        let x = plot.x + plot.width * i as f32 / 6.;
        let mut color = p.muted;
        if selected == i {
            line(
                f,
                Point::new(x, plot.y),
                Point::new(x, plot.bottom()),
                s.s0_5 / 2.,
                p.border_strong,
            );
            color = p.accent_ink;
        }
        label(
            f,
            day,
            Point::new(x, plot.bottom() + s.s6),
            ty.copy,
            FontWeight::Medium,
            color,
            0.5,
        );
    }
    series(f, t, plot, LAST, p.muted, selected);
    series(f, t, plot, RUN, p.accent_ink, selected);
}

fn goals(f: &mut Frame, t: &Theme, card: Rect) {
    let (s, p, ty) = (t.spacing, t.palette, t.type_scale);
    let x = card.x + s.s6;
    label(
        f,
        "Weekly goals",
        Point::new(x, card.y + s.s8),
        ty.heading,
        FontWeight::SemiBold,
        p.text,
        0.,
    );
    let center = Point::new(card.center().x, card.center().y - s.s6);
    let r = ((card.height - 6. * s.s8) / 2.).min(card.width / 2. - s.s8);
    let width = s.s3;
    for (i, (name, value, color)) in [
        ("Distance", 92, p.accent_ink),
        ("Active minutes", 84, p.text),
        ("Elevation", 70, p.muted),
    ]
    .into_iter()
    .enumerate()
    {
        let radius = r - i as f32 * (width + s.s1_5);
        f.stroke(
            &PathBuilder::new().circle(center, radius).build(),
            Stroke::new(width, p.border_subtle),
        );
        f.stroke(
            &PathBuilder::new()
                .arc(center, radius, -FRAC_PI_2, TAU * value as f32 / 100.)
                .build(),
            stroke(width, color),
        );
        let y = card.bottom() - s.s8 - (2 - i) as f32 * s.s6;
        dot(f, Point::new(x + s.s1, y), s.s1, color);
        label(
            f,
            name,
            Point::new(x + s.s4, y),
            ty.copy,
            FontWeight::Regular,
            p.muted,
            0.,
        );
        label(
            f,
            &format!("{value}%"),
            Point::new(card.right() - s.s6, y),
            ty.copy,
            FontWeight::Medium,
            p.text,
            1.,
        );
    }
    label(
        f,
        "82%",
        Point::new(center.x, center.y - s.s2),
        ty.display,
        FontWeight::SemiBold,
        p.text,
        0.5,
    );
    label(
        f,
        "Overall",
        Point::new(center.x, center.y + s.s4),
        ty.label,
        FontWeight::Regular,
        p.muted,
        0.5,
    );
}

pub(crate) fn layout(t: &Theme, bounds: Rect) -> Option<(Rect, Rect, Rect)> {
    let s = t.spacing;
    if bounds.width < s.s8 * 23. || bounds.height < s.s8 * 14. {
        return None;
    }
    let top = 2. * s.s8 + s.s2;
    let left = Rect::new(0., top, bounds.width * 0.64, bounds.height - top);
    let right = Rect::new(
        left.right() + s.s5,
        top,
        bounds.width - left.width - s.s5,
        left.height,
    );
    let plot = left.inset(Insets {
        left: s.s8 + s.s6,
        right: s.s8 + s.s2,
        top: s.s8 * 3.,
        bottom: s.s8 + s.s6,
    });
    Some((left, right, plot))
}

impl CanvasProgram for Report {
    type State = Selection;
    fn update(
        &self,
        state: &mut Selection,
        event: &Event,
        bounds: Rect,
        ctx: &mut CanvasEventContext<'_, ()>,
    ) -> EventStatus {
        let Some((_, _, plot)) = layout(ctx.theme, bounds) else {
            return EventStatus::Ignored;
        };
        match event {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            }
            | Event::PointerMove(pos)
                if matches!(event, Event::PointerDown { .. }) || ctx.is_captured() =>
            {
                if !ctx.is_captured() && !plot.inflate(ctx.theme.spacing.s6).contains(*pos) {
                    return EventStatus::Ignored;
                }
                let day = (((pos.x - plot.x) / plot.width * 6.).round() as usize).min(6);
                if day == state.0 && ctx.is_captured() {
                    return EventStatus::Ignored;
                }
                state.0 = day;
            }
            Event::PointerUp { .. } if ctx.is_captured() => {}
            Event::KeyDown { key, .. } => match key {
                Key::ArrowRight => state.0 = (state.0 + 1).min(6),
                Key::ArrowLeft => state.0 = state.0.saturating_sub(1),
                Key::Home => state.0 = 0,
                Key::End => state.0 = 6,
                _ => return EventStatus::Ignored,
            },
            _ => return EventStatus::Ignored,
        }
        EventStatus::Captured
    }
    fn draw(&self, state: &Selection, f: &mut Frame, t: &Theme, bounds: Rect) {
        let (s, p, ty) = (t.spacing, t.palette, t.type_scale);
        let Some((left, right, plot)) = layout(t, bounds) else {
            label(
                f,
                "Enlarge the window to view your report",
                bounds.center(),
                ty.copy,
                FontWeight::Regular,
                p.text,
                0.5,
            );
            return;
        };
        let y = s.s6;
        badge(f, Point::new(s.s5, y), s.s5, p.accent_ink);
        label(
            f,
            "Training overview",
            Point::new(s.s5 * 2. + s.s4, y),
            ty.display,
            FontWeight::SemiBold,
            p.text,
            0.,
        );
        label(
            f,
            "June 8 – 14, 2026",
            Point::new(bounds.right() - s.s1, y),
            ty.copy_lg,
            FontWeight::Medium,
            p.muted,
            1.,
        );
        for r in [left, right] {
            f.fill(
                &PathBuilder::new().rounded_rect(r, t.radii.xl).build(),
                Fill::new(p.surface),
            );
        }
        chart(f, t, left, plot, state.0);
        goals(f, t, right);
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let widget = VectorCanvas::new(Report);
    let (w, h) = (1000, 536);
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let path = args.get(i + 1).ok_or("Missing snapshot path")?;
        let mut host = HeadlessHost::new(widget, theme, w, h, 2., false);
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("Canvas audit failed: {findings:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        Ok(())
    } else {
        run_window(
            WindowConfig::desktop("Training overview", w, h, theme),
            widget,
        )
    }
}

#[test]
fn resized_chart_hit_testing_and_keyboard() {
    let theme = Theme::default_dark();
    let mut host = HeadlessHost::new(VectorCanvas::new(Report), theme, 1800, 560, 1., false);
    let b = host.layout().bounds;
    let s = host.theme.spacing;
    let x = b.x + s.s8 + s.s6 + (b.width * 0.64 - 2. * s.s8 - s.s6 - s.s2) * 0.09;
    host.dispatch(&Event::PointerDown {
        pos: Point::new(x, b.center().y),
        button: MouseButton::Left,
        modifiers: Default::default(),
    });
    assert_eq!(host.widget.state().0, 1);
    for (key, day) in [
        (Key::End, 6),
        (Key::ArrowLeft, 5),
        (Key::Home, 0),
        (Key::ArrowRight, 1),
    ] {
        host.dispatch(&Event::KeyDown {
            keypad: false,
            key,
            modifiers: Default::default(),
        });
        assert_eq!(host.widget.state().0, day);
    }
}
