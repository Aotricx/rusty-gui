//! Builds the documentation and demo site from this repository.
//!
//! Build everything, including the WebAssembly gallery, screenshots and the API reference:
//!   ./scripts/docs.sh
//!
//! Or regenerate only the pages while writing:
//!   cargo run --example docs -- --out .private/site --draft
//!
//! `docs/site/site.txt` lists the pages. Markdown is parsed and code is colored by
//! `rusty_gui::markdown`, every color, corner and spacing value comes from the theme generator,
//! icons are recorded from the routine that paints them, and the screenshots are rendered by
//! the headless host. Links between pages are relative, so the result can be served from any
//! directory.

#[path = "docs/components.rs"]
mod components;
#[allow(dead_code)]
#[path = "gallery.rs"]
mod gallery;
#[path = "docs/layout.rs"]
mod layout;
#[path = "docs/markdown.rs"]
mod markdown;
#[path = "docs/site.rs"]
mod site;
#[path = "docs/tokens.rs"]
mod tokens;

use markdown::{Heading, Hooks, Passage, escaped};
use rusty_gui::ipc::{JsonValue, to_json_string};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{BUILTIN_PRESETS, Insets, ThemeMode};
use site::{Api, Manifest, Package, Page, Stats};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Everything shared by the pages of one build.
pub struct Site {
    /// Repository root.
    pub repo: PathBuf,
    /// Directory the site is written to.
    pub out: PathBuf,
    /// Absolute path the site is served from. Only the not-found page needs it.
    pub base: String,
    /// Public address ending in a slash, for canonical links and the sitemap.
    pub url: Option<String>,
    /// Pages and menus.
    pub manifest: Manifest,
    /// Values from `Cargo.toml`.
    pub package: Package,
    /// Counts taken from the working tree.
    pub stats: Stats,
    /// Generated reference pages.
    pub api: Api,
    /// The widget picker from the builder's guide.
    pub catalog: Vec<components::Category>,
}

/// A page body before the surrounding frame is added.
pub struct Rendered {
    /// Page title without the site name.
    pub title: String,
    /// One-sentence summary for search engines and link previews.
    pub description: String,
    /// Content markup.
    pub body: String,
    /// Headings for the outline.
    pub headings: Vec<Heading>,
    /// Text for the search index.
    pub passages: Vec<Passage>,
    /// `wide` and `app` pages supply their own structure. The rest get the reading layout.
    pub wide: bool,
    /// An `app` page fills the window and has no footer.
    pub app: bool,
}

/// State for rendering one page.
pub struct Cx<'a> {
    /// The build.
    pub site: &'a Site,
    /// The page being rendered.
    pub page: &'a Page,
    /// Repository path of the text being rendered, which relative links start from.
    pub source: String,
    /// Prefix that leads back to the site root.
    pub root: String,
    /// Errors that fail the build.
    pub problems: Vec<String>,
    /// Generated files that were not found.
    pub absent: Vec<String>,
    /// Links to anchors as page address and identifier, checked once every page exists.
    pub anchors: Vec<(String, String)>,
    /// Search entries from the component rendered last.
    pub passages: Vec<Passage>,
}

impl<'a> Cx<'a> {
    fn new(site: &'a Site, page: &'a Page) -> Self {
        // The not-found page is served at any depth, so its links must be absolute.
        let root = if page.path == NOT_FOUND {
            site.base.clone()
        } else {
            site::root_prefix(&page.path)
        };
        Self {
            site,
            page,
            source: page.source.clone(),
            root,
            problems: Vec::new(),
            absent: Vec::new(),
            anchors: Vec::new(),
            passages: Vec::new(),
        }
    }

    /// Records an error in the page source.
    pub fn problem(&mut self, text: String) {
        self.problems.push(format!("{}: {text}", self.page.source));
    }

    /// Records a generated file that is not in the output directory yet.
    pub fn missing(&mut self, text: String) {
        self.absent
            .push(format!("{}: missing {text}", self.page.source));
    }

