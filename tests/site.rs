//! Static and server-rendered content stays usable without the interactive runtime.
use rusty_gui::platform::{
    headless::HeadlessHost,
    site::{Block, Field, InputType, Method, Page},
};
use rusty_gui::{Slider, Table, TableColumn, TableRow, Theme};

#[test]
fn escapes_content_attributes_and_metadata() {
    let payload = "</title><script>alert('x')</script>&\"";
    let html = Page::new(
        payload,
        payload,
        [
            Block::heading(1, payload),
            Block::link(payload, "/docs?a=1&b=2").unwrap(),
            Block::details(payload, [Block::paragraph(payload)]),
            Block::form(
                Method::Post,
                "/send",
                [
                    Field::input(InputType::Email, payload, payload).required(),
                    Field::select("view", payload, [(payload, payload)]),
                    Field::hidden("csrf", payload),
                ],
                payload,
            )
            .unwrap(),
        ],
    )
    .with_language("fr")
    .with_canonical("https://example.org/a")
    .unwrap()
    .render();
    let escaped = "&lt;/title&gt;&lt;script&gt;alert(&#39;x&#39;)&lt;/script&gt;&amp;&quot;";
    assert!(html.matches(escaped).count() >= 10);
    for fragment in [
        "<!doctype html>",
        "lang=\"fr\"",
        "href=\"/docs?a=1&amp;b=2\"",
        "<main id=\"content\"",
        "href=\"#content\"",
        "<details><summary>",
        "rel=\"canonical\" href=\"https://example.org/a\"",
        "method=\"post\"",
        "type=\"email\"",
        " required",
        "type=\"hidden\"",
        "<label>",
        "<select",
    ] {
        assert!(html.contains(fragment), "{fragment}");
    }
    assert!(!html.contains("<script"));
}

#[test]
fn rejects_active_or_ambiguous_urls_and_external_form_posts() {
    for url in [
        "",
        "javascript:alert(1)",
        "jAvA\nscript:alert(1)",
        " javascript:x",
        "data:text/html,X",
        "//example.org",
        "/\\example.org",
        "\\example.org",
        "https:///foo",
        "https://x@y/",
        "https://",
        "http://example.org",
        "vbscript:1",
        "file:/foo",
        "/path\0",
        "&#106;avascript:1",
    ] {
        assert!(Block::link("X", url).is_err(), "{url:?}");
        assert!(Block::image("X", url, 320, 220).is_err());
        assert!(Block::form(Method::Get, url, [], "Go").is_err());
    }
    for url in [
        "./index.html",
        "#name",
        "/docs",
        "../dir?k=a:b",
        "docs/x",
        "?q=a:b",
        "https://example.org/test",
    ] {
        assert!(Block::link("Go", url).is_ok());
    }
    assert!(Block::form(Method::Post, "https://example.org", [], "Go").is_err());
    assert!(
        Page::new("Title", "Description", [])
            .with_canonical("./")
            .is_err()
    );
}

#[test]
fn projects_existing_semantics_in_both_layouts_and_modes() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let table = Table::new(
                vec![
                    TableColumn::new("id", "Item"),
                    TableColumn::new("price", "Price"),
                ],
                vec![TableRow::new("a", vec!["<Tea>".into(), "$3".into()])],
            )
            .with_label("Menu");
            let width = if compact { 390 } else { 1024 };
            let mut host = HeadlessHost::new(table, theme.clone(), width, 360, 2., compact);
            let mut range = HeadlessHost::new(
                Slider::new(0., 10., 4.).with_label("Amount"),
                theme.clone(),
                width,
                100,
                2.,
                compact,
            );
            assert!(host.audit().is_empty(), "{:?}", host.audit());
            assert!(range.audit().is_empty(), "{:?}", range.audit());
            let html = Page::new(
                "Menu",
                "Drink prices",
                [
                    Block::snapshot(&host.accessibility_tree().root),
                    Block::snapshot(&range.accessibility_tree().root),
                ],
            )
            .with_theme(&theme)
            .render();
            for s in [
                "<caption>Menu</caption>",
                "<th scope=\"col\">Item</th>",
                "<td>&lt;Tea&gt;</td>",
                "<td>$3</td>",
                "Amount",
                "value=\"4\"",
                ":focus-visible",
                "prefers-reduced-motion",
                &theme.palette.bg.to_hex(),
            ] {
                assert!(html.contains(s), "{s}");
            }
            assert_eq!(html.matches("&lt;Tea&gt;").count(), 1);
            assert!(!html.contains("prefers-color-scheme"));
        }
    }
}

