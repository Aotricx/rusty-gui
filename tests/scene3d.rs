//! Scene geometry, input and rendering.
#![allow(clippy::unwrap_used)]
use rusty_gui::{platform::headless::HeadlessHost, widgets::scene3d::*, *};

fn sheet(z: f64, id: u32) -> Mesh3d {
    Mesh3d::new(
        vec![[-1., -1., z], [1., -1., z], [1., 1., z], [-1., 1., z]],
        vec![[0., 0., 1.]; 4],
        vec![[0, 1, 2], [0, 2, 3]],
        vec![id; 2],
        vec![Line3d::new(id + 1, [-1., 1., z], [1., 1., z])],
    )
    .unwrap()
}
fn host(theme: Theme, touch: bool) -> HeadlessHost<Scene3d> {
    let mut scene = Scene3d::new("Sheets");
    scene.set_mesh(1, sheet(0., 10));
    scene.set_mesh(2, sheet(1., 20));
    scene.set_view(View3d::Top);
    let mut h = HeadlessHost::new(scene, theme, 320, 320, 2., touch);
    h.layout();
    h
}
#[test]
fn rejects_inconsistent_or_unusable_geometry() {
    let p = vec![[0.; 3]; 3];
    let n = vec![[0., 0., 1.]; 3];
    for (points, normals, tri, ids) in [
        (p.clone(), n.clone(), [0, 1, 3], vec![1]),
        (p.clone(), n.clone(), [0, 1, 2], vec![]),
        (p.clone(), vec![], [0, 1, 2], vec![1]),
        (vec![[f64::NAN; 3]; 3], n.clone(), [0, 1, 2], vec![1]),
        (p, vec![[f64::INFINITY; 3]; 3], [0, 1, 2], vec![1]),
    ] {
        assert!(Mesh3d::new(points, normals, vec![tri], ids, vec![]).is_err());
    }
    assert!(
        Mesh3d::new(
            vec![],
            vec![],
            vec![],
            vec![],
            vec![Line3d::new(5, [0.; 3], [f64::NAN; 3])]
        )
        .is_err()
    );
}
#[test]
fn front_surface_hides_anchor_but_back_face_remains_available() {
    let mut h = host(Theme::default_dark(), false);
    let v = &mut h.widget;
    let at = v.project([0.; 3]);
    assert!(!at.visible);
    assert!(v.project([0., 0., 1.]).visible);
    let picks = v.pick(at.screen, false);
    assert_eq!(
        picks.iter().map(|p| p.target.id).collect::<Vec<_>>(),
        [20, 10]
    );
    assert_eq!(picks[0].normal, [0., 0., 1.]);
    assert!(picks[0].depth < picks[1].depth);
    let mut near = v.project([0., 1., 1.]).screen;
    near.y += 9.;
    assert_eq!(v.pick(near, false)[0].target.kind, Kind3d::Face);
    assert_eq!(v.pick(near, true)[0].target.kind, Kind3d::Edge);
    v.set_mesh(2, sheet(-1., 30));
    assert!(v.project([0.; 3]).visible);
    assert_eq!(v.pick(at.screen, false)[0].target.id, 10);
}
#[test]
fn click_selects_keyboard_turns_zoom_preserves_pointer_and_rest_is_idle() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = host(t.clone(), compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let p = [0.25, 0., 1.];
            let pos = h.widget.project(p).screen;
            for e in [
                Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                },
                Event::PointerUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                },
            ] {
                h.dispatch(&e);
            }
            assert_eq!(h.widget.selection().next().unwrap().id, 20);
            h.dispatch(&Event::Magnify { pos, delta: 0.5 });
            assert_eq!(h.widget.project(p).screen, pos);
            h.press_key(Key::ArrowRight);
            assert_ne!(h.widget.project(p).screen, pos);
            h.press_key(Key::Character('1'));
            for _ in 0..20 {
                h.step_tick(20.);
            }
            assert!(!h.is_tick_armed());
            h.render();
        }
    }
}

