//! Compare picking against a plain walk over the triangles and exercise changing geometry.
#![allow(clippy::unwrap_used)]
use rusty_gui::{platform::headless::HeadlessHost, widgets::scene3d::*, *};
use std::collections::{BTreeMap, BTreeSet};
struct Dice(u64);
impl Dice {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn point(&mut self, s: f64) -> [f64; 3] {
        [self.range(-s, s), self.range(-s, s), self.range(-s, s)]
    }
}
fn host(s: Scene3d) -> HeadlessHost<Scene3d> {
    let mut h = HeadlessHost::new(s, Theme::default_light(), 400, 300, 1., false);
    h.layout();
    h
}
fn soup(d: &mut Dice, n: usize, size: f64, at: [f64; 3]) -> (Vec<[f64; 3]>, Mesh3d) {
    let mut p = vec![];
    for _ in 0..n {
        let c = d.point(size);
        for _ in 0..3 {
            let o = d.point(size * 0.4);
            p.push([
                at[0] + c[0] + o[0],
                at[1] + c[1] + o[1],
                at[2] + c[2] + o[2],
            ]);
        }
    }
    let t = (0..n as u32)
        .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
        .collect();
    let m = Mesh3d::new(
        p.clone(),
        vec![[0., 0., 1.]; p.len()],
        t,
        (0..n as u32).collect(),
        vec![],
    )
    .unwrap();
    (p, m)
}
#[test]
fn picks_agree_with_a_walk_over_every_triangle() {
    let (mut hits, mut odd) = (0, vec![]);
    for seed in 1..=40u64 {
        let mut d = Dice(seed * 7_919);
        let size = 10f64.powf(d.range(-3., 4.));
        let far = if seed % 4 == 0 { 1e3 * size } else { 0. };
        let (p, m) = soup(&mut d, 400, size, [far, -far, far]);
        let mut s = Scene3d::new("Soup");
        s.set_mesh(1, m);
        let mut h = host(s);
        for turn in 0..6 {
            let mut c = h.widget.camera();
            c.orbit(c.target, d.range(-3., 3.), d.range(-1.5, 1.5));
            assert!(h.widget.set_camera(c));
            h.widget.fit();
            let plane = Plane3d::new([far, -far, far], [0.7, -0.3, 1.]).unwrap();
            if turn == 5 {
                h.widget.set_cut(Some(plane)).unwrap();
            }
            let q: Vec<_> = p.iter().map(|&p| h.widget.project(p)).collect();
            for _ in 0..40 {
                let at = Point::new(d.range(0., 400.) as f32, d.range(0., 300.) as f32);
                // Independent: sides of the projected triangle. Near a side either answer is fine.
                let (mut want, mut unsure) = (BTreeMap::new(), BTreeSet::new());
                for (i, t) in q.chunks(3).enumerate() {
                    let v: Vec<[f64; 2]> = t
                        .iter()
                        .map(|v| [f64::from(v.screen.x), f64::from(v.screen.y)])
                        .collect();
                    let a = [f64::from(at.x), f64::from(at.y)];
                    let w: Vec<f64> = (0..3)
                        .map(|k| {
                            let (b, c) = (v[(k + 1) % 3], v[(k + 2) % 3]);
                            (c[0] - b[0]) * (a[1] - b[1]) - (c[1] - b[1]) * (a[0] - b[0])
                        })
                        .collect();
                    let area: f64 = w.iter().sum();
                    let long = (0..3)
                        .map(|k| (v[k][0] - v[(k + 1) % 3][0]).hypot(v[k][1] - v[(k + 1) % 3][1]))
                        .fold(0., f64::max);
                    let near = w
                        .iter()
                        .map(|x| x * area.signum() / long.max(1e-9))
                        .fold(f64::MAX, f64::min);
                    if near.abs() < 0.02 {
                        unsure.insert(i as u32);
                    } else if near > 0. {
                        let depth = (0..3).map(|k| t[k].depth * w[k] / area).sum::<f64>();
                        if turn == 5 {
                            let p = h.widget.camera().unproject(h.widget.viewport(), at, depth);
                            let distance = plane.distance(p);
                            if distance.abs() < size * 1e-4 {
                                unsure.insert(i as u32);
                                continue;
                            }
                            if distance > 0. {
                                continue;
                            }
                        }
                        want.insert(i as u32, depth);
                    }
                }
                let got = h.widget.pick(at, false);
                if turn == 5 {
                    assert!(got.iter().all(|g| plane.distance(g.point) <= size * 1e-10));
                    assert!(
                        got.iter().all(|g| g.kind != Kind3d::Cap),
                        "disconnected triangles have no enclosed section"
                    );
                }
                hits += got.len();
                let ids: BTreeSet<u32> = got.iter().map(|g| g.target.id).collect();
                for id in want.keys().filter(|i| !ids.contains(i)) {
                    odd.push(format!("seed {seed} turn {turn}: missed {id}"));
                }
                for id in ids
                    .iter()
                    .filter(|i| !want.contains_key(i) && !unsure.contains(i))
                {
                    odd.push(format!("seed {seed} turn {turn}: invented {id}"));
                }
                for g in &got {
                    if let Some(z) = want.get(&g.target.id) {
                        if (z - g.depth).abs() > size * 0.01 {
                            odd.push(format!(
                                "seed {seed}: depth of {} is {} instead of {z}",
                                g.target.id, g.depth
                            ));
                        }
                    }
                    let back = h.widget.project(g.point).screen;
                    if (back.x - at.x).abs().max((back.y - at.y).abs()) > 0.05 {
                        odd.push(format!(
                            "seed {seed}: the 3D point lies {back:?}, asked {at:?}"
                        ));
                    }
                }
                if got
                    .windows(2)
                    .any(|w| w[0].depth > w[1].depth + size * 1e-9)
                {
                    odd.push(format!("seed {seed}: not ordered by depth"));
                }
                if got.first().is_some_and(|g| !g.visible) {
                    odd.push(format!("seed {seed}: the nearest is called hidden"));
                }
            }
        }
    }
    println!("{hits} hits compared, {} differences", odd.len());
    assert!(odd.is_empty(), "{:#?}", &odd[..odd.len().min(15)]);
}
#[test]
fn strange_but_accepted_geometry_neither_crashes_nor_hangs() {
    for (name, p) in [
        ("one point", vec![[0.; 3]; 3]),
        ("needle", vec![[0., 0., 0.], [1e6, 0., 0.], [1e6, 1e-6, 0.]]),
        (
            "huge",
            vec![[-1e29, -1e29, 0.], [1e29, 0., 0.], [0., 1e29, 1e29]],
        ),
        ("tiny", vec![[0.; 3], [1e-25, 0., 0.], [0., 1e-25, 0.]]),
        (
            "huge and tiny",
            vec![[0.; 3], [1e29, 0., 0.], [0., 1e-25, 0.]],
        ),
        (
            "far away",
            vec![
                [1e12, 1e12, 0.],
                [1e12 + 1., 1e12, 0.],
                [1e12, 1e12 + 1., 0.],
            ],
        ),
    ] {
        let m = Mesh3d::new(
            p.clone(),
            vec![[0., 0., 1.]; 3],
            vec![[0, 1, 2]],
            vec![u32::MAX],
            vec![Line3d::new(0, p[0], p[1])],
        )
        .unwrap();
        let mut s = Scene3d::new(name);
        s.set_mesh(u32::MAX, m);
        s.set_grid(true);
        s.set_edges(true, true);
        let mut h = host(s);
        for v in [View3d::Top, View3d::Front, View3d::Isometric] {
            h.widget.set_view(v);
            h.widget.fit();
            h.render();
            for z in [0.5, -0.5, 30., -30.] {
                h.dispatch(&Event::Magnify {
                    pos: Point::new(7., 9.),
                    delta: z,
                });
                h.render();
                h.widget.pick(Point::new(200., 150.), true);
                h.widget.region(Rect::new(0., 0., 400., 300.), true);
            }
        }
    }
    let mut h = host(Scene3d::new("Empty"));
    h.press_key(Key::Home);
    h.press_key(Key::PageDown);
    h.render();
    assert!(h.widget.pick(Point::new(5., 5.), false).is_empty());
}
#[test]
fn random_hands_never_break_the_view() {
    for seed in 1..=25u64 {
        let mut d = Dice(seed * 104_729);
        let (_, m) = soup(&mut d, 60, 5., [0.; 3]);
        let mut s = Scene3d::new("Hands");
        s.set_mesh(1, m);
        let mut h = host(s);
        for n in 0..400 {
            let pos = Point::new(d.range(-50., 450.) as f32, d.range(-50., 350.) as f32);
            let modifiers = Modifiers {
                shift: d.next() % 3 == 0,
                alt: d.next() % 4 == 0,
                ..Modifiers::default()
            };
            let button = [MouseButton::Left, MouseButton::Middle, MouseButton::Right]
                [(d.next() % 3) as usize];
            match d.next() % 16 {
                0..=2 => {
                    h.dispatch(&Event::PointerDown {
                        pos,
                        button,
                        modifiers,
                    });
                }
                3..=5 => {
                    h.dispatch(&Event::PointerUp {
                        pos,
                        button,
                        modifiers,
                    });
                }
                6..=8 => {
                    h.dispatch(&Event::PointerMove(pos));
                }
                9 => {
                    h.dispatch(&Event::Scroll {
                        pos,
                        delta_x: d.range(-400., 400.) as f32,
                        delta_y: d.range(-4000., 4000.) as f32,
                        modifiers,
                    });
                }
                10 => {
                    h.dispatch(&Event::Magnify {
                        pos,
                        delta: d.range(-3., 3.) as f32,
                    });
                }
                11 => {
                    h.press_key(
                        [
                            Key::Home,
                            Key::Escape,
                            Key::PageUp,
                            Key::PageDown,
                            Key::Character('7'),
                            Key::Character('+'),
                            Key::ArrowLeft,
                            Key::Tab,
                        ][(d.next() % 8) as usize],
                    );
                }
                12 => {
                    h.step_tick(d.range(0., 300.) as f32);
                }
                13 => {
                    h.dispatch(&Event::FocusLost);
                }
                14 => {
                    // The model changes under the hand, as after an edit of the AI.
                    if d.next() % 3 == 0 {
                        h.widget.remove_mesh(1);
                    } else {
                        let n = 1 + (d.next() % 50) as usize;
                        let m = soup(&mut d, n, 5., [0.; 3]).1;
                        h.widget.set_mesh(1, m);
                    }
                    let alive: BTreeSet<_> = h.widget.objects().collect();
                    assert!(
                        h.widget.selection().all(|t| alive.contains(&t)),
                        "seed {seed} step {n}: something removed is still selected"
                    );
                    assert!(
                        h.widget.hover().is_none_or(|t| alive.contains(&t)),
                        "seed {seed} step {n}: something removed is still hovered"
                    );
                }
                _ => {
                    h.layout();
                }
            }
            let c = h.widget.camera();
            assert!(
                c.height.is_finite() && c.target.iter().all(|x| x.is_finite()),
                "seed {seed} step {n}: {c:?}"
            );
        }
        h.render();
        h.dispatch(&Event::PointerUp {
            pos: Point::ZERO,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        });
        h.press_key(Key::Escape);
        h.press_key(Key::Home);
        // After Home everything is in the window again, whatever happened before.
        for _ in 0..40 {
            h.step_tick(50.);
        }
        assert!(!h.is_tick_armed(), "seed {seed}: still moving");
    }
}
#[test]
fn zoom_in_and_out_keeps_the_point_under_the_pointer() {
    let mut d = Dice(5);
    let (_, m) = soup(&mut d, 30, 50., [0.; 3]);
    let mut s = Scene3d::new("Zoom");
    s.set_mesh(1, m);
    let mut h = host(s);
    let (pos, r) = (Point::new(333., 41.), h.widget.viewport());
    let p = h.widget.camera().unproject(r, pos, 0.);
    for i in 0..200 {
        h.dispatch(&Event::Scroll {
            pos,
            delta_x: 0.,
            delta_y: if i % 2 == 0 { 120. } else { -90. },
            modifiers: Modifiers::default(),
        });
        let q = h.widget.project(p).screen;
        assert!(
            (q.x - pos.x).abs() < 0.1 && (q.y - pos.y).abs() < 0.1,
            "step {i}: {q:?}"
        );
    }
}

