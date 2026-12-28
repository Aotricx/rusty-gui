//! Style tokens and icons for the documentation pages, taken from the library itself.
use rusty_gui::markdown::{TokenKind, token_color};
use rusty_gui::scene::{Primitive, SceneBuilder};
use rusty_gui::widgets::draw_icon;
use rusty_gui::{
    BUILTIN_PRESETS, Canvas, Color, DATA_PALETTE_LEN, Density, IconName, Rect, Theme, ThemeMode,
    ThemePreset, data_color,
};
use std::fmt::Write;

/// The two appearances every built-in preset is generated for.
pub const MODES: [(ThemeMode, &str); 2] = [(ThemeMode::Light, "light"), (ThemeMode::Dark, "dark")];

/// Builds the theme a preset produces with its own corner style.
pub fn theme(preset: &ThemePreset, mode: ThemeMode) -> Theme {
    Theme::generate(
        preset.name,
        preset.accent_hex,
        mode,
        preset.default_corners,
        Density::Comfortable,
    )
}

/// Semantic palette entries in the order the reference page lists them.
pub fn palette(theme: &Theme) -> [(&'static str, Color); 25] {
    let p = &theme.palette;
    [
        ("bg", p.bg),
        ("surface", p.surface),
        ("surface-sunken", p.surface_sunken),
        ("surface-raised", p.surface_raised),
        ("surface-control", p.surface_control),
        ("surface-overlay", p.surface_overlay),
        ("text", p.text),
        ("muted", p.muted),
        ("border", p.border),
        ("border-strong", p.border_strong),
        ("field-edge", p.field_edge),
        ("border-subtle", p.border_subtle),
        ("hover", p.hover),
        ("press", p.press),
        ("selected", p.selected),
        ("accent", p.accent),
        ("accent-text", p.accent_text),
        ("accent-ink", p.accent_ink),
        ("accent-soft", p.accent_soft),
        ("focus", p.focus),
        ("scrim", p.scrim),
        ("success", p.success),
        ("warning", p.warning),
        ("danger", p.danger),
        ("info", p.info),
    ]
}

const SYNTAX: [(TokenKind, &str); 11] = [
    (TokenKind::Keyword, "k"),
    (TokenKind::Type, "t"),
    (TokenKind::String, "s"),
    (TokenKind::Number, "n"),
    (TokenKind::Comment, "c"),
    (TokenKind::Function, "f"),
    (TokenKind::Macro, "m"),
    (TokenKind::Operator, "o"),
    (TokenKind::Punctuation, "p"),
    (TokenKind::DiffAdd, "a"),
    (TokenKind::DiffRemove, "r"),
];

fn css_color(color: Color) -> String {
    if color.a == 255 {
        color.to_hex()
    } else {
        format!("{}{:02x}", color.to_hex(), color.a)
    }
}

fn px(value: f32) -> String {
    // Token values are whole or half pixels. Trim the fraction when it is zero.
    if value.fract() == 0. {
        format!("{value:.0}px")
    } else {
        format!("{value}px")
    }
}

/// Custom properties for one generated theme.
fn declarations(css: &mut String, theme: &Theme) {
    let mode = match theme.mode {
        ThemeMode::Dark => "dark",
        ThemeMode::Light => "light",
    };
    let _ = write!(css, "color-scheme:{mode};");
    for (name, color) in palette(theme) {
        let _ = write!(css, "--{name}:{};", css_color(color));
    }
    let p = &theme.palette;
    for step in 1..=12 {
        let _ = write!(css, "--n{step}:{};", css_color(p.neutral_scale.step(step)));
        let _ = write!(css, "--a{step}:{};", css_color(p.accent_scale.step(step)));
    }
    for index in 0..DATA_PALETTE_LEN {
        let _ = write!(css, "--d{index}:{};", css_color(data_color(theme, index)));
    }
    // Code is drawn on the sunken surface, so its inks are checked against that fill.
    for (kind, name) in SYNTAX {
        let ink = token_color(kind, theme, p.surface_sunken);
        let _ = write!(css, "--tk-{name}:{};", css_color(ink));
    }
    let r = theme.radii;
    for (name, value) in [
        ("xs", r.xs),
        ("sm", r.sm),
        ("md", r.md),
        ("lg", r.lg),
        ("xl", r.xl),
        ("xxl", r.xxl),
        ("control", r.control()),
    ] {
        let _ = write!(css, "--r-{name}:{};", px(value));
    }
}

/// Values shared by every preset: spacing, type sizes, control heights, strokes and timing.
fn shared(css: &mut String) {
    let theme = Theme::default_dark();
    let s = theme.spacing;
    css.push_str(":root{");
    for (name, value) in [
        ("0_5", s.s0_5),
        ("1", s.s1),
        ("1_5", s.s1_5),
        ("2", s.s2),
        ("3", s.s3),
        ("4", s.s4),
        ("5", s.s5),
        ("6", s.s6),
        ("8", s.s8),
    ] {
        let _ = write!(css, "--s{name}:{};", px(value));
    }
    let t = theme.type_scale;
    for (name, value) in [
        ("meta", t.meta),
        ("label", t.label),
        ("copy", t.copy),
        ("copy-lg", t.copy_lg),
        ("heading", t.heading),
        ("display", t.display),
    ] {
        // Type sizes follow the reader's root font size.
        let _ = write!(css, "--t-{name}:{}rem;", value / 16.);
    }
    let h = theme.control_heights;
    for (name, value) in [
        ("xs", h.xs),
        ("sm", h.sm),
        ("md", h.md),
        ("lg", h.lg),
        ("touch", h.touch),
    ] {
        let _ = write!(css, "--h-{name}:{};", px(value));
    }
    let m = theme.motion;
    let _ = writeln!(
        css,
        "--fast:{}ms;--normal:{}ms;--slow:{}ms;--stroke:{};--input-stroke:{};--ring:{};--ring-offset:{};}}",
        m.fast_ms,
        m.normal_ms,
        m.slow_ms,
        px(theme.border_width()),
        px(theme.input_border_width()),
        px(theme.focus_width),
        px(theme.focus_offset),
    );
}

/// The stylesheet holding every preset in both appearances.
///
/// Without a script the page follows the system appearance in the default preset. The theme
/// menu sets `data-preset` and `data-mode` on the root element to choose another.
pub fn stylesheet() -> String {
    let mut css = String::from("/* Generated from the rusty-gui theme engine. Do not edit. */\n");
    shared(&mut css);
    let fallback = &BUILTIN_PRESETS[0];
    css.push_str(":root{");
    declarations(&mut css, &theme(fallback, ThemeMode::Light));
    css.push_str("}\n@media (prefers-color-scheme:dark){:root{");
    declarations(&mut css, &theme(fallback, ThemeMode::Dark));
    css.push_str("}}\n");
    for preset in BUILTIN_PRESETS {
        for (mode, name) in MODES {
            let _ = write!(
                css,
                ":root[data-preset=\"{}\"][data-mode=\"{name}\"]{{",
                preset.id
            );
            declarations(&mut css, &theme(preset, mode));
            css.push_str("}\n");
        }
        // The seed itself, for choosers that show every preset at once.
        let _ = writeln!(css, ".seed-{}{{--seed:{}}}", preset.id, preset.accent_hex);
    }
    for (name, _) in palette(&Theme::default_dark()) {
        let _ = writeln!(css, ".sw-{name}{{background:var(--{name})}}");
    }
    for step in 1..=12 {
        let _ = writeln!(css, ".sw-n{step}{{background:var(--n{step})}}");
        let _ = writeln!(css, ".sw-a{step}{{background:var(--a{step})}}");
    }
    for index in 0..DATA_PALETTE_LEN {
        let _ = writeln!(css, ".sw-d{index}{{background:var(--d{index})}}");
    }
    css
}

/// Every icon with the name used on the reference page.
pub const ICONS: [IconName; 78] = [
    IconName::Plus,
    IconName::Minus,
    IconName::Close,
    IconName::Check,
    IconName::Search,
    IconName::ChevronDown,
    IconName::ChevronUp,
    IconName::ChevronLeft,
    IconName::ChevronRight,
    IconName::Settings,
    IconName::Sun,
    IconName::Moon,
    IconName::Palette,
    IconName::Copy,
    IconName::Trash,
    IconName::Edit,
    IconName::Refresh,
    IconName::Info,
    IconName::Warning,
    IconName::AlertCircle,
    IconName::Folder,
    IconName::File,
    IconName::Book,
    IconName::Calendar,
    IconName::Sliders,
    IconName::Menu,
    IconName::MoreHorizontal,
    IconName::Play,
    IconName::Pause,
    IconName::Volume,
    IconName::VolumeOff,
    IconName::Captions,
    IconName::Stop,
    IconName::Sparkles,
    IconName::Microphone,
    IconName::Waveform,
    IconName::Laptop,
    IconName::ArrowUp,
    IconName::ArrowDown,
    IconName::Link,
    IconName::Diagram,
    IconName::Branch,
    IconName::Star,
    IconName::Reply,
    IconName::Code,
    IconName::Maximize,
    IconName::Minimize,
    IconName::CheckCircle,
    IconName::CrossCircle,
    IconName::Clock,
    IconName::Circle,
    IconName::ExternalLink,
    IconName::Columns,
    IconName::Archive,
    IconName::Chat,
    IconName::Picture,
    IconName::Home,
    IconName::Mail,
    IconName::Inbox,
    IconName::Send,
    IconName::Attachment,
    IconName::Bell,
    IconName::BellOff,
    IconName::Pin,
    IconName::Flag,
    IconName::Person,
    IconName::People,
    IconName::Smile,
    IconName::Note,
    IconName::Grid,
    IconName::Download,
    IconName::Eye,
    IconName::EyeOff,
    IconName::Lock,
    IconName::Undo,
    IconName::Redo,
    IconName::ReplyAll,
    IconName::Forward,
];

/// Variant name as written in source. A new icon fails to compile until it is listed.
pub const fn icon_name(icon: IconName) -> &'static str {
    match icon {
        IconName::Plus => "Plus",
        IconName::Minus => "Minus",
        IconName::Close => "Close",
        IconName::Check => "Check",
        IconName::Search => "Search",
        IconName::ChevronDown => "ChevronDown",
        IconName::ChevronUp => "ChevronUp",
        IconName::ChevronLeft => "ChevronLeft",
        IconName::ChevronRight => "ChevronRight",
        IconName::Settings => "Settings",
        IconName::Sun => "Sun",
        IconName::Moon => "Moon",
        IconName::Palette => "Palette",
        IconName::Copy => "Copy",
        IconName::Trash => "Trash",
        IconName::Edit => "Edit",
        IconName::Refresh => "Refresh",
        IconName::Info => "Info",
        IconName::Warning => "Warning",
        IconName::AlertCircle => "AlertCircle",
        IconName::Folder => "Folder",
        IconName::File => "File",
        IconName::Book => "Book",
        IconName::Calendar => "Calendar",
        IconName::Sliders => "Sliders",
        IconName::Menu => "Menu",
        IconName::MoreHorizontal => "MoreHorizontal",
        IconName::Play => "Play",
        IconName::Pause => "Pause",
        IconName::Volume => "Volume",
        IconName::VolumeOff => "VolumeOff",
        IconName::Captions => "Captions",
        IconName::Stop => "Stop",
        IconName::Sparkles => "Sparkles",
        IconName::Microphone => "Microphone",
        IconName::Waveform => "Waveform",
        IconName::Laptop => "Laptop",
        IconName::ArrowUp => "ArrowUp",
        IconName::ArrowDown => "ArrowDown",
        IconName::Link => "Link",
        IconName::Diagram => "Diagram",
        IconName::Branch => "Branch",
        IconName::Star => "Star",
        IconName::Reply => "Reply",
        IconName::Code => "Code",
        IconName::Maximize => "Maximize",
        IconName::Minimize => "Minimize",
        IconName::CheckCircle => "CheckCircle",
        IconName::CrossCircle => "CrossCircle",
        IconName::Clock => "Clock",
        IconName::Circle => "Circle",
        IconName::ExternalLink => "ExternalLink",
        IconName::Columns => "Columns",
        IconName::Archive => "Archive",
        IconName::Chat => "Chat",
        IconName::Picture => "Picture",
        IconName::Home => "Home",
        IconName::Mail => "Mail",
        IconName::Inbox => "Inbox",
        IconName::Send => "Send",
        IconName::Attachment => "Attachment",
        IconName::Bell => "Bell",
        IconName::BellOff => "BellOff",
        IconName::Pin => "Pin",
        IconName::Flag => "Flag",
        IconName::Person => "Person",
        IconName::People => "People",
        IconName::Smile => "Smile",
        IconName::Note => "Note",
        IconName::Grid => "Grid",
        IconName::Download => "Download",
        IconName::Eye => "Eye",
        IconName::EyeOff => "EyeOff",
        IconName::Lock => "Lock",
        IconName::Undo => "Undo",
        IconName::Redo => "Redo",
        IconName::ReplyAll => "ReplyAll",
        IconName::Forward => "Forward",
    }
}

