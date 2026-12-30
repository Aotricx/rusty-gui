//! Site components written as fenced blocks: live demos, figures, cards and token views.
use crate::markdown::{self, Passage, escaped, inline_html, plain};
use crate::site::image_size;
use crate::tokens;
use crate::{Cx, gallery};
use rusty_gui::markdown::{Block, Inline, parse};
use rusty_gui::{BUILTIN_PRESETS, CornerStyle, DATA_PALETTE_LEN, IconName, Theme, ThemeMode};
use std::fmt::Write;
use std::fs;

/// One row of the widget picker in the builder's guide.
#[derive(Clone, Debug)]
pub struct Entry {
    /// What the reader wants to build.
    pub need: Vec<Inline>,
    /// Types named in the row, or functions when it names no type.
    pub names: Vec<String>,
    /// Constructors and methods worth knowing.
    pub usage: Vec<Inline>,
}

/// Leading identifier of a code span: `Popover` for `Popover<T, C>` or `Popover::new(anchor)`.
fn leading_name(code: &str) -> &str {
    let end = code
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(code.len());
    &code[..end]
}

/// Code spans of a cell. A name is often a link to its example.
fn codes<'a>(parts: &'a [Inline], out: &mut Vec<&'a str>) {
    for part in parts {
        match part {
            Inline::Code(code) => out.push(code),
            Inline::Link { label, .. } => codes(label, out),
            _ => {}
        }
    }
}

/// Names for a picker row. A cell that also lists calls becomes part of the usage text.
fn entry(need: &[Inline], widget: &[Inline], usage: &[Inline]) -> Entry {
    let mut spans = Vec::new();
    codes(widget, &mut spans);
    let is_type = |name: &&str| name.starts_with(|c: char| c.is_ascii_uppercase());
    let mut names: Vec<String> = Vec::new();
    let types = spans.iter().map(|code| leading_name(code)).filter(is_type);
    let functions = spans.iter().map(|code| leading_name(code));
    let chosen: Vec<&str> = if spans.iter().any(|code| is_type(&leading_name(code))) {
        types.collect()
    } else {
        functions.collect()
    };
    for name in chosen {
        if !name.is_empty() && !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    // `Scrollable<W>` is still just a name. `FileBrowser::lazy(root)` is a call worth showing.
    let calls = spans
        .iter()
        .any(|code| code.contains('(') || code.contains("::"));
    let mut text = Vec::new();
    if calls {
        text.extend_from_slice(widget);
        if !usage.is_empty() {
            text.push(Inline::Text(". ".to_owned()));
        }
    }
    text.extend_from_slice(usage);
    Entry {
        need: need.to_vec(),
        names,
        usage: text,
    }
}

/// A titled group of picker rows.
#[derive(Clone, Debug)]
pub struct Category {
    /// Heading of the group.
    pub title: String,
    /// Rows in source order.
    pub entries: Vec<Entry>,
}

/// The guide that holds the widget picker.
pub const GUIDE: &str = "docs/AI-GUIDE.md";

/// Reads the widget picker tables from the builder's guide.
pub fn catalog(guide: &str) -> Vec<Category> {
    let mut categories = Vec::new();
    let mut inside = false;
    let mut title = None;
    for block in &parse(guide).blocks {
        match block {
            Block::Heading { level: 2, content } => {
                inside = plain(content).contains("Widget Picker");
                title = None;
            }
            Block::Heading { level: 3, content } if inside => title = Some(plain(content)),
            Block::Table { rows, .. } if inside => {
                let Some(title) = title.take() else {
                    continue;
                };
                let entries = rows
                    .iter()
                    .filter_map(|row| match row.as_slice() {
                        [need, widget, usage, ..] => Some(entry(need, widget, usage)),
                        [need, widget] => Some(entry(need, widget, &[])),
                        _ => None,
                    })
                    .collect();
                categories.push(Category { title, entries });
            }
            _ => {}
        }
    }
    categories
}

/// `key: value` lines of a component body.
struct Fields<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Fields<'a> {
    fn parse(body: &'a str) -> Self {
        Self(
            body.lines()
                .filter_map(|line| line.split_once(':'))
                .map(|(key, value)| (key.trim(), value.trim()))
                .collect(),
        )
    }

    fn get(&self, key: &str) -> Option<&'a str> {
        self.0
            .iter()
            .find(|(name, value)| *name == key && !value.is_empty())
            .map(|(_, value)| *value)
    }
}

