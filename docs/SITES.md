# HTML websites

Use `rusty_gui::platform::site` for a public page or the server-rendered part of an app. It emits ordinary UTF-8 HTML. Browsers can navigate links, submit forms, expand details, search, print, and select text without any script. This matches the [HTML forms model](https://html.spec.whatwg.org/multipage/forms.html) and lets static content load independently of an interactive application.

## Export the example

```sh
RUSTY_GUI_LOCAL=1 ./scripts/dev.sh cargo run --example site -- .private/www/site.html
```

Serve `site.html` and `site.css` together in the same directory. The example's gallery form and links point to a sibling `index.html` running the portable gallery. The HTML page itself does not need WebAssembly. Its CSS tracks system appearance, keyboard focus, reduced motion, and forced colors. The icon paths come from the same vector commands that render on the desktop.

## Render on the server

```rust
use rusty_gui::platform::site::{Block, Field, InputType, InvalidUrl, Method, Page};

fn search_page(query: &str) -> Result<String, InvalidUrl> {
    let page = Page::new("Search", "Search projects", [
        Block::heading(1, "Search projects"),
        Block::paragraph(query),
        Block::form(Method::Get, "/search", [
            Field::input(InputType::Search, "q", "Project name").required(),
        ], "Find projects")?,
    ]).with_canonical("https://example.org/search")?;
    page.render_external("/assets/site.css")
}
```

Send the document as `text/html; charset=utf-8` and the result of `page.stylesheet()` as `text/css; charset=utf-8`. Reuse the CSS across requests with the same theme. A page with `with_theme(&theme)` uses that theme exclusively, so give different themes distinct stylesheet URLs. Use `render()` for a standalone HTML file with an embedded stylesheet.

- Pass plain text. The API escapes markup and attributes and accepts no raw HTML, CSS, or scripts.
- Links and images accept local paths or absolute HTTPS destinations with ASCII hostnames. Canonical metadata requires absolute HTTPS. Forms and stylesheets require local paths. Choose trusted destinations and percent-encode dynamic query components before passing a URL.
- Form handlers belong to the application. Validate inputs and access on the server. Supply and verify a per-session anti-forgery token for state changes where needed. Hidden inputs are visible to visitors.
- Use `Block::snapshot(&host.accessibility_tree().root)` to export read-only information from a mounted widget. Tables use their actual headings and mounted rows, including the current sort. For complete reports, supply every row directly from your data or expose pages of results. Only export data intended for the reader. Native event handlers do not transfer to static snapshots.
- Use a single level-one heading and unique section IDs. The page reserves `content` for the skip link. Use `Block::icon` beside a descriptive label. Give meaningful images alt text and dimensions.