/// Finds an icon by its lowercase name, as written in page templates.
pub fn icon_named(name: &str) -> Option<IconName> {
    ICONS
        .into_iter()
        .find(|icon| icon_name(*icon).eq_ignore_ascii_case(name))
}

/// Inline SVG recorded from the routine that paints the icon in an application.
pub fn icon(name: IconName) -> String {
    let mut scene = SceneBuilder::new();
    let size = 24.;
    {
        let mut canvas = Canvas::record(&mut scene, size, size);
        draw_icon(
            &mut canvas,
            Rect::new(0., 0., size, size),
            name,
            1.75,
            Color::WHITE,
        );
    }
    let mut svg = String::from(
        "<svg class=\"icon\" viewBox=\"0 0 24 24\" aria-hidden=\"true\" focusable=\"false\" \
         fill=\"none\" stroke=\"currentColor\" stroke-linecap=\"round\">",
    );
    for command in scene.finish().commands {
        match command.primitive {
            Primitive::Line(line) => {
                let _ = write!(
                    svg,
                    "<path d=\"M{} {}L{} {}\" stroke-width=\"{}\"/>",
                    line.a.x, line.a.y, line.b.x, line.b.y, line.width
                );
            }
            Primitive::Circle(circle) => {
                let _ = write!(
                    svg,
                    "<circle cx=\"{}\" cy=\"{}\" r=\"{}\" fill=\"currentColor\" stroke=\"none\"/>",
                    circle.center.x, circle.center.y, circle.radius
                );
            }
            Primitive::Quad(quad) => {
                let bounds = quad.bounds;
                let width = quad.border_width;
                let half = width / 2.;
                let fill = if quad.fill.a == 0 {
                    "none"
                } else {
                    "currentColor"
                };
                let _ = write!(
                    svg,
                    "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" \
                     stroke-width=\"{width}\" fill=\"{fill}\"/>",
                    bounds.x + half,
                    bounds.y + half,
                    (bounds.width - width).max(0.),
                    (bounds.height - width).max(0.),
                    (quad.radii.top_left - half).max(0.)
                );
            }
            _ => {}
        }
    }
    svg.push_str("</svg>");
    svg
}
