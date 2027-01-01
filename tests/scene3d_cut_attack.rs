//! Along a line of sight a convex solid occupies one interval. Compare its
//! clipped interval with picks on random tetrahedra, including the cap.
#![allow(clippy::unwrap_used)]
use rusty_gui::{platform::headless::HeadlessHost, widgets::scene3d::*, *};
use std::collections::BTreeMap;
type V = [f64; 3];
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
struct Dice(u64);
impl Dice {
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }
    fn point(&mut self, s: f64) -> V {
        [self.range(-s, s), self.range(-s, s), self.range(-s, s)]
    }
}
#[test]
fn a_cut_shows_and_picks_exactly_what_is_left() {
    let (mut compared, mut capped, mut odd) = (0, 0, vec![]);
    for seed in 1..=60u64 {
        let mut d = Dice(seed * 15_485_863);
        let size = 10f64.powf(d.range(-2., 3.));
        let mut s = Scene3d::new("Cut");
        let mut solids = vec![];
        for key in 0..12u32 {
            let c = d.point(size);
            let mut p: Vec<V> = (0..4)
                .map(|_| {
                    let o = d.point(size * 0.8);
                    [c[0] + o[0], c[1] + o[1], c[2] + o[2]]
                })
                .collect();
            if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), sub(p[3], p[0])) < 0. {
                p.swap(1, 2);
            }
            let (mut pos, mut nor, mut tri, mut planes) = (vec![], vec![], vec![], vec![]);
            for f in [[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]] {
                let n = cross(sub(p[f[1]], p[f[0]]), sub(p[f[2]], p[f[0]]));
                let l = dot(n, n).sqrt();
                let n = n.map(|x| x / l);
                let i = pos.len() as u32;
                tri.push([i, i + 1, i + 2]);
                for k in f {
                    pos.push(p[k]);
                    nor.push(n);
                }
                planes.push((n, p[f[0]]));
            }
            // A very flat one has no clear answer.
            if (0..4)
                .any(|i| dot(planes[i].0, sub(planes[i].1, p[[3, 2, 0, 1][i]])).abs() < size * 0.02)
            {
                continue;
            }
            s.set_mesh(
                key,
                Mesh3d::new(pos, nor, tri, vec![1, 2, 3, 4], vec![]).unwrap(),
            );
            solids.push((key, planes));
        }
        let mut h = HeadlessHost::new(s, Theme::default_light(), 400, 300, 1., false);
        h.layout();
        let n = d.point(1.);
        let point = d.point(size * 0.4);
        let plane = Plane3d::new(point, n).unwrap();
        for turn in 0..3 {
            let mut c = h.widget.camera();
            c.orbit(c.target, d.range(-3., 3.), d.range(-1.5, 1.5));
            h.widget.set_camera(c);
            h.widget.fit();
            h.widget.set_cut(Some(plane)).unwrap();
            h.layout();
            assert_eq!(h.widget.section_error(), None, "seed {seed}");
            let camera = h.widget.camera();
            let r = h.widget.viewport();
            for _ in 0..1500 {
                let at = Point::new(d.range(0., 400.) as f32, d.range(0., 300.) as f32);
                let a = camera.unproject(r, at, 0.);
                let b = camera.unproject(r, at, 1.);
                let way = sub(b, a);
                let mut want = BTreeMap::new();
                let mut unsure = vec![];
                for (key, planes) in &solids {
                    // Interval of the line inside the solid and on the kept side.
                    let (mut lo, mut hi, mut cap) = (f64::MIN, f64::MAX, false);
                    let narrow =
                        |n: V, q: V, is_cut: bool, lo: &mut f64, hi: &mut f64, cap: &mut bool| {
                            let (v, k) = (dot(n, way), dot(n, sub(q, a)));
                            if v.abs() < 1e-9 {
                                if k < 0. {
                                    *hi = f64::MIN
                                }
                            } else if v < 0. {
                                if k / v > *lo {
                                    *lo = k / v;
                                    *cap = is_cut
                                }
                            } else {
                                *hi = hi.min(k / v)
                            }
                        };
                    for &(n, q) in planes {
                        narrow(n, q, false, &mut lo, &mut hi, &mut cap);
                    }
                    let (lo0, hi0) = (lo, hi);
                    narrow(n, point, true, &mut lo, &mut hi, &mut cap);
                    if hi - lo > size * 0.03 {
                        want.insert(*key, (lo, cap));
                    } else if hi0 - lo0 > -size * 0.03 {
                        unsure.push(*key);
                    }
                }
                let got = h.widget.pick(at, false);
                let mut first = BTreeMap::new();
                for g in &got {
                    first.entry(g.target.instance).or_insert((g.depth, g.kind));
                    if plane.distance(g.point) > size * 1e-4 {
                        odd.push(format!("seed {seed} turn {turn}: picked the cut-away side"));
                    }
                }
                for (k, (z, cap)) in &want {
                    compared += 1;
                    capped += usize::from(*cap);
                    let Some(&(depth, kind)) = first.get(k) else {
                        odd.push(format!("seed {seed} turn {turn}: solid {k} not hit"));
                        continue;
                    };
                    if (depth - z).abs() > size * 0.01 || (kind == Kind3d::Cap) != *cap {
                        odd.push(format!(
                            "seed {seed} turn {turn}: solid {k} returned {kind:?} at {depth}, expected depth {z}, cap {cap}"
                        ));
                    }
                }
                for k in first
                    .keys()
                    .filter(|k| !want.contains_key(k) && !unsure.contains(k))
                {
                    odd.push(format!("seed {seed} turn {turn}: invented solid {k}"));
                }
            }
            h.render();
        }
    }
    println!(
        "{compared} compared, {capped} of them on a cut surface, {} differences",
        odd.len()
    );
    assert!(compared > 0 && capped > 0);
    assert!(odd.is_empty(), "{:#?}", &odd[..odd.len().min(12)]);
}