const MODES: [&str; 2] = ["dark", "light"];

impl Cx<'_> {
    /// Finds a generated image by name, preferring the smaller format.
    fn image(&mut self, folder: &str, name: &str) -> Option<(String, u32, u32)> {
        for extension in ["webp", "png", "gif"] {
            let relative = format!("assets/{folder}/{name}.{extension}");
            if let Some((width, height)) = image_size(&self.site.out.join(&relative)) {
                return Some((format!("{}{relative}", self.root), width, height));
            }
        }
        None
    }

    /// A screenshot in both appearances. The style sheet shows the one that matches the page.
    fn shots(&mut self, name: &str, alt: &str, eager: bool, narrow: bool) -> String {
        let mut html = String::new();
        for mode in MODES {
            let Some((src, width, height)) = self.image("shots", &format!("{name}-{mode}")) else {
                self.missing(format!("screenshot `{name}-{mode}`"));
                continue;
            };
            let _ = write!(html, "<picture class=\"shot shot--{mode}\">");
            let compact = self
                .image("shots", &format!("{name}-{mode}-compact"))
                .filter(|_| narrow);
            if let Some((small, w, h)) = compact {
                let _ = write!(
                    html,
                    "<source media=\"(max-width: 640px)\" srcset=\"{small}\" width=\"{w}\" \
                     height=\"{h}\">"
                );
            }
            let loading = if eager {
                "fetchpriority=\"high\""
            } else {
                "loading=\"lazy\""
            };
            let _ = write!(
                html,
                "<img src=\"{src}\" width=\"{width}\" height=\"{height}\" alt=\"{}\" {loading} \
                 decoding=\"async\"></picture>",
                escaped(alt)
            );
        }
        html
    }

    fn caption(&mut self, fields: &Fields<'_>) -> String {
        match fields.get("caption") {
            Some(text) => format!(
                "<figcaption>{}</figcaption>",
                markdown::render_inline(text, self)
            ),
            None => String::new(),
        }
    }

    /// The gallery running in the page, with a screenshot until it starts.
    fn demo(&mut self, body: &str) -> String {
        let fields = Fields::parse(body);
        let route = fields.get("route").unwrap_or("controls");
        if route == "workplace" {
            let wide = self.shots("chat-wide", "Team chat in Workplace", false, false);
            let phone = self.shots("chat-phone", "Team chat on a phone", false, false);
            return format!(
                r#"<figure class="demo" data-demo-workplace>
                <div class="work-preview">
                  <div class="work-wide">{wide}</div><div class="work-phone">{phone}</div>
                  <figcaption>Workplace runs in this tab. About 1.6 MB compressed. Changes last until you reload the page.</figcaption>
                  <button type="button" class="demo__action" data-run hidden>Run the app</button>
                  <span role="status"></span>
                </div>
                <dialog aria-label="Workplace">
                  <div class="demo__bar"><span class="demo__title">Workplace</span>
                    <button type="button" class="demo__action" data-expand>Full screen</button>
                    <button type="button" class="demo__action" data-return>Back to guide</button>
                  </div>
                  <div class="demo__frame" aria-label="Workplace"><p role="status">Starting Workplace…</p></div>
                </dialog>
                </figure>"#
            );
        }
        // One shelf of the glance cards has a route of its own.
        let known = if gallery::glance::shelf(route).is_some() {
            "glance"
        } else {
            route
        };
        let Some(&(_, section, _)) = gallery::SECTIONS.iter().find(|(id, _, _)| *id == known)
        else {
            self.problem(format!("demo names an unknown gallery section `{route}`"));
            return String::new();
        };
        let title = fields.get("title").unwrap_or(section);
        let size = fields.get("size").unwrap_or("m");
        let eager = fields.get("load") == Some("eager");
        let routes = if size == "xl" {
            format!(" data-routes=\"{}\"", crate::gallery_routes())
        } else {
            String::new()
        };
        let poster = self.shots(&format!("gallery-{route}"), "", eager, true);
        let caption = self.caption(&fields);
        let open = self.href(&format!("/gallery/?section={route}"));
        format!(
            "<figure class=\"demo demo--{size}\" data-demo data-route=\"{route}\" data-part=\"{part}\"{routes}{}>\
             <div class=\"demo__bar\"><span class=\"demo__lights\" aria-hidden=\"true\"><i></i><i></i>\
             <i></i></span><span class=\"demo__title\">{title}</span>\
             <span class=\"demo__status\" data-demo-status role=\"status\">Preview</span>\
             <button type=\"button\" class=\"demo__action\" data-demo-toggle hidden>Run live</button>\
             <a class=\"demo__action\" href=\"{open}\" aria-label=\"Open {title} in the full gallery\">\
             Full page</a></div>\
             <div class=\"demo__frame\"><div class=\"demo__stage\">{poster}</div>\
             <button type=\"button\" class=\"demo__guard\" data-demo-guard hidden>\
             <span>Tap to interact</span></button></div>\
             <a class=\"demo__more\" href=\"{open}\">See everything in the full gallery</a>\
             {caption}</figure>\n",
            if eager { " data-eager" } else { "" },
            part = gallery::sections::part(route),
            title = escaped(title),
        )
    }

    /// A screenshot figure.
    fn shot(&mut self, body: &str) -> String {
        let fields = Fields::parse(body);
        let Some(name) = fields.get("name") else {
            self.problem("a shot needs a name".to_owned());
            return String::new();
        };
        let Some(alt) = fields.get("alt") else {
            self.problem(format!("shot `{name}` needs alt text"));
            return String::new();
        };
        let frame = fields.get("frame").unwrap_or("window");
        // A single widget is shown as it looks on a phone. A whole window would grow too tall.
        let pictures = self.shots(name, alt, false, name.starts_with("widget-"));
        let caption = self.caption(&fields);
        format!("<figure class=\"figure figure--{frame}\">{pictures}{caption}</figure>\n")
    }

    /// Recordings. Several in one block, separated by blank lines, sit side by side.
    fn video(&mut self, body: &str) -> String {
        let records: Vec<&str> = body
            .split("\n\n")
            .filter(|record| !record.trim().is_empty())
            .collect();
        let figures: String = records
            .iter()
            .map(|record| self.recording(record))
            .collect();
        if records.len() > 1 {
            format!("<div class=\"figures\">{figures}</div>\n")
        } else {
            figures
        }
    }

    /// A recording: a looping clip, or a film with sound when `kind` is `film`.
    fn recording(&mut self, body: &str) -> String {
        let fields = Fields::parse(body);
        let Some(name) = fields.get("name") else {
            self.problem("a video needs a name".to_owned());
            return String::new();
        };
        let Some(alt) = fields.get("alt") else {
            self.problem(format!("video `{name}` needs alt text"));
            return String::new();
        };
        let film = fields.get("kind") == Some("film");
        let caption = self.caption(&fields);
        let movie = format!("assets/media/{name}.mp4");
        let media = if self.site.out.join(&movie).is_file() {
            let poster = self.image("media", name);
            let (size, poster) = match &poster {
                Some((src, width, height)) => (
                    format!(" width=\"{width}\" height=\"{height}\""),
                    format!(" poster=\"{src}\""),
                ),
                None => (String::new(), String::new()),
            };
            let behavior = if film {
                "controls preload=\"none\""
            } else {
                "controls muted loop playsinline preload=\"none\" data-clip"
            };
            format!(
                "<video class=\"clip\" {behavior}{size}{poster} aria-label=\"{}\">\
                 <source src=\"{}{movie}\" type=\"video/mp4\"></video>",
                escaped(alt),
                self.root
            )
        } else if let Some((src, width, height)) = self.image("media", name) {
            format!(
                "<img class=\"clip\" src=\"{src}\" width=\"{width}\" height=\"{height}\" \
                 alt=\"{}\" loading=\"lazy\" decoding=\"async\">",
                escaped(alt)
            )
        } else {
            self.missing(format!("recording `{name}`"));
            String::new()
        };
        let class = if film { "film" } else { "clip" };
        format!(
            "<figure class=\"figure figure--{class}\"><div class=\"figure__frame\">{media}</div>\
             {caption}</figure>\n"
        )
    }

    /// Link cards, one per line: title, address, description and an optional icon.
    fn cards(&mut self, body: &str) -> String {
        let mut html = String::from("<div class=\"cards\">");
        for line in body.lines().filter(|line| !line.trim().is_empty()) {
            let parts: Vec<&str> = line.split('|').map(str::trim).collect();
            let [title, address, description, rest @ ..] = parts.as_slice() else {
                self.problem(format!(
                    "card needs a title, address and description: {line}"
                ));
                continue;
            };
            let href = markdown::Hooks::link(self, address);
            let external = href.starts_with("https://");
            let _ = write!(
                html,
                "<a class=\"card{}\" href=\"{}\">",
                if external { " ext" } else { "" },
                escaped(&href)
            );
            if let Some(icon) = rest.first().and_then(|name| tokens::icon_named(name)) {
                let _ = write!(
                    html,
                    "<span class=\"card__icon\">{}</span>",
                    tokens::icon(icon)
                );
            } else if let Some(name) = rest.first() {
                self.problem(format!("card names an unknown icon `{name}`"));
            }
            let _ = write!(
                html,
                "<strong>{}</strong><span>{}</span></a>",
                escaped(title),
                markdown::render_inline(description, self)
            );
        }
        html.push_str("</div>\n");
        html
    }

    /// A highlighted remark.
    fn callout(&mut self, kind: &str, body: &str) -> String {
        let (icon, label) = match kind {
            "tip" => (IconName::Sparkles, "Tip"),
            "warning" => (IconName::Warning, "Warning"),
            _ => (IconName::Info, "Note"),
        };
        let inner = markdown::render(body, self);
        format!(
            "<aside class=\"callout callout--{kind}\" aria-label=\"{label}\">\
             <span class=\"callout__icon\">{}</span><div>{}</div></aside>\n",
            tokens::icon(icon),
            inner.html
        )
    }

    /// Lines from a file in the repository, so the listing cannot drift from the code.
    fn source(&mut self, body: &str) -> String {
        let fields = Fields::parse(body);
        let Some(file) = fields.get("file") else {
            self.problem("a source listing needs a file".to_owned());
            return String::new();
        };
        let Ok(text) = fs::read_to_string(self.site.repo.join(file)) else {
            self.problem(format!("source listing cannot read `{file}`"));
            return String::new();
        };
        let lines: Vec<&str> = text.lines().collect();
        // `from` is the first line containing the text. `to` is the next line equal to it,
        // such as the closing brace of an item. Both survive edits elsewhere in the file.
        let first = match fields.get("from") {
            Some(text) => lines.iter().position(|line| line.contains(text)),
            None => Some(0),
        };
        let last = first.and_then(|first| match fields.get("to") {
            Some(text) => lines[first..]
                .iter()
                .position(|line| line.trim_end() == text)
                .map(|offset| first + offset),
            None => lines.len().checked_sub(1),
        });
        let (Some(first), Some(last)) = (first, last) else {
            self.problem(format!("source listing cannot find its lines in `{file}`"));
            return String::new();
        };
        let (first, last) = (first + 1, last + 1);
        let excerpt = &lines[first - 1..last];
        // Drop the indentation the excerpt shares.
        let indent = excerpt
            .iter()
            .filter(|line| !line.trim().is_empty())
            .map(|line| line.len() - line.trim_start().len())
            .min()
            .unwrap_or(0);
        let code: Vec<&str> = excerpt
            .iter()
            .map(|line| line.get(indent..).unwrap_or(""))
            .collect();
        let language = file.rsplit('.').next().unwrap_or_default();
        format!(
            "<figure class=\"listing\">{}<figcaption><a class=\"ext\" href=\"{}/blob/main/{file}#L{first}-L{last}\">\
             <code>{file}</code></a>, lines {first} to {last}</figcaption></figure>\n",
            markdown::code_block(language, &code.join("\n")),
            escaped(&self.site.package.repository),
            file = escaped(file),
        )
    }

    /// Cards for one group of the widget picker.
    fn widgets(&mut self, title: &str) -> String {
        let site = self.site;
        let Some(category) = site.catalog.iter().find(|category| category.title == title) else {
            self.problem(format!("no widget picker group is titled `{title}`"));
            return String::new();
        };
        // The picker's links start from the guide, not from the page that shows it.
        let page = std::mem::replace(&mut self.source, GUIDE.to_owned());
        let mut html = String::from("<div class=\"widgets\">");
        for entry in &category.entries {
            let need = plain(&entry.need);
            let name = entry.names.first().cloned().unwrap_or_default();
            if name.is_empty() {
                self.problem(format!("the card `{need}` has no widget name"));
            }
            let mut id = format!("w-{}", markdown::slug(&name));
            // One widget may answer several needs. Each card keeps its own address.
            let first = site
                .catalog
                .iter()
                .flat_map(|category| &category.entries)
                .find(|other| other.names.first() == Some(&name));
            if first.is_some_and(|other| !std::ptr::eq(other, entry)) {
                id = format!("{id}-{}", markdown::slug(&need));
            }
            let _ = write!(
                html,
                "<article class=\"widget\" id=\"{}\"><h3>",
                escaped(&id)
            );
            for (index, name) in entry.names.iter().enumerate() {
                if index > 0 {
                    html.push_str("<span class=\"widget__sep\">, </span>");
                }
                match markdown::Hooks::code(self, name) {
                    Some(href) => {
                        let _ = write!(
                            html,
                            "<a class=\"api\" href=\"{}\"><code>{}</code></a>",
                            escaped(&href),
                            escaped(name)
                        );
                    }
                    None => {
                        let _ = write!(html, "<code>{}</code>", escaped(name));
                    }
                }
            }
            let _ = write!(
                html,
                "</h3><p class=\"widget__need\">{}</p><p class=\"widget__use\">{}</p></article>",
                inline_html(&entry.need, self),
                inline_html(&entry.usage, self)
            );
            self.passages.push(Passage {
                id,
                heading: entry.names.join(", "),
                text: format!("{need}. {}", plain(&entry.usage)),
            });
        }
        self.source = page;
        html.push_str("</div>\n");
        html
    }

    /// A view of design tokens. The body names which one.
    fn tokens(&mut self, kind: &str) -> String {
        let theme = Theme::default_dark();
        let mut html = String::new();
        match kind {
            "presets" => {
                html.push_str("<div class=\"presets\" role=\"group\" aria-label=\"Theme preset\">");
                for preset in BUILTIN_PRESETS {
                    let corners = match preset.default_corners {
                        CornerStyle::Square => "Square corners",
                        CornerStyle::Sharp => "Sharp corners",
                        CornerStyle::Soft => "Soft corners",
                        CornerStyle::Round => "Round corners",
                        CornerStyle::Circle => "Pill controls",
                    };
                    let _ = write!(
                        html,
                        "<button type=\"button\" class=\"preset seed-{id}\" data-set-preset=\"{id}\" \
                         aria-pressed=\"false\"><i class=\"preset__seed\"></i>\
                         <strong>{}</strong><span>{}</span>\
                         <small><code>{}</code> · {corners}</small></button>",
                        escaped(preset.name),
                        escaped(preset.description),
                        preset.accent_hex,
                        id = preset.id,
                    );
                }
                html.push_str("</div>\n");
            }
            "scales" => {
                for (prefix, name) in [("n", "Neutral"), ("a", "Accent")] {
                    let _ = write!(
                        html,
                        "<div class=\"scale\" role=\"img\" aria-label=\"{name} scale, steps 1 to 12\">\
                         <span class=\"scale__name\">{name}</span>"
                    );
                    for step in 1..=12 {
                        let _ = write!(
                            html,
                            "<span class=\"scale__step sw-{prefix}{step}\"><b>{step}</b>\
                             <i data-value=\"--{prefix}{step}\"></i></span>"
                        );
                    }
                    html.push_str("</div>");
                }
                html.push_str(
                    "<ol class=\"scale__legend\"><li class=\"scale__l5\">1–5 canvas, wells, surfaces \
                     and states</li><li class=\"scale__l3\">6–8 dividers and outlines</li>\
                     <li class=\"scale__l2\">9–10 solid fills</li><li class=\"scale__l2\">11–12 text\
                     </li></ol>\n",
                );
            }
            "palette" => {
                html.push_str("<div class=\"swatches\">");
                for ((name, _), (_, role)) in tokens::palette(&theme).iter().zip(ROLES) {
                    let _ = write!(
                        html,
                        "<div class=\"swatch\"><span class=\"swatch__chip sw-{name}\"></span>\
                         <code>{}</code><i data-value=\"--{name}\"></i><span>{role}</span></div>",
                        name.replace('-', "_")
                    );
                }
                html.push_str("</div>\n");
            }
            "data" => {
                html.push_str(
                    "<div class=\"series\" role=\"img\" aria-label=\"Eight categorical data colors\">",
                );
                for (index, name) in SERIES.iter().enumerate().take(DATA_PALETTE_LEN) {
                    let _ = write!(
                        html,
                        "<span class=\"series__bar series__bar--{index}\"><b class=\"sw-d{index}\"></b>\
                         <small>{name}</small></span>"
                    );
                }
                html.push_str("</div>\n");
            }
            "spacing" => {
                let s = theme.spacing;
                html.push_str("<div class=\"rhythm\">");
                for (name, value) in [
                    ("s0_5", s.s0_5),
                    ("s1", s.s1),
                    ("s1_5", s.s1_5),
                    ("s2", s.s2),
                    ("s3", s.s3),
                    ("s4", s.s4),
                    ("s5", s.s5),
                    ("s6", s.s6),
                    ("s8", s.s8),
                ] {
                    let _ = write!(
                        html,
                        "<div class=\"rhythm__row\"><code>{name}</code><span>{value} px</span>\
                         <i class=\"rhythm__bar rhythm__bar--{name}\"></i></div>"
                    );
                }
                html.push_str("</div>\n");
            }
            "radii" => {
                html.push_str("<div class=\"radii\">");
                for name in ["xs", "sm", "md", "lg", "xl", "xxl"] {
                    let _ = write!(
                        html,
                        "<div class=\"radii__item\"><i class=\"radii__box radii__box--{name}\"></i>\
                         <code>{name}</code><span data-value=\"--r-{name}\"></span></div>"
                    );
                }
                html.push_str(
                    "<div class=\"radii__item\"><i class=\"radii__box radii__box--pill\"></i>\
                     <code>pill</code><span>999px</span></div></div>\n",
                );
            }
            "type" => {
                let t = theme.type_scale;
                html.push_str("<div class=\"types\">");
                for (name, value, sample) in [
                    ("display", t.display, "Survey of the northern coast"),
                    ("heading", t.heading, "Sixteen islands mapped"),
                    ("copy_lg", t.copy_lg, "Collect the latest survey notes."),
                    ("copy", t.copy, "Mark each observation on the coastal map."),
                    ("label", t.label, "Last synced two minutes ago"),
                    ("meta", t.meta, "DRAFT · 16 ISLANDS"),
                ] {
                    let _ = write!(
                        html,
                        "<div class=\"types__row\"><code>{name}</code><span>{value} px</span>\
                         <p class=\"types__sample types__sample--{}\">{sample}</p></div>",
                        name.replace('_', "-")
                    );
                }
                html.push_str("</div>\n");
            }
            "heights" => {
                let h = theme.control_heights;
                html.push_str("<div class=\"heights\">");
                for (name, value, note) in [
                    ("xs", h.xs, "Icon and inline controls"),
                    ("sm", h.sm, "Small controls"),
                    ("md", h.md, "Standard desktop control"),
                    ("lg", h.lg, "Large controls"),
                    ("touch", h.touch, "Minimum target in compact mode"),
                ] {
                    let _ = write!(
                        html,
                        "<div class=\"heights__row\"><span class=\"heights__pill heights__pill--{name}\">\
                         <code>{name}</code> {value} px</span><span>{note}</span></div>"
                    );
                }
                html.push_str("</div>\n");
            }
            "motion" => {
                let m = theme.motion;
                html.push_str("<div class=\"motion\" data-motion>");
                for (name, value) in [
                    ("fast", m.fast_ms),
                    ("normal", m.normal_ms),
                    ("slow", m.slow_ms),
                ] {
                    let _ = write!(
                        html,
                        "<div class=\"motion__row\"><code>{name}</code><span>{value} ms</span>\
                         <span class=\"motion__track\"><i class=\"motion__dot motion__dot--{name}\"></i>\
                         </span></div>"
                    );
                }
                html.push_str(
                    "<button type=\"button\" class=\"button\" data-motion-play>Play</button></div>\n",
                );
            }
            "icons" => {
                html.push_str("<div class=\"glyphs\">");
                for icon in tokens::ICONS {
                    let _ = write!(
                        html,
                        "<div class=\"glyph\">{}<code>{}</code></div>",
                        tokens::icon(icon),
                        tokens::icon_name(icon)
                    );
                }
                html.push_str("</div>\n");
            }
            "contrast" => html.push_str(&contrast()),
            other => self.problem(format!("unknown token view `{other}`")),
        }
        html
    }

    /// A screenshot of every gallery section, each linking to the running section.
    fn sections(&mut self) -> String {
        let mut html = String::from("<div class=\"sections\">");
        for (id, title, _) in gallery::SECTIONS {
            let href = self.href(&format!("/gallery/?section={id}"));
            let picture = self.shots(&format!("gallery-{id}"), "", false, false);
            let _ = write!(
                html,
                "<a class=\"section\" href=\"{href}\">{picture}<strong>{title}</strong></a>"
            );
        }
        html.push_str("</div>\n");
        html
    }

    /// Renders a fenced block that names a component. `None` means ordinary code.
    pub fn component(&mut self, tag: &str, body: &str) -> Option<String> {
        Some(match tag.split_whitespace().next()? {
            "demo" => self.demo(body),
            "shot" => self.shot(body),
            "video" => self.video(body),
            "cards" => self.cards(body),
            "source" => self.source(body),
            "widgets" => self.widgets(body.trim()),
            "sections" => self.sections(),
            "tokens" => self.tokens(body.trim()),
            kind @ ("note" | "tip" | "warning") => self.callout(kind, body),
            _ => return None,
        })
    }
}

