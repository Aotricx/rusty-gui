//! Provider, model and effort selection in adjacent cards or one touch panel.
use super::{Control, IconName, SearchField, Svg, caption, draw_icon, label, pick_list::RowWheel};
use crate::{
    AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, Insets, Key, LayerEntry,
    LayerKind, LayerStack, LayoutNode, MouseButton, Point, Rect, Semantics, Size, SvgDocument,
    UiContext, Widget, WidgetId, WidgetRole, overlay::popup_area,
};
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// One complete selection using service identifiers, independent of captions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelSelection {
    /// Provider identifier.
    pub provider: String,
    /// Provider-scoped model identifier.
    pub model: String,
    /// Reasoning setting, empty for models without an effort choice.
    pub effort: String,
}
/// Where a provider asks for an account during selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountStep {
    /// Pick the account before browsing models.
    AfterProvider,
    /// Pick the account after the model and any effort.
    Last,
}

/// One account in a provider's list. Usage percentages are displayed in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelAccount {
    id: String,
    name: String,
    detail: String,
    usage: Vec<u8>,
    reason: String,
}
impl ModelAccount {
    /// Create an account with a stable identifier, title and optional second line.
    #[must_use]
    pub fn new(id: &str, name: &str, detail: &str) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            detail: detail.into(),
            usage: vec![],
            reason: String::new(),
        }
    }
    /// Add a percentage, up to two bars. A missing measurement draws no bar.
    #[must_use]
    pub fn usage(mut self, percent: u8) -> Self {
        if self.usage.len() < 2 {
            self.usage.push(percent.min(100));
        }
        self
    }
    /// Keep this account in search and explain why it cannot be chosen.
    #[must_use]
    pub fn unavailable(mut self, reason: &str) -> Self {
        self.reason = reason.into();
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Accounts {
    step: AccountStep,
    rows: Vec<ModelAccount>,
    current: String,
}

/// A model in a provider's catalog and the reasoning choices it supports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelRoute {
    provider: String,
    brand: String,
    model: String,
    name: String,
    efforts: Vec<(String, String, String)>,
    icon: String,
    default: String,
    symbol: Option<IconName>,
    terminal: bool,
    reason: String,
    provider_reason: String,
    accounts: Option<Arc<Accounts>>,
}
impl ModelRoute {
    /// Create a directly selectable model with separate identifiers and captions.
    #[must_use]
    pub fn new(provider: &str, brand: &str, model: &str, name: &str) -> Self {
        Self {
            provider: provider.into(),
            brand: brand.into(),
            model: model.into(),
            name: name.into(),
            efforts: vec![],
            icon: String::new(),
            default: String::new(),
            symbol: None,
            terminal: false,
            reason: String::new(),
            provider_reason: String::new(),
            accounts: None,
        }
    }
    /// End this provider's route without a model step. Set on its first entry.
    #[must_use]
    pub fn provider_only(mut self) -> Self {
        self.terminal = true;
        self
    }
    /// Draw a plain symbol for a special choice such as an inherited default.
    #[must_use]
    pub fn with_symbol(mut self, symbol: IconName) -> Self {
        self.symbol = Some(symbol);
        self
    }
    /// Explain why this model (or terminal provider) cannot be chosen.
    #[must_use]
    pub fn unavailable(mut self, reason: &str) -> Self {
        self.reason = reason.into();
        self
    }
    /// Keep a provider visible but disable its entire branch. Set on its first entry.
    #[must_use]
    pub fn provider_unavailable(mut self, reason: &str) -> Self {
        self.provider_reason = reason.into();
        self
    }
    /// Offer an account list for this provider. Set on its first entry. An empty list skips this step.
    #[must_use]
    pub fn with_accounts(
        mut self,
        step: AccountStep,
        rows: Vec<ModelAccount>,
        current: &str,
    ) -> Self {
        self.accounts = (!rows.is_empty()).then(|| {
            Arc::new(Accounts {
                step,
                rows,
                current: current.into(),
            })
        });
        self
    }
    /// The identifier of the provider this route belongs to.
    #[must_use]
    pub fn provider_id(&self) -> &str {
        &self.provider
    }
    /// Identifier of this model within its provider.
    #[must_use]
    pub fn model_id(&self) -> &str {
        &self.model
    }
    /// Add an effort level in display order, with optional supporting copy.
    #[must_use]
    pub fn effort(mut self, id: &str, name: &str, detail: &str) -> Self {
        self.efforts.push((id.into(), name.into(), detail.into()));
        self
    }
    /// Highlight this supported level when staging a new model.
    #[must_use]
    pub fn default_effort(mut self, id: &str) -> Self {
        self.default = id.into();
        self
    }
    /// Provide the provider mark as an SVG. A monogram covers missing artwork.
    #[must_use]
    pub fn with_icon(mut self, svg: &str) -> Self {
        self.icon = svg.into();
        self
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Back,
    Row(usize, usize),
}
struct Card {
    rect: Rect,
    title: Rect,
    field: Rect,
    rows: Vec<(usize, Rect)>,
    visible: usize,
    count: usize,
}
impl Card {
    fn empty() -> Self {
        Self {
            rect: Rect::ZERO,
            title: Rect::ZERO,
            field: Rect::ZERO,
            rows: vec![],
            visible: 0,
            count: 0,
        }
    }
}
struct Brand {
    first: usize,
    mark: Option<Svg>,
    trigger: Option<Svg>,
}
/// A model trigger with a searchable provider and model browser. Paint after siblings.
/// Desktop shows adjacent cards. Narrow windows use one card and a back button.
/// Only a complete selection emits a change. Escape and outside press discard staging.
pub struct ModelPicker {
    control: Control,
    options: Vec<ModelRoute>,
    brands: Vec<Brand>,
    selected: ModelSelection,
    account: Option<String>,
    staged_account: Option<usize>,
    staged_effort: Option<usize>,
    current: Option<usize>,
    // Only the open search. Indices remain in catalog order, including after filtering.
    matches: [Vec<usize>; 4],
    provider_size: usize,
    effort_start: usize,
    changed: Option<ModelSelection>,
    layers: Rc<RefCell<LayerStack>>,
    viewport: Option<Rect>,
    popup: Option<Rect>,
    compact: bool,
    step: usize,
    provider: usize,
    model: Option<usize>,
    active: [usize; 4],
    first: [usize; 4],
    fields: [SearchField; 4],
    cards: [Card; 4],
    hover: Option<Hit>,
    press: Option<Hit>,
    wheel: RowWheel,
    overlay_id: WidgetId,
    back_id: WidgetId,
    ids: [Vec<WidgetId>; 4],
}
impl ModelPicker {
    /// Create a picker in catalog order. The first occurrence supplies provider art.
    #[must_use]
    pub fn new(options: Vec<ModelRoute>) -> Self {
        let mut result = Self {
            control: Control::new(),
            options: vec![],
            brands: vec![],
            selected: ModelSelection::default(),
            account: None,
            staged_account: None,
            staged_effort: None,
            current: None,
            matches: Default::default(),
            provider_size: 0,
            effort_start: 0,
            changed: None,
            layers: Rc::default(),
            viewport: None,
            popup: None,
            compact: false,
            step: 0,
            provider: 0,
            model: None,
            active: [0; 4],
            first: [0; 4],
            fields: ["Search providers", "Search models", "", "Search accounts"]
                .map(|s| SearchField::new().with_label(s).with_placeholder(s)),
            cards: std::array::from_fn(|_| Card::empty()),
            hover: None,
            press: None,
            wheel: RowWheel::default(),
            overlay_id: WidgetId::next(),
            back_id: WidgetId::next(),
            ids: std::array::from_fn(|_| vec![]),
        };
        result.set_options(options);
        result
    }
    /// Share overlay dismissal with the surrounding form.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.close();
        self.layers = layers;
        self
    }
    /// Replace a changed catalog. Identical refreshes preserve the open picker and queries.
    pub fn set_options(&mut self, options: Vec<ModelRoute>) {
        if self.options == options {
            return;
        }
        self.close();
        self.options = options;
        self.resolve_selection();
        self.brands.clear();
        let mut seen = std::collections::BTreeSet::new();
        for (first, o) in self.options.iter().enumerate() {
            if seen.insert(&o.provider) {
                let doc = SvgDocument::parse(&o.icon).ok().map(Arc::new);
                let mark = doc.clone().map(Svg::decorative);
                self.brands.push(Brand {
                    first,
                    mark,
                    trigger: doc.map(Svg::decorative),
                });
            }
        }
        self.reset_account();
        let accounts = self
            .options
            .iter()
            .filter_map(|o| o.accounts.as_ref())
            .map(|a| a.rows.len())
            .sum();
        let efforts = self.options.iter().map(|o| o.efforts.len()).sum();
        for (ids, count) in
            self.ids
                .iter_mut()
                .zip([self.options.len(), self.options.len(), efforts, accounts])
        {
            ids.resize_with(count, WidgetId::next);
        }
    }
    /// Synchronize the committed value without producing a change event.
    pub fn set_selection(&mut self, provider: &str, model: &str, effort: &str) {
        if self.selected.provider == provider
            && self.selected.model == model
            && self.selected.effort == effort
        {
            return;
        }
        self.selected = ModelSelection {
            provider: provider.into(),
            model: model.into(),
            effort: effort.into(),
        };
        self.resolve_selection();
        self.reset_account();
    }
    fn reset_account(&mut self) {
        self.account = self
            .options
            .iter()
            .find(|o| o.provider == self.selected.provider)
            .and_then(|o| o.accounts.as_ref())
            .map(|a| a.current.clone());
    }
    /// The account of the committed selection, including after taking the change.
    /// An empty identifier may mean an automatic account. None means no account step.
    pub fn account(&self) -> Option<&str> {
        self.account.as_deref()
    }
    /// Limit the floating cards to the available window or pane.
    pub fn set_viewport(&mut self, r: Rect) {
        self.viewport = Some(r)
    }
    /// Continue at the account step when the account list arrives after model selection.
    /// Returns false if the current provider or model no longer offers that step.
    pub fn open_accounts(&mut self, ctx: &UiContext<'_>) -> bool {
        let Some(m) = self.current else {
            return false;
        };
        if self.control.disabled || self.is_open() {
            return false;
        }
        self.open(ctx);
        if self.accounts().is_empty()
            || !self.reason(0, self.provider).is_empty()
            || !self.reason(1, m).is_empty()
        {
            self.close();
            return false;
        }
        if !self.before() && !self.provider_route().terminal {
            self.choose(1, m);
            if self.step == 2 {
                self.choose(2, self.active[2]);
            }
        }
        self.step = 3;
        self.position(ctx);
        self.reveal(3);
        true
    }
    /// Disable input, also dismissing any open cards.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.control.disabled = disabled;
        if disabled {
            self.close();
            self.control.pressed = false;
        }
    }
    /// Take a completed route exactly once.
    pub fn take_changed(&mut self) -> Option<ModelSelection> {
        self.changed.take()
    }
    /// The committed identifiers.
    pub fn selection(&self) -> &ModelSelection {
        &self.selected
    }
    /// Whether the cards are visible.
    pub fn is_open(&self) -> bool {
        self.popup.is_some()
    }
    /// Bounds of the visible cards, including their gaps.
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.popup
    }
    /// Dismiss the picker without changing the selection.
    pub fn close(&mut self) {
        if self.popup.take().is_some() {
            self.layers.borrow_mut().remove(self.id());
        }
        self.press = None;
        self.hover = None;
        self.model = None;
        self.staged_account = None;
        self.staged_effort = None;
        self.matches = Default::default();
        self.wheel = RowWheel::default();
    }
    fn resolve_selection(&mut self) {
        self.current = self
            .options
            .iter()
            .position(|o| o.provider == self.selected.provider && o.model == self.selected.model);
    }
    fn caption(&self) -> String {
        let Some(i) = self.current else {
            return if self.selected.model.is_empty() {
                "Choose model".into()
            } else {
                self.selected.model.clone()
            };
        };
        let o = &self.options[i];
        let account = self
            .options
            .iter()
            .find(|route| route.provider == o.provider)
            .and_then(|route| route.accounts.as_ref())
            .and_then(|a| {
                a.rows
                    .iter()
                    .find(|r| Some(r.id.as_str()) == self.account())
            });
        let mut caption = match o.efforts.iter().find(|v| v.0 == self.selected.effort) {
            Some(v) => format!("{} · {}", o.name, v.1),
            None => o.name.clone(),
        };
        if let Some(row) = account {
            if o.terminal {
                return row.name.clone();
            }
            if !row.id.is_empty() {
                caption.push_str(" · ");
                caption.push_str(&row.name);
            }
        }
        caption
    }
    fn viewport(&self, ctx: &UiContext<'_>) -> Rect {
        let s = ctx.theme.spacing;
        self.viewport.unwrap_or_else(|| {
            let r = self.control.bounds;
            match popup_area() {
                Some(w) => Rect::new(r.x, w.y, r.width, w.height),
                None => Rect::new(r.x, r.y, r.width, s.s8 * 11. + s.s2),
            }
        })
    }
    fn narrow(&self, ctx: &UiContext<'_>) -> bool {
        let s = ctx.theme.spacing;
        ctx.compact || self.viewport(ctx).width < s.s8 * 20. + s.s5
    }
    fn open(&mut self, ctx: &UiContext<'_>) {
        if self.options.is_empty() || self.control.disabled {
            return;
        }
        self.fields[0].set_value("");
        self.provider = self
            .brands
            .iter()
            .find(|b| self.options[b.first].provider == self.selected.provider)
            .map_or(0, |b| b.first);
        self.matches[0] = self.search(0);
        self.reset_models();
        self.active = [self.provider, self.current.unwrap_or(self.provider), 0, 0];
        self.first = [0; 4];
        self.reset_accounts();
        self.step = if self.narrow(ctx) {
            0
        } else {
            self.next_provider().unwrap_or(0)
        };
        self.position(ctx);
        for col in 0..4 {
            self.reveal(col);
        }
    }
    fn provider_route(&self) -> &ModelRoute {
        &self.options[self.provider]
    }
    fn accounts(&self) -> &[ModelAccount] {
        self.provider_route()
            .accounts
            .as_ref()
            .map_or(&[], |a| a.rows.as_slice())
    }
    fn before(&self) -> bool {
        self.provider_route()
            .accounts
            .as_ref()
            .is_some_and(|a| a.step == AccountStep::AfterProvider)
    }
    fn next_provider(&self) -> Option<usize> {
        let route = self.provider_route();
        if !self.reason(0, self.provider).is_empty() {
            None
        } else if self.before() || route.terminal && route.accounts.is_some() {
            Some(3)
        } else if route.terminal {
            None
        } else {
            Some(1)
        }
    }
    fn reset_accounts(&mut self) {
        self.staged_account = None;
        self.fields[3].set_value("");
        self.matches[3] = self.search(3);
        let selected = if self.provider_route().provider == self.selected.provider {
            self.account()
        } else {
            None
        };
        self.active[3] = self
            .accounts()
            .iter()
            .position(|a| Some(a.id.as_str()) == selected)
            .unwrap_or_default();
        self.first[3] = 0;
    }
    fn reason(&self, col: usize, i: usize) -> &str {
        match col {
            0 if !self.options[i].provider_reason.is_empty() => &self.options[i].provider_reason,
            0 if self.options[i].terminal => &self.options[i].reason,
            1 => &self.options[i].reason,
            3 => &self.accounts()[i].reason,
            _ => "",
        }
    }
    fn reset_models(&mut self) {
        self.fields[1].set_value("");
        self.matches[1] = self.search(1);
        self.provider_size = self.matches[1].len();
    }
    fn search(&self, col: usize) -> Vec<usize> {
        let q = self
            .fields
            .get(col)
            .map_or(String::new(), |s| s.value().trim().to_lowercase());
        let has = |s: &str| q.is_empty() || s.to_lowercase().contains(&q);
        match col {
            0 => self
                .brands
                .iter()
                .map(|b| b.first)
                .filter(|&i| has(&self.options[i].brand) || has(&self.options[i].provider))
                .collect(),
            1 => self
                .options
                .iter()
                .enumerate()
                .filter(|(_, o)| {
                    o.provider == self.options[self.provider].provider
                        && (has(&o.name) || has(&o.model))
                })
                .map(|(i, _)| i)
                .collect(),
            3 => self
                .accounts()
                .iter()
                .enumerate()
                .filter_map(|(i, a)| (has(&a.name) || has(&a.detail)).then_some(i))
                .collect(),
            _ => self
                .model
                .map_or_else(Vec::new, |i| (0..self.options[i].efforts.len()).collect()),
        }
    }
    fn reveal(&mut self, col: usize) {
        let index = self.matches[col]
            .binary_search(&self.active[col])
            .unwrap_or_default();
        let visible = self.cards[col].visible.max(1);
        self.first[col] = self.first[col]
            .min(index)
            .max((index + 1).saturating_sub(visible));
    }
    fn choose(&mut self, col: usize, i: usize) {
        self.hover = None;
        self.press = None;
        self.step = col;
        self.active[col] = i;
        if !self.reason(col, i).is_empty() {
            return;
        }
        if col == 0 {
            self.provider = i;
            self.model = None;
            self.staged_effort = None;
            self.reset_accounts();
            self.reset_models();
            self.active[1] = self
                .current
                .filter(|j| self.options[*j].provider == self.options[i].provider)
                .unwrap_or(i);
            self.first[1] = 0;
            if let Some(next) = self.next_provider() {
                self.step = next;
                self.reveal(next);
                return;
            }
            self.commit(i);
            return;
        }
        if col == 3 {
            self.staged_account = Some(i);
            if self.before() && !self.provider_route().terminal {
                self.model = None;
                self.staged_effort = None;
                self.step = 1;
                self.reveal(1);
                return;
            }
            self.commit(self.model.unwrap_or(self.provider));
            return;
        }
        if col == 1 {
            self.staged_effort = None;
            self.model = Some(i);
        }
        if col == 1 && self.options[i].efforts.len() > 1 {
            self.matches[2] = self.search(2);
            self.effort_start = self.options[..i].iter().map(|o| o.efforts.len()).sum();
            self.step = 2;
            self.first[2] = 0;
            let wanted = if self.current == Some(i) {
                &self.selected.effort
            } else {
                &self.options[i].default
            };
            self.active[2] = self.options[i]
                .efforts
                .iter()
                .position(|v| v.0 == *wanted)
                .unwrap_or_default();
            self.reveal(2);
            return;
        }
        if col == 2 {
            self.staged_effort = Some(i);
        }
        if !self.before() && !self.accounts().is_empty() {
            self.step = 3;
            self.reveal(3);
            return;
        }
        if let Some(m) = self.model {
            self.commit(m);
        }
    }
    fn commit(&mut self, model: usize) {
        self.account = self.staged_account.map(|i| self.accounts()[i].id.clone());
        let o = &self.options[model];
        let effort = o
            .efforts
            .get(self.staged_effort.unwrap_or_default())
            .map(|e| e.0.clone())
            .unwrap_or_default();
        self.selected = ModelSelection {
            provider: o.provider.clone(),
            model: o.model.clone(),
            effort,
        };
        self.resolve_selection();
        self.changed = Some(self.selected.clone());
        self.close();
    }
    fn back(&mut self) {
        if self.step == 0 {
            self.close();
            return;
        }
        self.step = self.previous(self.step);
        self.staged_effort = None;
        if self.step != 2 {
            self.model = None;
        }
        if self.step == 0 || self.step == 3 {
            self.staged_account = None;
        }
        self.hover = None;
        self.press = None;
    }
    fn previous(&self, col: usize) -> usize {
        match col {
            1 if self.before() => 3,
            2 => 1,
            3 if !self.before() && !self.provider_route().terminal => {
                if self
                    .model
                    .is_some_and(|m| self.options[m].efforts.len() > 1)
                {
                    2
                } else {
                    1
                }
            }
            _ => 0,
        }
    }
    fn columns(&self) -> Vec<usize> {
        if self.compact {
            return vec![self.step];
        }
        let mut columns = vec![0];
        if let Some(next) = self.next_provider() {
            columns.push(next);
            if next == 3 && self.staged_account.is_some() && !self.provider_route().terminal {
                columns.push(1);
            }
            if self
                .model
                .is_some_and(|i| self.options[i].efforts.len() > 1)
            {
                columns.push(2);
            }
            if next == 1
                && self.model.is_some()
                && self.provider_route().accounts.is_some()
                && (self.step == 3 || self.staged_effort.is_some())
            {
                columns.push(3);
            }
        }
        columns
    }
    fn position(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let margin = s.s2;
        let view = if ctx.compact {
            self.viewport(ctx)
        } else {
            self.viewport(ctx).inset(Insets::all(margin))
        };
        self.compact = self.narrow(ctx);
        let columns = self.columns();
        let count = columns.len();
        let gap = if ctx.compact { s.touch_gap } else { s.s1 };
        let h = ctx.control_height();
        let width = view.width.min(if ctx.compact {
            view.width
        } else if self.compact {
            s.s8 * 12. + s.s4
        } else {
            count as f32 * (s.s8 * 7. + s.s5) + s.s2 * (count - 1) as f32
        });
        let anchor = self.control.bounds;
        let above = (anchor.y - margin - view.y).max(0.);
        let below = (view.bottom() - anchor.bottom() - margin).max(0.);
        let high = above.max(below);
        // Size against the unfiltered catalog so that typing doesn't move the search field.
        let details = [
            self.brands
                .iter()
                .any(|b| !self.reason(0, b.first).is_empty()),
            self.options.iter().any(|o| !o.reason.is_empty()),
            true,
            true,
        ];
        let row_height = |col: usize| {
            if ctx.compact {
                h
            } else if details[col] {
                h.max(t.type_scale.copy + t.type_scale.label + s.s5)
            } else {
                h
            }
        };
        let required = |col, max_rows: usize| {
            let n = match col {
                0 => self.brands.len(),
                1 => self.provider_size,
                3 => self.accounts().len(),
                _ => self.model.map_or(0, |m| self.options[m].efforts.len()),
            }
            .min(max_rows);
            s.s2 * 2. + h + if col != 2 { h + gap } else { 0. } + n as f32 * (row_height(col) + gap)
        };
        let fit = |rows| {
            columns
                .iter()
                .map(|&col| required(col, rows))
                .fold(0., f32::max)
        };
        let target = fit(if self.compact { 6 } else { 7 });
        let height = view.height.min(if !ctx.compact && high >= fit(2) {
            target.min(high)
        } else {
            target
        });
        let y = if ctx.compact || high < height {
            view.bottom() - height
        } else if above > below {
            anchor.y - margin - height
        } else {
            anchor.bottom() + margin
        };
        let x = if self.compact {
            view.center().x - width * 0.5
        } else {
            anchor.x.clamp(view.x, (view.right() - width).max(view.x))
        };
        let panel = Rect::new(x, y, width, height);
        self.popup = Some(panel);
        let w = (width - s.s2 * (count - 1) as f32) / count as f32;
        self.cards = std::array::from_fn(|_| Card::empty());
        for (k, col) in columns.into_iter().enumerate() {
            let rect = Rect::new(panel.x + k as f32 * (w + s.s2), panel.y, w, height);
            let inner = rect.inset(Insets::all(s.s2));
            let title = Rect::new(inner.x, inner.y, inner.width, h);
            let mut top = title.bottom() + gap;
            let field = if col != 2 {
                let field = Rect::new(inner.x, top, inner.width, h);
                top = field.bottom() + gap;
                field
            } else {
                Rect::ZERO
            };
            let row_h = row_height(col);
            // Subtract local heights, not absolute coordinates. Fractional trigger
            // origins can otherwise round an exact row count down by one.
            let available = inner.height - h - if col != 2 { h + gap } else { 0. };
            let visible = ((available / (row_h + gap)).floor().max(0.)) as usize;
            let matches = &self.matches[col];
            let count = matches.len();
            self.first[col] = self.first[col].min(count.saturating_sub(visible));
            let rows = matches
                .iter()
                .copied()
                .skip(self.first[col])
                .take(visible)
                .enumerate()
                .map(|(n, i)| {
                    (
                        i,
                        Rect::new(inner.x, top + n as f32 * (row_h + gap), inner.width, row_h),
                    )
                })
                .collect();
            self.cards[col] = Card {
                rect,
                title,
                field,
                rows,
                visible,
                count,
            };
        }
        self.layers.borrow_mut().push(LayerEntry {
            id: self.id(),
            kind: LayerKind::Popover,
            inside_rects: vec![anchor, panel],
            dismiss_on_escape: true,
            dismiss_on_outside: true,
        });
    }
    fn field_ctx<'a>(&self, col: usize, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: (self.step == col).then_some(self.fields[col].id()),
            ..*ctx
        }
    }
    fn text(&self, col: usize, i: usize) -> &str {
        match col {
            0 => &self.options[i].brand,
            1 => &self.options[i].name,
            3 => &self.accounts()[i].name,
            _ => self
                .model
                .map_or("", |m| self.options[m].efforts[i].1.as_str()),
        }
    }
    fn chosen(&self, col: usize, i: usize) -> bool {
        match col {
            0 => self.options[i].provider == self.selected.provider,
            1 => self.current == Some(i),
            3 => {
                self.provider_route().provider == self.selected.provider
                    && self.account() == Some(self.accounts()[i].id.as_str())
            }
            _ => self.model.is_some_and(|m| {
                Some(m) == self.current && self.options[m].efforts[i].0 == self.selected.effort
            }),
        }
    }
    fn hit(&self, p: Point) -> Option<Hit> {
        for (col, card) in self.cards.iter().enumerate() {
            if self.compact && col > 0 && card.title.contains_half_open(p) {
                return Some(Hit::Back);
            }
            if let Some((i, _)) = card.rows.iter().find(|(_, r)| r.contains_half_open(p)) {
                return Some(Hit::Row(col, *i));
            }
        }
        None
    }
}
impl Drop for ModelPicker {
    fn drop(&mut self) {
        self.close();
    }
}

