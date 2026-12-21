//! URL parsing and reference resolution used by the HTTPS, SSE and WebSocket clients.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use rusty_gui::net::{Scheme, Url};

#[test]
fn parses_defaults_ports_and_paths() {
    let u = Url::parse("https://Example.COM/a/b?x=1#frag").unwrap();
    assert_eq!(
        (u.scheme, u.host.as_str(), u.port, u.path.as_str()),
        (Scheme::Https, "example.com", 443, "/a/b?x=1")
    );
    assert_eq!(u.to_string(), "https://example.com/a/b?x=1");
    let u = Url::parse("http://127.0.0.1:8080").unwrap();
    assert_eq!((u.port, u.path.as_str()), (8080, "/"));
    assert_eq!(u.host_header(), "127.0.0.1:8080");
    let u = Url::parse("wss://relay.example/v1/host?token=abc").unwrap();
    assert!(u.scheme.is_secure());
    assert_eq!(u.host_header(), "relay.example");
    let u = Url::parse("http://host?q=1").unwrap();
    assert_eq!(u.path, "/?q=1");
    let u = Url::parse("https://[::1]:9443/x").unwrap();
    assert_eq!((u.host.as_str(), u.port), ("::1", 9443));
    assert_eq!(u.host_header(), "[::1]:9443");
}

#[test]
fn rejects_malformed_urls() {
    for bad in [
        "example.com/x",
        "ftp://example.com/",
        "https://user:pw@example.com/",
        "https:///path",
        "https://exa mple.com/",
        "https://example.com:0/",
        "https://example.com:99999/",
        "https://example.com:80a/",
        "https://example.com/a b",
        "https://[::1/x",
        "https://ex\r\nample.com/",
    ] {
        assert!(Url::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn resolves_references() {
    let base = Url::parse("https://a.example/dir/page?x=1").unwrap();
    assert_eq!(
        base.join("other").unwrap().to_string(),
        "https://a.example/dir/other"
    );
    assert_eq!(
        base.join("/root").unwrap().to_string(),
        "https://a.example/root"
    );
    assert_eq!(
        base.join("../up").unwrap().to_string(),
        "https://a.example/up"
    );
    assert_eq!(
        base.join("./here/").unwrap().to_string(),
        "https://a.example/dir/here/"
    );
    assert_eq!(
        base.join("?y=2").unwrap().to_string(),
        "https://a.example/dir/page?y=2"
    );
    assert_eq!(
        base.join("//b.example/z").unwrap().to_string(),
        "https://b.example/z"
    );
    assert_eq!(
        base.join("http://c.example:81/q#f").unwrap().to_string(),
        "http://c.example:81/q"
    );
    assert!(base.join("/a b").is_err());
    // A URL inside the query does not make the reference absolute.
    for (reference, resolved) in [
        (
            "/login?next=https://x/",
            "https://a.example/login?next=https://x/",
        ),
        (
            "login?next=https://x/",
            "https://a.example/dir/login?next=https://x/",
        ),
        (
            "?next=https://x/",
            "https://a.example/dir/page?next=https://x/",
        ),
    ] {
        assert_eq!(base.join(reference).unwrap().to_string(), resolved);
    }
    assert!(base.join("mailto:a@b.example").is_err());
}

#[test]
fn origin_comparison_covers_scheme_host_and_port() {
    let a = Url::parse("https://a.example/x").unwrap();
    assert!(a.same_origin(&Url::parse("https://a.example:443/y").unwrap()));
    assert!(!a.same_origin(&Url::parse("https://a.example:8443/y").unwrap()));
    assert!(!a.same_origin(&Url::parse("https://b.example/y").unwrap()));
    assert!(!a.same_origin(&Url::parse("http://a.example:443/y").unwrap()));
}
