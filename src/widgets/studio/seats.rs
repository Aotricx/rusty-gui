use super::*;
use std::collections::BTreeSet;
/// Choose seats by their unique short codes. Empty strings are aisles.
pub struct SeatMap {
    shell: Shell,
    rows: Vec<Vec<String>>,
    cols: usize,
    taken: BTreeSet<String>,
    selected: BTreeSet<String>,
    first: usize,
    changed: bool,
}
impl SeatMap {
    /// Build from front to back. Supply a unique code for every nonempty place.
    #[must_use]
    pub fn new(rows: impl IntoIterator<Item = impl IntoIterator<Item = impl AsRef<str>>>) -> Self {
        let rows: Vec<Vec<_>> = rows
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|s| crate::untrusted::display_text(s.as_ref()).into_owned())
                    .collect()
            })
            .collect();
        let cols = rows.iter().map(Vec::len).max().unwrap_or(0);
        Self {
            shell: Shell::new(),
            rows,
            cols,
            taken: BTreeSet::new(),
            selected: BTreeSet::new(),
            first: 0,
            changed: false,
        }
    }
    /// Replace unavailable places, dropping any selections no longer available.
    #[must_use]
    pub fn with_taken(mut self, codes: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        self.taken = codes
            .into_iter()
            .map(|s| crate::untrusted::display_text(s.as_ref()).into_owned())
            .collect();
        self.selected.retain(|s| !self.taken.contains(s));
        self
    }
    /// Restore available seats without reporting a user change. Unknown codes are ignored.
    #[must_use]
    pub fn with_selected(mut self, codes: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let wanted: BTreeSet<String> = codes
            .into_iter()
            .map(|s| crate::untrusted::display_text(s.as_ref()).into_owned())
            .collect();
        self.selected = self
            .rows
            .iter()
            .flatten()
            .filter(|v| !v.is_empty() && wanted.contains(*v) && !self.taken.contains(*v))
            .cloned()
            .collect();
        self
    }
    /// Selected codes in seating order.
    #[must_use]
    pub fn selected(&self) -> Vec<&str> {
        self.rows
            .iter()
            .flatten()
            .filter(|n| self.selected.contains(*n))
            .map(String::as_str)
            .collect()
    }
    /// Whether a person changed their selection.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    fn capacity(&self, w: f32, ctx: &UiContext<'_>) -> usize {
        let m = metrics(ctx);
        let gap = ctx.theme.spacing.touch_gap;
        let min = self
            .rows
            .iter()
            .flatten()
            .map(|v| crate::widgets::agent::common::text_width(v, m.label) + ctx.theme.spacing.s3)
            .fold(ctx.theme.control_heights.touch, f32::max);
        (((w - 2. * m.pad + gap) / (min + gap)) as usize).max(1)
    }
}
impl Model for SeatMap {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "SeatMap"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(format!("Seat map, {} selected", self.selected.len()))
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