fn cube(missing: std::ops::Range<usize>, flip: bool) -> Mesh3d {
    let q = [
        [-1., -1., -1.],
        [1., -1., -1.],
        [1., 1., -1.],
        [-1., 1., -1.],
        [-1., -1., 1.],
        [1., -1., 1.],
        [1., 1., 1.],
        [-1., 1., 1.],
    ];
    let all = [
        [0, 2, 1],
        [0, 3, 2],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    let mut pos = vec![];
    let mut nor = vec![];
    let mut tri = vec![];
    for (i, mut t) in all.into_iter().enumerate() {
        if missing.contains(&i) {
            continue;
        }
        if flip && i % 3 == 0 {
            t.swap(0, 1);
        }
        let n = cross(sub(q[t[1]], q[t[0]]), sub(q[t[2]], q[t[0]]));
        let at = pos.len() as u32;
        tri.push([at, at + 1, at + 2]);
        for k in t {
            pos.push(q[k]);
            nor.push(n.map(|x| x / 4.));
        }
    }
    let ids = vec![1; tri.len()];
    Mesh3d::new(pos, nor, tri, ids, vec![]).unwrap()
}

#[test]
fn only_a_closed_cut_outline_gets_a_cap() {
    let up = [0., 0., 1.];
    let across = [1., 0., 0.];
    let mid = [0.; 3];
    for (case, missing, flip, point, normal, expected) in [
        ("whole", 0..0, false, mid, up, true),
        ("gap below cut", 0..1, false, mid, up, true),
        ("gap on cut", 0..1, false, mid, across, false),
        ("open bottom", 0..2, false, mid, across, false),
        ("open side", 4..6, false, mid, up, false),
        ("reversed triangles", 0..0, true, mid, [1.; 3], true),
        ("coincident face", 0..0, false, up, up, false),
    ] {
        let mut scene = Scene3d::new("Section");
        scene.set_mesh(1, cube(missing, flip));
        let mut h = HeadlessHost::new(scene, Theme::default_light(), 300, 300, 1., false);
        h.layout();
        let cut = Plane3d::new(point, normal).unwrap();
        assert_eq!(h.widget.set_cut(Some(cut)), Ok(()), "{case}");
        h.render();
        assert_eq!(h.widget.section_error(), None, "{case}");
        assert_eq!(
            h.widget.objects().any(|o| o.kind == Kind3d::Cap),
            expected,
            "{case}"
        );
    }
}

#[test]
fn section_has_thin_diagonal_lines_on_a_light_surface_at_both_scales() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for scale in [1., 2.] {
            let mut scene = Scene3d::new("Section");
            scene.set_mesh(1, cube(0..0, false));
            scene.set_view(View3d::Top);
            let mut h = HeadlessHost::new(scene, theme.clone(), 320, 320, scale, false);
            h.layout();
            h.widget
                .set_cut(Some(Plane3d::new([0.; 3], [0., 0., 1.]).unwrap()))
                .unwrap();
            h.render();
            // A 45° hatch every 7–8 logical pixels crosses a horizontal
            // 160 px scan about 15 times. Most of the face stays light.
            let row = |offset: f32| {
                (0..(160. * scale) as usize)
                    .map(|i| {
                        let p = Point::new(80. + i as f32 / scale + offset, 160. + offset);
                        h.read_pixel(p).unwrap().relative_luminance() > 0.6
                    })
                    .collect::<Vec<_>>()
            };
            let gaps = row(0.);
            assert_eq!(gaps, row(8.));
            let strokes = gaps.windows(2).filter(|w| w[0] && !w[1]).count();
            assert!((14..=17).contains(&strokes), "{strokes} hatch lines");
            let bright = gaps.iter().filter(|&&light| light).count();
            assert!(
                bright * 5 > gaps.len() * 4,
                "{bright} light pixels at {scale}×"
            );
        }
    }
}
