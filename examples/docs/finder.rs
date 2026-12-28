//! Build static, linkable pages from the guide and the very same expressions as the live host.
use crate::finder::{Preview, Sample, samples};
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
use std::{fs, path::Path};

fn host(item: &Sample, dark: bool, compact: bool) -> HeadlessHost<Preview> {
    let theme = if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    };
    let size = if item.shelf.is_some() {
        GlanceSize::Medium
    } else {
        GlanceSize::Large
    };
    let mut host = HeadlessHost::new(
        item.preview(size, GlanceState::Live, false),
        theme,
        if compact { 320 } else { 520 },
        264,
        2.,
        compact,
    )
    .with_padding(Insets::ZERO);
    let natural = host
        .widget
        .child
        .child
        .measure(
            Constraints::loose(Size::new(host.width as f32 - 24., f32::INFINITY)),
            &host.context(),
        )
        .height;
    if natural.is_finite() {
        host.height = host.height.max(natural.ceil() as u32 + 24);
    }
    host.layout();
    if item.name == "Tooltip" {
        host.dispatch(&Event::LongPress {
            pos: host.viewport().center(),
        });
    }
    host
}

pub fn pictures(out: &Path) -> Result<(), String> {
    let folder = out.join("assets/shots");
    fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    for item in samples() {
        for (dark, mode) in [(true, "dark"), (false, "light")] {
            let mut host = host(&item, dark, true);
            for _ in 0..12 {
                host.dispatch(&Event::Tick { dt_ms: 20. });
            }
            let file = folder.join(format!("widget-{}-{mode}.png", item.name));
            host.render_to_png(&file)
                .map_err(|e| format!("{}: {e}", item.name))?;
        }
    }
    Ok(())
}

#[test]
fn the_preview_fits_in_both_modes() {
    let mut faults = Vec::new();
    for item in samples() {
        for dark in [true, false] {
            for compact in [true, false] {
                let mut h = host(&item, dark, compact);
                for issue in h.audit() {
                    faults.push(format!("{} {compact} {}", item.name, issue.detail));
                }
            }
        }
    }
    faults.sort();
    faults.dedup();
    assert!(faults.is_empty(), "{faults:#?}");
}

use crate::{
    Rendered, Site,
    markdown::{code_block, escaped, plain},
    site::Page,
};
use std::{collections::BTreeSet, fmt::Write};

pub const ROOT: &str = "/all-widgets/";

pub struct Entry {
    sample: Sample,
    kind: String,
    need: String,
    terms: String,
    guide: String,
    size: &'static str,
    touch: bool,
    moving: bool,
    data: bool,
    speech: String,
    height: u32,
    frame: String,
}

fn fallback(name: &str) -> (&'static str, &'static str) {
    match name {
        "Shared" => (
            "Layout",
            "Keep a handle on a control while its parent owns it",
        ),
        "Following" => ("Layout", "Refresh a widget from a shared model"),
        "ApplicationHost" => ("Layout", "Run a message-driven application inside a window"),
        "DiagramEditor" => ("Creative Tools", "Edit an Excalidraw diagram"),
        "Menu" => ("Inputs & Actions", "Open a menu of actions"),
        "TextResponse" => ("Conversations & Agent Work", "Show an answer as it arrives"),
        "TaskList" => ("Conversations & Agent Work", "Track the steps of a task"),
        "AgentRuns" => (
            "Conversations & Agent Work",
            "Follow several agents at work",
        ),
        "Agenda" => ("Calendars & Scheduling", "See the meetings for one day"),
        "ThinkingState" => (
            "Conversations & Agent Work",
            "Show what an agent is doing now",
        ),
        "Checkpoint" => ("Conversations & Agent Work", "Resume work at a saved point"),
        "Queue" => ("Conversations & Agent Work", "Review upcoming requests"),
        "Reasoning" => ("Conversations & Agent Work", "Expand a model’s reasoning"),
        "ChainOfThought" => (
            "Conversations & Agent Work",
            "Follow a sequence of reasoning steps",
        ),
        _ => panic!("{name} needs a purpose in the widget picker in docs/AI-GUIDE.md"),
    }
}