    /// Link to an address below the site root, such as `/docs/themes/#presets`.
    pub fn href(&mut self, address: &str) -> String {
        let (path, anchor) = address.split_once('#').unwrap_or((address, ""));
        let path = path.split_once('?').map_or(path, |(path, _)| path);
        if self.site.manifest.by_path(path).is_some() {
            if !anchor.is_empty() {
                self.anchors.push((path.to_owned(), anchor.to_owned()));
            }
        } else if path.starts_with("/api/") || path.starts_with("/assets/") {
            let file = self.site.out.join(site::output_file(path));
            if !file.is_file() {
                self.missing(format!("file for `{path}`"));
            }
        } else {
            self.problem(format!("link to `{address}`, which is not a page"));
        }
        format!("{}{}", self.root, address.trim_start_matches('/'))
    }
}

impl Hooks for Cx<'_> {
    fn link(&mut self, url: &str) -> String {
        if url.contains("://") || url.starts_with("mailto:") {
            return url.to_owned();
        }
        if let Some(anchor) = url.strip_prefix('#') {
            self.anchors
                .push((self.page.path.clone(), anchor.to_owned()));
            return url.to_owned();
        }
        if url.starts_with('/') {
            return self.href(url);
        }
        // Anything else is a path relative to the source file, as on a code host.
        let (path, anchor) = url.split_once('#').unwrap_or((url, ""));
        let Some(target) = site::join(&self.source, path) else {
            self.problem(format!("link to `{url}` leaves the repository"));
            return url.to_owned();
        };
        if let Some(page) = self.site.manifest.by_source(&target) {
            let address = if anchor.is_empty() {
                page.path.clone()
            } else {
                format!("{}#{anchor}", page.path)
            };
            return self.href(&address);
        }
        let on_disk = self.site.repo.join(&target);
        let view = if on_disk.is_dir() {
            "tree"
        } else if on_disk.is_file() {
            "blob"
        } else {
            self.problem(format!("link to `{url}`, which does not exist"));
            return url.to_owned();
        };
        let mut address = format!("{}/{view}/main/{target}", self.site.package.repository);
        if !anchor.is_empty() {
            let _ = write!(address, "#{anchor}");
        }
        address
    }

    fn code(&mut self, text: &str) -> Option<String> {
        let page = self.site.api.find(text)?;
        Some(format!("{}api/rusty_gui/{page}", self.root))
    }

    fn component(&mut self, tag: &str, body: &str) -> Option<String> {
        Cx::component(self, tag, body)
    }

    fn component_passages(&mut self) -> Vec<Passage> {
        std::mem::take(&mut self.passages)
    }
}

const NOT_FOUND: &str = "/404.html";

/// Shortens text to a sentence or word boundary for a page description.
fn summary(text: &str) -> String {
    const LIMIT: usize = 180;
    if text.chars().count() <= LIMIT {
        return text.to_owned();
    }
    let cut: String = text.chars().take(LIMIT).collect();
    match cut.rfind(". ") {
        Some(end) if end > 60 => cut[..=end].to_owned(),
        _ => format!(
            "{}…",
            cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head)
        ),
    }
}

fn markdown_page(cx: &mut Cx<'_>, source: &str) -> Rendered {
    let output = markdown::render(source, cx);
    let description = output
        .passages
        .iter()
        .map(|passage| passage.text.trim())
        .find(|text| !text.is_empty())
        .map(summary)
        .unwrap_or_default();
    Rendered {
        title: output
            .title
            .or_else(|| cx.page.label.clone())
            .unwrap_or_else(|| cx.page.path.clone()),
        description,
        body: output.html,
        headings: output.headings,
        passages: output.passages,
        wide: false,
        app: false,
    }
}

