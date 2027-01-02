//! Generated perforated plate, with stable groups and no source files.
use rusty_gui::prelude::*;
use std::f64::consts::FRAC_PI_2;
type V = [f64; 3];
#[derive(Default)]
struct Plate {
    positions: Vec<V>,
    normals: Vec<V>,
    triangles: Vec<[u32; 3]>,
    ids: Vec<u32>,
    lines: Vec<Line3d>,
}
impl Plate {
    fn quad(&mut self, points: [V; 4], normals: [V; 4], id: u32) {
        let i = self.positions.len() as u32;
        self.positions.extend(points);
        self.normals.extend(normals);
        self.triangles
            .extend([[i, i + 1, i + 2], [i, i + 2, i + 3]]);
        self.ids.extend([id, id])
    }
    fn edge(&mut self, id: u32, a: V, b: V, snap: bool) {
        self.lines.push(Line3d {
            id,
            ends: [a, b],
            snap: [snap; 2],
        })
    }
}
pub fn plate(cols: usize, rows: usize, radius: f64, large: bool) -> Mesh3d {
    let segments = cols * rows * if large { 22 } else { 80 };
    let quads = 6 + 3 * segments;
    let mut p = Plate {
        positions: Vec::with_capacity(4 * quads),
        normals: Vec::with_capacity(4 * quads),
        triangles: Vec::with_capacity(2 * quads),
        ids: Vec::with_capacity(2 * quads),
        lines: Vec::with_capacity(12 + 2 * segments),
    };
    let z = 0.32;
    let bottom = |[x, y, _]: V| [x, y, -z];
    let (w, h) = (cols as f64, rows as f64);
    let corners = [[-w, -h, z], [w, -h, z], [w, h, z], [-w, h, z]];
    for (i, &a) in corners.iter().enumerate() {
        let b = corners[(i + 1) % 4];
        let n = [[0., -1., 0.], [1., 0., 0.], [0., 1., 0.], [-1., 0., 0.]][i];
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, z];
        let id = i as u32 + 2;
        if i % 2 == 0 {
            for (l, r) in [(a, mid), (mid, b)] {
                p.quad([l, bottom(l), bottom(r), r], [n; 4], id)
            }
        } else {
            p.quad([a, bottom(a), bottom(b), b], [n; 4], id)
        }
        p.edge(3 * id, a, b, true);
        p.edge(3 * id + 1, bottom(a), bottom(b), true);
        p.edge(3 * id + 2, a, bottom(a), true)
    }
    let mut angles = vec![];
    for side in 0..4 {
        let samples = if large { 5 + side % 2 } else { 20 };
        for i in 0..samples {
            angles.push((side as f64 + 0.5 + i as f64 / samples as f64) * FRAC_PI_2)
        }
    }
    for row in 0..rows {
        for col in 0..cols {
            let k = (row * cols + col) as u32;
            let x = 2. * col as f64 + 1. - w;
            let y = 2. * row as f64 + 1. - h;
            let ring = |a: f64| {
                let (s, c) = a.sin_cos();
                let d = s.abs().max(c.abs());
                (
                    [x + radius * c, y + radius * s, z],
                    [x + c / d, y + s / d, z],
                    [-c, -s, 0.],
                )
            };
            for (j, &angle) in angles.iter().enumerate() {
                let (a, b, n) = ring(angle);
                let (c, d, m) = ring(angles[(j + 1) % angles.len()]);
                p.quad([a, b, d, c], [[0., 0., 1.]; 4], 0);
                p.quad([c, d, b, a].map(bottom), [[0., 0., -1.]; 4], 1);
                p.quad(
                    [a, c, bottom(c), bottom(a)],
                    [n, m, m, n],
                    6 + k * 8 + (j * 8 / angles.len()) as u32,
                );
                p.edge(18 + k * 2, a, c, false);
                p.edge(19 + k * 2, bottom(a), bottom(c), false);
            }
        }
    }
    if large {
        assert_eq!(p.triangles.len(), 211_212)
    }
    Mesh3d::new(p.positions, p.normals, p.triangles, p.ids, p.lines)
        .unwrap_or_else(|error| panic!("Generated plate: {error}"))
}
pub fn sample(large: bool) -> impl Widget {
    demo(large, "")
}
pub fn demo(large: bool, mode: &str) -> impl Widget + use<> {
    let mut scene = Scene3d::new("Perforated plate");
    let make = move |r| {
        if large {
            plate(40, 40, r, true)
        } else {
            plate(3, 2, r, false)
        }
    };
    scene.set_mesh(1, make(0.56));
    if mode == "color" {
        scene.set_color(1, Some(Theme::default_light().palette.success));
    }
    let section = mode == "section";
    if mode == "changes" {
        for (id, x, material) in [(2, -1.5, Material3d::Added), (3, 1.5, Material3d::Removed)] {
            let t = Transform3d::new(
                [[0.45, 0., 0.], [0., 0.65, 0.], [0., 0., 0.6]],
                [x, 0., 0.65],
            )
            .unwrap_or_else(|e| panic!("{e}"));
            scene
                .set_instance(id, 1, t)
                .unwrap_or_else(|e| panic!("{e}"));
            scene
                .set_material(id, material)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        scene.set_edges(true, true);
    }
    if section {
        let plane = Plane3d::new([0.; 3], [0., 0., 1.]).unwrap_or_else(|e| panic!("{e}"));
        scene.set_cut(Some(plane)).unwrap_or_else(|e| panic!("{e}"));
    }
    scene.set_grid(!large);
    let field = shared(
        NumberField::new(0.3, 0.9, 0.56)
            .with_label("Radius")
            .with_step(0.02)
            .with_decimals(2),
    );
    let theme = Theme::default_light();
    let u = theme.spacing.s8;
    let field_point = if large {
        [1., 1., if section { 0. } else { 0.32 }]
    } else {
        [0., 1., if section { 0. } else { 0.32 }]
    };
    let anchor = scene.anchor(
        field_point,
        Point::new(0., if mode == "handles" { -3.5 * u } else { -2. * u }),
        Size::new(5. * u, theme.control_heights.touch),
        field.clone(),
    );
    let mut grips = vec![];
    let pivot = [0., 0., 0.32];
    if mode == "handles" {
        for (label, axis, kind, step) in [
            ("Move along X", [1., 0., 0.], Handle3d::Move, 0.1),
            (
                "Turn about Z",
                [0., 0., 1.],
                Handle3d::Turn,
                std::f64::consts::PI / 36.,
            ),
        ] {
            grips.push(
                scene
                    .handle(label, pivot, axis, kind, step)
                    .unwrap_or_else(|e| panic!("{e}")),
            );
        }
    }
    let (mut shift, mut angle) = (0., 0.);
    let objects: Vec<_> = scene.objects().collect();
    let rows = objects
        .iter()
        .enumerate()
        .map(|(i, t)| ListRowItem::new(i.to_string(), format!("{:?} {}", t.kind, t.id)))
        .collect();
    let list = shared(List::new(rows).with_label("Plate objects"));
    let popup = shared(
        Popover::new(
            Button::new("Objects"),
            Container::new(list.clone()).with_max_width(8. * u),
        )
        .with_layers(std::rc::Rc::new(std::cell::RefCell::new(LayerStack::new()))),
    );
    let fit = shared(Button::new("Fit"));
    let ring = shared(Button::new("Ring"));
    let scene = shared(scene);
    let toolbar = Row::new()
        .with_gap(theme.spacing.touch_gap)
        .push(popup.clone())
        .push(ring.clone())
        .push(fit.clone());
    let content = Column::new()
        .with_gap(theme.spacing.s3)
        .push(toolbar)
        .push_sized(scene.clone(), Sizing::fill());
    let mut open = false;
    follow(content, move |_| {
        let mut scene = scene.borrow_mut();
        while let Some(e) = scene.take_handle_event() {
            let x = shift + e.delta[0];
            let a = angle + e.angle;
            let (s, c) = a.sin_cos();
            if let Ok(t) = Transform3d::new([[c, -s, 0.], [s, c, 0.], [0., 0., 1.]], [x, 0., 0.]) {
                let _ = scene.set_instance(1, 1, t);
                scene.move_anchor(anchor, t.point(field_point));
                for &id in &grips {
                    if e.id != id || e.phase != HandlePhase3d::Changing {
                        scene.move_handle(id, t.point(pivot));
                    }
                }
                if e.phase == HandlePhase3d::Finished {
                    shift = x;
                    angle = a;
                }
            }
        }
        if let Some(r) = field.borrow_mut().take_changed() {
            scene.set_mesh(1, make(r));
        }
        if fit.borrow_mut().was_clicked() {
            scene.fit();
        }
        if ring.borrow_mut().was_clicked() {
            // The app owns grouping. The viewport only sees stable primitive IDs.
            let index = if large { 820 } else { 4 };
            scene.select((0..8).map(|i| Target3d {
                instance: 1,
                kind: Kind3d::Face,
                id: 6 + 8 * index + i,
            }));
        }
        let mut popup = popup.borrow_mut();
        let mut list = list.borrow_mut();
        if list.was_activated() {
            scene.select(list.selected_index().and_then(|i| objects.get(i)).copied());
            popup.set_open(false);
        }
        if !open && popup.is_open() {
            let row = scene
                .selection()
                .next()
                .and_then(|t| objects.binary_search(&t).ok())
                .map(|i| i.to_string());
            list.set_selected_id(row.as_deref());
        }
        open = popup.is_open();
    })
}
