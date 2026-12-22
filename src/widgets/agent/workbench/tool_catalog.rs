//! [`ToolCatalog`]: the tools an agent can use and what it may do with them.
use super::super::common::{
    Chrome, Doc, Field, Metrics, Model, Shell, Stop, metrics, model_widget,
};
use super::{
    bounded, button_width, count, distinct, named, one_line, search_field, status_line, tag,
    tag_width, target_gap, width_of,
};
use crate::{
    AccessRole, Color, Event, EventResponse, FontWeight, IconName, Key, Point, Rect, Semantics,
    UiContext, font,
    widgets::{ButtonVariant, TextBox},
};
use std::collections::{HashMap, HashSet, VecDeque};

/// Tools shown before "Show more".
const PAGE: usize = 60;
/// Longest description shown.
const MAX_ABOUT: usize = 600;

const STATUS: u64 = 1;
const SEARCH: u64 = 2;
const MORE: u64 = 3;
/// Group `g` has its header at `GROUP + g * STRIDE` and its three options after it.
///
/// Groups and tools are numbered once, by name and id, so a key means the same tool after a server
/// announced another list. Otherwise the focus would slide onto the permission of its neighbor.
const GROUP: u64 = 1 << 10;
const TOOL: u64 = 1 << 40;
const STRIDE: u64 = 8;

/// What an agent may do with a tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolPermission {
    /// Use it without asking.
    Allow,
    /// Ask the person every time.
    #[default]
    Ask,
    /// Never use it.
    Block,
}

impl ToolPermission {
    const ALL: [Self; 3] = [Self::Allow, Self::Ask, Self::Block];
    fn label(self) -> &'static str {
        match self {
            Self::Allow => "Allow",
            Self::Ask => "Ask",
            Self::Block => "Block",
        }
    }
}

/// The worst a tool can do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolEffect {
    /// Only reads.
    #[default]
    Reads,
    /// Changes something that can be changed back.
    Changes,
    /// Sends something out of the app.
    Sends,
    /// Removes something for good, or spends money.
    Destroys,
}

impl ToolEffect {
    fn label(self) -> &'static str {
        match self {
            Self::Reads => "Reads",
            Self::Changes => "Changes",
            Self::Sends => "Sends out",
            Self::Destroys => "Cannot be undone",
        }
    }
}

/// A tool in a [`ToolCatalog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogTool {
    id: String,
    group: String,
    name: String,
    about: String,
    effect: ToolEffect,
    permission: ToolPermission,
    locked: Option<String>,
    changed: bool,
    /// Number of the tool in its catalog.
    serial: u64,
}

impl CatalogTool {
    /// A tool of `group`, such as the server it comes from. It asks first until told otherwise.
    #[must_use]
    pub fn new(id: impl Into<String>, group: impl AsRef<str>, name: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            group: one_line(group.as_ref()),
            name: named(name.as_ref(), "Unnamed tool"),
            about: String::new(),
            effect: ToolEffect::default(),
            permission: ToolPermission::default(),
            locked: None,
            changed: false,
            serial: 0,
        }
    }
    /// What it does. The text usually comes from the tool's maker and is shown as such.
    #[must_use]
    pub fn with_about(mut self, about: impl AsRef<str>) -> Self {
        self.about = bounded(about.as_ref(), MAX_ABOUT);
        self
    }
    /// The worst it can do, as judged by the app and not by the tool.
    #[must_use]
    pub fn with_effect(mut self, effect: ToolEffect) -> Self {
        self.effect = effect;
        self
    }
    /// Sets the permission.
    #[must_use]
    pub fn with_permission(mut self, permission: ToolPermission) -> Self {
        self.permission = permission;
        self
    }
    /// Keeps the person from changing the permission and says why.
    #[must_use]
    pub fn with_locked(mut self, reason: impl AsRef<str>) -> Self {
        self.locked = Some(one_line(reason.as_ref()));
        self
    }
    /// Says that the tool's description or parameters changed since the permission was set.
    #[must_use]
    pub fn with_changed(mut self, changed: bool) -> Self {
        self.changed = changed;
        self
    }
}

