//! Excalidraw scene import/export fidelity, PNG and SVG export.
use rusty_gui::diagram::{ElementKind, ExportOptions, Scene, SceneError, export_png, export_svg};
use rusty_gui::image::decode;
use rusty_gui::ipc::json::{JsonValue, parse_json};

const FIXTURE: &str = include_str!("fixtures/diagram_scene.excalidraw");

#[allow(clippy::expect_used)] // Malformed test fixtures should fail immediately.
fn scene() -> Scene {
    Scene::parse(FIXTURE).expect("fixture parses")
}

#[test]
fn the_fixture_has_every_tool_kind_and_an_embedded_image() {
    let s = scene();
    let has = |k: ElementKind| s.elements.iter().any(|e| e.kind == k);
    for k in [
        ElementKind::Rectangle,
        ElementKind::Ellipse,
        ElementKind::Diamond,
        ElementKind::Arrow,
        ElementKind::Line,
        ElementKind::Freedraw,
        ElementKind::Text,
        ElementKind::Image,
    ] {
        assert!(has(k.clone()), "missing {k:?}");
    }
    assert!(!s.files.is_empty());
    assert!(s.files[0].decode().is_some(), "the embedded image decodes");
}

#[test]
fn a_round_trip_keeps_members_this_editor_does_not_know() {
    let s = scene();
    let again = Scene::parse(&s.to_json_string()).expect("reparse");
    assert_eq!(again.elements.len(), s.elements.len());
    assert_eq!(again.to_json(), s.to_json(), "serialising is stable");
    let original = parse_json(FIXTURE).expect("json");
    let out = s.to_json();
    assert_eq!(out.get("source"), original.get("source"));
    let first_in = original
        .get("elements")
        .and_then(|e| e.index(0))
        .expect("in");
    let first_out = out.get("elements").and_then(|e| e.index(0)).expect("out");
    assert_eq!(first_out.get("customData"), first_in.get("customData"));
    assert_eq!(first_out.get("seed"), first_in.get("seed"));
    assert_eq!(first_out.get("index"), first_in.get("index"));
}

#[test]
fn deleted_elements_stay_in_the_document_but_are_not_visible() {
    let mut s = scene();
    let total = s.elements.len();
    let before = s.visible().count();
    s.elements[0].is_deleted = true;
    let again = Scene::parse(&s.to_json_string()).expect("reparse");
    assert_eq!(again.elements.len(), total);
    assert_eq!(again.visible().count(), before - 1);
}

#[test]
fn the_clipboard_form_parses_and_keeps_its_type() {
    let mut s = scene();
    s.doc_type = "excalidraw/clipboard".into();
    let again = Scene::parse(&s.to_json_string()).expect("clipboard");
    assert_eq!(again.doc_type, "excalidraw/clipboard");
}

