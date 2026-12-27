//! Keyed results for fields that keep their own focus and free text.
use super::{List, ListRowItem, ListVariant, actions::Leading, navigate};
use crate::{
    Avatar, Canvas, Constraints, Event, EventResponse, IconName, Key, LayoutNode, Rect, Size,
    UiContext, Widget, WidgetId,
};
use std::collections::HashMap;

/// A result with an opaque key and independent display strings.
#[derive(Clone, Debug)]
pub struct Suggestion {
    row: ListRowItem,
    leading: Option<Leading>,
}
impl Suggestion {
    /// Keys must be unique across groups. Titles need not be.
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            row: ListRowItem::new(key, title),
            leading: None,
        }
    }
    /// The stable application key.
    pub fn key(&self) -> &str {
        &self.row.id
    }
    /// Adds a second line such as an address.
    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.row.description = Some(detail.into());
        self
    }
    /// Adds a leading symbol, replacing any avatar.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.leading = Some(Leading::Icon(icon));
        self
    }
    /// Replaces the leading symbol with a photo or initials and optional presence.
    #[must_use]
    pub fn with_avatar(mut self, avatar: Avatar) -> Self {
        self.leading = Some(Leading::Avatar(Box::new(avatar)));
        self
    }
    /// Adds a short trailing status.
    #[must_use]
    pub fn with_status(mut self, status: impl Into<String>) -> Self {
        self.row.meta = Some(status.into());
        self
    }
    /// Shows the row but skips it for navigation and acceptance.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.row.disabled = disabled;
        self
    }
}
/// A nonselectable heading and the matching rows in caller order.
#[derive(Clone, Debug)]
pub struct SuggestionGroup {
    heading: String,
    rows: Vec<Suggestion>,
}
impl SuggestionGroup {
    /// An empty heading presents the rows alone.
    pub fn new(heading: impl Into<String>, rows: Vec<Suggestion>) -> Self {
        Self {
            heading: heading.into(),
            rows,
        }
    }
}
/// Virtualized suggestions. Forward keys from the owning field before editing or submitting.
/// Place loading, retry and empty controls beside this widget.
#[derive(Debug)]
pub struct SuggestionList {
    list: List,
    keys: HashMap<String, usize>,
    wrap: bool,
    tab: bool,
    own_focus: bool,
    choice: Option<String>,
    query: Option<WidgetId>,
}
impl SuggestionList {
    /// Starts with no active row. Navigation clamps at the ends by default.
    pub fn new(rows: Vec<Suggestion>) -> Self {
        let mut view = Self {
            list: List::new(vec![])
                .with_label("Suggestions")
                .with_variant(ListVariant::Plain),
            keys: HashMap::new(),
            wrap: false,
            tab: false,
            own_focus: false,
            choice: None,
            query: None,
        };
        view.set_rows(rows);
        view
    }
    /// Gives standalone results keyboard focus on a press. By default an owning field keeps it.
    #[must_use]
    pub fn with_own_focus(mut self, own: bool) -> Self {
        self.own_focus = own;
        self
    }
    /// Wraps arrows between the first and last enabled rows.
    #[must_use]
    pub fn with_wrap(mut self, wrap: bool) -> Self {
        self.wrap = wrap;
        self
    }
    /// Lets Tab accept an active suggestion. Shift+Tab should always go on.
    #[must_use]
    pub fn with_tab_accept(mut self, tab: bool) -> Self {
        self.tab = tab;
        self
    }
    /// Replaces all rows, preserving the highlighted key only if still enabled.
    pub fn set_rows(&mut self, rows: Vec<Suggestion>) {
        self.set_groups(vec![SuggestionGroup::new("", rows)])
    }
    /// Replaces already filtered groups. Empty groups are omitted.
    pub fn set_groups(&mut self, groups: Vec<SuggestionGroup>) {
        let old = self.active_key().map(str::to_owned);
        let mut rows = Vec::new();
        self.keys.clear();
        self.list.headings.clear();
        self.list.accessories.items.clear();
        self.list.accessories.avatars = 0;
        for group in groups {
            if group.rows.is_empty() {
                continue;
            }
            if !group.heading.is_empty() {
                self.list.headings.push(rows.len());
                rows.push(ListRowItem::new("", group.heading).with_disabled(true));
            }
            for Suggestion { row, leading } in group.rows {
                if let Some(leading) = leading {
                    self.list.set_leading(&row.id, leading);
                }
                if !row.disabled {
                    self.keys.insert(row.id.clone(), rows.len());
                }
                rows.push(row);
            }
        }
        self.list.row_ids = WidgetId::next();
        self.list.items = rows;
        self.list.descriptions = self.list.items.iter().any(|r| r.description.is_some());
        self.list.rows.forget();
        self.highlight(old.and_then(|s| self.keys.get(&s).copied()));
    }
    /// Underlines every query word in titles and details, ignoring case. A long
    /// detail opens near its first match. An empty query clears the marks.
    /// This does not filter rows, change the active key or start a request.
    pub fn set_query(&mut self, query: &str) {
        self.list.marks = super::query::Marks::new(query);
    }
    /// Clears old results and issues a fresh token for a delayed search.
    pub fn begin_query(&mut self) -> WidgetId {
        self.dismiss();
        let token = WidgetId::next();
        self.query = Some(token);
        token
    }
    /// Accepts results only for the current query. More groups may arrive later.
    pub fn supply(&mut self, token: WidgetId, groups: Vec<SuggestionGroup>) -> bool {
        if self.query != Some(token) {
            return false;
        }
        self.set_groups(groups);
        true
    }
    /// Clears the view and invalidates outstanding replies.
    pub fn dismiss(&mut self) {
        self.query = None;
        self.set_rows(vec![]);
    }
    /// Key of the enabled row shown as active.
    pub fn active_key(&self) -> Option<&str> {
        self.list.selected.map(|i| self.list.items[i].id.as_str())
    }
    fn highlight(&mut self, index: Option<usize>) -> bool {
        self.list.selected = index;
        self.list.reveal_selection = true;
        index.is_some()
    }
    /// Highlights and reveals a key. An unknown or disabled key clears the highlight.
    pub fn set_active_key(&mut self, key: &str) -> bool {
        self.highlight(self.keys.get(key).copied())
    }
    /// Handles one unmodified key. Returns true only if the field should consume it.
    pub fn handle_key(&mut self, key: Key) -> bool {
        match key {
            Key::Enter | Key::Tab if key != Key::Tab || self.tab => {
                let Some(id) = self.active_key() else {
                    return false;
                };
                self.choice = Some(id.to_owned());
                true
            }
            Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                let from = self.list.selected;
                let next = |cursor| {
                    navigate(cursor, self.list.items.len(), key, |i| {
                        !self.list.items[i].disabled
                    })
                };
                let mut to = next(from);
                if self.wrap && to == from && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                    to = next(None)
                }
                self.highlight(to)
            }
            _ => false,
        }
    }
    /// Consumes one acceptance, including explicit re-selection.
    pub fn take_choice(&mut self) -> Option<String> {
        self.choice.take()
    }
}
impl Widget for SuggestionList {
    fn id(&self) -> WidgetId {
        self.list.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.list.measure(c, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.list.layout(bounds, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.list.paint(c, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::KeyDown { key, modifiers, .. } = e {
            return if ctx.is_focused(self.id())
                && *modifiers == Default::default()
                && self.handle_key(*key)
            {
                EventResponse::HANDLED_REPAINT
            } else {
                EventResponse::IGNORED
            };
        }
        let mut response = self.list.handle_event(e, ctx);
        if !self.own_focus {
            response.request_focus = false;
            response.release_focus = false;
        }
        if self.list.was_activated() {
            self.handle_key(Key::Enter);
        }
        response
    }
}
