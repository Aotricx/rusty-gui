//! The sketch generator against rough.js 4.6 and perfect-freehand 1.2, the libraries
//! Excalidraw draws with. `fixtures/diagram_rough_reference.json` holds their output for
//! Excalidraw-style elements (shape, fill, rounded corners, arrowheads, dashes and small
//! shapes) and freehand strokes; the generator must reproduce every number.
use rusty_gui::diagram::freehand::{self, Sample};
use rusty_gui::diagram::rough::{Op, SetKind};
use rusty_gui::diagram::shape::{ShapeSet, shape_sets};
use rusty_gui::diagram::{ElementKind, Scene};
use rusty_gui::ipc::{JsonValue, parse_json, to_json_string};

const REFERENCE: &str = include_str!("fixtures/diagram_rough_reference.json");
const TOLERANCE: f64 = 2e-5;

#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn root() -> JsonValue {
    parse_json(REFERENCE).unwrap()
}
#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn num(v: &JsonValue) -> f64 {
    v.as_f64().unwrap()
}
fn pt(v: &[JsonValue], at: usize) -> (f64, f64) {
    (num(&v[at]), num(&v[at + 1]))
}
#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn expected_op(v: &JsonValue) -> Op {
    let a = v.as_array().unwrap();
    match a[0].as_str().unwrap() {
        "move" => Op::Move(pt(a, 1)),
        "lineTo" => Op::Line(pt(a, 1)),
        "bcurveTo" => Op::Curve(pt(a, 1), pt(a, 3), pt(a, 5)),
        other => panic!("unknown op {other}"),
    }
}
fn close(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() <= TOLERANCE && (a.1 - b.1).abs() <= TOLERANCE
}
fn same_op(a: &Op, b: &Op) -> bool {
    match (a, b) {
        (Op::Move(p), Op::Move(q)) | (Op::Line(p), Op::Line(q)) => close(*p, *q),
        (Op::Curve(a1, a2, a3), Op::Curve(b1, b2, b3)) => {
            close(*a1, *b1) && close(*a2, *b2) && close(*a3, *b3)
        }
        _ => false,
    }
}

#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn element_of(case: &JsonValue) -> rusty_gui::diagram::Element {
    let el = case.get("element").unwrap().clone();
    let scene = JsonValue::Object(vec![
        ("type".into(), JsonValue::String("excalidraw".into())),
        ("version".into(), JsonValue::Number(2.)),
        ("elements".into(), JsonValue::Array(vec![el])),
        ("appState".into(), JsonValue::Object(vec![])),
        ("files".into(), JsonValue::Object(vec![])),
    ]);
    Scene::parse(&to_json_string(&scene))
        .unwrap()
        .elements
        .remove(0)
}

#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn check_case(case: &JsonValue) -> Result<(), String> {
    let name = case.get("name").unwrap().as_str().unwrap();
    let e = element_of(case);
    let got: Vec<ShapeSet> = shape_sets(&e);
    let want = case.get("sets").unwrap().as_array().unwrap();
    if got.len() != want.len() {
        return Err(format!("{name}: {} sets, want {}", got.len(), want.len()));
    }
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        let kind = match w.get("type").unwrap().as_str().unwrap() {
            "path" => SetKind::Path,
            "fillPath" => SetKind::FillPath,
            _ => SetKind::FillSketch,
        };
        if g.kind != kind {
            return Err(format!("{name} set {i}: kind {:?}, want {kind:?}", g.kind));
        }
        let ops = w.get("ops").unwrap().as_array().unwrap();
        if g.ops.len() != ops.len() {
            return Err(format!(
                "{name} set {i} ({kind:?}): {} ops, want {}",
                g.ops.len(),
                ops.len()
            ));
        }
        for (k, (a, b)) in g.ops.iter().zip(ops).enumerate() {
            let b = expected_op(b);
            if !same_op(a, &b) {
                return Err(format!("{name} set {i} op {k}: {a:?}, want {b:?}"));
            }
        }
    }
    Ok(())
}

#[test]
fn every_reference_element_draws_the_same_sketch_as_excalidraw() {
    let root = root();
    let cases = root.get("rough").unwrap().as_array().unwrap();
    assert!(cases.len() >= 25);
    let failures: Vec<String> = cases.iter().filter_map(|c| check_case(c).err()).collect();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn freehand_outlines_match_perfect_freehand() {
    let root = root();
    for case in root.get("freehand").unwrap().as_array().unwrap() {
        let name = case.get("name").unwrap().as_str().unwrap();
        let sim = case.get("simulatePressure").unwrap().as_bool().unwrap();
        let width = num(case.get("strokeWidth").unwrap());
        let pressures = case.get("pressures").unwrap().as_array().unwrap();
        let samples: Vec<Sample> = case
            .get("points")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, p)| Sample {
                point: pt(p.as_array().unwrap(), 0),
                pressure: if sim { None } else { pressures.get(i).map(num) },
            })
            .collect();
        let got = freehand::outline(&samples, &freehand::Options::excalidraw(width, sim, true));
        let want = case.get("outline").unwrap().as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{name} point count");
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            let w = pt(w.as_array().unwrap(), 0);
            assert!(close(*g, w), "{name} point {i}: {g:?}, want {w:?}");
        }
    }
}

#[test]
fn one_seed_always_gives_one_sketch_and_seeds_differ() {
    let root = root();
    let cases = root.get("rough").unwrap().as_array().unwrap();
    let mut e = element_of(&cases[1]);
    assert_eq!(e.kind, ElementKind::Rectangle);
    let a = shape_sets(&e);
    assert_eq!(a, shape_sets(&e));
    e.seed += 1;
    assert_ne!(a, shape_sets(&e));
}