pub fn register(site: &mut Site) -> Vec<Entry> {
    let guides: Vec<_> = site
        .manifest
        .pages
        .iter()
        .filter(|p| p.path.starts_with("/docs/") && p.source.starts_with("docs/site/"))
        .map(|p| {
            (
                &p.path,
                fs::read_to_string(site.repo.join(&p.source)).unwrap_or_default(),
            )
        })
        .collect();
    let mut entries = Vec::new();
    for sample in samples() {
        let name = sample.name;
        let mut needs = vec![];
        let mut kind = "";
        for group in &site.catalog {
            for row in &group.entries {
                if row.names.iter().any(|n| n == name) {
                    if needs.is_empty() {
                        kind = &group.title;
                    }
                    needs.push(plain(&row.need));
                }
            }
        }
        if needs.is_empty() {
            let (group, description) = fallback(name);
            kind = group;
            needs.push(description.into());
        }
        let guide = guides
            .iter()
            .max_by_key(|(_, text)| text.matches(&format!("{name}::")).count())
            .filter(|(_, text)| text.contains(&format!("{name}::")))
            .map_or("/docs/builders-guide/", |(p, _)| p.as_str())
            .to_owned();
        let mut group = match name {
            "TitleBar" => "Overlays & Native Desktop",
            "GlanceBoard" => "Navigation, Layout & Containers",
            "Shared" | "Following" | "ApplicationHost" => "Navigation, Layout & Containers",
            "SeriesChart" | "BarChart" | "Sparkline" | "Heatmap" | "Bars" | "RingGauge"
            | "DualRing" | "Gauge" => "Charts",
            _ => kind,
        }
        .to_owned();
        let mut guide = guide;
        if name == "GlanceBoard" {
            guide = "/docs/glance-board/".into();
        }
        if let Some(shelf) = sample.shelf {
            if let Some((_, label, _)) = crate::glance::SHELVES
                .iter()
                .find(|(id, _, _)| *id == shelf)
            {
                group = format!("Glance · {label}");
                guide = if shelf == "music" {
                    "/docs/music/".into()
                } else {
                    format!("/docs/glance-{shelf}/")
                };
            }
        }
        assert!(
            site.manifest.by_path(&guide).is_some(),
            "Missing guide for {name}"
        );
        let mut h = host(&sample, true, true);
        // WindowRoot and Container surround the actual widget in every sample.
        let rect = h.layout().children[0].children[0].bounds;
        let frame = format!(
            "{:.0} {:.0} {:.0} {:.0} {} {}",
            rect.x, rect.y, rect.width, rect.height, h.width, h.height
        );
        let height = h.height.max(host(&sample, true, false).height);
        if sample.shelf.is_some() {
            h.widget = sample.preview(GlanceSize::Large, GlanceState::Live, false);
            h.height = 384;
            h.layout();
        }
        let tree = h.accessibility_tree();
        let target = tree.iter().find(|n| n.interactive);
        let touch = target.is_some();
        let speech = target
            .or_else(|| {
                tree.iter()
                    .find(|n| !matches!(n.access_role, AccessRole::Group))
            })
            .map_or_else(
                || {
                    format!(
                        "Label the surrounding group with its purpose, such as “{}”.",
                        needs[0]
                    )
                },
                |node| {
                    format!(
                        "The example exposes “{}” ({:?}).",
                        node.spoken_name(),
                        node.access_role
                    )
                },
            );
        let preferred = h
            .widget
            .child
            .child
            .measure(Constraints::loose(Size::new(400., 480.)), &h.context())
            .height;
        let size = if sample.shelf.is_some() {
            "all"
        } else if preferred <= 64. {
            "small"
        } else if preferred <= 200. {
            "medium"
        } else {
            "large"
        };
        let moving = h.widget.wants_tick()
            || matches!(
                name,
                "HeartRate"
                    | "AnimatedNumber"
                    | "Celebration"
                    | "AnimatedImage"
                    | "ReactionBurst"
                    | "ProgressRing"
                    | "ActivityIndicator"
                    | "Skeleton"
                    | "SkeletonText"
                    | "Slide"
                    | "Fade"
                    | "Collapse"
                    | "Crossfade"
                    | "Transition"
            );
        let data = matches!(sample.shelf, Some("home" | "body" | "watch" | "travel"))
            || matches!(
                name,
                "Waveform"
                    | "LiveCaptions"
                    | "TickerCard"
                    | "OrderBook"
                    | "UsageStream"
                    | "WorldHours"
                    | "WeatherPanel"
                    | "WorldClock"
                    | "LogView"
                    | "Scoreboard"
                    | "NowPlaying"
                    | "AgentRuns"
                    | "CostMeter"
                    | "Seismograph"
                    | "FlightHorizon"
            );
        let need = match name {
            "Button" => "Run one action, such as saving changes",
            "IconButton" => "Put an action behind a familiar symbol",
            "Text" => "Display text people can select and copy",
            "Rule" => "Separate sections with a thin line",
            "Space" => "Leave a gap between items",
            "BarChart" => "Compare quantities using simple or stacked bars",
            "Table" => "Sort rows by column and select a record",
            "SeriesChart" => "Compare values, trends, distributions and flows",
            "PickList" => "Choose one option from a dropdown",
            "TextBox" => "Enter a single line of text",
            _ => &needs[0],
        }
        .to_owned();
        if !needs.contains(&need) {
            needs.push(need.clone());
        }
        entries.push(Entry {
            sample,
            kind: group,
            need,
            terms: needs.join(" "),
            guide,
            size,
            touch,
            moving,
            data,
            speech,
            height,
            frame,
        });
    }
    let mut addresses = BTreeSet::new();
    for entry in &entries {
        let path = format!("{ROOT}{}/", entry.sample.name.to_lowercase());
        assert!(
            addresses.insert(path.clone()),
            "Duplicate widget address {path}"
        );
        site.manifest.pages.push(Page {
            path,
            source: "examples/finder/samples.rs".into(),
            label: None,
            group: None,
        });
    }
    entries
}