/// Replaces `{{name}}` and `{{name:argument}}` in one line of a page template.
fn placeholders(cx: &mut Cx<'_>, line: &str, out: &mut String) {
    let mut rest = line;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find("}}") else {
            break;
        };
        let token = &rest[start + 2..start + end];
        rest = &rest[start + end + 2..];
        let (name, argument) = token.split_once(':').unwrap_or((token, ""));
        let site = cx.site;
        let value = match name {
            "root" => cx.root.clone(),
            "link" => escaped(&cx.href(argument)),
            "repo" => escaped(&site.package.repository),
            "version" => escaped(&site.package.version),
            "rust" => escaped(&site.package.rust),
            "mark" => layout::mark("mark"),
            "sections" => gallery::SECTIONS.map(|(id, _, _)| id).join(" "),
            "icon" => match tokens::icon_named(argument) {
                Some(icon) => tokens::icon(icon),
                None => {
                    cx.problem(format!("unknown icon `{argument}`"));
                    String::new()
                }
            },
            "stat" => match argument {
                "dependencies" => site.package.dependencies.to_string(),
                "lines" => format!("{}k", (site.stats.lines + 500) / 1000),
                "tests" => site.stats.tests.to_string(),
                "examples" => site.stats.examples.to_string(),
                "presets" => BUILTIN_PRESETS.len().to_string(),
                "themes" => (BUILTIN_PRESETS.len() * 2).to_string(),
                "icons" => tokens::ICONS.len().to_string(),
                "sections" => gallery::SECTIONS.len().to_string(),
                // Types named in the widget picker, rounded down: the picker is a guide to
                // choosing a widget, not an inventory, so the page claims no exact number.
                "widgets" => {
                    let named = site
                        .catalog
                        .iter()
                        .flat_map(|category| &category.entries)
                        .flat_map(|entry| &entry.names)
                        .filter(|name| name.starts_with(|c: char| c.is_ascii_uppercase()))
                        .collect::<BTreeSet<_>>()
                        .len();
                    format!("{}+", named / 10 * 10)
                }
                _ => {
                    cx.problem(format!("unknown figure `{argument}`"));
                    String::new()
                }
            },
            _ => {
                cx.problem(format!("unknown placeholder `{token}`"));
                String::new()
            }
        };
        out.push_str(&value);
    }
    out.push_str(rest);
}

/// Renders a hand-written page: markup with placeholders and fenced components.
fn template_page(cx: &mut Cx<'_>, source: &str) -> Rendered {
    let mut rendered = Rendered {
        title: cx.page.label.clone().unwrap_or_default(),
        description: String::new(),
        body: String::with_capacity(source.len() * 2),
        headings: Vec::new(),
        passages: Vec::new(),
        wide: true,
        app: false,
    };
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some(meta) = trimmed
            .strip_prefix("<!--")
            .and_then(|rest| rest.strip_suffix("-->"))
        {
            match meta
                .trim()
                .split_once(':')
                .map(|(k, v)| (k.trim(), v.trim()))
            {
                Some(("title", value)) => rendered.title = value.to_owned(),
                Some(("description", value)) => rendered.description = value.to_owned(),
                Some(("layout", "app")) => rendered.app = true,
                _ => {}
            }
            continue;
        }
        let Some(tag) = trimmed.strip_prefix("```") else {
            placeholders(cx, line, &mut rendered.body);
            rendered.body.push('\n');
            continue;
        };
        let indent = line.len() - line.trim_start().len();
        let mut body = String::new();
        for inner in lines.by_ref() {
            if inner.trim() == "```" {
                break;
            }
            body.push_str(inner.get(indent..).unwrap_or_else(|| inner.trim_start()));
            body.push('\n');
        }
        // Placeholders work inside listings too, so a command can name the repository.
        let mut filled = String::with_capacity(body.len());
        placeholders(cx, body.trim_end_matches('\n'), &mut filled);
        let block = cx
            .component(tag, &filled)
            .unwrap_or_else(|| markdown::code_block(tag, &filled));
        rendered.body.push_str(&block);
        rendered.passages.append(&mut cx.passages);
    }
    rendered
}