/// Something a [`ToolCatalog`] reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolCatalogEvent {
    /// A tool, by id, got another permission, or its present one was confirmed after a change.
    Changed(String, ToolPermission),
    /// Every tool of this group that is not locked got this permission. While a search shows only
    /// some of them, [`Changed`](Self::Changed) reports each of those instead.
    GroupChanged(String, ToolPermission),
}

/// Tools by group, each with allow, ask first or block.
///
/// Every row says the worst the tool can do. A tool that changed since the person decided is
/// marked until they decide again, because a server can swap what a trusted name does. Moving
/// through the options with the arrow keys never grants anything; Enter or Space does.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut tools = ToolCatalog::new(vec![
///     CatalogTool::new("read", "Files", "Read file").with_permission(ToolPermission::Allow),
///     CatalogTool::new("write", "Files", "Write file").with_effect(ToolEffect::Changes),
/// ]);
/// assert_eq!(tools.permission("write"), Some(ToolPermission::Ask));
/// while let Some(event) = tools.take_event() {
///     // Store the new permission.
/// #   let _ = event;
/// }
/// ```
#[derive(Debug)]
pub struct ToolCatalog {
    shell: Shell,
    title: String,
    tools: Vec<CatalogTool>,
    groups: Vec<String>,
    /// Number of each group, in the order of `groups`.
    serials: Vec<u64>,
    /// The last number given out.
    last: u64,
    folded: HashSet<String>,
    fields: Vec<Field>,
    shown: usize,
    events: VecDeque<ToolCatalogEvent>,
}

impl ToolCatalog {
    /// Lists `tools` in the order given, by group.
    #[must_use]
    pub fn new(tools: Vec<CatalogTool>) -> Self {
        let mut this = Self {
            shell: Shell::new(),
            title: "Tools".into(),
            tools: Vec::new(),
            groups: Vec::new(),
            serials: Vec::new(),
            last: 0,
            folded: HashSet::new(),
            fields: vec![Field {
                key: SEARCH,
                input: TextBox::new()
                    .with_frameless(true)
                    .with_label("Search tools"),
            }],
            shown: PAGE,
            events: VecDeque::new(),
        };
        this.set_tools(tools);
        this
    }
    /// Replaces the heading.
    #[must_use]
    pub fn with_title(mut self, title: impl AsRef<str>) -> Self {
        self.title = one_line(title.as_ref());
        self
    }
    /// Starts with a search.
    #[must_use]
    pub fn with_query(mut self, query: &str) -> Self {
        self.fields[0].input.set_value(query);
        self
    }
    /// Folds a group.
    #[must_use]
    pub fn with_folded(mut self, group: &str) -> Self {
        self.folded.insert(group.to_owned());
        self
    }
    /// Replaces the tools, for example after a server announced others. An id counts once: the
    /// later of two tools takes the place of the earlier one.
    pub fn set_tools(&mut self, tools: Vec<CatalogTool>) {
        let known: HashMap<String, u64> = self.tools.drain(..).map(|t| (t.id, t.serial)).collect();
        let groups: HashMap<String, u64> =
            self.groups.drain(..).zip(self.serials.drain(..)).collect();
        let mut last = self.last;
        let mut number = |old: Option<&u64>| {
            old.copied().unwrap_or_else(|| {
                last += 1;
                last
            })
        };
        self.tools = distinct(tools, |t| &t.id);
        let mut seen = HashSet::new();
        for t in &mut self.tools {
            t.serial = number(known.get(&t.id));
            if seen.insert(t.group.clone()) {
                self.serials.push(number(groups.get(&t.group)));
                self.groups.push(t.group.clone());
            }
        }
        self.last = last;
    }
    /// The permission of a tool.
    #[must_use]
    pub fn permission(&self, id: &str) -> Option<ToolPermission> {
        self.tools.iter().find(|t| t.id == id).map(|t| t.permission)
    }
    /// Ids of the tools listed, in order.
    #[must_use]
    pub fn visible_ids(&self) -> Vec<&str> {
        let searching = !self.query().is_empty();
        (0..self.groups.len())
            .filter(|&g| searching || !self.folded.contains(&self.groups[g]))
            .flat_map(|g| self.members(g))
            .map(|i| self.tools[i].id.as_str())
            .collect()
    }
    /// The next thing the person decided.
    pub fn take_event(&mut self) -> Option<ToolCatalogEvent> {
        self.events.pop_front()
    }

