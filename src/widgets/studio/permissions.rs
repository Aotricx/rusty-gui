use super::*;
use crate::{IconName, untrusted::display_text};
use std::collections::{BTreeMap, BTreeSet};
const BULK: u64 = 1 << 63;
/// Local permission draft. The host is responsible for authorizing and saving changes.
pub struct PermissionMatrix {
    shell: Shell,
    roles: Vec<String>,
    actions: Vec<String>,
    grants: BTreeSet<(usize, usize)>,
    locked: BTreeMap<(usize, usize), String>,
    bulk: Option<usize>,
    changed: bool,
}
impl PermissionMatrix {
    /// Starts with no grants. Roles and actions are indexed in supplied order.
    #[must_use]
    pub fn new(
        roles: impl IntoIterator<Item = impl AsRef<str>>,
        actions: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Self {
        Self {
            shell: Shell::new(),
            roles: roles
                .into_iter()
                .map(|n| display_text(n.as_ref()).into_owned())
                .collect(),
            actions: actions
                .into_iter()
                .map(|n| display_text(n.as_ref()).into_owned())
                .collect(),
            grants: BTreeSet::new(),
            locked: BTreeMap::new(),
            bulk: None,
            changed: false,
        }
    }
    /// Set one proposed permission.
    #[must_use]
    pub fn with_grant(mut self, role: usize, action: usize, on: bool) -> Self {
        if on {
            self.grants.insert((role, action));
        } else {
            self.grants.remove(&(role, action));
        }
        self
    }
    /// Make one cell read-only.
    #[must_use]
    pub fn with_lock(self, role: usize, action: usize) -> Self {
        self.with_lock_reason(role, action, "This permission is managed by policy")
    }
    /// Explain why a cell cannot change, both visually and to assistive technology.
    #[must_use]
    pub fn with_lock_reason(mut self, role: usize, action: usize, reason: impl AsRef<str>) -> Self {
        self.locked
            .insert((role, action), display_text(reason.as_ref()).into_owned());
        self
    }
    /// Whether a role may perform this action in the draft. Missing coordinates give None.
    #[must_use]
    pub fn granted(&self, role: usize, action: usize) -> Option<bool> {
        (role < self.roles.len() && action < self.actions.len())
            .then(|| self.grants.contains(&(role, action)))
    }
    /// Whether the draft changed since the last read.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}
impl Model for PermissionMatrix {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "PermissionMatrix"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named("Permissions")
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let x = o.x + m.pad;
        let mut y = o.y + m.pad;
        let width = (w - 2. * m.pad).max(0.);

        d.strong(
            Rect::new(x, y, width, m.row),
            "Permissions",
            t.type_scale.heading,
            p.text,
        );
        y += m.row + s.s2;
        if self.roles.is_empty() || self.actions.is_empty() {
            y += d.para(x, y, width, "No permissions to set", m.copy, p.muted);
        } else {
            let gap = s.touch_gap;
            let min = m.row.max(t.control_heights.touch);
            // At large text sizes, give the permission its own line. Keep
            // comparable roles side by side instead of breaking words into fragments.
            let stacked = width * 0.31 < m.copy * 4.;
            let share = if stacked { width } else { width * 0.69 };
            let role_width = if stacked {
                self.roles
                    .iter()
                    .flat_map(|r| r.split_whitespace())
                    .map(|word| crate::widgets::agent::common::text_width(word, m.label))
                    .fold(min, f32::max)
            } else {
                min
            };
            let capacity = (((share + gap) / (role_width + gap)) as usize).max(1);
            let columns = self
                .roles
                .len()
                .div_ceil(self.roles.len().div_ceil(capacity));
            for (page, roles) in self.roles.chunks(columns).enumerate() {
                let pitch = ((share + gap) / roles.len() as f32)
                    .max(min + gap)
                    .min(if stacked { width + gap } else { s.s8 * 4. });
                let label = if stacked {
                    width
                } else {
                    width - pitch * roles.len() as f32
                };
                let start = if stacked {
                    x + (width + gap - pitch * roles.len() as f32) * 0.5
                } else {
                    x + label + gap
                };
                let col = |i: usize| start + i as f32 * pitch;
                let mut high = m.row;
                for role in roles {
                    high = high.max(
                        crate::widgets::agent::common::para_height(role, m.label, pitch - gap)
                            + s.s1,
                    );
                }
                for (i, role) in roles.iter().enumerate() {
                    let index = page * columns + i;
                    let header = Rect::new(col(i), y, pitch - gap, high);
                    d.stop(
                        Stop::new(u64::MAX - index as u64, header, role)
                            .chrome(Chrome::Row)
                            .expanded(self.bulk == Some(index))
                            .described("Change all unlocked permissions"),
                    );
                    if crate::widgets::agent::common::text_width(role, m.label) <= header.width {
                        d.text_center(header, role, m.label, p.muted);
                    } else {
                        d.para(header.x, y, header.width, role, m.label, p.muted);
                    }
                }
                y += high + gap;
                if let Some(r) = self.bulk.filter(|r| *r / columns == page) {
                    let role = &self.roles[r];
                    y += d.para(
                        x,
                        y,
                        width,
                        &format!("Unlocked permissions for {role}"),
                        m.copy,
                        p.text,
                    ) + s.s2;
                    let half = (width - gap) * 0.5;
                    for (i, title) in ["All", "None"].iter().enumerate() {
                        d.stop(
                            Stop::new(
                                BULK + i as u64,
                                Rect::new(x + i as f32 * (half + gap), y, half, m.row),
                                format!("Allow {} for {role}", title.to_lowercase()),
                            )
                            .labelled(*title)
                            .chrome(Chrome::Button(ButtonVariant::Secondary)),
                        );
                    }
                    y += m.row + gap;
                }
                let nav = &self.shell.nav;
                let active = if ctx.is_focused(self.shell.id)
                    && (ctx.is_focus_visible(self.shell.id) || ctx.compact)
                {
                    nav.focus_key(ctx, self.shell.id)
                } else {
                    nav.hover
                };
                let mut hint = None;
                for (a, action) in self.actions.iter().enumerate() {
                    d.line(
                        Point::new(x, y - gap * 0.5),
                        Point::new(x + width, y - gap * 0.5),
                        p.border_subtle,
                    );
                    let text = crate::widgets::agent::common::para_height(action, m.copy, label);
                    let h = if stacked { m.row } else { text.max(m.row) };
                    if stacked {
                        y += d.para(x, y, label, action, word_size(action, label, ctx), p.text)
                            + s.s1;
                    } else {
                        d.para(x, y + (h - text) * 0.5, label, action, m.copy, p.text);
                    }
                    for (i, role) in roles.iter().enumerate() {
                        let r = page * columns + i;
                        let on = self.grants.contains(&(r, a));
                        let reason = self.locked.get(&(r, a));
                        let lock = reason.is_some();
                        let cell = Rect::new(col(i), y, pitch - gap, h);
                        let id = (r * self.actions.len() + a) as u64;
                        let mut stop = Stop::new(id, cell, format!("{role}, {action}"))
                            .chrome(Chrome::Row)
                            .arrow()
                            .semantics(Semantics::new(AccessRole::Checkbox).checked(on));
                        if let Some(reason) = reason {
                            stop = stop.described(format!("Locked. {reason}"));
                            if active == Some(id) {
                                hint = Some(reason);
                            }
                        }
                        d.stop(stop);
                        let icon = if on { IconName::Check } else { IconName::Minus };
                        let center = cell.center();
                        let size = m.icon.max(m.label);
                        let side = (m.row.min(t.control_heights.md) - s.s1)
                            .min(cell.width - m.label - s.s1);
                        let shift = if lock { (m.label + s.s1) * 0.5 } else { 0. };
                        if on {
                            d.rect(
                                Rect::new(
                                    center.x - shift - side * 0.5,
                                    center.y - side * 0.5,
                                    side,
                                    side,
                                ),
                                t.radii.pill,
                                Some(p.selected),
                                None,
                            );
                        }
                        d.icon(
                            Rect::new(
                                center.x - size * 0.5 - shift,
                                center.y - size * 0.5,
                                size,
                                size,
                            ),
                            icon,
                            if on { p.accent_ink } else { p.muted },
                        );
                        if lock {
                            d.icon(
                                Rect::new(
                                    center.x - shift + side * 0.5 + s.s1,
                                    center.y - m.label * 0.5,
                                    m.label,
                                    m.label,
                                ),
                                IconName::Lock,
                                p.muted,
                            );
                        }
                    }
                    y += h + gap;
                }
                if let Some(reason) = hint {
                    let height =
                        crate::widgets::agent::common::para_height(reason, m.copy, width - s.s4)
                            + s.s4;
                    let box_r = Rect::new(x, y, width, height);
                    d.rect(box_r, t.radii.md, Some(p.surface_sunken), None);
                    d.para(x + s.s2, y + s.s2, width - s.s4, reason, m.copy, p.text);
                    d.stop(Stop::new(BULK + 2, box_r, reason).passive(AccessRole::Tooltip));
                    y += height + gap;
                }
                y += s.s2;
            }
            y -= s.s2 + gap;
        }

        d.height = y - o.y + m.pad;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if ctx.is_focused(self.shell.id)
            && matches!(
                e,
                Event::KeyDown {
                    key: Key::Escape,
                    ..
                }
            )
        {
            let role = self.bulk.take()?;
            self.shell.nav.focus_on(u64::MAX - role as u64);
            return Some(EventResponse::HANDLED_REPAINT);
        }
        None
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        if key == BULK || key == BULK + 1 {
            if let Some(role) = self.bulk.take() {
                for a in 0..self.actions.len() {
                    let cell = (role, a);
                    if !self.locked.contains_key(&cell) {
                        self.changed |= if key == BULK {
                            self.grants.insert(cell)
                        } else {
                            self.grants.remove(&cell)
                        };
                    }
                }
                self.shell.nav.focus_on(u64::MAX - role as u64);
            }
        } else if key > BULK {
            let role = (u64::MAX - key) as usize;
            self.bulk = (self.bulk != Some(role)).then_some(role);
        } else if !self.actions.is_empty() {
            let i = key as usize;
            let cell = (i / self.actions.len(), i % self.actions.len());
            if !self.locked.contains_key(&cell) && cell.0 < self.roles.len() {
                if !self.grants.remove(&cell) {
                    self.grants.insert(cell);
                }
                self.changed = true;
            }
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(PermissionMatrix);
