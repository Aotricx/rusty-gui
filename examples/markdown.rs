//! Review a small code change with an interactive verification checklist.
use rusty_gui::{
    Theme, WindowConfig, platform::headless::HeadlessHost, run_window,
    widgets::markdown::MarkdownView,
};

pub(crate) const REVIEW: &str = r#"# Retry failed downloads
I found the delay in **fetch_asset**. It retries every request immediately, even when the server asks us to wait. Use `Retry-After` first, then fall back to *exponential backoff*. See the [HTTP reference](https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers/Retry-After).

> **Keep a ceiling.** After the third retry, return the last error so the caller can decide what to do.

## Proposed delay
```rust
fn delay_ms(attempt: u32) -> u64 {
    // Start at 250 ms and double on each retry.
    250 * 2_u64.pow(attempt.min(2))
}
```

| Attempt | Delay | Elapsed |
| :--- | :---: | ---: |
| First retry | 250 ms | 250 ms |
| Second retry | 500 ms | 750 ms |
| Final retry | 1,000 ms | 1,750 ms |

## Client configuration
```json
{ "max_retries": 3, "respect_retry_after": true }
```

```diff
- let wait = 0;
+ let wait = retry_after_ms.unwrap_or_else(|| delay_ms(attempt));
```

---

### Verification
- [x] Check the default delay sequence.
- [ ] Simulate a server-provided delay.
- [ ] Confirm cancellation stops pending retries."#;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let view = MarkdownView::new(REVIEW);
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let path = args.get(i + 1).ok_or("missing snapshot path")?;
        let mut host = HeadlessHost::new(view, theme, 680, 980, 2., false);
        let findings = host.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        host.render_to_png(path)?;
    } else {
        run_window(
            WindowConfig::desktop("Markdown review", 680, 760, theme),
            view,
        )?;
    }
    Ok(())
}