#[test]
fn only_the_background_color_of_app_state_is_required() {
    let s = Scene::parse(r##"{"type":"excalidraw","elements":[],"appState":{"viewBackgroundColor":"#f8f9fa","theme":"dark"}}"##)
        .expect("parse");
    assert_eq!(s.app_state.view_background_color, "#f8f9fa");
    let out = s.to_json();
    let app = out.get("appState").expect("app state");
    assert_eq!(
        app.get("viewBackgroundColor").and_then(JsonValue::as_str),
        Some("#f8f9fa")
    );
    assert_eq!(app.get("theme").and_then(JsonValue::as_str), Some("dark"));
}

#[test]
fn invalid_input_is_an_error_not_a_panic() {
    assert_eq!(Scene::parse("not json").err(), Some(SceneError::Json));
    assert_eq!(Scene::parse("{}").err(), Some(SceneError::NotAScene));
    assert_eq!(
        Scene::parse(r#"{"type":"other","elements":[]}"#).err(),
        Some(SceneError::NotAScene)
    );
    assert_eq!(Scene::parse("[1,2]").err(), Some(SceneError::NotAScene));
    assert!(Scene::parse(r#"{"type":"excalidraw","elements":[1,"x",{"type":"bogus"}]}"#).is_ok());
}

#[test]
fn png_export_decodes_to_the_scene_size_and_is_not_blank() {
    let s = scene();
    let o = ExportOptions::default();
    let png = export_png(&s, &o).expect("png");
    let img = decode(&png).expect("decodes");
    assert!(img.width() > 100 && img.height() > 100);
    let first = &img.rgba()[..4];
    assert!(
        img.rgba().chunks(4).any(|p| p != first),
        "drawn content differs from the background"
    );
    let again = export_png(&s, &o).expect("png");
    assert_eq!(png, again, "export is deterministic");
}

#[test]
fn png_export_honours_scale_background_and_dark() {
    let s = scene();
    let one = decode(
        &export_png(
            &s,
            &ExportOptions {
                scale: 1.,
                ..Default::default()
            },
        )
        .expect("1x"),
    )
    .expect("d");
    let two = decode(
        &export_png(
            &s,
            &ExportOptions {
                scale: 2.,
                ..Default::default()
            },
        )
        .expect("2x"),
    )
    .expect("d");
    assert!((i64::from(two.width()) - 2 * i64::from(one.width())).abs() <= 2);
    let clear = decode(
        &export_png(
            &s,
            &ExportOptions {
                background: None,
                ..Default::default()
            },
        )
        .expect("c"),
    )
    .expect("d");
    assert_eq!(clear.rgba()[3], 0, "transparent corner");
    let white = decode(&export_png(&s, &ExportOptions::default()).expect("w")).expect("d");
    assert_eq!(white.rgba()[..4], [255, 255, 255, 255]);
    let dark = decode(
        &export_png(
            &s,
            &ExportOptions {
                dark: true,
                ..Default::default()
            },
        )
        .expect("k"),
    )
    .expect("d");
    assert_eq!(
        dark.rgba()[..4],
        [18, 18, 18, 255],
        "dark mode maps white to #121212"
    );
}

#[test]
fn exporting_a_subset_leaves_the_rest_out() {
    let s = scene();
    let id = s.elements[0].id.clone();
    let full = decode(&export_png(&s, &ExportOptions::default()).expect("f")).expect("d");
    let one = decode(
        &export_png(
            &s,
            &ExportOptions {
                only: Some(vec![id]),
                ..Default::default()
            },
        )
        .expect("o"),
    )
    .expect("d");
    assert!(one.width() < full.width() || one.height() < full.height());
    assert!(
        export_png(&Scene::default(), &ExportOptions::default()).is_none(),
        "nothing to draw"
    );
}

#[test]
fn svg_export_is_well_formed_and_themable() {
    let s = scene();
    let svg = export_svg(&s, &ExportOptions::default());
    assert!(svg.starts_with("<svg") || svg.starts_with("<?xml"));
    assert!(svg.trim_end().ends_with("</svg>"));
    assert!(svg.contains("<path"), "rough shapes are paths");
    assert!(svg.contains("<text"), "text elements are text");
    assert!(svg.contains("<image"), "images are embedded");
    // Tag balance: every opening tag is closed or self-closed.
    let mut stack: Vec<String> = Vec::new();
    let mut rest = svg.as_str();
    while let Some(i) = rest.find('<') {
        let tail = &rest[i..];
        let end = tail.find('>').expect("tag ends");
        let tag = &tail[1..end];
        rest = &tail[end + 1..];
        if tag.starts_with('?') || tag.starts_with('!') || tag.ends_with('/') {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            assert_eq!(stack.pop().as_deref(), Some(name.trim()), "balanced");
        } else {
            stack.push(tag.split_whitespace().next().unwrap_or("").to_owned());
        }
    }
    assert!(stack.is_empty(), "unclosed: {stack:?}");
    let dark = export_svg(
        &s,
        &ExportOptions {
            dark: true,
            ..Default::default()
        },
    );
    assert_ne!(svg, dark);
    assert_eq!(
        svg,
        export_svg(&s, &ExportOptions::default()),
        "deterministic"
    );
}

#[test]
fn text_is_escaped_in_svg() {
    let s = Scene::parse(r##"{"type":"excalidraw","elements":[{"id":"t","type":"text","x":0,"y":0,"width":80,"height":25,"text":"a<b & \"c\"","originalText":"a<b & \"c\"","fontSize":20,"fontFamily":1,"seed":1,"strokeColor":"#1e1e1e"}]}"##)
        .expect("parse");
    let svg = export_svg(&s, &ExportOptions::default());
    assert!(svg.contains("a&lt;b &amp;"), "{svg}");
    assert!(!svg.contains("a<b"));
}

#[test]
fn svg_export_only_embeds_inline_raster_images() {
    for url in [
        "https://example.com/x.png",
        "data:image/svg+xml;base64,PHN2Zy8+",
        "data:text/html;base64,AA==",
        "data:image/png,plain",
    ] {
        let text = format!(
            r#"{{"type":"excalidraw","elements":[{{"id":"i","type":"image","fileId":"f","width":10,"height":10}}],"files":{{"f":{{"id":"f","dataURL":"{url}"}}}}}}"#
        );
        let s = Scene::parse(&text).expect("parses");
        let svg = export_svg(&s, &ExportOptions::default());
        assert!(
            !svg.contains("<image") && !svg.contains("example.com"),
            "{url}"
        );
    }
}