/// What each palette entry is for, in the order of [`tokens::palette`].
const ROLES: [(&str, &str); 25] = [
    ("bg", "Window canvas"),
    ("surface", "Cards, panels and resting controls"),
    ("surface-sunken", "Wells, tracks, inputs and footers"),
    (
        "surface-raised",
        "Raised emphasis, such as hovered cards in dark mode",
    ),
    (
        "surface-control",
        "A control inside a track, such as the selected segment",
    ),
    ("surface-overlay", "Popovers, menus and dialogs"),
    ("text", "Primary text"),
    ("muted", "Captions, placeholders and metadata"),
    ("border", "Dividers and resting outlines"),
    ("border-strong", "Hovered and active outlines"),
    (
        "field-edge",
        "Field boundary that stays visible on every surface",
    ),
    ("border-subtle", "Hairlines inside a surface"),
    ("hover", "Neutral hover fill"),
    ("press", "Neutral press fill"),
    ("selected", "Tint behind the selected item"),
    ("accent", "The primary action, selection and live state"),
    ("accent-text", "Text on the accent fill"),
    ("accent-ink", "Accent text on ordinary surfaces"),
    ("accent-soft", "Soft accent wash"),
    ("focus", "Keyboard focus ring"),
    ("scrim", "Dim layer behind modal surfaces"),
    ("success", "Completed or healthy"),
    ("warning", "Needs attention"),
    ("danger", "Destructive or failed"),
    ("info", "Neutral information"),
];

