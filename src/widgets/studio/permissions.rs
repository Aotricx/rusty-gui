use super::*;
use crate::{IconName, untrusted::display_text};
use std::collections::BTreeSet;
/// Local permission draft. The host is responsible for authorizing and saving changes.
pub struct PermissionMatrix {
    shell: Shell,
    roles: Vec<String>,
    actions: Vec<String>,
    grants: BTreeSet<(usize, usize)>,
    locked: BTreeSet<(usize, usize)>,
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
            locked: BTreeSet::new(),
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
    pub fn with_lock(mut self, role: usize, action: usize) -> Self {
        self.locked.insert((role, action));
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
            let capacity = (((width * 0.69 + gap) / (min + gap)) as usize).max(1);
            let columns = self
                .roles
                .len()
                .div_ceil(self.roles.len().div_ceil(capacity));
            for (page, roles) in self.roles.chunks(columns).enumerate() {
                let pitch = ((width * 0.69 + gap) / roles.len() as f32)
                    .max(min + gap)
                    .min(s.s8 * 4.);
                let label = width - pitch * roles.len() as f32;
                let col = |i: usize| x + label + gap + i as f32 * pitch;
                let mut high = m.copy;
                for (i, role) in roles.iter().enumerate() {
                    high = high.max(d.para(col(i), y, pitch - gap, role, m.label, p.muted));
                }
                y += high + s.s2;
                for (a, action) in self.actions.iter().enumerate() {
                    let text = crate::widgets::agent::common::para_height(action, m.copy, label);
                    let h = text.max(m.row);
                    d.para(x, y + (h - text) * 0.5, label, action, m.copy, p.text);
                    for (i, role) in roles.iter().enumerate() {
                        let r = page * columns + i;
                        let on = self.grants.contains(&(r, a));
                        let lock = self.locked.contains(&(r, a));
                        let cell = Rect::new(col(i), y, pitch - gap, h);
                        let id = (r * self.actions.len() + a) as u64;
                        d.stop(
                            Stop::new(id, cell, format!("{role}, {action}"))
                                .labelled("")
                                .chrome(Chrome::Choice(on))
                                .disabled(lock)
                                .arrow()
                                .semantics(Semantics::new(AccessRole::Checkbox).checked(on)),
                        );
                        let icon = if on { IconName::Check } else { IconName::Minus };
                        let center = cell.center();
                        let size = m.icon;
                        let shift = if lock { s.s2 } else { 0. };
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
                                    center.x + s.s0_5,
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
                y += s.s2;
            }
            y -= s.s2 + gap;
        }

        d.height = y - o.y + m.pad;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        if !self.actions.is_empty() {
            let i = key as usize;
            let cell = (i / self.actions.len(), i % self.actions.len());
            if !self.locked.contains(&cell) && cell.0 < self.roles.len() {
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
