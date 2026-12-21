//! A restore-point divider for transcripts, with an inline confirmation before restoring.
use super::common::{Chrome, Doc, Model, Shell, Stop, metrics, model_widget, text_width};
use crate::{
    AccessRole, Event, EventResponse, Key, Point, Rect, Semantics, UiContext,
    widgets::{ActivityState, ButtonVariant},
};

const RESTORE: u64 = 1;
const CANCEL: u64 = 2;
const CONFIRM: u64 = 3;

/// A divider marking a restore point: label, time and a Restore action that asks to confirm.
#[derive(Debug)]
pub struct Checkpoint {
    shell: Shell,
    label: String,
    time: Option<String>,
    confirming: bool,
    restored: bool,
    requested: bool,
}

impl Checkpoint {
    /// Creates a checkpoint divider.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            shell: Shell::new(),
            label: label.into(),
            time: None,
            confirming: false,
            restored: false,
            requested: false,
        }
    }
    /// Shows when the checkpoint was taken.
    #[must_use]
    pub fn with_time(mut self, time: impl Into<String>) -> Self {
        self.time = Some(time.into());
        self
    }
    /// Starts with the inline confirmation showing.
    #[must_use]
    pub fn with_confirming(mut self, confirming: bool) -> Self {
        self.confirming = confirming && !self.restored;
        self
    }
    /// Starts in the restored state.
    #[must_use]
    pub fn with_restored(mut self, restored: bool) -> Self {
        self.restored = restored;
        self.confirming = false;
        self
    }
    /// Whether the inline confirmation is showing.
    #[must_use]
    pub fn is_confirming(&self) -> bool {
        self.confirming
    }
    /// Whether the restore has been confirmed.
    #[must_use]
    pub fn is_restored(&self) -> bool {
        self.restored
    }
    /// Clears the restored marker, e.g. after the app finished a restore elsewhere.
    pub fn reset(&mut self) {
        self.restored = false;
        self.confirming = false;
    }
    /// Consumes a confirmed restore request. The host performs the restore.
    pub fn take_restore_confirmed(&mut self) -> bool {
        std::mem::take(&mut self.requested)
    }
    /// Restore button rectangle after layout.
    #[must_use]
    pub fn restore_bounds(&self) -> Option<Rect> {
        self.shell.nav.stop(RESTORE).map(|s| s.rect)
    }
    /// Cancel button rectangle while confirming.
    #[must_use]
    pub fn cancel_bounds(&self) -> Option<Rect> {
        self.shell.nav.stop(CANCEL).map(|s| s.rect)
    }
    /// Confirm button rectangle while confirming.
    #[must_use]
    pub fn confirm_bounds(&self) -> Option<Rect> {
        self.shell.nav.stop(CONFIRM).map(|s| s.rect)
    }
}

impl Model for Checkpoint {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let mut d = Doc::new();
        d.height = m.row;
        let cy = o.y + m.row * 0.5;
        let btn = |label: &str| (text_width(label, m.copy) + s.s3 * 2.).max(m.row);
        let mut right = o.x + w;
        let mut prompt: Option<&str> = None;
        if self.restored {
            // Terminal state: no action.
        } else if self.confirming {
            // Cancel covers where Restore was, so a second click there backs out.
            let k = btn("Cancel").max(btn("Restore"));
            let cancel = Rect::new(right - k, o.y, k, m.row);
            right -= k + s.s2;
            let c = btn("Restore");
            right -= c;
            d.stop(
                Stop::new(CONFIRM, Rect::new(right, o.y, c, m.row), "Restore")
                    .chrome(Chrome::Button(ButtonVariant::Danger))
                    .described("Restore the conversation to this checkpoint"),
            );
            d.stop(
                Stop::new(CANCEL, cancel, "Cancel")
                    .chrome(Chrome::Button(ButtonVariant::Secondary)),
            );
            right -= s.s2;
            prompt = Some("Restore to this point?");
        } else {
            let r = btn("Restore");
            right -= r;
            d.stop(
                Stop::new(RESTORE, Rect::new(right, o.y, r, m.row), "Restore")
                    .chrome(Chrome::Button(ButtonVariant::Secondary))
                    .described(format!("Restore to checkpoint {}", self.label)),
            );
            right -= s.s2;
        }
        // Marker, label and time.
        d.status(
            Point::new(o.x + s.s2 + m.icon * 0.5, cy),
            ActivityState::Idle,
        );
        let mut x = o.x + s.s2 + m.icon + s.s2;
        let label_w = text_width(&self.label, m.copy);
        let mut avail = (right - x).max(0.);
        if let Some(q) = prompt {
            let qw = text_width(q, m.label).min(avail);
            d.text(Rect::new(right - qw, o.y, qw, m.row), q, m.label, p.muted);
            right -= qw + s.s2;
            avail = (right - x).max(0.);
        }
        let lw = label_w.min(avail);
        d.text(Rect::new(x, o.y, lw, m.row), &self.label, m.copy, p.text);
        x += lw + s.s2;
        if let Some(time) = &self.time {
            let tw = text_width(time, m.label).min((right - x).max(0.));
            if tw > 0. {
                d.text(Rect::new(x, o.y, tw, m.row), time, m.label, p.muted);
                x += tw + s.s2;
            }
        }
        if self.restored {
            let st = "Restored";
            let sw = text_width(st, m.label).min((right - x).max(0.));
            d.status(Point::new(x + s.s2, cy), ActivityState::Done);
            d.text(Rect::new(x + s.s5, o.y, sw, m.row), st, m.label, p.text);
            x += s.s5 + sw + s.s2;
        }
        if right - x > s.s4 {
            d.line(
                Point::new(x + s.s1, cy),
                Point::new(right - s.s1, cy),
                p.border_strong,
            );
        }
        d
    }
    fn semantics(&self) -> Semantics {
        let mut name = format!("Checkpoint: {}", self.label);
        if let Some(t) = &self.time {
            name.push_str(", ");
            name.push_str(t);
        }
        Semantics::new(AccessRole::Group).named(name)
    }
    fn node_name(&self) -> &'static str {
        "Checkpoint"
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            RESTORE => {
                self.confirming = true;
                // Land on the non-destructive choice.
                self.shell.nav.focus_on(CANCEL);
            }
            CANCEL => {
                self.confirming = false;
                self.shell.nav.focus_on(RESTORE);
            }
            CONFIRM => {
                self.confirming = false;
                self.restored = true;
                self.requested = true;
                self.shell.nav.focus = None;
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if let Event::KeyDown {
            key: Key::Escape, ..
        } = e
        {
            if self.confirming && ctx.is_focused(self.shell.id) {
                return Some(self.activate(CANCEL, ctx));
            }
        }
        None
    }
}
model_widget!(Checkpoint);
