use super::*;
use crate::input::{Keystroke, Os};
use crate::widgets::agent::common::{para_height, text_width};
/// Captures one key combination while armed. Binding it is up to the application.
pub struct ShortcutRecorder {
    shell: Shell,
    title: String,
    value: Option<Keystroke>,
    suggestions: Vec<Keystroke>,
    conflict: Option<String>,
    plain: bool,
    rejected: bool,
    armed: bool,
    changed: bool,
}
impl ShortcutRecorder {
    /// Action name and current assignment.
    #[must_use]
    pub fn new(title: impl AsRef<str>, value: Option<Keystroke>) -> Self {
        Self {
            shell: Shell::new(),
            title: crate::untrusted::display_text(title.as_ref()).into_owned(),
            value,
            suggestions: Vec::new(),
            conflict: None,
            plain: false,
            rejected: false,
            armed: false,
            changed: false,
        }
    }
    /// Offer host-approved combinations that can also be set by touch.
    #[must_use]
    pub fn with_suggestions(mut self, suggestions: impl IntoIterator<Item = Keystroke>) -> Self {
        self.suggestions = suggestions.into_iter().collect();
        self
    }
    /// Allow printable keys without Control, Alt or Command, for example in a drawing tool.
    #[must_use]
    pub fn with_plain_keys(mut self, allow: bool) -> Self {
        self.plain = allow;
        self
    }
    /// Replace the assignment from the host, clearing warnings and pending changes.
    pub fn set_value(&mut self, value: Option<Keystroke>) {
        self.value = value;
        self.armed = false;
        self.changed = false;
        self.conflict = None;
        self.rejected = false;
    }
    /// Announce the host's conflict warning. A new assignment clears it.
    pub fn set_conflict(&mut self, warning: Option<&str>) {
        self.conflict = warning
            .filter(|v| !v.is_empty())
            .map(|v| crate::untrusted::display_text(v).into_owned());
    }
    /// The current assignment, or none after clearing it.
    #[must_use]
    pub fn value(&self) -> Option<Keystroke> {
        self.value
    }
    /// Whether the next chord belongs to this editor.
    #[must_use]
    pub fn recording(&self) -> bool {
        self.armed
    }
    /// Whether the user changed the assignment since the last read.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    fn set(&mut self, value: Option<Keystroke>) {
        if let Some(k) = value {
            let m = k.modifiers;
            if !self.plain
                && !m.ctrl
                && !m.alt
                && !m.meta
                && matches!(k.key, Key::Character(_))
                && k.key.function_number().is_none()
                && !matches!(k.key, Key::INSERT | Key::MENU)
            {
                self.rejected = true;
                self.armed = true;
                self.shell.nav.focus_on(0);
                return;
            }
        }
        if self.value != value {
            self.conflict = None;
            self.changed = true;
        }
        self.rejected = false;
        self.value = value;
        self.armed = false;
    }
    fn caption(&self) -> String {
        if self.armed {
            "Press a key combination".into()
        } else {
            self.value
                .map_or_else(|| "Unassigned".into(), |v| v.display(Os::current()))
        }
    }
}
impl Model for ShortcutRecorder {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "ShortcutRecorder"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named(format!("{}, {}", self.title, self.caption()))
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