    fn query(&self) -> &str {
        self.fields[0].input.value().trim()
    }
    /// Tools of a group that the search lets through.
    fn members(&self, g: usize) -> Vec<usize> {
        let q = self.query().to_lowercase();
        let hit = |t: &CatalogTool| {
            q.is_empty()
                || t.name.to_lowercase().contains(&q)
                || t.about.to_lowercase().contains(&q)
                || t.group.to_lowercase().contains(&q)
        };
        (0..self.tools.len())
            .filter(|&i| self.tools[i].group == self.groups[g] && hit(&self.tools[i]))
            .collect()
    }
    /// Number of tools in a group, with those the search leaves out.
    fn size(&self, g: usize) -> usize {
        let group = &self.groups[g];
        self.tools.iter().filter(|t| t.group == *group).count()
    }
    fn summary(&self) -> String {
        if self.tools.is_empty() {
            return "No tools yet".into();
        }
        let of = |p| self.tools.iter().filter(|t| t.permission == p).count();
        let mut out = format!(
            "{} allowed, {} ask first, {} blocked",
            of(ToolPermission::Allow),
            of(ToolPermission::Ask),
            of(ToolPermission::Block)
        );
        let changed = self.tools.iter().filter(|t| t.changed).count();
        if changed > 0 {
            out.push_str(&format!(", {changed} to look at"));
        }
        out
    }