#[test]
fn system_themes_can_ship_as_cacheable_css() {
    let page = Page::new("Gallery", "Explore", [Block::paragraph("Welcome")]);
    assert!(page.stylesheet().contains("prefers-color-scheme: dark"));
    let html = page.render_external("./design.css").unwrap();
    assert!(!html.contains("<style"));
    assert!(html.contains("rel=\"stylesheet\" href=\"./design.css\""));
    assert!(page.render_external("//example.org").is_err());
}

#[path = "../examples/site.rs"]
mod example;

#[test]
fn example_links_to_all_gallery_sections_without_a_script() {
    let markup = example::site()
        .unwrap()
        .render_external("./site.css")
        .unwrap();
    assert!(markup.contains(r#"<form method="get" action="./index.html">"#));
    assert_eq!(markup.matches("<option ").count(), 20);
    for key in [
        "themes",
        "controls",
        "surfaces",
        "data",
        "overlays",
        "composers",
        "files",
        "calendar",
        "email",
        "runs",
        "desktop",
        "code",
        "browser",
        "characters",
        "workbench",
        "media",
        "voice",
        "figures",
        "fields",
        "guides",
    ] {
        assert!(markup.contains(&format!(r#"<option value="{key}">"#)));
    }
    assert_eq!(markup.matches("<h1>").count(), 1);
    assert!(markup.contains("<svg aria-hidden=\"true\""));
    assert!(markup.contains("<path d=\"M"));
    assert!(!markup.contains("<script"));
    assert!(!markup.contains(" style="));
    assert!(!markup.contains("wasm"));
    let _entry = example::main;
}

#[test]
fn keyboard_and_adaptive_site_styles_follow_theme() {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    theme.focus_width = 3.;
    theme.focus_offset = 4.;
    let page = Page::new("Site", "Site", [Block::code("long words")]).with_theme(&theme);
    let css = page.stylesheet();
    assert!(css.contains("--ring:3px") && css.contains("--offset:4px"));
    assert!(css.contains("--speed:0ms"));
    assert!(css.contains(&format!(
        "--strong:{}",
        theme.palette.field_border(false).to_hex()
    )));
    assert!(css.contains(&format!(
        "--field-hover:{}",
        theme.palette.field_border(true).to_hex()
    )));
    assert!(css.contains("--input-stroke:2.25px"));
    assert!(css.contains("forced-colors:active") && css.contains("ButtonText"));
    assert!(css.contains("white-space:pre-wrap"));
}

#[test]
fn the_content_security_policy_allows_exactly_the_inline_stylesheet() {
    let page = Page::new("T", "D", [Block::paragraph("x")]);
    let html = page.render();
    let style = html
        .split_once("<style>")
        .and_then(|(_, rest)| rest.split_once("</style>"))
        .map(|(style, _)| style)
        .unwrap();
    let hash = rusty_gui::ipc::base64_encode(&rusty_gui::crypto::sha256(style.as_bytes()));
    let policy = page.content_security_policy();
    assert!(policy.contains(&format!("'sha256-{hash}'")), "{policy}");
    assert!(policy.starts_with("default-src 'none'"));
    assert!(!policy.contains("unsafe-inline"));
    assert!(!html.contains("style=\""));
}
