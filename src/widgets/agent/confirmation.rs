//! A tool-approval request with risk level, keyboard shortcuts and resolved states.
use super::common::{Chrome, Doc, Model, Shell, Stop, metrics, model_widget, text_width};
use crate::{
    AccessRole, Event, EventResponse, IconName, Key, LivePoliteness, Point, Rect, Semantics,
    UiContext, widgets::ActivityState, widgets::ButtonVariant,
};

/// How consequential approving the request is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RiskLevel {
    /// Read-only or easily undone.
    Low,
    /// Changes local state.
    Medium,
    /// Destructive, costly or leaves the machine.
    High,
}

impl RiskLevel {
    /// Wording that never relies on color, e.g. `High risk`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low risk",
            Self::Medium => "Medium risk",
            Self::High => "High risk",
        }
    }
    fn icon(self) -> IconName {
        match self {
            Self::Low => IconName::Info,
            Self::Medium => IconName::Warning,
            Self::High => IconName::AlertCircle,
        }
    }
}

/// Where a request stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmationState {
    /// Waiting for a decision.
    Pending,
    /// Approved once.
    Approved,
    /// Denied.
    Denied,
    /// Approved now and for future similar requests.
    AlwaysAllowed,
}

impl ConfirmationState {
    /// Wording for the resolved row.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Awaiting your decision",
            Self::Approved => "Approved",
            Self::Denied => "Denied",
            Self::AlwaysAllowed => "Always allowed",
        }
    }
}

/// The user's choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Allow this once.
    Approve,
    /// Refuse.
    Deny,
    /// Allow now and remember.
    AlwaysAllow,
}

const DENY: u64 = 1;
const ALWAYS: u64 = 2;
const APPROVE: u64 = 3;

/// Approval card. Y approves, N or Escape denies, A always allows while the card has focus.
#[derive(Debug)]
pub struct Confirmation {
    shell: Shell,
    title: String,
    description: String,
    tool: Option<String>,
    risk: RiskLevel,
    state: ConfirmationState,
    decision: Option<Decision>,
    autofocus: bool,
}

impl Confirmation {
    /// Creates a pending request.
    #[must_use]
    pub fn new(title: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            shell: Shell::new(),
            title: title.into(),
            description: description.into(),
            tool: None,
            risk: RiskLevel::Medium,
            state: ConfirmationState::Pending,
            decision: None,
            autofocus: false,
        }
    }
    /// Names the tool being requested.
    #[must_use]
    pub fn with_tool(mut self, tool: impl Into<String>) -> Self {
        self.tool = Some(tool.into());
        self
    }
    /// Sets the risk level.
    #[must_use]
    pub fn with_risk(mut self, risk: RiskLevel) -> Self {
        self.risk = risk;
        self
    }
    /// Shows an already-resolved request.
    #[must_use]
    pub fn with_state(mut self, state: ConfirmationState) -> Self {
        self.state = state;
        self
    }
    /// Asks the host for keyboard focus on the safest action as soon as the card is shown.
    #[must_use]
    pub fn with_autofocus(mut self, autofocus: bool) -> Self {
        self.autofocus = autofocus;
        self
    }
    /// Current state.
    #[must_use]
    pub fn state(&self) -> ConfirmationState {
        self.state
    }
    /// Programmatically resolves the request.
    pub fn resolve(&mut self, decision: Decision) {
        if self.state != ConfirmationState::Pending {
            return;
        }
        self.state = match decision {
            Decision::Approve => ConfirmationState::Approved,
            Decision::Deny => ConfirmationState::Denied,
            Decision::AlwaysAllow => ConfirmationState::AlwaysAllowed,
        };
        self.decision = Some(decision);
    }
    /// Consumes the user's decision.
    pub fn take_decision(&mut self) -> Option<Decision> {
        self.decision.take()
    }
    /// Rectangle of the Approve button after layout.
    #[must_use]
    pub fn approve_bounds(&self) -> Option<Rect> {
        self.shell.nav.stop(APPROVE).map(|s| s.rect)
    }
    /// Rectangle of the Deny button after layout.
    #[must_use]
    pub fn deny_bounds(&self) -> Option<Rect> {
        self.shell.nav.stop(DENY).map(|s| s.rect)
    }
    /// Rectangle of the Always allow button after layout.
    #[must_use]
    pub fn always_bounds(&self) -> Option<Rect> {
        self.shell.nav.stop(ALWAYS).map(|s| s.rect)
    }
    fn pending(&self) -> bool {
        self.state == ConfirmationState::Pending
    }
}