/// Identifiers present in a page, for checking links to anchors.
fn identifiers(html: &str) -> BTreeSet<&str> {
    html.split(" id=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect()
}

fn write(path: &Path, contents: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    fs::write(path, contents).map_err(|error| format!("{}: {error}", path.display()))
}

fn read(repo: &Path, file: &str) -> Result<String, String> {
    fs::read_to_string(repo.join(file)).map_err(|error| format!("{file}: {error}"))
}

/// Renders every gallery section in both appearances, at desktop and compact widths.
fn screenshots(out: &Path) -> Result<(), String> {
    let folder = out.join("assets/shots");
    fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    for (section, _, _) in gallery::SECTIONS {
        for (mode, name) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
            for compact in [false, true] {
                let app = gallery::GalleryApp::new(section, mode);
                let theme = app.active_theme.clone();
                let width = if compact { 390 } else { 1200 };
                let mut host = HeadlessHost::new(app, theme, width, 840, 2., compact)
                    .with_padding(Insets::all(0.));
                let suffix = if compact { "-compact" } else { "" };
                let path = folder.join(format!("gallery-{section}-{name}{suffix}.png"));
                host.render_to_png(&path)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            }
        }
        println!("docs: rendered {section}");
    }
    Ok(())
}

struct Options {
    out: PathBuf,
    base: String,
    url: Option<String>,
    shots: bool,
    draft: bool,
}

fn options() -> Result<Options, String> {
    let mut options = Options {
        out: PathBuf::from(".private/site"),
        base: "/".to_owned(),
        url: None,
        shots: false,
        draft: false,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--out" => options.out = PathBuf::from(value("--out")?),
            "--base" => options.base = value("--base")?,
            "--url" => options.url = Some(value("--url")?),
            "--shots" => options.shots = true,
            "--draft" => options.draft = true,
            _ => return Err(format!("unknown argument {arg}")),
        }
    }
    if !options.base.starts_with('/') || !options.base.ends_with('/') {
        return Err("--base must start and end with a slash".to_owned());
    }
    if options.url.as_ref().is_some_and(|url| !url.ends_with('/')) {
        return Err("--url must end with a slash".to_owned());
    }
    Ok(options)
}

