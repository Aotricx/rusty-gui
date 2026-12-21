//! Semantic HTML for static export or server-side rendering. Text and attributes
//! are escaped at construction. No JavaScript, WASM, browser host or build-time
//! dependencies are needed to read the page or submit its forms.
//!
//! ```
//! use rusty_gui::platform::site::{Block, Page, InvalidUrl};
//! let page = Page::new("Projects", "Browse projects", [
//!     Block::heading(1, "Projects"),
//!     Block::link("Open workspace", "/workspace")?,
//! ]);
//! assert!(page.render().contains("<h1>Projects</h1>"));
//! # Ok::<(), InvalidUrl>(())
//! ```

mod snapshot;
mod style;

use crate::Theme;
use std::fmt::{self, Write};

/// A destination fell outside the supported URL policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidUrl;

impl fmt::Display for InvalidUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected a local path, or an absolute HTTPS URL where permitted")
    }
}

impl std::error::Error for InvalidUrl {}

// Reject controls before scheme detection, since the browser strips tabs, CR and LF.
// Backslashes are also path separators in HTTP(S) URLs. No entity decoding occurs
// here: escape() encodes literal ampersands once at the HTML boundary.
fn safe_characters(url: &str) -> bool {
    !url.is_empty()
        && !url.starts_with("&#")
        && !url.contains(['\\', '"', '<', '>'])
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn local(url: &str) -> bool {
    safe_characters(url)
        && !url.starts_with("//")
        && !url
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|s| s.contains(':'))
}

fn absolute(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = authority
        .split_once(':')
        .map_or((authority, None), |(h, p)| (h, Some(p)));
    !host.is_empty()
        && host.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        && port.is_none_or(|p| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok())
        && safe_characters(url)
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            '\0' => out.push('\u{fffd}'),
            _ => out.push(ch),
        }
    }
    out
}

/// Form submission method. Forms always submit to a relative or root-relative path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Query parameters, suitable for navigable search results.
    Get,
    /// URL-encoded request body for a server-side handler.
    Post,
}

/// Native browser controls with platform keyboard and validation support.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputType {
    /// Single-line free text.
    Text,
    /// Query with platform search affordances.
    Search,
    /// Email address.
    Email,
    /// Numeric entry.
    Number,
    /// Calendar date.
    Date,
    /// Boolean choice. A checked box submits `on`.
    Checkbox,
}

/// One named form control. Visible controls carry an implicit HTML label.
#[derive(Debug, Clone)]
pub struct Field(String);

impl Field {
    /// Creates a labeled input.
    #[must_use]
    pub fn input(kind: InputType, name: &str, label: &str) -> Self {
        let kind = match kind {
            InputType::Text => "text",
            InputType::Search => "search",
            InputType::Email => "email",
            InputType::Number => "number",
            InputType::Date => "date",
            InputType::Checkbox => "checkbox",
        };
        Self(format!(
            r#"<label>{}<input type="{kind}" name="{}"></label>"#,
            escape(label),
            escape(name)
        ))
    }

    /// Creates a multiline input.
    #[must_use]
    pub fn textarea(name: &str, label: &str) -> Self {
        Self(format!(
            r#"<label>{}<textarea name="{}"></textarea></label>"#,
            escape(label),
            escape(name)
        ))
    }

    /// Creates a native picker from (submitted value, visible label) pairs.
    #[must_use]
    pub fn select<'a>(
        name: &str,
        label: &str,
        choices: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let mut out = format!(
            r#"<label>{}<select name="{}">"#,
            escape(label),
            escape(name)
        );
        for (value, text) in choices {
            let _ = write!(
                out,
                r#"<option value="{}">{}</option>"#,
                escape(value),
                escape(text)
            );
        }
        out.push_str("</select></label>");
        Self(out)
    }

    /// Adds a hidden parameter. Its value is visible in the page source.
    #[must_use]
    pub fn hidden(name: &str, value: &str) -> Self {
        Self(format!(
            r#"<input type="hidden" name="{}" value="{}">"#,
            escape(name),
            escape(value)
        ))
    }

    /// Enables native required validation for visible controls.
    #[must_use]
    pub fn required(mut self) -> Self {
        if self.0.starts_with("<label>") {
            self.0 = self.0.replacen(" name=\"", " required name=\"", 1);
        }
        self
    }
}