        y += d.para(
            x,
            y,
            width,
            &self.title,
            word_size(&self.title, width, ctx),
            p.text,
        ) + s.s3;
        let label = self.caption();
        let inside = (width - s.s4).max(0.);
        let face_size = word_size(&label, inside, ctx);
        let split = text_width(&label, face_size) > inside;
        let height = if split {
            para_height(&label, face_size, inside).max(m.row)
        } else {
            m.row
        };
        let face = Rect::new(x, y, width, height + s.s6);
        d.rect(face, t.radii.md, Some(p.surface_sunken), None);
        if split {
            d.para(
                x + s.s2,
                y + s.s3,
                inside,
                &label,
                face_size,
                if self.armed { p.accent_ink } else { p.text },
            );
        } else if let Some(k) = self.value.filter(|_| !self.armed) {
            let os = Os::current();
            let key = Keystroke::new(k.key, crate::Modifiers::default()).display(os);
            let prefix = label.strip_suffix(&key).unwrap_or_default();
            let mut parts: Vec<String> = if os == Os::MacOs {
                prefix.chars().map(|c| c.to_string()).collect()
            } else {
                prefix
                    .split('+')
                    .filter(|p| !p.is_empty())
                    .map(str::to_owned)
                    .collect()
            };
            parts.push(key);
            let key_width = |v: &str| (text_width(v, m.copy) + s.s4).max(m.row);
            let total = parts.iter().map(|v| key_width(v) + s.s1_5).sum::<f32>() - s.s1_5;
            if total <= width - s.s3 {
                let mut left = x + (width - total) * 0.5;
                for part in parts {
                    let r = Rect::new(left, face.center().y - m.row * 0.5, key_width(&part), m.row);
                    d.rect(
                        Rect::new(r.x, r.y + s.s0_5, r.width, r.height),
                        t.radii.sm,
                        Some(p.border),
                        None,
                    );
                    d.rect(
                        r,
                        t.radii.sm,
                        Some(p.surface_raised),
                        Some((t.border_width(), p.border)),
                    );
                    d.text_center(r, &part, m.copy, p.text);
                    left += r.width + s.s1_5;
                }
            } else {
                d.text_center(face, &label, face_size, p.text);
            }
        } else {
            d.text_center(
                face,
                &label,
                face_size,
                if self.armed { p.accent_ink } else { p.muted },
            );
        }
        d.stop(Stop::new(2, face, label).passive(AccessRole::StaticText));
        y += face.height + s.s3;
        let warning = if self.rejected && self.armed {
            Some("Add Ctrl, Alt or Cmd")
        } else {
            self.conflict.as_deref()
        };
        if let Some(message) = warning {
            let offset = m.icon + s.s2;
            let h = d
                .para(
                    x + offset,
                    y,
                    (width - offset).max(0.),
                    message,
                    word_size(message, width - offset, ctx),
                    p.text,
                )
                .max(m.icon);
            d.icon(
                Rect::new(
                    x,
                    y + (crate::font::line_height(m.copy) - m.icon) * 0.5,
                    m.icon,
                    m.icon,
                ),
                crate::IconName::Warning,
                p.muted,
            );
            d.stop(
                Stop::new(u64::MAX, Rect::new(x, y, width, h), message)
                    .passive(AccessRole::Alert)
                    .semantics(
                        Semantics::new(AccessRole::Alert).live(crate::LivePoliteness::Assertive),
                    ),
            );
            y += h + s.s3;
        }
        let clear = (text_width("Clear", m.copy) + s.s6)
            .max(m.row)
            .max(s.s8 * 2.);
        let stacked = text_width("Record shortcut", m.copy) + s.s4 + clear + s.touch_gap > width;
        let first = if stacked {
            width
        } else {
            width - clear - s.touch_gap
        };
        let record = if self.armed {
            "Cancel"
        } else {
            "Record shortcut"
        };
        // Large text in a wide font needs more than the whole row for both words.
        let shown = if text_width(record, m.copy) + s.s4 > first {
            record.split(' ').next().unwrap_or(record)
        } else {
            record
        };
        d.stop(
            Stop::new(0, Rect::new(x, y, first, m.row), record)
                .labelled(shown)
                .chrome(Chrome::Button(ButtonVariant::Secondary)),
        );
        let clear = if stacked {
            y += m.row + s.touch_gap;
            width
        } else {
            clear
        };
        d.stop(
            Stop::new(
                1,
                Rect::new(x + width - clear, y, clear, m.row),
                "Clear shortcut",
            )
            .labelled("Clear")
            .disabled(self.value.is_none() || self.armed)
            .chrome(Chrome::Button(ButtonVariant::Secondary)),
        );
        y += m.row;

        if !self.suggestions.is_empty() {
            y += s.s4;
            d.strong(
                Rect::new(x, y, width, m.copy + s.s1),
                "Suggestions",
                m.label,
                p.muted,
            );
            y += m.copy + s.s3;
            let mut left = x;
            for (i, k) in self.suggestions.iter().enumerate() {
                let name = k.display(Os::current());
                let wide = (text_width(&name, m.copy) + s.s6).max(m.row).min(width);
                if left > x && left + wide > x + width {
                    y += m.row + s.s2;
                    left = x;
                }
                let on = Some(*k) == self.value;
                let box_r = Rect::new(left, y, wide, m.row);
                let mut stop = Stop::new(3 + i as u64, box_r, &name)
                    .chrome(Chrome::Choice(on))
                    .semantics(Semantics::new(AccessRole::Radio).checked(on));
                let narrow = text_width(&name, m.copy) > wide - s.s4;
                if narrow {
                    stop = stop.labelled("");
                }
                d.stop(stop);
                if narrow {
                    d.text_center(box_r, &name, m.label, p.text);
                }
                left += wide + s.s2;
            }
            y += m.row;
        }
        d.height = y - o.y + m.pad;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        if key == 0 {
            self.rejected = false;
            self.armed = !self.armed;
        } else if key == 1 {
            self.set(None);
            self.shell.nav.focus_on(0);
        } else if let Some(k) = self.suggestions.get(key.saturating_sub(3) as usize) {
            self.set(Some(*k));
        }
        EventResponse::HANDLED_REPAINT
    }

    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if !self.armed {
            return None;
        }
        match e {
            Event::FocusLost => {
                self.armed = false;
                None
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.shell.id) => {
                match key {
                    Key::Tab => {
                        self.armed = false;
                        return Some(EventResponse {
                            needs_repaint: true,
                            ..EventResponse::IGNORED
                        });
                    }
                    Key::Escape => self.armed = false,
                    _ => {
                        if let Some(k) = Keystroke::from_event(*key, *modifiers) {
                            self.set(Some(k))
                        }
                    }
                }
                Some(EventResponse::HANDLED_REPAINT)
            }
            _ => None,
        }
    }
}
model_widget!(ShortcutRecorder);