        let gap = s.touch_gap;
        let count = self.capacity(w, ctx);
        let first = self.first.min(self.cols.saturating_sub(count));
        let shown = self.cols.min(count);
        let pitch = ((width + gap) / shown.max(1) as f32).min(t.control_heights.touch + s.s3 + gap);
        let left = x + (width + gap - pitch * shown as f32) * 0.5;
        let stage = Rect::new(x + width * 0.12, y, width * 0.76, s.s1);
        d.rect(stage, t.radii.pill, Some(p.border), None);
        y += stage.height;
        d.text_center(Rect::new(x, y, width, m.row), "Front", m.label, p.muted);
        y += m.row + gap;
        if self.cols > shown {
            let side = t.control_heights.touch;
            d.stop(
                Stop::new(u64::MAX, Rect::new(x, y, side, m.row), "Previous seats")
                    .chrome(Chrome::Icon(crate::IconName::ChevronLeft))
                    .disabled(first == 0),
            );
            d.stop(
                Stop::new(
                    u64::MAX - 1,
                    Rect::new(x + width - side, y, side, m.row),
                    "Next seats",
                )
                .chrome(Chrome::Icon(crate::IconName::ChevronRight))
                .disabled(first + shown >= self.cols),
            );
            d.text_center(
                Rect::new(x + side, y, width - 2. * side, m.row),
                &format!("{}–{} of {}", first + 1, first + shown, self.cols),
                m.copy,
                p.text,
            );
            y += m.row + gap;
        }
        let high = m.row.max(t.control_heights.touch);
        for (i, row) in self.rows.iter().enumerate() {
            for (j, name) in row.iter().enumerate().skip(first).take(count) {
                if name.is_empty() {
                    continue;
                }
                let used = self.taken.contains(name);
                let on = self.selected.contains(name);
                let seat = Rect::new(left + (j - first) as f32 * pitch, y, pitch - gap, high);
                let id = (i * self.cols + j) as u64;
                let nav = &self.shell.nav;
                let fill = if used {
                    p.surface
                } else if nav.pressed == Some(id) {
                    p.press
                } else if nav.hover == Some(id) {
                    p.hover
                } else if on {
                    p.selected
                } else {
                    p.surface_sunken
                };
                d.rect(seat, t.radii.md, Some(fill), None);
                let ink = if used {
                    p.muted
                } else if on {
                    p.accent_ink
                } else {
                    p.text
                };
                d.text_center(seat, name, m.label, ink);
                if used {
                    d.line(
                        Point::new(seat.x + s.s2, seat.center().y),
                        Point::new(seat.right() - s.s2, seat.center().y),
                        p.muted,
                    );
                } else {
                    let edge = Rect::new(
                        seat.x + s.s1,
                        seat.bottom() - s.s1_5,
                        seat.width - s.s2,
                        if on { s.s1 } else { s.s0_5 },
                    );
                    d.rect(
                        edge,
                        t.radii.pill,
                        Some(if on { ink } else { p.field_edge }),
                        None,
                    );
                }
                d.stop(
                    Stop::new(id, seat, name)
                        .chrome(Chrome::Bare)
                        .disabled(used)
                        .semantics(Semantics::new(AccessRole::Checkbox).checked(on))
                        .described(if used { "Taken" } else { "Available" }),
                );
            }
            y += high + gap;
        }
        let summary = if self
            .rows
            .iter()
            .flatten()
            .all(|n| n.is_empty() || self.taken.contains(n))
        {
            "No seats available".to_owned()
        } else if self.selected.is_empty() {
            "Choose seats · Crossed out seats are taken".to_owned()
        } else {
            format!("Selected · {}", self.selected().join(", "))
        };
        y += s.s2;
        let h = d.para(x, y, width, &summary, m.copy, p.text);
        d.stop(
            Stop::new(u64::MAX - 2, Rect::new(x, y, width, h), summary)
                .passive(AccessRole::Status)
                .semantics(Semantics::new(AccessRole::Status).live(crate::LivePoliteness::Polite)),
        );
        y += h;
        d.height = y - o.y + m.pad;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn activate(&mut self, key: u64, ctx: &UiContext<'_>) -> EventResponse {
        let count = self.capacity(self.shell.bounds.width, ctx);
        if key == u64::MAX {
            self.first = self
                .first
                .min(self.cols.saturating_sub(count))
                .saturating_sub(count);
        } else if key == u64::MAX - 1 {
            self.first = (self.first + count).min(self.cols.saturating_sub(count));
        } else if let Some(row) = (key as usize).checked_div(self.cols) {
            let n = key as usize;
            if let Some(code) = self.rows.get(row).and_then(|r| r.get(n % self.cols)) {
                if !self.taken.contains(code) && !code.is_empty() {
                    if !self.selected.remove(code) {
                        self.selected.insert(code.clone());
                    }
                    self.changed = true;
                }
            }
        }
        EventResponse::HANDLED_REPAINT
    }

    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, .. } = e else {
            return None;
        };
        let (dx, dy) = match key {
            Key::ArrowLeft => (-1, 0),
            Key::ArrowRight => (1, 0),
            Key::ArrowUp => (0, -1),
            Key::ArrowDown => (0, 1),
            _ => return None,
        };
        let k = self.shell.nav.focus_key(ctx, self.shell.id)? as usize;
        if self.cols == 0 || k / self.cols >= self.rows.len() {
            return None;
        }
        let (mut i, mut j) = (k / self.cols, k % self.cols);
        let count = self.capacity(self.shell.bounds.width, ctx);
        while i < self.rows.len() && j < self.cols {
            i = i.wrapping_add_signed(dy);
            j = j.wrapping_add_signed(dx);
            if let Some(code) = self.rows.get(i).and_then(|r| r.get(j)) {
                if !code.is_empty() && !self.taken.contains(code) {
                    self.first = self.first.min(j).max((j + 1).saturating_sub(count));
                    self.shell.nav.focus_on((i * self.cols + j) as u64);
                    return Some(EventResponse::HANDLED_REPAINT);
                }
            }
        }
        Some(EventResponse::IGNORED)
    }
}
model_widget!(SeatMap);
