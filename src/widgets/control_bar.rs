//! Session controls for an application that presents a remote desktop or agent preview.
use super::agent::common::{
    Chrome, Doc, Model, Shell, Stop, button_colors, metrics, model_widget, text_width,
};
use crate::{
    AccessRole, ActivityState, ButtonVariant, Event, EventResponse, IconName, Key, LivePoliteness,
    Point, Rect, Semantics, UiContext, input::CursorIcon,
};
use std::collections::VecDeque;

/// Who currently controls the session shown by a [ControlBar].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlState {
    /// The agent is running.
    #[default]
    Working,
    /// Execution is suspended.
    Paused,
    /// Input belongs to the user until they hand back control.
    UserControl,
    /// The session has finished. No actions are available.
    Ended,
}

/// An explicit user request from a [ControlBar].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlAction {
    /// Suspend agent execution.
    Pause,
    /// Continue a paused session.
    Resume,
    /// Transfer control to the user.
    TakeControl,
    /// Return control to the agent and continue.
    HandBack,
    /// End the session.
    Stop,
}

use ControlAction as Action;
use ControlState as State;

impl State {
    fn status(self) -> (&'static str, ActivityState) {
        match self {
            Self::Working => ("Agent working", ActivityState::Working),
            Self::Paused => ("Agent paused", ActivityState::Queued),
            Self::UserControl => ("You have control", ActivityState::NeedsInput),
            Self::Ended => ("Session ended", ActivityState::Idle),
        }
    }

    fn actions(self) -> &'static [Action] {
        use Action::*;
        match self {
            Self::Working => &[Pause, TakeControl, Stop],
            Self::Paused => &[Resume, TakeControl, Stop],
            Self::UserControl => &[HandBack, Stop],
            Self::Ended => &[],
        }
    }
}

impl Action {
    fn label(self) -> &'static str {
        match self {
            Self::Pause => "Pause",
            Self::Resume => "Resume",
            Self::TakeControl => "Take control",
            Self::HandBack => "Hand back",
            Self::Stop => "Stop",
        }
    }

    fn variant(self) -> ButtonVariant {
        match self {
            Self::Stop => ButtonVariant::Danger,
            Self::TakeControl | Self::HandBack => ButtonVariant::Secondary,
            Self::Pause | Self::Resume => ButtonVariant::Ghost,
        }
    }
}

/// An interactive computer-use toolbar. Navigation, activation and status
/// updates work locally. The host owns the session and all actual input routing.
///
/// Drain [Self::take_action] after each input event. The displayed state updates
/// optimistically. Use [Self::set_state] for external changes or rejected requests.
/// Tab and the arrow keys navigate commands. Enter or Space activates one.
#[derive(Debug)]
pub struct ControlBar {
    shell: Shell,
    state: State,
    pending: VecDeque<Action>,
}

impl Default for ControlBar {
    fn default() -> Self {
        Self::new()
    }
}

impl ControlBar {
    /// Creates a bar showing a working agent.
    #[must_use]
    pub fn new() -> Self {
        Self {
            shell: Shell::new(),
            state: State::Working,
            pending: VecDeque::new(),
        }
    }

    /// Returns the state currently displayed by the bar.
    #[must_use]
    pub fn state(&self) -> State {
        self.state
    }

    /// Updates the display without generating a user request. Cancels a held
    /// press when the state changes so it cannot trigger a replacement action.
    pub fn set_state(&mut self, state: State) {
        if self.state != state {
            self.state = state;
            self.shell.nav.pressed = None;
            self.shell.nav.hover = None;
            self.shell.nav.focus = None;
        }
    }

    /// Consumes the oldest user request, if any.
    pub fn take_action(&mut self) -> Option<Action> {
        self.pending.pop_front()
    }

    fn command(&self, doc: &mut Doc, a: Action, rect: Rect, icon_only: bool, ctx: &UiContext<'_>) {
        let m = metrics(ctx);
        let t = ctx.theme;
        let key = a as u64;
        let mut stop = Stop::new(key, rect, a.label())
            .arrow()
            .chrome(Chrome::Button(a.variant()));
        stop.text.clear();
        doc.stop(stop);
        let hot = self.shell.nav.hover == Some(key);
        let down = hot && self.shell.nav.pressed == Some(key);
        let (ink, _, _) = button_colors(a.variant(), hot, down, false, t);
        let gap = t.spacing.s1_5;
        let width = text_width(a.label(), m.copy).ceil();
        let with_icon = icon_only || rect.width >= width + gap + m.icon + 2. * t.spacing.s2;
        let lead = if with_icon && !icon_only {
            m.icon + gap
        } else {
            0.
        };
        if with_icon {
            let x = rect.center().x - if icon_only { m.icon } else { width + lead } * 0.5;
            let r = Rect::new(x, rect.center().y - m.icon * 0.5, m.icon, m.icon);
            match a {
                Action::Pause => {
                    for offset in [-1., 1.] {
                        let x = r.center().x + offset * m.icon / 5. - t.focus_width * 0.5;
                        doc.rect(
                            Rect::new(
                                x,
                                r.y + t.spacing.s0_5,
                                t.focus_width,
                                r.height - t.spacing.s1,
                            ),
                            t.radii.pill,
                            Some(ink),
                            None,
                        );
                    }
                }
                Action::Resume => doc.icon(r, IconName::Play, ink),
                Action::TakeControl => doc.icon(r, IconName::Laptop, ink),
                Action::HandBack => doc.icon(r, IconName::Sparkles, ink),
                Action::Stop => doc.icon(r, IconName::Stop, ink),
            }
        }
        if !icon_only {
            doc.text_center(
                Rect::new(rect.x + lead, rect.y, rect.width - lead, rect.height),
                a.label(),
                m.copy,
                ink,
            );
        }
    }
}