#[test]
fn transformed_instances_snap_and_window_select_by_whole_id() {
    let mut h = host(Theme::default_light(), false);
    h.widget.remove_instance(2);
    let m = Transform3d::new([[0.5, 0., 0.], [0., 1., 0.], [0., 0., 1.]], [3., 0., 0.]).unwrap();
    h.widget.set_instance(3, 1, m).unwrap();
    h.widget.fit();
    let p = h.widget.project([3., 0., 0.]).screen;
    let area = Rect::new(p.x - 2., p.y - 2., 4., 4.);
    assert!(h.widget.region(area, false).is_empty());
    let cross = h.widget.region(area, true);
    assert_eq!(cross.len(), 1);
    assert_eq!(cross.first().unwrap().instance, 3);
    let p = h.widget.project([3.5, 1., 0.]).screen;
    let pick = h.widget.pick(p, false)[0];
    assert_eq!(pick.kind, Kind3d::Point);
    assert_eq!(pick.point, [3.5, 1., 0.]);
    assert_eq!(h.widget.region(h.viewport(), false).len(), 4);
}
#[test]
fn clicked_anchor_receives_input_and_follows_the_camera() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = host(theme.clone(), compact);
            let b = shared(Button::new("Edit"));
            let p = [0.4, 0.4, 1.];
            h.widget
                .anchor(p, Point::ZERO, Size::new(80., 44.), b.clone());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.click_on("Edit").unwrap();
            assert!(b.borrow_mut().was_clicked());
            assert!(h.widget.selection().next().is_none());
            let before = h.widget.project(p).screen;
            let mut camera = h.widget.camera();
            camera.orbit([0., 0., 1.], 0.25, 0.);
            h.widget.set_camera(camera);
            let after = h.layout().children[0].bounds.center();
            assert_ne!(before, after);
            assert_eq!(after, h.widget.project(p).screen);
            h.widget.move_anchor(b.borrow().id(), [0.; 3]);
            assert!(h.layout().children.is_empty());
        }
    }
}
#[test]
fn pivot_and_zoom_survive_view_changes_without_a_reduced_motion_tick() {
    let mut h = host(Theme::default_dark(), false);
    let pivot = [0.25, 0.1, 1.];
    let p = h.widget.project(pivot).screen;
    let mut camera = h.widget.camera();
    camera.orbit(pivot, 0.4, 0.3);
    h.widget.set_camera(camera);
    let q = h.widget.project(pivot).screen;
    assert!((p.x - q.x).abs() + (p.y - q.y).abs() < 0.001);
    let mut t = Theme::default_light();
    t.motion.reduced = true;
    h.widget.transition(View3d::Bottom, &t);
    assert!(!h.widget.wants_tick());
    assert_eq!(h.widget.camera().axes()[2], [0., 0., -1.]);
}

