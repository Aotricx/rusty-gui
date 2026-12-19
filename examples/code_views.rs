//! Code views: a diff viewer (side by side and unified), a code editor with its find
//! bar, and a commit graph, all fed with fixture data.
//!
//! - Live window: `./scripts/dev.sh preview code_views`
//! - Headless 2x snapshots:
//!   `./scripts/dev.sh snapshot code_views -- --snapshot .private/evidence/code-views-dark.png`
//!   Options: `--light`, `--compact`, `--size <w>x<h>` (default 1280x900) and
//!   `--section diff|unified|editor|graph` to fill the window with one view.

use std::env;
use std::process;

use rusty_gui::diff::{DiffLayout, DiffModel, DiffOptions};
use rusty_gui::font::{self, FontWeight};
use rusty_gui::graph::Commit;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::syntax::Lang;
use rusty_gui::{CodeEditor, CommitGraph, DiffView, WindowConfig, run_window};

const OLD: &str = r#"use std::collections::HashMap;

/// Counts words in a document.
pub fn count_words(text: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word.to_string()).or_insert(0) += 1;
    }
    counts
}

pub fn top(counts: &HashMap<String, usize>) -> Option<&String> {
    counts.iter().max_by_key(|(_, n)| **n).map(|(w, _)| w)
}

fn unrelated_helper_one() {}
fn unrelated_helper_two() {}
fn unrelated_helper_three() {}
fn unrelated_helper_four() {}
fn unrelated_helper_five() {}
fn unrelated_helper_six() {}
fn unrelated_helper_seven() {}

pub fn describe(n: usize) -> &'static str {
    if n == 0 { "none" } else { "some" }
}
"#;

const NEW: &str = r#"use std::collections::HashMap;

/// Counts words in a document, ignoring case and punctuation.
pub fn count_words(text: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        let word = word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        if word.is_empty() {
            continue;
        }
        *counts.entry(word).or_insert(0) += 1;
    }
    counts
}

pub fn top(counts: &HashMap<String, usize>) -> Option<&String> {
    counts.iter().max_by_key(|(_, n)| **n).map(|(w, _)| w)
}

fn unrelated_helper_one() {}
fn unrelated_helper_two() {}
fn unrelated_helper_three() {}
fn unrelated_helper_four() {}
fn unrelated_helper_five() {}
fn unrelated_helper_six() {}
fn unrelated_helper_seven() {}

pub fn describe(n: usize) -> &'static str {
    match n {
        0 => "none",
        1 => "one",
        _ => "some",
    }
}
"#;

const SOURCE: &str = r#"//! Parses a tiny settings language.
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i64),
    Text(String),
    List(Vec<Value>),
}

/// Reads `key = value` lines into a sorted map.
pub fn parse(source: &str) -> Result<BTreeMap<String, Value>, String> {
    let mut state = BTreeMap::new();
    for (n, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| format!("line {}: expected `key = value`", n + 1))?;
        state.insert(key.trim().to_owned(), value_of(value.trim())?);
    }
    Ok(state)
}

fn value_of(text: &str) -> Result<Value, String> {
    if let Ok(n) = text.parse::<i64>() {
        return Ok(Value::Int(n));
    }
    Ok(Value::Text(text.trim_matches('"').to_owned()))
}
"#;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    All,
    Diff,
    Unified,
    Editor,
    Graph,
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Diff,
    Editor,
    Graph,
}

