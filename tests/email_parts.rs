//! Hosts decide which image references to resolve and which quotes to show.
use rusty_gui::widgets::email::{BodyPart, ImageReference, body_parts};

#[test]
fn fragments_keep_order_and_distinguish_content_ids_from_web_addresses() {
    let parts = body_parts(
        r#"<p>Before <img src="CID:chart@example.com" alt="Chart &amp; key">after</p>
        <blockquote><img src="https://example.com/a?x=1&amp;y=2"><a href="https://other.example/">example.com</a></blockquote>
        <style>hidden</style><script>hidden</script><img src="relative.png" alt="Local"><img src="javascript:bad"><img alt="Missing"><img src='unfinished"#,
    );
    assert!(matches!(&parts[0],BodyPart::Text(doc) if format!("{doc:?}").contains("Before")));
    assert!(
        matches!(&parts[1],BodyPart::Image{source:ImageReference::Embedded(id),alt} if id=="chart@example.com" && alt=="Chart & key")
    );
    assert!(matches!(&parts[2],BodyPart::Text(doc) if format!("{doc:?}").contains("after")));
    assert!(matches!(parts[3], BodyPart::QuoteStart));
    assert!(
        matches!(&parts[4],BodyPart::Image{source:ImageReference::Web(url),..} if url=="https://example.com/a?x=1&y=2")
    );
    assert!(
        matches!(&parts[5],BodyPart::Text(doc) if format!("{doc:?}").contains("(other.example)"))
    );
    assert!(matches!(parts[6], BodyPart::QuoteEnd));
    for (part, expected) in parts[7..10].iter().zip(["Local", "", "Missing"]) {
        assert!(
            matches!(part,BodyPart::Image{source:ImageReference::Unavailable,alt} if alt==expected)
        );
    }
    assert!(matches!(parts.last(), Some(BodyPart::Omitted)));
}

#[test]
fn body_and_fragment_limits_report_omission_and_close_nested_quotes() {
    assert!(body_parts("").is_empty());
    for input in [
        "<img>".repeat(100_000),
        "é→　".repeat(100_000),
        "<".repeat(1_000_000),
    ] {
        let parts = body_parts(&format!("<blockquote><blockquote>{input}"));
        assert!(matches!(
            parts[parts.len() - 3..],
            [BodyPart::Omitted, BodyPart::QuoteEnd, BodyPart::QuoteEnd]
        ));
    }
}