#[test]
fn keyboard_moves_from_view_to_anchored_field_and_back() {
    let mut h = host(Theme::default_dark(), false);
    let field = shared(NumberField::new(0., 10., 1.));
    h.widget.anchor(
        [0., 0., 1.],
        Point::ZERO,
        Size::new(180., 44.),
        field.clone(),
    );
    h.layout();
    h.dispatch(&Event::PointerDown {
        pos: Point::new(45., 110.),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    h.dispatch(&Event::PointerUp {
        pos: Point::new(45., 110.),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    h.press_key(Key::Tab);
    let old = h.widget.camera();
    h.press_key(Key::ArrowUp);
    assert_eq!(old, h.widget.camera());
    assert_eq!(field.borrow().value(), 2.);
    h.dispatch(&Event::KeyDown {
        key: Key::Tab,
        keypad: false,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    });
    h.press_key(Key::ArrowUp);
    assert_ne!(old, h.widget.camera());
}

#[test]
fn face_depth_controls_color_and_group_tint_changes_only_the_selected_instance() {
    let mut h = host(Theme::default_light(), false);
    let center = h.viewport().center();
    h.render();
    let before = h.read_pixel(center);
    assert_ne!(before, h.read_pixel(Point::new(1., 1.)));
    let picks = h.widget.pick(center, false);
    h.widget.select([picks[1].target]);
    h.render();
    assert_eq!(before, h.read_pixel(center));
    h.widget.select([picks[0].target]);
    h.render();
    assert_ne!(before, h.read_pixel(center));
    h.widget.remove_mesh(2);
    assert!(h.widget.selection().next().is_none());
}

fn hollow() -> Mesh3d {
    let mut positions = Vec::new();
    let mut triangles = Vec::new();
    let mut ids = Vec::new();
    for radius in [1., 0.35] {
        let base = positions.len() as u32;
        for z in [-1., 1.] {
            positions.extend([
                [-radius, -radius, z],
                [radius, -radius, z],
                [radius, radius, z],
                [-radius, radius, z],
            ]);
        }
        for j in 0..4 {
            let a = base + j;
            let b = base + (j + 1) % 4;
            triangles.extend([[a, b, b + 4], [a, b + 4, a + 4]]);
            ids.extend([j; 2]);
        }
    }
    for j in 0..4 {
        let b = (j + 1) % 4;
        for a in [0, 4] {
            triangles.extend([[a + j, a + b, a + b + 8], [a + j, a + b + 8, a + j + 8]]);
            ids.extend([10 + a; 2]);
        }
    }
    Mesh3d::new(
        positions.clone(),
        vec![[0., 0., 1.]; positions.len()],
        triangles,
        ids,
        vec![
            Line3d::new(30, [0., 0., 1.], [0.1, 0., 1.]),
            Line3d::new(31, [-1., -1., -1.], [1., -1., 1.]),
        ],
    )
    .unwrap()
}

#[test]
fn section_closes_the_shell_leaves_the_bore_and_removes_cut_targets() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for touch in [true, false] {
            let mut scene = Scene3d::new("Section");
            scene.set_mesh(1, hollow());
            scene.set_view(View3d::Top);
            let mut h = HeadlessHost::new(scene, theme.clone(), 320, 320, 2., touch);
            h.layout();
            h.widget
                .set_cut(Some(Plane3d::new([0.; 3], [0., 0., 2.]).unwrap()))
                .unwrap();
            assert!(h.audit().is_empty());
            let mid = h.viewport().center();
            assert!(h.widget.pick(mid, touch).is_empty());
            let p = h.widget.project([0.6, 0., 0.]).screen;
            let hits = h.widget.pick(p, touch);
            assert_eq!(hits[0].target.kind, Kind3d::Cap);
            assert_eq!(hits[0].normal, [0., 0., 1.]);
            assert!(hits.iter().all(|p| p.point[2] <= 0.));
            assert!(!h.widget.project([0., 0., 1.]).visible);
            assert!(
                !h.widget
                    .region(h.viewport(), true)
                    .iter()
                    .any(|t| matches!(t.id, 14 | 30))
            );
            h.render();
            assert_ne!(h.read_pixel(mid), h.read_pixel(p));
            assert!(
                (1..18).any(|i| h.read_pixel(Point::new(p.x + i as f32, p.y)) != h.read_pixel(p))
            );
            let hatch = |host: &HeadlessHost<Scene3d>| {
                (0..18)
                    .map(|i| host.read_pixel(Point::new(p.x + i as f32, p.y)))
                    .collect::<Vec<_>>()
            };
            let before = hatch(&h);
            h.widget.set_color(1, Some(theme.palette.success));
            h.render();
            assert_eq!(hatch(&h), before);
            h.widget.set_cut(None).unwrap();
            assert_eq!(h.widget.pick(p, touch)[0].target.id, 14);
        }
    }
}

#[test]
fn section_rims_follow_edges_without_becoming_pick_targets() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        let mut scene = Scene3d::new("Section");
        scene.set_mesh(1, hollow());
        scene.set_view(View3d::Top);
        scene
            .set_cut(Some(Plane3d::new([0.; 3], [0., 0., 1.]).unwrap()))
            .unwrap();
        let mut h = HeadlessHost::new(scene, theme.clone(), 320, 320, 2., false);
        h.render();
        let rims = [0.35, 1.].map(|x| h.widget.project([x, 0.14, 0.]).screen);
        let stroke = |h: &HeadlessHost<Scene3d>, p: Point| {
            (-3..=3)
                .filter(|&i| {
                    h.read_pixel(Point::new(p.x + i as f32 * 0.5, p.y)) == Some(theme.palette.text)
                })
                .count()
        };
        for p in rims {
            assert!(
                (1..=3).contains(&stroke(&h, p)),
                "missing or thick rim at {p:?}"
            );
            let hits = h.widget.pick(p, false);
            assert!(
                hits.iter()
                    .all(|hit| !matches!(hit.kind, Kind3d::Edge | Kind3d::Point))
            );
        }
        h.widget.set_edges(false, true);
        h.render();
        for p in rims {
            assert_eq!(stroke(&h, p), 0);
        }
    }
}