fn image(root: &str, name: &str) -> String {
    let src = format!("{root}assets/shots/widget-{name}");
    // Only set src near the viewport. WebKit can fetch every source in a dark
    // picture, even when its img has loading=lazy.
    format!(r#"<img data-shot="{src}" decoding="async" alt="">"#)
}

// Preserve the Rust identifier for search, addresses and copyable code.
fn display_name(name: &str) -> String {
    match name {
        "QrCode" => return "QR code".into(),
        "PdfView" => return "PDF view".into(),
        "Svg" => return "SVG".into(),
        "PickList" => return "Dropdown".into(),
        _ => {}
    }
    let mut title = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !title.is_empty() {
            title.push(' ');
            title.push(c.to_ascii_lowercase());
        } else {
            title.push(c);
        }
    }
    title
}

// These shortcuts span the more specialized guide sections in the Kind filter.
fn topic(e: &Entry) -> &'static str {
    match e.sample.name {
        "List" | "Table" | "ActionList" | "VirtualList" | "WidgetList" | "DragList"
        | "FileTree" | "NavigationTree" | "MatrixView" | "KanbanBoard" | "GlanceBoard" => {
            "Lists and tables"
        }
        "OrderBook" | "BudgetCard" | "PaymentField" | "TickerCard" | "CostMeter" | "Basket" => {
            "Money"
        }
        "NowPlaying" | "PianoRoll" | "SoundTrack" | "MixerDesk" | "SyncedLyrics" | "Waveform" => {
            "Music"
        }
        "HouseModel" => "Home",
        "MapView" => "Travel",
        "MessageBubble" | "ModelPicker" | "ModelSelector" => "AI and chat",
        _ => match e.sample.shelf {
            Some("body") => "Health",
            Some("home") => "Home",
            Some("travel") => "Travel",
            Some("music") => "Music",
            Some("play") => "Games",
            _ => match e.kind.as_str() {
                "Inputs & Actions" | "Fields for More Than Text" => "Buttons and input",
                "Charts" => "Charts",
                "Conversations & Agent Work" | "Working with AI Models" => "AI and chat",
                "Calendars & Scheduling" => "Dates and time",
                _ => "",
            },
        },
    }
}