fn build() -> Result<bool, String> {
    let options = options()?;
    if options.shots {
        screenshots(&options.out)?;
        return Ok(true);
    }
    let draft = options.draft;
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let site = Site {
        manifest: Manifest::parse(&read(&repo, "docs/site/site.txt")?)?,
        package: Package::parse(&read(&repo, "Cargo.toml")?),
        stats: Stats::count(&repo),
        api: Api::index(&options.out.join("api/rusty_gui")),
        catalog: components::catalog(&read(&repo, components::GUIDE)?),
        repo,
        out: options.out,
        base: options.base,
        url: options.url,
    };
    let mut problems = Vec::new();
    let mut absent = Vec::new();
    // The pages say every built-in theme passes its contrast check. Hold them to it.
    for preset in BUILTIN_PRESETS {
        for (mode, label) in tokens::MODES {
            let violations = tokens::theme(preset, mode).check_contrast().len();
            if violations > 0 {
                problems.push(format!(
                    "preset `{}` has {violations} contrast violations in its {label} appearance",
                    preset.id
                ));
            }
        }
    }
    if site.api.is_empty() {
        absent.push("the API reference is not in the output directory".to_owned());
    }

    // Render every body first: menus need all titles and anchors need all pages.
    let mut pages = Vec::new();
    let mut anchors = Vec::new();
    for page in &site.manifest.pages {
        let source = read(&site.repo, &page.source)?;
        let mut cx = Cx::new(&site, page);
        let rendered = if page.source.ends_with(".md") {
            markdown_page(&mut cx, &source)
        } else {
            template_page(&mut cx, &source)
        };
        problems.append(&mut cx.problems);
        absent.append(&mut cx.absent);
        anchors.extend(
            cx.anchors
                .into_iter()
                .map(|link| (page.source.as_str(), link)),
        );
        pages.push((cx.root, rendered));
    }
    let known: HashMap<&str, BTreeSet<&str>> = site
        .manifest
        .pages
        .iter()
        .zip(&pages)
        .map(|(page, (_, rendered))| (page.path.as_str(), identifiers(&rendered.body)))
        .collect();
    for (source, (path, anchor)) in &anchors {
        if !known
            .get(path.as_str())
            .is_some_and(|ids| ids.contains(anchor.as_str()))
        {
            problems.push(format!(
                "{source}: link to `{path}#{anchor}`, which has no such section"
            ));
        }
    }

    let titles: Vec<String> = pages.iter().map(|(_, page)| page.title.clone()).collect();
    let mut index = Vec::new();
    let mut sitemap = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for (page, (root, rendered)) in site.manifest.pages.iter().zip(&pages) {
        let html = layout::document(&site, page, root, rendered, &titles);
        write(
            &site.out.join(site::output_file(&page.path)),
            html.as_bytes(),
        )?;
        if page.path == NOT_FOUND {
            continue;
        }
        if let Some(url) = &site.url {
            let _ = writeln!(
                sitemap,
                "<url><loc>{}{}</loc></url>",
                escaped(url),
                escaped(page.path.trim_start_matches('/'))
            );
        }
        let entry = |anchor: &str, heading: &str, text: &str| {
            JsonValue::Object(
                [
                    ("p", page.path.trim_start_matches('/')),
                    ("a", anchor),
                    ("t", rendered.title.as_str()),
                    ("h", heading),
                    ("x", text),
                ]
                .into_iter()
                .map(|(key, value)| (key.to_owned(), JsonValue::String(value.to_owned())))
                .collect(),
            )
        };
        if rendered.passages.is_empty() {
            index.push(entry("", "", &rendered.description));
        }
        for passage in &rendered.passages {
            if !passage.text.trim().is_empty() || !passage.heading.is_empty() {
                index.push(entry(&passage.id, &passage.heading, passage.text.trim()));
            }
        }
    }
    sitemap.push_str("</urlset>\n");

    let assets = site.out.join("assets");
    write(&assets.join("tokens.css"), tokens::stylesheet().as_bytes())?;
    write(&assets.join("favicon.svg"), layout::favicon().as_bytes())?;
    write(
        &assets.join("search.json"),
        to_json_string(&JsonValue::Array(index)).as_bytes(),
    )?;
    // The rules every page needs to host a running application.
    let host = read(&site.repo, "web/gallery.css")?;
    let rules = host
        .split_once("/* Host styles")
        .and_then(|(_, rest)| rest.split_once("*/"))
        .map(|(_, rules)| rules.trim_start())
        .ok_or("web/gallery.css has no `Host styles` marker")?;
    write(&assets.join("host.css"), rules.as_bytes())?;
    let shell = site.repo.join("web/docs");
    for entry in fs::read_dir(&shell).map_err(|error| format!("{}: {error}", shell.display()))? {
        let path = entry.map_err(|error| error.to_string())?.path();
        if let (true, Some(name)) = (path.is_file(), path.file_name()) {
            let bytes = fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            write(&assets.join(name), &bytes)?;
        }
    }
    if site.url.is_some() {
        write(&site.out.join("sitemap.xml"), sitemap.as_bytes())?;
    }

    for line in &absent {
        eprintln!("docs: {line}");
    }
    for line in &problems {
        eprintln!("docs: error: {line}");
    }
    // A draft tolerates missing generated files, so pages can be previewed on their own.
    let complete = problems.is_empty() && (draft || absent.is_empty());
    println!(
        "docs: {} pages in {}, {} problems, {} missing files",
        pages.len(),
        site.out.display(),
        problems.len(),
        absent.len()
    );
    Ok(complete)
}

fn main() -> ExitCode {
    match build() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("docs: {error}");
            ExitCode::FAILURE
        }
    }
}