fn join(children: impl IntoIterator<Item = Block>) -> String {
    children.into_iter().map(|b| b.0).collect()
}

/// Composable flow content. The inner markup is private to keep user-supplied text inert.
#[derive(Debug, Clone)]
pub struct Block(String);

impl Block {
    /// A heading with the level constrained to the HTML range.
    #[must_use]
    pub fn heading(level: u8, text: &str) -> Self {
        let n = level.clamp(1, 6);
        Self(format!("<h{n}>{}</h{n}>", escape(text)))
    }

    /// Plain paragraph.
    #[must_use]
    pub fn paragraph(text: &str) -> Self {
        Self(format!("<p>{}</p>", escape(text)))
    }

    /// Short supporting label above a heading.
    #[must_use]
    pub fn eyebrow(text: &str) -> Self {
        Self(format!(r#"<p class="eyebrow">{}</p>"#, escape(text)))
    }

    /// A preformatted, selectable code sample.
    #[must_use]
    pub fn code(text: &str) -> Self {
        Self(format!("<pre><code>{}</code></pre>", escape(text)))
    }

    /// Link to a relative path, fragment, query, or HTTPS address.
    pub fn link(label: &str, href: &str) -> Result<Self, InvalidUrl> {
        if !local(href) && !absolute(href) {
            return Err(InvalidUrl);
        }
        Ok(Self(format!(
            r#"<a href="{}">{}</a>"#,
            escape(href),
            escape(label)
        )))
    }

    /// Responsive image with reserved aspect ratio. Pass empty alt text only for decoration.
    pub fn image(alt: &str, src: &str, width: u32, height: u32) -> Result<Self, InvalidUrl> {
        if !local(src) && !absolute(src) {
            return Err(InvalidUrl);
        }
        Ok(Self(format!(
            r#"<img alt="{}" src="{}" width="{width}" height="{height}">"#,
            escape(alt),
            escape(src)
        )))
    }

    /// Named navigation landmark.
    #[must_use]
    pub fn navigation(label: &str, children: impl IntoIterator<Item = Block>) -> Self {
        Self(format!(
            r#"<nav aria-label="{}">{}</nav>"#,
            escape(label),
            join(children)
        ))
    }

    /// Fragment destination. Use a unique identifier without whitespace, other than `content`.
    #[must_use]
    pub fn section(id: &str, children: impl IntoIterator<Item = Block>) -> Self {
        Self(format!(
            r#"<section id="{}">{}</section>"#,
            escape(id),
            join(children)
        ))
    }

    /// Native disclosure, operated by keyboard or pointer.
    #[must_use]
    pub fn details(summary: &str, children: impl IntoIterator<Item = Block>) -> Self {
        Self(format!(
            "<details><summary>{}</summary>{}</details>",
            escape(summary),
            join(children)
        ))
    }

    /// Vertical stack with theme spacing.
    #[must_use]
    pub fn stack(children: impl IntoIterator<Item = Block>) -> Self {
        Self(format!(r#"<div class="stack">{}</div>"#, join(children)))
    }

    /// Wrapping layout with auto-fit columns at wider viewports.
    #[must_use]
    pub fn grid(children: impl IntoIterator<Item = Block>) -> Self {
        Self(format!(r#"<div class="grid">{}</div>"#, join(children)))
    }

    /// Framed content group.
    #[must_use]
    pub fn card(children: impl IntoIterator<Item = Block>) -> Self {
        Self(format!(r#"<div class="card">{}</div>"#, join(children)))
    }

    /// Native form using local navigation and one submit button.
    pub fn form(
        method: Method,
        action: &str,
        fields: impl IntoIterator<Item = Field>,
        submit: &str,
    ) -> Result<Self, InvalidUrl> {
        if !local(action) {
            return Err(InvalidUrl);
        }
        let method = match method {
            Method::Get => "get",
            Method::Post => "post",
        };
        let fields: String = fields.into_iter().map(|f| f.0).collect();
        Ok(Self(format!(
            r#"<form method="{method}" action="{}">{fields}<button type="submit">{}</button></form>"#,
            escape(action),
            escape(submit)
        )))
    }
}

/// A complete document. By default, colors track the visitor's system appearance.
#[derive(Debug, Clone)]
pub struct Page {
    title: String,
    description: String,
    language: String,
    canonical: Option<String>,
    theme: Option<Theme>,
    header: String,
    main: String,
    footer: String,
}

impl Page {
    /// Creates the document body and metadata.
    #[must_use]
    pub fn new(title: &str, description: &str, main: impl IntoIterator<Item = Block>) -> Self {
        Self {
            title: escape(title),
            description: escape(description),
            language: "en".into(),
            canonical: None,
            theme: None,
            header: String::new(),
            main: join(main),
            footer: String::new(),
        }
    }

    /// Sets the page language using a BCP 47 tag.
    #[must_use]
    pub fn with_language(mut self, tag: &str) -> Self {
        self.language = escape(tag);
        self
    }

    /// Sets an absolute HTTPS canonical URL.
    pub fn with_canonical(mut self, url: &str) -> Result<Self, InvalidUrl> {
        if !absolute(url) {
            return Err(InvalidUrl);
        }
        self.canonical = Some(escape(url));
        Ok(self)
    }

    /// Pins a generated theme, overriding system light and dark colors.
    #[must_use]
    pub fn with_theme(mut self, theme: &Theme) -> Self {
        self.theme = Some(theme.clone());
        self
    }

    /// Adds the top banner landmark.
    #[must_use]
    pub fn with_header(mut self, blocks: impl IntoIterator<Item = Block>) -> Self {
        self.header = join(blocks);
        self
    }

    /// Adds the bottom content information landmark.
    #[must_use]
    pub fn with_footer(mut self, blocks: impl IntoIterator<Item = Block>) -> Self {
        self.footer = join(blocks);
        self
    }

    /// Self-contained UTF-8 HTML document with embedded style rules.
    #[must_use]
    pub fn render(&self) -> String {
        self.document(&format!("<style>{}</style>", self.stylesheet()))
    }

    /// A `Content-Security-Policy` header value for [`Self::render`]: nothing loads or
    /// runs except this page's own stylesheet (allowed by its SHA-256), images from this
    /// site or over HTTPS, and forms posting back to this site. It also suits
    /// [`Self::render_external`] when the stylesheet is served from the same site.
    #[must_use]
    pub fn content_security_policy(&self) -> String {
        let hash = crate::ipc::base64_encode(&crate::crypto::sha256(self.stylesheet().as_bytes()));
        format!(
            "default-src 'none'; style-src 'self' 'sha256-{hash}'; img-src 'self' https:; \
             form-action 'self'; base-uri 'none'; frame-ancestors 'none'"
        )
    }

    /// HTML for a strict policy with external CSS. Serve [`Self::stylesheet`] at `path`.
    pub fn render_external(&self, path: &str) -> Result<String, InvalidUrl> {
        if !local(path) {
            return Err(InvalidUrl);
        }
        Ok(self.document(&format!(
            r#"<link rel="stylesheet" href="{}">"#,
            escape(path)
        )))
    }

    fn document(&self, style: &str) -> String {
        let mut html = format!(
            r#"<!doctype html>
<html lang="{}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>{}</title><meta name="description" content="{}">"#,
            self.language, self.title, self.description
        );
        if let Some(url) = &self.canonical {
            let _ = write!(html, r#"<link rel="canonical" href="{url}">"#);
        }
        let _ = write!(
            html,
            r##"{style}</head><body><a class="skip" href="#content">Skip to content</a>"##
        );
        if !self.header.is_empty() {
            let _ = write!(html, "<header>{}</header>", self.header);
        }
        let _ = write!(
            html,
            r#"<main id="content" tabindex="-1">{}</main>"#,
            self.main
        );
        if !self.footer.is_empty() {
            let _ = write!(html, "<footer>{}</footer>", self.footer);
        }
        html.push_str("</body></html>\n");
        html
    }
}