fn commits() -> Vec<Commit> {
    let mut list = vec![
        Commit::new(
            "a1f0c32d",
            &["b2e91a04", "c77d5e18"],
            "Merge branch 'feature/word-count'",
        ),
        Commit::new(
            "b2e91a04",
            &["d41a77f0"],
            "fix(parser): trim punctuation before counting",
        ),
        Commit::new(
            "c77d5e18",
            &["d41a77f0"],
            "feat(editor): find and replace bar",
        ),
        Commit::new("d41a77f0", &["e8b30c91"], "chore(deps): refresh lockfile"),
        Commit::new(
            "e8b30c91",
            &["f92a6d05", "0a7c11be"],
            "Merge pull request 'diff view'",
        ),
        Commit::new(
            "f92a6d05",
            &["19cd04a3"],
            "perf(diff): bisect in linear space",
        ),
        Commit::new("0a7c11be", &["19cd04a3"], "refactor: share the scroll pane"),
        Commit::new("19cd04a3", &["2b3f8e60"], "docs: describe the graph widget"),
        Commit::new("2b3f8e60", &[], "Initial commit"),
    ];
    let meta = [
        ("Ada", "2h ago", Some((14, 3)), false, "v0.9.0"),
        ("Ada", "3h ago", Some((22, 9)), false, ""),
        ("Grace", "5h ago", Some((312, 41)), false, ""),
        ("release-bot", "yesterday", Some((4, 4)), true, ""),
        ("Grace", "yesterday", Some((9, 0)), false, ""),
        ("Linus", "2 days ago", Some((88, 130)), false, ""),
        ("Ada", "2 days ago", Some((51, 47)), false, ""),
        ("Grace", "last week", Some((17, 2)), false, ""),
        ("Ada", "last month", Some((640, 0)), false, "v0.1.0"),
    ];
    for (c, (author, when, stats, bot, tag)) in list.iter_mut().zip(meta) {
        c.author = author.into();
        c.when = when.into();
        c.additions = stats.map(|s| s.0);
        c.deletions = stats.map(|s| s.1);
        c.automated = bot;
        if !tag.is_empty() {
            c.tags.push(tag.into());
        }
    }
    list
}

struct Showcase {
    id: WidgetId,
    section: Section,
    panels: [Rect; 3],
    diff: DiffView,
    editor: CodeEditor,
    graph: CommitGraph,
    rects: [Rect; 3],
    router: Router<Part>,
}

impl Showcase {
    fn new(section: Section) -> Self {
        let model = DiffModel::from_texts(OLD, NEW, DiffOptions::default());
        let layout = if section == Section::Unified {
            DiffLayout::Unified
        } else {
            DiffLayout::SideBySide
        };
        let mut editor = CodeEditor::new(SOURCE, Lang::Rust);
        editor.find_for("state");
        let mut graph = CommitGraph::new(commits()).with_has_more(true);
        graph.select("c77d5e18");
        Self {
            id: WidgetId::next(),
            section,
            panels: [Rect::ZERO; 3],
            diff: DiffView::new(model)
                .with_language(Lang::Rust)
                .with_layout(layout)
                .with_context(Some(3)),
            editor,
            graph,
            rects: [Rect::ZERO; 3],
            router: Router::new(),
        }
    }

    fn shown(&self, i: usize) -> bool {
        matches!(
            (self.section, i),
            (Section::All, _)
                | (Section::Diff | Section::Unified, 0)
                | (Section::Editor, 1)
                | (Section::Graph, 2)
        )
    }

    fn focused_child(&self) -> Option<WidgetId> {
        Some(match self.router.focused()? {
            Part::Diff => self.diff.id(),
            Part::Editor => self.editor.id(),
            Part::Graph => self.graph.id(),
        })
    }

    fn child_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        self.router.paint_ctx(self.id, self.focused_child(), ctx)
    }

    fn body(panel: Rect, ctx: &UiContext<'_>, titled: bool) -> Rect {
        let t = ctx.theme;
        let title = if titled {
            font::line_height(t.type_scale.label) + t.spacing.s2
        } else {
            0.
        };
        Rect::new(
            panel.x + t.spacing.s3,
            panel.y + t.spacing.s3 + title,
            (panel.width - t.spacing.s3 * 2.).max(0.),
            (panel.height - t.spacing.s3 * 2. - title).max(0.),
        )
    }
}

