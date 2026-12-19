//! Accessible-name quality: detects names that are widget type names or bare placeholders.
use super::model::AccessRole;

/// Why an accessible name does not describe its element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NameIssue {
    /// The name is a widget type or layout role name (`"Slider"`, `"Panel"`, `"Tabs"`), not a label.
    Generic,
    /// The name is only the placeholder or a format hint (`"YYYY-MM-DD"`, `"#rrggbb"`).
    PlaceholderOnly,
}

/// Normalized (lowercase, alphanumeric only) names that identify a widget kind, not its purpose.
const GENERIC_NAMES: &[&str] = &[
    "activityrail",
    "agentcard",
    "bars",
    "card",
    "colorpicker",
    "combobox",
    "datepicker",
    "dot",
    "dualring",
    "emptystate",
    "examples",
    "group",
    "heatmap",
    "image",
    "list",
    "listbox",
    "meter",
    "notice",
    "overlay",
    "panel",
    "picklist",
    "progress",
    "progressbar",
    "ringgauge",
    "scrollarea",
    "searchfield",
    "segmented",
    "skeleton",
    "skeletontext",
    "slider",
    "sparkline",
    "splitview",
    "statusdot",
    "statuspill",
    "table",
    "tablist",
    "tabs",
    "textbox",
    "texteditor",
    "textfield",
    "themeselector",
    "tilestrip",
    "timeline",
    "toolbar",
    "uptimestrip",
    "verticalslider",
    "virtuallist",
];

fn normalize(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `text` looks like an input format hint (`"YYYY-MM-DD"`, `"hh:mm"`, `"#rrggbb"`).
///
/// A hint has no spaces, uses only date/time/hex pattern letters, contains a separator or `#`,
/// and repeats at least one letter (`yy`, `mm`, `rr`).
#[must_use]
pub fn looks_like_format_hint(text: &str) -> bool {
    let text = text.trim();
    if text.len() < 4 || text.contains(char::is_whitespace) {
        return false;
    }
    let separator = text
        .chars()
        .any(|c| matches!(c, '-' | '/' | ':' | '.' | '#'));
    let pattern = text.chars().all(|c| {
        matches!(c, '-' | '/' | ':' | '.' | '#')
            || matches!(
                c.to_ascii_lowercase(),
                'y' | 'm' | 'd' | 'h' | 's' | 'r' | 'g' | 'b' | 'x'
            )
    });
    let mut chars = text.chars().map(|c| c.to_ascii_lowercase());
    let mut previous = chars.next();
    let mut doubled = false;
    for c in chars {
        doubled |= previous == Some(c) && c.is_alphabetic();
        previous = Some(c);
    }
    separator && pattern && doubled
}

/// Classifies `name`, returning the problem when it fails to describe the element.
///
/// Names of [`AccessRole::StaticText`] and [`AccessRole::Cell`] are their own content and are never
/// judged. A name equal to the `placeholder` (ignoring case and whitespace) or shaped like a format
/// hint is [`NameIssue::PlaceholderOnly`]; a name that is a widget type name is
/// [`NameIssue::Generic`].
#[must_use]
pub fn name_issue(name: &str, placeholder: Option<&str>, role: AccessRole) -> Option<NameIssue> {
    if matches!(role, AccessRole::StaticText | AccessRole::Cell) {
        return None;
    }
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if placeholder.is_some_and(|p| p.trim().eq_ignore_ascii_case(name))
        || looks_like_format_hint(name)
    {
        return Some(NameIssue::PlaceholderOnly);
    }
    GENERIC_NAMES
        .contains(&normalize(name).as_str())
        .then_some(NameIssue::Generic)
}