    /// Allow, Ask and Block next to each other. Returns the width used.
    #[allow(clippy::too_many_arguments)]
    fn options(
        &self,
        d: &mut Doc,
        key: u64,
        name: &str,
        (x, y, w): (f32, f32, f32),
        picked: Option<ToolPermission>,
        locked: Option<&str>,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let gap = target_gap(ctx);
        let ow = (w - gap * 2.) / 3.;
        if !ctx.compact {
            // One track behind the three where a finger does not need them apart.
            let track = Rect::new(x, y, ow * 3. + gap * 2., m.row);
            d.rect(track, t.radii.control(), Some(p.surface_sunken), None);
        }
        for (k, permission) in ToolPermission::ALL.into_iter().enumerate() {
            let r = Rect::new(x + k as f32 * (ow + gap), y, ow, m.row);
            let on = picked == Some(permission);
            let label = permission.label();
            let mut stop = Stop::new(key + 1 + k as u64, r, format!("{name}: {label}"))
                .labelled("")
                .disabled(locked.is_some())
                .semantics(Semantics::new(AccessRole::Radio).checked(on));
            if let Some(why) = locked {
                stop = stop.described(why);
            }
            // One option of the three is in the Tab order: the picked one, or the first.
            if on || (picked.is_none() && k == 0) {
                stop = stop.arrow();
            } else {
                stop = stop.skip_tab();
            }
            let hot = self.shell.nav.hover == Some(key + 1 + k as u64) && locked.is_none();
            let radius = t.radii.control();
            if on {
                let edge = (t.border_width(), p.control_border(true));
                d.rect(r, radius, Some(p.selected), Some(edge));
            } else if hot || ctx.compact {
                let edge = ctx
                    .compact
                    .then_some((t.border_width(), p.control_border(hot)));
                d.rect(r, radius, hot.then_some(p.hover), edge);
            }
            d.stop(stop);
            let ink = match (locked.is_some(), on) {
                (true, false) => p.muted,
                (_, true) => p.text,
                _ => p.muted,
            };
            if on {
                let side = t.type_scale.label;
                let tw = width_of(label, m.copy, FontWeight::SemiBold);
                let all = side + t.spacing.s1 + tw;
                let icon = Rect::new(
                    r.center().x - all * 0.5,
                    r.center().y - side * 0.5,
                    side,
                    side,
                );
                let (glyph, color) = match permission {
                    ToolPermission::Allow => (IconName::Check, p.success),
                    ToolPermission::Ask => (IconName::Info, p.text),
                    ToolPermission::Block => (IconName::Close, p.danger),
                };
                d.icon(icon, glyph, color);
                let text = Rect::new(icon.right() + t.spacing.s1, r.y, tw, r.height);
                d.strong(text, label, m.copy, ink);
            } else {
                d.text_center(r, label, m.copy, ink);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tool(
        &self,
        d: &mut Doc,
        i: usize,
        x: f32,
        y: f32,
        w: f32,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let item = &self.tools[i];
        let key = TOOL + item.serial * STRIDE;
        let controls = options_width(m, ctx);
        let beside = w - controls - s.s4 >= s.s8 * 6.;
        let tw = if beside { w - controls - s.s4 } else { w };
        let line = font::line_height(m.copy);
        let mut yy = y + s.s1_5;
        let effect = item.effect.label();
        let ew = tag_width(effect, t);
        let nw = width_of(&item.name, m.copy, FontWeight::Medium).min((tw - ew - s.s2).max(1.));
        d.text(Rect::new(x, yy, nw, line), &item.name, m.copy, p.text);
        let ink: Color = match item.effect {
            ToolEffect::Destroys => p.danger,
            _ => p.text,
        };
        tag(d, x + nw + s.s2, yy + line * 0.5, effect, ink, t);
        yy += line;
        let name = Rect::new(x, y + s.s1_5, tw, line);
        d.stop(
            Stop::new(key, name, format!("{}, {effect}", item.name))
                .passive(AccessRole::ListItem)
                .described(item.about.clone()),
        );
        if !item.about.is_empty() {
            yy += s.s0_5;
            yy += d.para(x, yy, tw, &item.about, m.label, p.muted);
        }
        let mut note = |icon: IconName, ink: Color, text: &str, key: u64, yy: &mut f32| {
            *yy += s.s1;
            let small = font::line_height(m.label);
            let side = t.type_scale.label;
            let r = Rect::new(x, *yy + (small - side) * 0.5, side, side);
            d.icon(r, icon, ink);
            let nx = r.right() + s.s1_5;
            let nw = (x + tw - nx).max(1.);
            let h = d.para(nx, *yy, nw, text, m.label, p.text);
            let r = Rect::new(x, *yy, tw, h);
            d.stop(Stop::new(key, r, text).passive(AccessRole::StaticText));
            *yy += h;
        };
        if item.changed {
            let text = "Changed since you last decided";
            note(IconName::Warning, p.warning, text, key + 5, &mut yy);
        }
        if let Some(why) = item.locked.as_deref().filter(|w| !w.is_empty()) {
            note(IconName::Info, p.muted, why, key + 6, &mut yy);
        }
        let mut bottom = yy + s.s1_5;
        let at = if beside {
            bottom = bottom.max(y + m.row);
            (x + w - controls, y + ((bottom - y) - m.row) * 0.5, controls)
        } else {
            let at = (x, bottom, w.min(controls * 1.5));
            bottom += m.row + s.s1_5;
            at
        };
        let picked = Some(item.permission);
        self.options(
            d,
            key,
            &item.name,
            at,
            picked,
            item.locked.as_deref(),
            m,
            ctx,
        );
        bottom - y
    }
    /// The permission all tools of a group share.
    fn shared(&self, members: &[usize]) -> Option<ToolPermission> {
        let mut open = members.iter().filter(|&&i| self.tools[i].locked.is_none());
        let first = self.tools[*open.next()?].permission;
        open.all(|&i| self.tools[i].permission == first)
            .then_some(first)
    }
    /// Which tool (`true`) or group a key belongs to, and which of its parts.
    fn part(&self, key: u64) -> Option<(bool, usize, u64)> {
        let (tool, rest) = match key.checked_sub(TOOL) {
            Some(rest) => (true, rest),
            None => (false, key.checked_sub(GROUP)?),
        };
        let serial = rest / STRIDE;
        let i = if tool {
            self.tools.iter().position(|t| t.serial == serial)
        } else {
            self.serials.iter().position(|s| *s == serial)
        };
        Some((tool, i?, rest % STRIDE))
    }
    fn decide(&mut self, i: usize, permission: ToolPermission) {
        let t = &mut self.tools[i];
        if t.locked.is_none() && (t.permission != permission || t.changed) {
            t.permission = permission;
            t.changed = false;
            let event = ToolCatalogEvent::Changed(t.id.clone(), permission);
            self.events.push_back(event);
        }
    }
    fn decide_group(&mut self, g: usize, permission: ToolPermission) {
        let members = self.members(g);
        if members.len() < self.size(g) {
            // Nobody decides about tools they do not see.
            for i in members {
                self.decide(i, permission);
            }
            return;
        }
        for i in members {
            let t = &mut self.tools[i];
            if t.locked.is_none() {
                t.permission = permission;
                t.changed = false;
            }
        }
        let name = self.groups[g].clone();
        self.events
            .push_back(ToolCatalogEvent::GroupChanged(name, permission));
    }
}

/// Width of one option, the same for all three.
fn option_width(m: &Metrics, ctx: &UiContext<'_>) -> f32 {
    let s = ctx.theme.spacing;
    let text = width_of("Allow", m.copy, FontWeight::SemiBold);
    text + ctx.theme.type_scale.label + s.s1 + s.s2 * 2.
}
fn options_width(m: &Metrics, ctx: &UiContext<'_>) -> f32 {
    option_width(m, ctx) * 3. + target_gap(ctx) * 2.
}
impl Model for ToolCatalog {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "ToolCatalog"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(&self.title)
            .described(self.summary())
    }
    fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 20.
    }
    fn fields(&self) -> &[Field] {
        &self.fields
    }
    fn fields_mut(&mut self) -> &mut [Field] {
        &mut self.fields
    }
    fn edited(&mut self, _key: u64, _ctx: &UiContext<'_>) {
        self.shown = PAGE;
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;
        let (line, small) = (font::line_height(m.copy), font::line_height(m.label));
        d.strong(Rect::new(x, y, iw, line), &self.title, m.copy, p.text);
        y += line;
        let status = Rect::new(x, y, iw, small);
        status_line(&mut d, STATUS, status, &self.summary(), p.muted, &m);
        y += small + s.s3;
        if self.tools.is_empty() {
            let text = "Tools appear here when a server is connected.";
            y += d.para(x, y, iw, text, m.copy, p.muted) + m.pad;
            d.height = y - o.y;
            d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
            return d;
        }
        let on = self.shell.nav.focus_key(ctx, self.shell.id) == Some(SEARCH);
        let hot = self.shell.nav.hover == Some(SEARCH);
        let field = Rect::new(x, y, iw, m.row);
        let empty = self.query().is_empty();
        search_field(
            &mut d,
            SEARCH,
            field,
            "Search tools",
            empty,
            (on, hot),
            &m,
            t,
        );
        y += m.row + s.s3;

        let searching = !self.query().is_empty();
        let mut left = self.shown;
        let mut hidden = 0;
        let mut any = false;
        for (g, group) in self.groups.iter().enumerate() {
            let members = self.members(g);
            if members.is_empty() {
                continue;
            }
            if left == 0 {
                hidden += members.len();
                continue;
            }
            if any {
                y += s.s2;
                d.line(Point::new(x, y), Point::new(x + iw, y), p.border_subtle);
                y += s.s2;
            }
            any = true;
            let open = searching || !self.folded.contains(group);
            let key = GROUP + self.serials[g] * STRIDE;
            let controls = options_width(&m, ctx);
            let beside = iw - controls - s.s4 >= s.s8 * 5.;
            let head_w = if beside { iw - controls - s.s4 } else { iw };
            let shown = if group.is_empty() {
                "Other tools"
            } else {
                group
            };
            let all = self.size(g);
            let some = members.len() < all;
            let total = if some {
                format!("{} of {all} tools", members.len())
            } else {
                count(all, "tool", "tools")
            };
            let row = Rect::new(x - s.s2, y, head_w + s.s2, m.row);
            d.stop(
                Stop::new(key, row, format!("{shown}, {total}"))
                    .chrome(Chrome::Row)
                    .labelled("")
                    .disabled(searching)
                    .expanded(open)
                    .arrow(),
            );
            let icon = Rect::new(x, row.center().y - m.icon * 0.5, m.icon, m.icon);
            let glyph = if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            };
            d.icon(icon, glyph, p.muted);
            let gx = icon.right() + s.s1_5;
            let cw = width_of(&total, m.label, FontWeight::Medium);
            let room = (row.right() - gx - cw - s.s4).max(1.);
            let gw = width_of(shown, m.copy, FontWeight::SemiBold).min(room);
            d.strong(Rect::new(gx, y, gw, m.row), shown, m.copy, p.text);
            let cell = Rect::new(gx + gw + s.s2, y, cw, m.row);
            d.text(cell, &total, m.label, p.muted);
            let at = if beside {
                (x + iw - controls, y, controls)
            } else {
                y += m.row + target_gap(ctx);
                (x, y, iw.min(controls * 1.5))
            };
            let everyone = members.iter().all(|&i| self.tools[i].locked.is_some());
            let locked = everyone.then_some("Every tool here is locked");
            let name = if some {
                format!("Found in {shown}")
            } else {
                format!("All of {shown}")
            };
            self.options(
                &mut d,
                key,
                &name,
                at,
                self.shared(&members),
                locked,
                &m,
                ctx,
            );
            y += m.row + target_gap(ctx);
            if open {
                hidden += members.len().saturating_sub(left);
                for &i in members.iter().take(left) {
                    y += self.tool(&mut d, i, x, y, iw, &m, ctx) + target_gap(ctx);
                }
                left = left.saturating_sub(members.len());
            }
        }
        if !any {
            y += d.para(x, y, iw, "No tool matches this search.", m.copy, p.muted);
        }
        if hidden > 0 {
            let name = format!("Show {} more", hidden.min(PAGE));
            let r = Rect::new(x, y, button_width(&name, &m, ctx), m.row);
            let look = Chrome::Button(ButtonVariant::Ghost);
            d.stop(Stop::new(MORE, r, &name).chrome(look).arrow());
            y += m.row;
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, modifiers, .. } = e else {
            return None;
        };
        if modifiers.alt || modifiers.ctrl || modifiers.meta {
            return None;
        }
        let at = self.shell.nav.focus_key(ctx, self.shell.id)?;
        if at == SEARCH {
            if *key == Key::Escape && !self.query().is_empty() {
                self.fields[0].input.set_value("");
                self.shown = PAGE;
                return Some(EventResponse::HANDLED_REPAINT);
            }
            return None;
        }
        let (tool, i, option) = self.part(at)?;
        let base = at - option;
        let to = match (key, option) {
            // Left and Right on a group's name fold and unfold it.
            (Key::ArrowLeft, 0) if !tool => {
                self.folded.insert(self.groups.get(i)?.clone());
                at
            }
            (Key::ArrowRight, 0) if !tool && self.folded.contains(self.groups.get(i)?) => {
                let name = self.groups[i].clone();
                self.folded.remove(&name);
                at
            }
            (Key::ArrowRight, 0..=2) => base + option + 1,
            (Key::ArrowLeft, 2..=3) => base + option - 1,
            (Key::ArrowLeft, 1) if !tool => base,
            (Key::ArrowLeft | Key::ArrowRight, _) => at,
            _ => return None,
        };
        if self.shell.nav.stop(to).is_some_and(|s| !s.disabled) {
            self.shell.nav.focus_on(to);
        }
        Some(EventResponse::HANDLED_REPAINT)
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        if key == MORE {
            self.shown += PAGE;
            return EventResponse::HANDLED_REPAINT;
        }
        let Some((tool, i, option)) = self.part(key) else {
            return EventResponse::IGNORED;
        };
        let picked = option
            .checked_sub(1)
            .and_then(|k| ToolPermission::ALL.get(k as usize).copied());
        match picked {
            Some(p) if tool => self.decide(i, p),
            Some(p) => self.decide_group(i, p),
            None if !tool => {
                let name = self.groups[i].clone();
                if !self.folded.remove(&name) {
                    self.folded.insert(name);
                }
            }
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(ToolCatalog);