impl Widget for Showcase {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let gap = ctx.theme.spacing.s4;
        self.panels = if self.section == Section::All {
            let top = (r.height - gap) * 0.52;
            let half = (r.width - gap) * 0.5;
            let bottom = r.height - gap - top;
            [
                Rect::new(r.x, r.y, r.width, top),
                Rect::new(r.x, r.y + top + gap, half, bottom),
                Rect::new(
                    r.x + half + gap,
                    r.y + top + gap,
                    r.width - half - gap,
                    bottom,
                ),
            ]
        } else {
            [r; 3]
        };
        let child = self.child_ctx(ctx);
        let titled = self.section == Section::All;
        let mut nodes = Vec::new();
        for i in 0..3 {
            self.rects[i] = if self.shown(i) {
                Self::body(self.panels[i], ctx, titled)
            } else {
                Rect::ZERO
            };
        }
        if self.shown(0) {
            nodes.push(self.diff.layout(self.rects[0], &child));
        }
        if self.shown(1) {
            nodes.push(self.editor.layout(self.rects[1], &child));
        }
        if self.shown(2) {
            nodes.push(self.graph.layout(self.rects[2], &child));
        }
        LayoutNode::new(self.id, "CodeViews", WidgetRole::Container, r).with_children(nodes)
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let child = self.child_ctx(ctx);
        let titles = [
            "Diff: old and new, side by side",
            "Editor with find",
            "Commit graph",
        ];
        let xl = CornerRadii::all(t.radii.xl);
        for (i, title) in titles.iter().enumerate() {
            if !self.shown(i) {
                continue;
            }
            if self.section == Section::All {
                let panel = self.panels[i];
                c.fill_rounded_rect(panel, xl, p.surface);
                c.stroke_rounded_rect(panel, xl, 1., p.border_subtle);
                c.draw_text(
                    title,
                    Point::new(panel.x + t.spacing.s3, panel.y + t.spacing.s3),
                    t.type_scale.label,
                    FontWeight::Medium,
                    p.muted,
                );
            }
        }
        if self.shown(0) {
            self.diff.paint(c, &child);
        }
        if self.shown(1) {
            self.editor.paint(c, &child);
        }
        if self.shown(2) {
            self.graph.paint(c, &child);
        }
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let [a, b, c] = self.rects;
        let mut items = [
            RouteItem::leaf(Part::Diff, a, &mut self.diff),
            RouteItem::leaf(Part::Editor, b, &mut self.editor),
            RouteItem::leaf(Part::Graph, c, &mut self.graph),
        ];
        self.router.route(self.id, &mut items, event, ctx)
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let child = self.child_ctx(ctx);
        self.editor.ime_cursor_rect(&child)
    }
}

fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(String::as_str)
}

/// Code views need a fixed-pitch family for the Mono role; the first one installed wins.
fn pick_mono_family() {
    const FAMILIES: [&str; 6] = [
        "Menlo",
        "SF Mono",
        "Cascadia Mono",
        "Consolas",
        "DejaVu Sans Mono",
        "Liberation Mono",
    ];
    for name in FAMILIES {
        if font::set_family(font::FontRole::Mono, Some(name)).is_ok() {
            return;
        }
    }
    eprintln!("no monospace family found; code will use the interface font");
}

fn main() {
    let args: Vec<String> = env::args().collect();
    pick_mono_family();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (w, h) = arg_value(&args, "--size")
        .and_then(|v| v.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or((1280, 900));
    let compact = args.iter().any(|a| a == "--compact");
    let section = match arg_value(&args, "--section") {
        Some("diff") => Section::Diff,
        Some("unified") => Section::Unified,
        Some("editor") => Section::Editor,
        Some("graph") => Section::Graph,
        _ => Section::All,
    };

    if let Some(out) = arg_value(&args, "--snapshot") {
        let mut host = HeadlessHost::new(Showcase::new(section), theme, w, h, 2.0, compact);
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("probe findings: {findings:#?}");
            process::exit(1);
        }
        if let Err(err) = host.render_to_png(out) {
            eprintln!("failed to write snapshot: {err}");
            process::exit(1);
        }
        println!("wrote {out}");
        return;
    }

    let config = WindowConfig::desktop("rusty-gui code views", w, h, theme);
    if let Err(err) = run_window(config, Showcase::new(section)) {
        eprintln!("{err}");
        process::exit(1);
    }
}