#[test]
fn change_previews_keep_the_base_visible_and_distinguish_the_sign_in_both_themes() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let mut h = host(theme, false);
        let p = h.viewport().center();
        h.render();
        let solid = h.read_pixel(p);
        h.widget.set_material(2, Material3d::Added).unwrap();
        h.render();
        let added = h.read_pixel(p);
        assert_ne!(added, solid);
        assert!(h.widget.project([0.; 3]).visible);
        assert!(h.widget.pick(p, false).iter().all(|v| v.visible));
        h.widget.set_material(2, Material3d::Removed).unwrap();
        h.render();
        let removed = h.read_pixel(p);
        assert_ne!(added, removed);
        assert!((0..24).any(|x| h.read_pixel(Point::new(p.x + x as f32, p.y)) != removed));
        h.widget.remove_mesh(1);
        h.render();
        assert_ne!(removed, h.read_pixel(p));
        h.widget.set_material(2, Material3d::Solid).unwrap();
        h.render();
        assert_eq!(h.read_pixel(p), solid);
    }
}
#[test]
fn dashed_edges_show_only_selected_intervals_behind_a_face() {
    let mut h = host(Theme::default_light(), false);
    h.widget.set_mesh(
        3,
        Mesh3d::new(
            vec![],
            vec![],
            vec![],
            vec![],
            vec![Line3d::new(1, [-0.6, 0., 0.], [0.6, 0., 0.])],
        )
        .unwrap(),
    );
    let p = h.viewport().center();
    h.render();
    let solid = h.read_pixel(p);
    h.widget.set_edges(true, true);
    h.render();
    let n = (0..36)
        .filter(|&i| h.read_pixel(Point::new(p.x + i as f32, p.y)) != solid)
        .count();
    assert!((10..26).contains(&n), "{n} marked pixels");
}

