//! Excalidraw-compatible diagram editor.
//!
//! Live window: `cargo run --release --example diagram_editor [scene.excalidraw]`.
//! Audited 2x PNG: `cargo run --example diagram_editor -- --snapshot out.png [--light]
//! [--compact] [--select rect1,ell1] [--tool rectangle]`.
//! Exports: `--export-png out.png` and `--export-svg out.svg` render the scene without a window.

use std::{env, fs, process};

use rusty_gui::diagram::{DiagramEditor, ExportOptions, Scene, Tool, export_png, export_svg};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::{WindowConfig, run_window};

const FIXTURE: &str = include_str!("../tests/fixtures/diagram_scene.excalidraw");

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let source = match args
        .iter()
        .find(|a| !a.starts_with("--") && (a.ends_with(".excalidraw") || a.ends_with(".json")))
    {
        Some(path) => {
            fs::read_to_string(path).unwrap_or_else(|e| fail(&format!("cannot read {path}: {e}")))
        }
        None => FIXTURE.to_owned(),
    };
    let scene =
        Scene::parse(&source).unwrap_or_else(|e| fail(&format!("not an Excalidraw scene: {e}")));
    if let Some(path) = arg(&args, "--export-png") {
        let dark = args.iter().any(|a| a == "--dark");
        let png = export_png(
            &scene,
            &ExportOptions {
                dark,
                ..ExportOptions::default()
            },
        )
        .unwrap_or_else(|| fail("nothing to export"));
        fs::write(path, png).unwrap_or_else(|e| fail(&e.to_string()));
        return;
    }
    if let Some(path) = arg(&args, "--export-svg") {
        fs::write(path, export_svg(&scene, &ExportOptions::default()))
            .unwrap_or_else(|e| fail(&e.to_string()));
        return;
    }
    let light = args.iter().any(|a| a == "--light");
    let compact = args.iter().any(|a| a == "--compact");
    let theme = if light {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let mut editor = DiagramEditor::with_scene(scene);
    editor
        .state_mut()
        .set_clipboard(Box::new(SystemClipboard::new()));
    if let Some(path) = arg(&args, "--snapshot") {
        let (w, h) = if compact { (400, 760) } else { (1000, 640) };
        let mut host = HeadlessHost::new(editor, theme, w, h, 2., compact);
        host.layout();
        let st = host.widget.state_mut();
        st.wait_for_images();
        st.zoom_to_fit();
        st.pan_by(
            if compact { 0. } else { 150. },
            if compact { 60. } else { 0. },
        );
        if let Some(ids) = arg(&args, "--select") {
            st.set_selection(ids.split(',').map(str::to_owned).collect());
        }
        if let Some(name) = arg(&args, "--tool") {
            if let Some(t) = Tool::ALL
                .iter()
                .find(|t| t.label().eq_ignore_ascii_case(&name))
            {
                st.set_tool(*t);
            }
        }
        let findings = host.audit();
        if !findings.is_empty() {
            fail(&format!("audit failed: {findings:?}"));
        }
        host.render_to_png(&path)
            .unwrap_or_else(|e| fail(&e.to_string()));
        return;
    }
    let config = WindowConfig::desktop("Diagrams", 1100, 720, theme);
    if let Err(e) = run_window(config, editor) {
        fail(&e.to_string());
    }
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    process::exit(1);
}