fn options(id: &str, label: &str, values: &[&str], selected: &str) -> String {
    let mut html = format!(r#"<fieldset class="options" id="{id}"><legend>{label}</legend>"#);
    for &word in values {
        let value = match word {
            "Any" => String::new(),
            "Enabled" => "live".into(),
            _ => word.to_ascii_lowercase(),
        };
        let checked = if word == selected { " checked" } else { "" };
        let _ = write!(
            html,
            r#"<label><input type="radio" name="{id}" value="{value}"{checked}>{word}</label>"#
        );
    }
    html.push_str("</fieldset>");
    html
}

fn index(entries: &[Entry]) -> String {
    let mut html = String::from(
        r#"<section class="finder"><h1>All widgets</h1>
<div class="find-bar"><input type="search" id="find" aria-label="Find a widget" placeholder="Search by name or task" autocomplete="off" spellcheck="false"><button aria-controls="filters" aria-expanded="false" id="refine">Filters</button></div>
<div id="filters" hidden><label>Kind <select id="kind"><option value="">All kinds</option>"#,
    );
    for kind in entries.iter().map(|e| &e.kind).collect::<BTreeSet<_>>() {
        let _ = write!(html, "<option>{}</option>", escaped(kind));
    }
    let mut topics = String::new();
    for label in [
        "Buttons and input",
        "Lists and tables",
        "Charts",
        "Health",
        "Home",
        "Money",
        "Travel",
        "Music",
        "AI and chat",
        "Dates and time",
        "Games",
    ] {
        if entries.iter().any(|e| topic(e) == label) {
            let _ = write!(topics, r#"<button aria-pressed="false">{label}</button>"#);
        }
    }
    let _ = write!(
        html,
        r#"</select></label>{}
<label><input type="checkbox" id="touch">Touch</label><label><input type="checkbox" id="moving">Moving</label><label><input type="checkbox" id="data">Shows live data</label></div>
<div id="topics" role="group" aria-label="Topics">{topics}</div>
<div class="result-line"><output aria-live="polite">{} widgets</output><button hidden id="reset">Clear all</button></div>
<div class="tiles">"#,
        options("size", "Size", &["Any", "Small", "Medium", "Large"], "Any"),
        entries.len()
    );
    // Start with a cross-section, then follow the guide. Related links still
    // use the guide order.
    let first = [
        "HeartRate",
        "Thermostat",
        "PickList",
        "Table",
        "Companion",
        "Calendar",
        "Waveform",
        "BarChart",
    ];
    let mut order: Vec<_> = entries.iter().collect();
    order.sort_by_key(|e| {
        first
            .iter()
            .position(|n| *n == e.sample.name)
            .unwrap_or(first.len())
    });
    for e in order {
        let n = e.sample.name;
        let flags = [(e.touch, "touch"), (e.moving, "moving"), (e.data, "data")]
            .into_iter()
            .filter_map(|(yes, label)| yes.then_some(label))
            .collect::<Vec<_>>()
            .join(" ");
        let _ = write!(
            html,
            r#"<a href="./{}/" data-item="{n}" data-words="{}|{}" data-kind="{}" data-size="{}" data-flags="{flags}" data-topic="{}"><span class="picture" data-frame="{}">{}</span><strong>{}</strong><span>{}</span></a>"#,
            n.to_lowercase(),
            escaped(e.sample.words),
            escaped(&e.terms),
            escaped(&e.kind),
            e.size,
            topic(e),
            e.frame,
            image("../", n),
            display_name(n),
            escaped(&e.need)
        );
    }
    html.push_str(r#"</div><nav class="related"><a href="../widgets/">Browse the widget guide</a></nav></section>"#);
    html
}

fn advice(e: &Entry) -> &'static str {
    match e.sample.name {
        "Text" => "Use rich text when only part of a sentence is a link.",
        "Button" => "Use a switch when the action has a persistent on or off state.",
        "IconButton" => "Prefer a button with a visible label for an unfamiliar action.",
        "TimeGrid" | "EventMonth" => {
            "Use an agenda when the order of events matters more than gaps between them."
        }
        "Calendar" => "Use a date picker if the calendar should close after one choice.",
        "DatePicker" => "Use a date range picker for a start and end date.",
        "ComboBox" => "Use a dropdown for a short set of fixed options.",
        "Slider" | "VerticalSlider" => {
            "Use a number field when people must specify an exact value."
        }
        "TextEditor" => "Use a code editor for syntax highlighting.",
        "ProgressRing" | "Skeleton" | "SkeletonText" => {
            "Use a progress bar when the amount of work left is known."
        }
        "Thermostat" => "Use a temperature readout alone if the person cannot change the target.",
        "HeartRate" => "Use a vital reading for a single measurement without beat history.",
        "Table" => "Use a matrix view for very large sheets or a list for a single column.",
        "PickList" | "Radio" => "Use a combo box when people need to search a long list.",
        "TextBox" => "Use secure input for secrets or a text editor for multiple lines.",
        "SecureInput" => "Use a text box for values people need to check and copy.",
        "Switch" => "Use a checkbox when a choice takes effect only after submission.",
        "Checkbox" => "Use radio buttons for mutually exclusive options.",
        _ if e.kind.contains("Games") => "For a finished match, show the result with a scoreboard.",
        _ if e.kind.contains("Music") => {
            "For playback of a recorded track, use the Now playing card."
        }
        _ if e.kind.contains("Characters") => {
            "For important status changes, include a written notice that remains after the reaction."
        }
        _ if e.kind.contains("Overlays") => {
            "Keep information people need throughout a task in the main page."
        }
        _ if e.kind.contains("Voice") => {
            "Pair audio with a written transcript when people need to refer back to it."
        }
        _ if e.kind.contains("Creative") => {
            "For a finished picture with no editing tools, use an image."
        }
        _ if e.sample.shelf.is_some() => {
            "Use a full chart or table when people need to compare individual readings."
        }
        _ if e.kind.contains("Layout") || e.kind == "Phones & Tablets" => {
            "For a single action, start with a button and add layout only when several controls share the view."
        }
        _ if e.kind.contains("Agent") || e.kind.contains("AI") => {
            "For a plain announcement, use a notice so readers do not have to follow a conversation."
        }
        _ if e.kind.contains("Inputs") || e.kind.contains("Fields") => {
            "For a read-only value, use text with a label so readers do not expect an edit."
        }
        _ if e.data => "For an exact list of numbers, prefer a table with named columns.",
        _ => "For a short, read-only label, use text instead.",
    }
}

fn detail(entries: &[Entry], e: &Entry) -> String {
    let s = &e.sample;
    let name = s.name;
    let height = if s.shelf.is_some() { 0 } else { e.height };
    let mut html = format!(
        r#"<article class="finder detail"><a class="back" href="../">← All widgets</a>
<p class="kind">{}</p><h1>{}</h1><p>{}</p>
<div class="choices">{}"#,
        escaped(&e.kind),
        display_name(name),
        escaped(&e.need),
        options("scale", "Size", &["Small", "Medium", "Large"], "Large")
    );
    if s.shelf.is_some() {
        html.push_str(&options(
            "state",
            "State",
            &["Live", "Stale", "Offline", "Missing"],
            "Live",
        ));
    }
    if s.disabled.is_some() {
        html.push_str(&options(
            "state",
            "State",
            &["Enabled", "Disabled"],
            "Enabled",
        ));
    }
    let _ = write!(
        html,
        r#"<button id="restart">Reset</button><button id="pause">Stop</button><output aria-live="polite">Preview</output></div>
<div class="stage"><div data-live="{name}" data-height="{height}" data-fit="{}" class="picture">{}</div></div>
<p class="advice">{}</p><h2>Rust example</h2>"#,
        e.size,
        image("../../", name),
        advice(e)
    );
    let code = format!(
        "use rusty_gui::{{prelude::*, *}};\n\nlet widget = {};",
        s.code
    );
    if matches!(name, "MediaPlayer" | "PdfView") {
        html.push_str("<p>Replace the sample path with the path to your own file.</p>");
    }
    if s.shelf.is_some() {
        html.push_str("<p>The preview uses sample readings from the gallery. Start with this constructor and add your own data.</p>");
    }
    html.push_str(&code_block("rust", &code));
    let keys = match name {
        "PickList" | "ComboBox" => {
            "Open with Enter, move with the arrows and press Enter to choose. Escape cancels."
        }
        "Thermostat" => {
            "Tab to the temperature dial and use the arrows, or activate the plus and minus buttons."
        }
        "Button" | "IconButton" | "Checkbox" | "Radio" | "Switch" => {
            "Tab to the control and press Space to activate it."
        }
        "TextBox" | "SecureInput" | "TextEditor" | "CodeEditor" => {
            "Use Left and Right to move the caret. Hold Shift to select."
        }
        "Table" => {
            "Press Up from the first row to reach the column heading. Enter cycles the sort order. Use Down to return to the rows."
        }
        "Slider" | "VerticalSlider" | "RangeSlider" => "Use the arrow keys to change the value.",
        _ if e.touch => "Use Tab and Shift+Tab to move between controls.",
        _ => "Tab passes over static content.",
    };
    let _ = write!(
        html,
        r#"<h2>Keyboard and screen readers</h2><p>{keys} To leave the preview, press Escape twice, then Tab.</p><p>{}</p>
<nav class="related" aria-label="Learn more"><a href="../..{}">Read the guide</a>"#,
        escaped(&e.speech),
        e.guide
    );
    let peers: Vec<_> = entries.iter().filter(|x| x.kind == e.kind).collect();
    let i = peers
        .iter()
        .position(|x| x.sample.name == name)
        .unwrap_or_default();
    for other in [(i + peers.len() - 1) % peers.len(), (i + 1) % peers.len()]
        .into_iter()
        .collect::<BTreeSet<_>>()
    {
        let n = peers[other].sample.name;
        if n != name {
            let _ = write!(
                html,
                r#"<a href="../{}/">{}</a>"#,
                n.to_lowercase(),
                display_name(n)
            );
        }
    }
    html.push_str("</nav></article>");
    html
}

pub fn render(entries: &[Entry], page: &Page) -> Rendered {
    let (title, description, body) = if page.path == ROOT {
        (
            "All widgets".into(),
            "Search Rusty GUI widgets by name, task, size and interaction.".into(),
            index(entries),
        )
    } else {
        let slug = page
            .path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default();
        let e = entries
            .iter()
            .find(|e| e.sample.name.eq_ignore_ascii_case(slug))
            .unwrap_or_else(|| panic!("Missing example for {slug}"));
        (
            display_name(e.sample.name),
            e.need.clone(),
            detail(entries, e),
        )
    };
    Rendered {
        title,
        description,
        body,
        headings: vec![],
        passages: vec![],
        wide: true,
        app: false,
    }
}
