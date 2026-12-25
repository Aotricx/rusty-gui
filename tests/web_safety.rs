//! The browser host builds pages for people's terminals and chats, so it may only ever write
//! text into the document.
use std::{fs, path::Path};

const SINKS: [&str; 7] = [
    "innerHTML",
    "outerHTML",
    "insertAdjacentHTML",
    "document.write",
    "eval(",
    "new Function",
    "srcdoc",
];

#[test]
fn browser_modules_never_turn_text_into_markup_or_code() {
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
    let mut checked = Vec::new();
    for entry in fs::read_dir(&web).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "mjs") {
            let source = fs::read_to_string(&path).unwrap();
            for sink in SINKS {
                assert!(!source.contains(sink), "{} uses {sink}", path.display());
            }
            checked.push(path.file_name().unwrap().to_string_lossy().into_owned());
        }
    }
    for name in [
        "host.mjs",
        "access.mjs",
        "scene.mjs",
        "files.mjs",
        "media.mjs",
    ] {
        assert!(checked.iter().any(|c| c == name), "{name} was not checked");
    }
}

#[test]
fn the_application_page_ships_one_restrictive_policy() {
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("web");
    let headers = fs::read_to_string(web.join("_headers")).unwrap();
    let page = fs::read_to_string(web.join("index.html")).unwrap();
    let policy = page
        .split("http-equiv=\"Content-Security-Policy\" content=\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap();
    assert!(policy.starts_with("default-src 'none'; script-src 'self' 'wasm-unsafe-eval';"));
    assert!(!policy.contains("'unsafe-inline'"));
    assert!(headers.contains(&format!("{policy}; frame-ancestors 'none'")));
}