const SERIES: [&str; 8] = [
    "Blue", "Orange", "Aqua", "Yellow", "Magenta", "Green", "Violet", "Red",
];

/// Measured contrast of every built-in preset in both appearances.
fn contrast() -> String {
    let mut html = String::from(
        "<div class=\"table\" tabindex=\"0\"><table class=\"ratios\">\n<thead><tr>\
         <th scope=\"col\">Preset</th><th scope=\"col\" class=\"end\">Text on canvas</th>\
         <th scope=\"col\" class=\"end\">Muted text on a card</th>\
         <th scope=\"col\" class=\"end\">Accent text on a card</th>\
         <th scope=\"col\" class=\"end\">Label on the accent</th>\
         <th scope=\"col\" class=\"end\">Focus ring on canvas</th></tr></thead>\n<tbody>\n",
    );
    let mut themes = 0;
    let mut violations = 0;
    for preset in BUILTIN_PRESETS {
        let _ = write!(
            html,
            "<tr><th scope=\"row\"><span class=\"chip seed-{}\"><i></i>{}</span></th>",
            preset.id,
            escaped(preset.name)
        );
        let pair = [ThemeMode::Dark, ThemeMode::Light].map(|mode| tokens::theme(preset, mode));
        for theme in &pair {
            themes += 1;
            violations += theme.check_contrast().len();
        }
        let cell = |measure: &dyn Fn(&Theme) -> f32| {
            format!(
                "<td class=\"end\">{:.1} <span>dark</span> · {:.1} <span>light</span></td>",
                // Round down so a ratio is never shown higher than it is.
                (measure(&pair[0]) * 10.).floor() / 10.,
                (measure(&pair[1]) * 10.).floor() / 10.
            )
        };
        html.push_str(&cell(&|t| t.palette.text.contrast_ratio(t.palette.bg)));
        html.push_str(&cell(&|t| {
            t.palette.muted.contrast_ratio(t.palette.surface)
        }));
        html.push_str(&cell(&|t| {
            t.palette.accent_ink.contrast_ratio(t.palette.surface)
        }));
        html.push_str(&cell(&|t| {
            t.palette.accent_text.contrast_ratio(t.palette.accent)
        }));
        html.push_str(&cell(&|t| t.palette.focus.contrast_ratio(t.palette.bg)));
        html.push_str("</tr>\n");
    }
    let _ = write!(
        html,
        "</tbody></table></div>\n<p class=\"ratios__note\"><code>Theme::check_contrast</code> \
         reports {violations} violations across these {themes} themes.</p>\n"
    );
    html
}