#[test]
fn oblique_cut_in_a_transformed_solid_has_an_independent_cap_hit() {
    let t = Transform3d::new([[2., 0., 0.], [0., 0.5, 0.], [0., 0., 1.]], [5., 1., 0.]).unwrap();
    let m = Mesh3d::new(
        vec![[-1., -1., -1.], [1., -1., -1.], [0., 1., -1.], [0., 0., 1.]],
        vec![[0., 0., 1.]; 4],
        vec![[0, 1, 2], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
        vec![0, 1, 2, 3],
        vec![Line3d::new(5, [0., 0., -1.], [0., 0., 1.])],
    )
    .unwrap();
    let mut s = Scene3d::new("Section");
    s.set_mesh(1, m);
    s.set_instance(1, 1, t).unwrap();
    let plane = Plane3d::new([5., 1., 0.], [0.2, 0.1, 1.]).unwrap();
    s.set_cut(Some(plane)).unwrap();
    s.set_view(View3d::Top);
    let h = host(s);
    let p = h.widget.project([5., 1., 0.]).screen;
    let hits = h.widget.pick(p, false);
    assert!(hits.iter().all(|v| plane.distance(v.point) < 1e-9));
    let cap = hits.iter().find(|v| v.kind == Kind3d::Cap).unwrap();
    assert_eq!(cap.target.instance, 1);
    assert!(plane.distance(cap.point).abs() < 1e-9);
    assert!(cap.visible && cap.normal[2] > 0.95);
}
