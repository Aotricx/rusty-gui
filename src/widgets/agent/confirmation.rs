//! A tool-approval request with risk level, keyboard shortcuts and resolved states.
use super::common::{
    Chrome, Cmd, Doc, Model, Shell, Stop, metrics, model_widget, para_height, text_width,
};
use crate::{
    AccessRole, Color, Event, EventResponse, IconName, Key, LivePoliteness, Point, Rect, Semantics,
    UiContext, font, untrusted::display_text, widgets::ActivityState, widgets::ButtonVariant,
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
///
/// A card that took focus by itself ([`Confirmation::with_autofocus`]) ignores Y and A until the
/// user moves focus with Tab or an arrow key or presses on the card, so keys typed elsewhere a
/// moment earlier cannot approve anything. A card too short for its text scrolls the text and
/// keeps the buttons on screen.
#[derive(Debug)]
pub struct Confirmation {
    shell: Shell,
    title: String,
    description: String,
    tool: Option<String>,
    risk: RiskLevel,
    state: ConfirmationState,
    decision: Option<Decision>,
    always_allowed: bool,
    autofocus: bool,
    /// Took focus by itself, so the key hint has two wordings of possibly different height.
    guarded: bool,
    /// Whether the letter keys may approve.
    armed: bool,
    scroll: f32,
    /// Scrolling region and its furthest offset from the last layout.
    overflow: Option<(Rect, f32)>,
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
            always_allowed: true,
            autofocus: false,
            guarded: false,
            armed: true,
            scroll: 0.,
            overflow: None,
        }
    }
    /// Whether this request can grant lasting permission (default true).
    /// When false even a delayed Always Allow decision is ignored.
    #[must_use]
    pub fn with_always_allowed(mut self, allowed: bool) -> Self {
        self.always_allowed = allowed;
        self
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
        self.guarded = autofocus;
        self.armed = !autofocus;
        self
    }
    /// Current state.
    #[must_use]
    pub fn state(&self) -> ConfirmationState {
        self.state
    }
    /// Programmatically resolves the request.
    pub fn resolve(&mut self, decision: Decision) {
        if !self.pending() || (!self.always_allowed && decision == Decision::AlwaysAllow) {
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

impl Confirmation {
    /// Icon, title, risk, description and tool from `top`; returns where they end.
    fn body(&self, d: &mut Doc, o: Point, w: f32, top: f32, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let ix = o.x + m.pad;
        let iw = (w - m.pad * 2.).max(1.);
        let mut y = top;
        let rw = text_width(self.risk.label(), m.label);
        d.icon(
            Rect::new(ix, y + (m.row - m.icon) * 0.5, m.icon, m.icon),
            self.risk.icon(),
            self.risk_ink(ctx),
        );
        let tx = ix + m.icon + s.s2;
        let lead = ((m.row - font::line_height(m.copy)) * 0.5).max(0.);
        let title_w = (iw - m.icon - rw - s.s4).max(1.);
        let title_h = d.para(tx, y + lead, title_w, &self.title, m.copy, p.text);
        d.text(
            Rect::new(ix + iw - rw, y, rw, m.row),
            self.risk.label(),
            m.label,
            p.muted,
        );
        y += (title_h + lead * 2.).max(m.row);
        let avail = (iw - m.icon - s.s2).max(1.);
        y += d.para(tx, y, avail, &self.description, m.copy, p.muted);
        if let Some(tool) = &self.tool {
            y += s.s2;
            let tool = display_text(tool);
            let cw = (text_width(&tool, m.label) + s.s3 * 2.).min(avail);
            let inner = (cw - s.s3 * 2.).max(1.);
            let text_h = para_height(&tool, m.label, inner);
            let chip_h = (text_h + s.s1 * 2.).max(t.control_heights.xs);
            let radius = if text_h > font::line_height(m.label) * 1.5 {
                t.radii.control()
            } else {
                t.radii.pill
            };
            d.rect(
                Rect::new(tx, y, cw, chip_h),
                radius,
                Some(p.surface_sunken),
                None,
            );
            d.para(
                tx + s.s3,
                y + (chip_h - text_h) * 0.5,
                inner,
                &tool,
                m.label,
                p.muted,
            );
            y += chip_h;
        }
        y
    }

    fn risk_ink(&self, ctx: &UiContext<'_>) -> Color {
        let p = &ctx.theme.palette;
        match self.risk {
            RiskLevel::Low => p.muted,
            RiskLevel::Medium => p.warning,
            RiskLevel::High => p.danger,
        }
    }

    /// Key hint and buttons, or the resolved row, from `top`; returns where they end.
    fn footer(
        &self,
        d: &mut Doc,
        o: Point,
        w: f32,
        top: f32,
        scrolls: bool,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let ix = o.x + m.pad;
        let iw = (w - m.pad * 2.).max(1.);
        let tx = ix + m.icon + s.s2;
        let mut y = top;
        if !self.pending() {
            let state = match self.state {
                ConfirmationState::Denied => ActivityState::Failed,
                _ => ActivityState::Done,
            };
            d.status(Point::new(ix + m.icon * 0.5, y + m.row * 0.5), state);
            d.text(
                Rect::new(tx, y, iw - m.icon - s.s2, m.row),
                self.state.label(),
                m.copy,
                p.text,
            );
            return y + m.row;
        }
        let (armed, unarmed) = if self.always_allowed {
            (
                "Keys: Y approve · N deny · A always allow",
                "Keys: N deny · Tab enables Y approve and A always allow",
            )
        } else {
            (
                "Keys: Y approve · N deny",
                "Keys: N deny · Tab enables Y approve",
            )
        };
        let hint = if scrolls {
            "Scroll or Page Down to read all"
        } else if self.armed {
            armed
        } else {
            unarmed
        };
        // A phone has no keys to name.
        let keys = !ctx.compact || scrolls;
        let mut hint_h = if keys {
            d.para(ix, y, iw, hint, m.label, p.muted)
        } else {
            0.
        };
        if keys && self.guarded && !scrolls {
            // Arming must not move the buttons under a press.
            let other = if self.armed { unarmed } else { armed };
            hint_h = hint_h.max(para_height(other, m.label, iw));
        }
        y += if keys { hint_h + s.s2 } else { 0. };
        let mut specs = vec![
            (DENY, "Deny", ButtonVariant::Secondary, "N"),
            (ALWAYS, "Always allow", ButtonVariant::Ghost, "A"),
            (APPROVE, "Approve", ButtonVariant::Primary, "Y"),
        ];
        if !self.always_allowed {
            specs.retain(|item| item.0 != ALWAYS);
        }
        let widths: Vec<f32> = specs
            .iter()
            .map(|(_, l, _, _)| (text_width(l, m.copy) + s.s3 * 2.).max(m.row))
            .collect();
        let gap = m.gap.max(s.s2);
        let total: f32 = widths.iter().sum::<f32>() + gap * (specs.len() - 1) as f32;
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
        y + m.row
    }

    /// The card at `width`; `height` pins the footer and scrolls the body to fit.
    fn compose(&self, o: Point, w: f32, height: Option<f32>, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let top = o.y + m.pad;
        let y = match height {
            None => {
                let y = self.body(&mut d, o, w, top, ctx) + s.s3;
                self.footer(&mut d, o, w, y, false, ctx)
            }
            Some(h) => {
                let body_h = self.body(&mut Doc::new(), o, w, top, ctx) - top;
                let footer_h = self.footer(&mut Doc::new(), o, w, 0., true, ctx);
                let view_h = (h - m.pad * 2. - footer_h - s.s3).max(0.);
                let view = Rect::new(o.x, top, w, view_h);
                let max = (body_h - view_h).max(0.);
                d.overflow = Some((view, max));
                d.cmds.push(Cmd::Clip(view));
                self.body(&mut d, o, w, top - self.scroll.min(max), ctx);
                d.cmds.push(Cmd::Unclip);
                self.footer(&mut d, o, w, view.bottom() + s.s3, true, ctx)
            }
        };
        d.height = y + m.pad - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        if self.pending() {
            d.rect(
                Rect::new(o.x, o.y, w, d.height),
                t.radii.lg,
                None,
                Some((t.focus_width, self.risk_ink(ctx))),
            );
        }
        d
    }

    fn scroll_by(&mut self, delta: f32) -> bool {
        let max = self.overflow.map_or(0., |(_, max)| max);
        let old = self.scroll;
        self.scroll = (old + delta).clamp(0., max);
        self.scroll != old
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
        self.compose(o, w, None, ctx)
    }
    fn build_bounded(&self, o: Point, w: f32, h: f32, ctx: &UiContext<'_>) -> Doc {
        let d = self.compose(o, w, None, ctx);
        if d.height <= h + 0.5 {
            d
        } else {
            self.compose(o, w, Some(h), ctx)
        }
    }
    fn laid_out(&mut self, doc: &Doc) {
        self.overflow = doc.overflow;
        self.scroll = self.scroll.min(doc.overflow.map_or(0., |(_, max)| max));
    }
    fn semantics(&self) -> Semantics {
        if self.pending() {
            Semantics::new(AccessRole::Alert)
                .named(format!("Approval required: {}", self.title))
                .described(match &self.tool {
                    Some(tool) => {
                        format!("{}. Tool: {tool}. {}", self.risk.label(), self.description)
                    }
                    None => format!("{}. {}", self.risk.label(), self.description),
                })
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
            ALWAYS if self.always_allowed => Decision::AlwaysAllow,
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
        if matches!(e, Event::PointerDown { pos, .. } if self.shell.bounds.contains_half_open(*pos))
        {
            // A press is the user choosing this card: nothing left to steal, keys may approve.
            self.autofocus = false;
            self.armed = true;
        }
        if self.autofocus && self.pending() {
            self.autofocus = false;
            // Land on the safest choice first.
            self.shell.nav.focus_on(DENY);
            return Some(EventResponse {
                request_focus: true,
                needs_repaint: true,
                ..EventResponse::IGNORED
            });
        }
        if let Event::Scroll { pos, delta_y, .. } = e {
            let inside = self.overflow.is_some_and(|(r, _)| r.contains(*pos));
            return (inside && self.scroll_by(*delta_y)).then_some(EventResponse::HANDLED_REPAINT);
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
        if matches!(key, Key::PageUp | Key::PageDown) {
            let page = self.overflow.map_or(0., |(r, _)| r.height);
            let step = if *key == Key::PageUp { -page } else { page };
            return self
                .scroll_by(step)
                .then_some(EventResponse::HANDLED_REPAINT);
        }
        if matches!(
            key,
            Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End
        ) {
            self.armed = true;
        }
        // Assistive focus alone must not allow a held Enter to choose a positive stop.
        if !self.armed
            && matches!(key, Key::Enter | Key::Character(' '))
            && self.shell.nav.focus_key(ctx, self.shell.id) != Some(DENY)
        {
            return Some(EventResponse::HANDLED_REPAINT);
        }
        let decision = match key {
            Key::Character('y' | 'Y' | 'a' | 'A') if !self.armed => return None,
            Key::Character('y' | 'Y') => Decision::Approve,
            Key::Character('n' | 'N') | Key::Escape => Decision::Deny,
            Key::Character('a' | 'A') if self.always_allowed => Decision::AlwaysAllow,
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