impl Model for Confirmation {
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
        let ix = o.x + m.pad;
        let iw = (w - m.pad * 2.).max(1.);
        let mut y = o.y + m.pad;
        let risk_ink = match self.risk {
            RiskLevel::Low => p.muted,
            RiskLevel::Medium => p.warning,
            RiskLevel::High => p.danger,
        };
        let rw = text_width(self.risk.label(), m.label);
        d.icon(
            Rect::new(ix, y + (m.row - m.icon) * 0.5, m.icon, m.icon),
            self.risk.icon(),
            risk_ink,
        );
        let tx = ix + m.icon + s.s2;
        d.text(
            Rect::new(tx, y, (iw - m.icon - rw - s.s4).max(0.), m.row),
            &self.title,
            m.copy,
            p.text,
        );
        d.text(
            Rect::new(ix + iw - rw, y, rw, m.row),
            self.risk.label(),
            m.label,
            p.muted,
        );
        y += m.row;
        y += d.para(
            tx,
            y,
            (iw - m.icon - s.s2).max(1.),
            &self.description,
            m.copy,
            p.muted,
        );
        if let Some(tool) = &self.tool {
            y += s.s2;
            let chip_h = t.control_heights.xs;
            let cw = (text_width(tool, m.label) + s.s3 * 2.).min(iw - m.icon - s.s2);
            let chip = Rect::new(tx, y, cw, chip_h);
            d.rect(chip, t.radii.pill, Some(p.surface_sunken), None);
            d.text_center(chip, tool, m.label, p.muted);
            y += chip_h;
        }
        y += s.s3;
        if self.pending() {
            let hint = "Keys: Y approve · N deny · A always allow";
            y += d.para(ix, y, iw, hint, m.label, p.muted) + s.s2;
            let specs = [
                (DENY, "Deny", ButtonVariant::Secondary, "N"),
                (ALWAYS, "Always allow", ButtonVariant::Ghost, "A"),
                (APPROVE, "Approve", ButtonVariant::Primary, "Y"),
            ];
            let widths: Vec<f32> = specs
                .iter()
                .map(|(_, l, _, _)| (text_width(l, m.copy) + s.s3 * 2.).max(m.row))
                .collect();
            let gap = m.gap.max(s.s2);
            let total: f32 = widths.iter().sum::<f32>() + gap * 2.;
            let mut x = ix + (iw - total).max(0.);
            for (i, (key, label, variant, hint)) in specs.iter().enumerate() {
                if total > iw && x > ix && x + widths[i] > ix + iw {
                    x = ix;
                    y += m.row + gap;
                }
                d.stop(
                    Stop::new(*key, Rect::new(x, y, widths[i].min(iw), m.row), *label)
                        .chrome(Chrome::Button(*variant))
                        .arrow()
                        .shortcut(*hint),
                );
                x += widths[i] + gap;
            }
            y += m.row;
        } else {
            let (state, ink) = match self.state {
                ConfirmationState::Denied => (ActivityState::Failed, p.text),
                _ => (ActivityState::Done, p.text),
            };
            d.status(Point::new(ix + m.icon * 0.5, y + m.row * 0.5), state);
            d.text(
                Rect::new(tx, y, iw - m.icon - s.s2, m.row),
                self.state.label(),
                m.copy,
                ink,
            );
            y += m.row;
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        if self.pending() {
            d.rect(
                Rect::new(o.x, o.y, w, d.height),
                t.radii.lg,
                None,
                Some((t.focus_width, risk_ink)),
            );
        }
        d
    }
    fn semantics(&self) -> Semantics {
        if self.pending() {
            Semantics::new(AccessRole::Alert)
                .named(format!("Approval required: {}", self.title))
                .described(format!("{}. {}", self.risk.label(), self.description))
                .live(LivePoliteness::Assertive)
        } else {
            Semantics::new(AccessRole::Status)
                .named(format!("{}: {}", self.title, self.state.label()))
                .live(LivePoliteness::Polite)
        }
    }
    fn node_name(&self) -> &'static str {
        "Confirmation"
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        let decision = match key {
            DENY => Decision::Deny,
            ALWAYS => Decision::AlwaysAllow,
            APPROVE => Decision::Approve,
            _ => return EventResponse::IGNORED,
        };
        self.resolve(decision);
        EventResponse {
            release_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if self.autofocus && self.pending() && !matches!(e, Event::PointerDown { .. }) {
            self.autofocus = false;
            // Land on the safest choice first.
            self.shell.nav.focus_on(DENY);
            return Some(EventResponse {
                request_focus: true,
                needs_repaint: true,
                ..EventResponse::IGNORED
            });
        }
        let Event::KeyDown { key, modifiers, .. } = e else {
            return None;
        };
        if !self.pending()
            || !ctx.is_focused(self.shell.id)
            || modifiers.ctrl
            || modifiers.meta
            || modifiers.alt
        {
            return None;
        }
        let decision = match key {
            Key::Character('y' | 'Y') => Decision::Approve,
            Key::Character('n' | 'N') | Key::Escape => Decision::Deny,
            Key::Character('a' | 'A') => Decision::AlwaysAllow,
            _ => return None,
        };
        self.resolve(decision);
        Some(EventResponse {
            release_focus: true,
            ..EventResponse::HANDLED_REPAINT
        })
    }
}
model_widget!(Confirmation);