fn square(row: Rect, x: f32, size: f32) -> Rect {
    Rect::new(x, row.center().y - size * 0.5, size, size)
}
impl ModelPicker {
    fn row_id(&self, col: usize, i: usize) -> WidgetId {
        let index = match col {
            2 => i + self.effort_start,
            3 => {
                i + self.options[..self.provider]
                    .iter()
                    .filter_map(|o| o.accounts.as_ref())
                    .map(|a| a.rows.len())
                    .sum::<usize>()
            }
            _ => i,
        };
        self.ids[col][index]
    }
    fn header(&self, col: usize) -> &'static str {
        ["Provider", "Model", "Reasoning effort", "Account"][col]
    }
    fn back_label(&self, col: usize) -> &'static str {
        [
            "Back to providers",
            "Back to models",
            "Back to effort",
            "Back to accounts",
        ][self.previous(col)]
    }
    fn detail(&self, col: usize, i: usize) -> &str {
        let why = self.reason(col, i);
        if !why.is_empty() {
            return why;
        }
        match col {
            3 => &self.accounts()[i].detail,
            2 => self
                .model
                .map_or("", |m| self.options[m].efforts[i].2.as_str()),
            _ => "",
        }
    }
    fn continues(&self, col: usize, i: usize) -> bool {
        if !self.reason(col, i).is_empty() {
            return false;
        }
        let last = || !self.before() && !self.accounts().is_empty();
        match col {
            0 => !self.options[i].terminal || self.options[i].accounts.is_some(),
            1 => self.options[i].efforts.len() > 1 || last(),
            2 => last(),
            _ => self.before() && !self.provider_route().terminal,
        }
    }
    fn paint_row(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, col: usize, i: usize, r: Rect) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let selected = self.chosen(col, i);
        let hit = Hit::Row(col, i);
        let current = self.step == col && self.active[col] == i;
        let staged = match col {
            0 => self.provider == i,
            1 => self.model == Some(i),
            _ => false,
        };
        let radius = CornerRadii::all(t.radii.lg);
        if self.press == Some(hit) || self.hover == Some(hit) || current || staged {
            let fill = if self.press == Some(hit) {
                p.press
            } else if staged {
                p.selected
            } else {
                p.hover
            };
            c.fill_rounded_rect(r, radius, fill);
        }
        if current && ctx.is_focus_visible(self.id()) {
            c.mark_focus(r);
            c.stroke_rounded_rect(r, radius, t.focus_width, p.focus);
        }
        let mut left = r.x + s.s2;
        let mut right = r.right() - s.s2;
        let ink = if selected { p.accent_ink } else { p.text };
        if self.continues(col, i) {
            right -= s.s4;
            draw_icon(
                c,
                square(r, right, s.s4),
                IconName::ChevronRight,
                t.input_border_width(),
                p.muted,
            );
            right -= s.s1;
        }
        if selected {
            right -= s.s4;
            draw_icon(
                c,
                square(r, right, s.s4),
                IconName::Check,
                t.focus_width,
                p.accent_ink,
            );
            right -= s.s1;
        }
        if col == 0 {
            let at = square(r, left, s.s5);
            if let Some(symbol) = self.options[i].symbol {
                draw_icon(c, at, symbol, t.input_border_width(), ink);
            } else if let Some(mark) = self
                .brands
                .binary_search_by_key(&i, |b| b.first)
                .ok()
                .and_then(|at| self.brands[at].mark.as_ref())
            {
                mark.paint(c, ctx)
            } else {
                let tint = crate::theme_presets::data_color(t, i);
                c.fill_rounded_rect(at, CornerRadii::all(t.radii.sm), tint.with_alpha(0.18));
                label(
                    c,
                    at,
                    &self.text(col, i).chars().take(1).collect::<String>(),
                    t.type_scale.label,
                    p.text,
                    true,
                );
            }
            left += s.s5 + s.s2;
        }
        if col == 2 {
            let count = self.cards[col].count;
            let bars = 4;
            let level = if count <= 1 {
                bars
            } else {
                1 + i * (bars - 1) / (count - 1)
            };
            for j in 0..bars {
                let height = s.s1 + (j as f32 + 1.) * s.s1;
                let rect = Rect::new(
                    left + j as f32 * s.s1_5,
                    r.center().y + s.s3 - height,
                    s.s1,
                    height,
                );
                c.fill_rounded_rect(
                    rect,
                    CornerRadii::all(s.s0_5),
                    if j < level { ink } else { p.border },
                );
            }
            left += s.s6 + s.s2;
        }
        if col == 3 && !self.accounts()[i].usage.is_empty() {
            let bars = &self.accounts()[i].usage;
            let width = (s.s8 + s.s2).min((right - left) / 4.);
            let percent = t.type_scale.label * 3.;
            let x = right - width - percent - s.s1;
            for (n, value) in bars.iter().enumerate() {
                let line = t.type_scale.label + s.s1;
                let y = r.center().y + (n as f32 - (bars.len() - 1) as f32 * 0.5) * line;
                let track = Rect::new(x, y - s.s0_5, width, s.s1);
                let radius = CornerRadii::all(s.s0_5);
                c.fill_rounded_rect(track, radius, p.border);
                c.fill_rounded_rect(
                    Rect {
                        width: width * f32::from(*value) / 100.,
                        ..track
                    },
                    radius,
                    p.muted,
                );
                caption(
                    c,
                    Rect::new(x + width + s.s1, y - line / 2., percent, line),
                    &format!("{value}%"),
                    t.type_scale.label,
                    p.text,
                    false,
                    t,
                );
            }
            right = x - s.s1;
        }
        let mut text = Rect::new(left, r.y, (right - left).max(0.), r.height);
        let detail = self.detail(col, i);
        if !detail.is_empty() {
            let offset = (t.type_scale.copy + t.type_scale.label + s.s1) / 4.;
            text.y += offset;
            caption(c, text, detail, t.type_scale.label, p.muted, false, t);
            text.y -= 2. * offset;
        }
        let size = t.type_scale.copy;
        caption(c, text, self.text(col, i), size, ink, false, t);
    }
    fn field_event(&mut self, col: usize, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let child = self.field_ctx(col, ctx);
        let response = self.fields[col].handle_event(event, &child);
        self.sync_query(col);
        response
    }
    fn sync_query(&mut self, col: usize) {
        if self.fields[col].take_changed() {
            self.first[col] = 0;
            self.matches[col] = self.search(col);
            self.active[col] = self.matches[col].first().copied().unwrap_or(usize::MAX);
            self.hover = None;
            self.press = None;
        }
    }
}
impl Widget for ModelPicker {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        c.constrain(Size::new(s.s8 * 7. + s.s4, ctx.control_height()))
    }
    fn layout(&mut self, mut r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        r.height = r.height.min(ctx.control_height());
        self.control.bounds = r;
        for brand in &mut self.brands {
            if self.options[brand.first].provider == self.selected.provider {
                if let Some(mark) = &mut brand.trigger {
                    mark.layout(
                        square(r, r.x + ctx.theme.spacing.s2, ctx.theme.spacing.s4),
                        ctx,
                    );
                }
            }
        }
        let disabled = self.control.disabled || self.options.is_empty();
        let mut node = LayoutNode::new(self.id(), "Model picker", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::ComboBox)
                    .named("Model")
                    .with_text_value(self.caption())
                    .expanded(self.is_open())
                    .disabled(disabled),
            )
            .with_interactive(!disabled);
        if !self.is_open() {
            return node;
        }
        if self.layers.borrow().top_interactive() == Some(self.id()) {
            self.position(ctx);
        }
        let mut nodes = Vec::new();
        for col in 0..4 {
            let card = &self.cards[col];
            if card.rect.is_empty() {
                continue;
            }
            if self.compact && col > 0 {
                nodes.push(
                    LayoutNode::new(
                        self.back_id,
                        self.back_label(col),
                        WidgetRole::Control,
                        card.title,
                    )
                    .with_semantics(Semantics::new(AccessRole::Button).named(self.back_label(col))),
                );
            }
            if col != 2 {
                let cx = self.field_ctx(col, ctx);
                nodes.push(self.fields[col].layout(card.field, &cx));
            }
            for &(i, row) in &card.rows {
                let caption = self.text(col, i);
                let mut description = self.detail(col, i).to_string();
                if col == 3 {
                    for percent in &self.accounts()[i].usage {
                        description.push_str(&format!(" {percent}%"));
                    }
                }
                nodes.push(
                    LayoutNode::new(self.row_id(col, i), caption, WidgetRole::Control, row)
                        .with_semantics(
                            Semantics::new(AccessRole::ListBoxOption)
                                .named(caption)
                                .described(description)
                                .disabled(!self.reason(col, i).is_empty())
                                .with_place(
                                    self.matches[col].binary_search(&i).unwrap_or_default() + 1,
                                    self.matches[col].len(),
                                )
                                .selected(self.chosen(col, i)),
                        ),
                );
                if col == 0 {
                    if let Some(mark) = self
                        .brands
                        .binary_search_by_key(&i, |b| b.first)
                        .ok()
                        .and_then(|at| self.brands[at].mark.as_mut())
                    {
                        mark.layout(
                            square(row, row.x + ctx.theme.spacing.s2, ctx.theme.spacing.s5),
                            ctx,
                        );
                    }
                }
            }
        }
        if let Some(rect) = self.popup {
            node.children.push(
                LayoutNode::new(self.overlay_id, "Listbox", WidgetRole::Overlay, rect)
                    .with_semantics(Semantics::new(AccessRole::ListBox).named("Choose a model"))
                    .with_children(nodes),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let r = self.control.bounds;
        let radius = CornerRadii::all(t.radii.control());
        let ink = if self.control.disabled || self.options.is_empty() {
            p.muted
        } else {
            p.text
        };
        let fill = if self.control.pressed {
            p.press
        } else if self.control.hovered {
            p.hover
        } else {
            p.surface_control
        };
        c.fill_rounded_rect(r, radius, fill);
        c.stroke_rounded_rect(
            r,
            radius,
            t.border_width(),
            p.field_border(self.control.hovered),
        );
        self.control.focus(c, ctx);
        let at = square(r, r.x + s.s2, s.s4);
        if let Some(brand) = self
            .brands
            .iter()
            .find(|b| self.options[b.first].provider == self.selected.provider)
        {
            let route = &self.options[brand.first];
            if let Some(symbol) = route.symbol {
                draw_icon(c, at, symbol, t.input_border_width(), ink);
            } else if let Some(mark) = &brand.trigger {
                mark.paint(c, ctx);
            } else {
                label(
                    c,
                    at,
                    &route.brand.chars().take(1).collect::<String>(),
                    t.type_scale.label,
                    ink,
                    true,
                );
            }
        } else {
            draw_icon(c, at, IconName::Sparkles, t.input_border_width(), ink);
        }
        let center = r.inset(Insets::symmetric(s.s8, 0.));
        let size = t.type_scale.copy;
        caption(c, center, &self.caption(), size, ink, false, t);
        draw_icon(
            c,
            square(r, r.right() - s.s6, s.s4),
            IconName::ChevronDown,
            t.input_border_width(),
            ink,
        );
        if !self.is_open() {
            return;
        }
        for (col, card) in self.cards.iter().enumerate() {
            if card.rect.is_empty() {
                continue;
            }
            let radius = if ctx.compact {
                CornerRadii {
                    top_left: t.radii.xl,
                    top_right: t.radii.xl,
                    ..CornerRadii::all(0.)
                }
            } else {
                CornerRadii::all(t.radii.xl)
            };
            c.draw_elevation_shadow(card.rect, radius, 3, t.mode);
            c.fill_rounded_rect(card.rect, radius, p.surface_overlay);
            c.stroke_rounded_rect(card.rect, radius, t.border_width(), p.border);
            if ctx.compact {
                c.fill_rounded_rect(
                    Rect::new(card.rect.center().x - s.s4, card.rect.y + s.s1, s.s8, s.s1),
                    CornerRadii::all(s.s0_5),
                    p.muted,
                );
            }
            let mut title = card.title.inset(Insets::symmetric(s.s2, 0.));
            if self.compact && col > 0 {
                if self.press == Some(Hit::Back) || self.hover == Some(Hit::Back) {
                    c.fill_rounded_rect(card.title, CornerRadii::all(t.radii.lg), p.hover);
                }
                draw_icon(
                    c,
                    square(title, title.x, s.s4),
                    IconName::ChevronLeft,
                    t.input_border_width(),
                    p.text,
                );
                title.x += s.s5;
                title.width -= s.s5;
            }
            let size = t.type_scale.copy;
            caption(c, title, self.header(col), size, p.text, false, t);
            if col != 2 {
                self.fields[col].paint(c, &self.field_ctx(col, ctx));
            }
            if card.count == 0 {
                let mut empty = card.field;
                empty.y += empty.height + s.s2;
                label(c, empty, "No matches", t.type_scale.copy, p.muted, true);
            }
            for &(i, row) in &card.rows {
                self.paint_row(c, ctx, col, i, row);
            }
            if card.count > card.visible && card.visible > 0 {
                let top = card.rows[0].1.y;
                let unit = (card.rect.bottom() - s.s2 - top) / card.count as f32;
                let bar = Rect::new(
                    card.rect.right() - s.s1,
                    top + self.first[col] as f32 * unit,
                    s.s0_5,
                    unit * card.visible as f32,
                );
                c.fill_rounded_rect(bar, CornerRadii::all(s.s0_5), p.muted);
            }
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if !self.is_open() || self.step == 2 {
            return None;
        }
        self.fields[self.step].ime_cursor_rect(&self.field_ctx(self.step, ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        use crate::AccessAction;
        if self.control.disabled || self.options.is_empty() {
            return EventResponse::IGNORED;
        }
        if target == self.id()
            && !self.is_open()
            && matches!(action, AccessAction::Expand | AccessAction::Press)
        {
            self.open(ctx);
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        if !self.is_open() || self.layers.borrow().top_interactive() != Some(self.id()) {
            return EventResponse::IGNORED;
        }
        if target == self.id() && matches!(action, AccessAction::Collapse | AccessAction::Press) {
            self.close();
            return EventResponse::HANDLED_REPAINT;
        }
        for col in 0..4 {
            if self.cards[col].rect.is_empty() {
                continue;
            }
            if col != 2 && target == self.fields[col].id() {
                self.step = col;
                let cx = self.field_ctx(col, ctx);
                let response = self.fields[col].handle_accessibility_action(target, action, &cx);
                self.sync_query(col);
                return response;
            }
            if matches!(action, AccessAction::Press) {
                if self.compact && col > 0 && target == self.back_id {
                    self.back();
                    return EventResponse::HANDLED_REPAINT;
                }
                if let Some(&(i, _)) = self.cards[col]
                    .rows
                    .iter()
                    .find(|(i, _)| self.row_id(col, *i) == target)
                {
                    self.choose(col, i);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
        }
        EventResponse::IGNORED
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let handled = EventResponse::HANDLED_REPAINT;
        if self.control.disabled || self.options.is_empty() {
            return EventResponse::IGNORED;
        }
        if !self.is_open() {
            let (r, clicked) = self.control.handle(e, ctx);
            if clicked
                || ctx.is_focused(self.id())
                    && matches!(
                        e,
                        Event::KeyDown {
                            key: Key::ArrowDown,
                            ..
                        }
                    )
            {
                self.open(ctx);
                return handled;
            }
            return r;
        }
        if self.layers.borrow().top_interactive() != Some(self.id()) {
            return EventResponse::IGNORED;
        }
        match e {
            Event::FocusLost => {
                self.close();
                return handled;
            }
            Event::KeyDown { key, modifiers, .. } => {
                let col = self.step;
                let list = &self.matches[col];
                let index = list.binary_search(&self.active[col]).unwrap_or_default();
                match key {
                    Key::Escape => self.close(),
                    Key::Tab => {
                        let columns = self.columns();
                        let pos = columns.iter().position(|v| *v == col).unwrap_or_default();
                        if modifiers.shift && col > 0 {
                            self.back()
                        } else if !modifiers.shift && pos + 1 < columns.len() {
                            self.step = columns[pos + 1];
                        } else {
                            self.close();
                            return EventResponse {
                                needs_repaint: true,
                                ..EventResponse::IGNORED
                            };
                        }
                    }
                    Key::ArrowLeft
                        if col == 2 || col != 0 && self.fields[col].value().is_empty() =>
                    {
                        self.back()
                    }
                    Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                        let n = match key {
                            Key::Home => 0,
                            Key::End => list.len().saturating_sub(1),
                            Key::ArrowUp => index.saturating_sub(1),
                            _ => index + 1,
                        };
                        if let Some(&i) = list.get(n) {
                            self.active[col] = i;
                            self.reveal(col);
                        }
                        self.hover = None;
                    }
                    Key::Enter | Key::ArrowRight
                        if *key == Key::Enter
                            || col != 2 && self.fields[col].value().is_empty() =>
                    {
                        if let Some(&i) = list.get(index) {
                            self.choose(col, i);
                        }
                    }
                    _ if col != 2 => return self.field_event(col, e, ctx),
                    _ => {}
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if !self.popup.is_some_and(|r| r.contains_half_open(*pos)) {
                    self.close();
                    return handled;
                }
                for col in [0, 1, 3] {
                    if self.cards[col].field.contains_half_open(*pos) {
                        self.step = col;
                        self.field_event(col, e, ctx);
                        return handled;
                    }
                }
                self.press = self.hit(*pos);
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(target) = self.press.take() {
                    if self.hit(*pos) == Some(target) {
                        match target {
                            Hit::Back => self.back(),
                            Hit::Row(col, i) => self.choose(col, i),
                        }
                    }
                } else if self.step != 2 {
                    self.field_event(self.step, e, ctx);
                }
            }
            Event::PointerMove(pos) => {
                self.hover = self.hit(*pos);
                if self.step != 2 {
                    self.field_event(self.step, e, ctx);
                }
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } => {
                if let Some(col) = self
                    .cards
                    .iter()
                    .position(|card| card.rect.contains_half_open(*pos))
                {
                    let card = &self.cards[col];
                    if let Some(steps) = self.wheel.steps(*delta_x, *delta_y, ctx) {
                        self.first[col] = self.first[col]
                            .saturating_add_signed(steps)
                            .min(card.count.saturating_sub(card.visible));
                        self.press = None;
                        self.hover = None;
                    }
                }
            }
            _ if self.step != 2 => return self.field_event(self.step, e, ctx),
            _ => return EventResponse::IGNORED,
        }
        handled
    }
}
