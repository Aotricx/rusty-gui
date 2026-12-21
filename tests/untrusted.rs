//! The shared rules for text from outside the app.

use rusty_gui::untrusted::*;

#[test]
fn links_allow_web_mail_and_relative_targets_only() {
    for ok in [
        "https://example.com/a?b#c",
        "HTTP://example.com",
        "mailto:ada@example.com",
        "docs/page.html",
        "/a:b",
        "?next=https://example.com",
    ] {
        assert!(is_safe_link(ok), "{ok}");
    }
    for bad in [
        "",
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "java\tscript:alert(1)",
        "\u{1}javascript:alert(1)",
        " javascript:alert(1)",
        "data:text/html,x",
        "vbscript:x",
        "file:///etc/passwd",
        "//evil.example/x",
        "https:\\\\evil.example",
        "https://example.com/\u{202E}gpj.exe",
    ] {
        assert!(!is_safe_link(bad), "{bad:?}");
        assert!(!is_safe_web_link(bad), "{bad:?}");
    }
    assert!(!is_safe_web_link("docs/page.html"));
    assert!(is_safe_web_link("mailto:ada@example.com"));
}

#[test]
fn a_host_is_the_one_the_network_connects_to() {
    for (url, host) in [
        ("https://google.com@evil.example/", Some("evil.example")),
        ("https://a:b@evil.example:8443/x", Some("evil.example")),
        ("https://evil.example?@google.com", Some("evil.example")),
        ("http://[2001:db8::1]:80/", Some("2001:db8::1")),
        ("javascript:x://google.com", None),
        ("mailto:a@b.example", None),
        ("https:///x", None),
    ] {
        assert_eq!(display_host(url), host, "{url}");
    }
}

#[test]
fn shown_text_reveals_what_would_reorder_or_hide_it() {
    assert_eq!(
        display_text("invoice\u{202E}fdp.exe"),
        "invoice<U+202E>fdp.exe"
    );
    assert_eq!(display_text("a\u{1b}[2Kb\u{0}"), "a<U+001B>[2Kb<U+0000>");
    let plain = "two\nlines\tand 👩‍💻 é";
    assert!(matches!(
        display_text(plain),
        std::borrow::Cow::Borrowed(t) if t == plain
    ));
}

#[test]
fn names_cannot_leave_their_folder() {
    for bad in ["", ".", "..", "a/b", "../..", "a\\b", "a\0", "x\u{202E}y"] {
        assert!(!is_path_component(bad), "{bad:?}");
    }
    assert!(is_path_component("..notes") && is_path_component("é 1.txt"));
    for (suggested, name) in [
        ("..\\..\\x.txt", "x.txt"),
        ("../../.bashrc", "bashrc"),
        ("a:b\"c.txt", "a_b_c.txt"),
        ("..", "download"),
        ("", "download"),
        ("report.pdf. ", "report.pdf"),
    ] {
        assert_eq!(safe_file_name(suggested), name, "{suggested:?}");
    }
    let long = safe_file_name(&format!("{}.pdf", "é".repeat(300)));
    assert!(long.len() <= 200 && long.ends_with("é.pdf"), "{long}");
}