#[test]
fn axis_drag_and_keyboard_turn_emit_total_changes_and_cancel_restores_origin() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let mut h = host(theme.clone(), compact);
            let p = [0., 0., 1.];
            let axis = h
                .widget
                .handle("Move", p, [2., 0., 0.], Handle3d::Move, 0.2)
                .unwrap();
            let turn = h
                .widget
                .handle("Turn", p, [0., 0., 1.], Handle3d::Turn, 0.1)
                .unwrap();
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let r = h.widget.handle_bounds(axis).unwrap();
            let b = h.widget.handle_bounds(turn).unwrap();
            let center = h.widget.project(p).screen;
            let press = |pos| Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            };
            let release = |pos| Event::PointerUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            };
            h.dispatch(&press(r.center()));
            let dest = Point::new(r.center().x + 25., r.center().y + 5.);
            h.dispatch(&Event::PointerMove(dest));
            let e = h.widget.take_handle_event().unwrap();
            assert_eq!(e.phase, HandlePhase3d::Changing);
            assert_eq!(e.id, axis);
            assert!(
                (e.delta[0]
                    - 25. * h.widget.camera().height / f64::from(h.widget.viewport().height))
                .abs()
                    < 1e-7
            );
            assert_eq!(&e.delta[1..], &[0., 0.]);
            h.press_key(Key::Escape);
            assert_eq!(
                h.widget.take_handle_event().unwrap().phase,
                HandlePhase3d::Cancelled
            );
            h.dispatch(&release(dest));
            assert_eq!(h.widget.handle_bounds(axis), Some(r));
            h.press_key(Key::Tab);
            h.press_key(Key::ArrowUp);
            assert_eq!(h.widget.take_handle_event().unwrap().angle, 0.1);
            h.press_key(Key::Enter);
            assert_eq!(
                h.widget.take_handle_event().unwrap().phase,
                HandlePhase3d::Finished
            );
            h.dispatch(&press(b.center()));
            let end = Point::new(center.x - (center.y - b.center().y), center.y);
            h.dispatch(&Event::PointerMove(end));
            h.dispatch(&release(end));
            let e = h.widget.take_handle_event().unwrap();
            assert_eq!(e.id, turn);
            assert!((e.angle - std::f64::consts::FRAC_PI_2).abs() < 1e-6);
            assert_eq!(e.phase, HandlePhase3d::Finished);
            h.dispatch(&Event::Magnify {
                pos: center,
                delta: 1.,
            });
            h.layout();
            assert_eq!(h.widget.handle_bounds(axis), Some(r));
            assert!(h.widget.remove_handle(axis));
        }
    }
}