impl Model for ControlBar {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }

    fn build(&self, o: Point, width: f32, ctx: &UiContext<'_>) -> Doc {
        let mut doc = Doc::new();
        let t = ctx.theme;
        let s = t.spacing;
        let m = metrics(ctx);
        let pad = s.s2;
        let gap = s.touch_gap;
        let inner = (width - 2. * pad).max(0.);
        let (status, glyph) = self.state.status();
        let actions = self.state.actions();
        let gaps = gap * actions.len().saturating_sub(1) as f32;
        // Reserve the widest live row across transitions. In particular, Stop
        // must stay put when a takeover removes Pause or a hand-back restores it.
        let widths = |a: Action| {
            let label = match a {
                Action::Pause => Action::Resume.label(),
                Action::HandBack => Action::TakeControl.label(),
                _ => a.label(),
            };
            text_width(label, m.copy).ceil() + 2. * s.s2 + m.icon + s.s1_5
        };
        let commands =
            widths(Action::Resume) + widths(Action::TakeControl) + widths(Action::Stop) + 2. * gap;
        let full = actions.iter().copied().map(widths).sum::<f32>() + gaps;
        let status_w = s.s2 + m.icon + gap + text_width("You have control", m.copy).ceil();
        let wrapped = !actions.is_empty() && inner < status_w + gap + commands;
        let title_h = if wrapped { t.control_heights.xs } else { m.row };
        let next = if wrapped { title_h + gap } else { 0. };
        doc.height = 2. * pad + next + m.row;
        doc.card_behind(Rect::new(o.x, o.y, width, doc.height), t);
        let x = o.x + pad + s.s2;
        let y = o.y + pad;
        doc.status(Point::new(x + m.icon * 0.5, y + title_h * 0.5), glyph);
        let left = x + m.icon + gap;
        let right = o.x + width - pad;
        let title_end = if wrapped || actions.is_empty() {
            right
        } else {
            right - full - gap
        };
        doc.text(
            Rect::new(left, y, (title_end - left).max(0.), title_h),
            status,
            m.copy,
            t.palette.text,
        );
        let compact = inner < commands;
        let mut x = if compact { o.x + pad } else { right - full };
        for &a in actions {
            let transfer = matches!(a, Action::TakeControl | Action::HandBack);
            // Preserve the explicit transfer label even on the narrowest phones.
            let w = if !compact {
                widths(a)
            } else if transfer {
                inner - gaps - m.row * (actions.len() - 1) as f32
            } else {
                m.row
            };
            self.command(
                &mut doc,
                a,
                Rect::new(x, y + next, w, m.row),
                compact && !transfer,
                ctx,
            );
            x += w + gap;
        }
        doc
    }

    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Toolbar)
            .named("Session controls")
            .with_text_value(self.state.status().0)
            .live(LivePoliteness::Polite)
    }
    fn node_name(&self) -> &'static str {
        "Session controls"
    }

    fn activate(&mut self, key: u64, ctx: &UiContext<'_>) -> EventResponse {
        let Some(&a) = self.state.actions().iter().find(|&&a| a as u64 == key) else {
            return EventResponse::IGNORED;
        };
        self.pending.push_back(a);
        self.set_state(match a {
            Action::Pause => State::Paused,
            Action::Resume | Action::HandBack => State::Working,
            Action::TakeControl => State::UserControl,
            Action::Stop => State::Ended,
        });
        let b = self.shell.bounds;
        let doc = self.build(Point::new(b.x, b.y), b.width, ctx);
        self.shell.nav.sync(&doc, b, ctx.is_focused(self.shell.id));
        if a == Action::HandBack {
            self.shell.nav.focus_on(Action::TakeControl as u64);
        }
        EventResponse::HANDLED_REPAINT
    }

    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if self.state == State::Ended {
            return Some(EventResponse::IGNORED);
        }
        let own = self.shell.id;
        let nav = &mut self.shell.nav;
        match *e {
            Event::KeyDown {
                key: Key::Escape, ..
            } if nav.pressed.take().is_some() => Some(EventResponse::HANDLED_REPAINT),
            Event::KeyDown {
                key: key @ (Key::ArrowLeft | Key::ArrowRight),
                modifiers,
                keypad,
            } => {
                let key = if key == Key::ArrowLeft {
                    Key::ArrowUp
                } else {
                    Key::ArrowDown
                };
                let mapped = Event::KeyDown {
                    key,
                    modifiers,
                    keypad,
                };
                Some(nav.handle(&mapped, ctx, own).0)
            }
            Event::PointerMove(_) => {
                let mut response = nav.handle(e, ctx, own).0;
                if nav.hover.is_some() {
                    response.cursor = Some(CursorIcon::Pointer);
                }
                Some(response)
            }
            _ => None,
        }
    }
}
model_widget!(ControlBar);