#[test]
fn two_commits_between_layouts_both_reach_the_model() {
    let mut h = host(Theme::default_light(), false);
    let id = h
        .widget
        .handle("Move", [0., 0., 1.], [1., 0., 0.], Handle3d::Move, 1.)
        .unwrap();
    h.layout();
    let p = h.widget.handle_bounds(id).unwrap().center();
    h.dispatch(&Event::PointerDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    h.press_key(Key::Escape);
    h.widget.take_handle_event();
    for key in [Key::ArrowRight, Key::Enter, Key::ArrowLeft, Key::Enter] {
        h.press_key(key);
    }
    for delta in [1., -1.] {
        let e = h.widget.take_handle_event().unwrap();
        assert_eq!(e.phase, HandlePhase3d::Finished);
        assert_eq!(e.delta[0], delta);
    }
    assert!(h.widget.take_handle_event().is_none());
}

/// Where two surfaces of one plane meet, the line between them lies inside the plane.
#[test]
fn a_line_inside_a_tilted_surface_has_no_gaps_and_one_behind_it_stays_hidden() {
    let theme = Theme::default_dark();
    let end = [[-0.83, -0.31, 0.], [0.77, 0.43, 0.]];
    let plate = |line: Option<f64>| {
        Mesh3d::new(
            vec![[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]],
            vec![[0., 0., 1.]; 4],
            vec![[0, 1, 2], [0, 2, 3]],
            vec![1; 2],
            line.map(|z| {
                let [a, b] = end.map(|p| [p[0], p[1], z]);
                Line3d::new(2, a, b)
            })
            .into_iter()
            .collect(),
        )
        .unwrap()
    };
    for (yaw, pitch) in [(0.7, 0.3), (0.2, 0.9), (-1.1, 1.3), (2.4, 0.5)] {
        for scale in [1., 2., 3.] {
            for device in [false, true] {
                let draw = |line| {
                    let mut scene = Scene3d::new("Plate");
                    scene.set_mesh(1, plate(line));
                    scene.set_view(View3d::Top);
                    scene.set_grid(false);
                    scene.set_edges(true, false);
                    let mut h = HeadlessHost::new(scene, theme.clone(), 320, 320, 1., false);
                    h.layout();
                    let mut c = h.widget.camera();
                    c.orbit([0.; 3], yaw, pitch);
                    h.widget.set_camera(c);
                    h.layout();
                    let image = if device {
                        h.widget.render_offscreen(&theme, scale).map(|(_, i)| i)
                    } else {
                        h.widget.render_software(&theme, scale)
                    };
                    (image.unwrap(), c, h.widget.viewport())
                };
                let (plain, ..) = draw(None);
                let (seen, camera, view) = draw(Some(0.));
                let (behind, ..) = draw(Some(-0.1));
                let (w, high) = (seen.width() as i32, seen.height() as i32);
                let differs = |a: &image::ImageData, x: i32, y: i32| {
                    let i = ((y * w + x) * 4) as usize;
                    x >= 0
                        && y >= 0
                        && x < w
                        && y < high
                        && a.rgba()[i..i + 3]
                            .iter()
                            .zip(&plain.rgba()[i..i + 3])
                            .any(|(a, b)| a.abs_diff(*b) > 20)
                };
                let [right, up, _] = camera.axes();
                let size = f64::from(view.height) / camera.height;
                let place = |p: [f64; 3]| {
                    let d: Vec<f64> = (0..3).map(|i| p[i] - camera.target[i]).collect();
                    let along = |v: [f64; 3]| (0..3).map(|i| d[i] * v[i]).sum::<f64>();
                    [
                        (f64::from(view.width) / 2. + along(right) * size) * f64::from(scale),
                        (f64::from(view.height) / 2. - along(up) * size) * f64::from(scale),
                    ]
                };
                let [a, b] = end.map(place);
                let steps = (b[0] - a[0]).hypot(b[1] - a[1]) as i32;
                let (mut gaps, mut through) = (0, 0);
                for k in 3..steps - 3 {
                    let t = f64::from(k) / f64::from(steps);
                    let x = (a[0] + t * (b[0] - a[0])) as i32;
                    let y = (a[1] + t * (b[1] - a[1])) as i32;
                    let near =
                        |image| (-1..2).any(|i| (-1..2).any(|j| differs(image, x + i, y + j)));
                    gaps += i32::from(!near(&seen));
                    through += i32::from(near(&behind));
                }
                let what = format!("turned {yaw} {pitch}, {scale}x, device {device}");
                assert!(steps > 30, "{what}: only {steps} pixels");
                assert_eq!(gaps, 0, "{what}: gaps in {steps} pixels");
                // A line elsewhere on the screen may cross this one once.
                assert!(through <= 6, "{what}: {through} pixels shine through");
            }
        }
    }
}

#[test]
fn a_placement_keeps_its_fill_under_hover_and_selection() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for touch in [true, false] {
            let mut h = host(theme.clone(), touch);
            let p = h.viewport().center();
            let face = h.widget.pick(p, false)[0].target;
            h.render();
            let base = h.read_pixel(p);
            let red = Color::rgb(220, 20, 30);
            h.widget.set_color(2, Some(red));
            h.render();
            let painted = h.read_pixel(p);
            assert_ne!(painted, base);
            assert!(painted.unwrap().r > painted.unwrap().b);
            for hover in [true, false] {
                if hover {
                    h.widget.set_hover(Some(face));
                } else {
                    h.widget.select([face]);
                }
                h.render();
                let marked = h.read_pixel(p);
                assert_ne!(marked, painted);
                h.widget.set_color(2, None);
                h.render();
                assert_eq!(h.read_pixel(p), marked);
                h.widget.set_color(2, Some(red));
                h.widget.set_hover(None);
                h.widget.select([]);
                h.render();
                assert_eq!(h.read_pixel(p), painted);
            }
            h.widget.remove_mesh(2);
            h.widget.set_mesh(2, sheet(1., 20));
            h.render();
            assert_eq!(h.read_pixel(p), base);
            assert!(h.audit().is_empty());
        }
    }
}
