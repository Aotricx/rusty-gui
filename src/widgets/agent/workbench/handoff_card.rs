//! Let a person pick up interrupted work and give it back.
use super::super::common::{Chrome, Doc, Model, Shell, Stop, model_widget};
use super::{MAX_TEXT, announce, bounded, named, report::Report};
use crate::{
    AccessRole, ActivityState, AgentAvatar, AvatarSize, ButtonVariant, EventResponse, Point, Rect,
    Semantics, UiContext, Widget, font,
};

/// Intent only. The host decides whether the transfer can happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffRequest {
    /// Move responsibility to the person.
    TakeOver,
    /// Return responsibility to the agent.
    HandBack,
}

/// A reversible transfer of responsibility, with progress and the unresolved question.
/// Supply public display text. Never use a transfer as authorization for a tool.
#[derive(Debug)]
pub struct HandoffCard {
    shell: Shell,
    agent: String,
    task: String,
    progress: String,
    next: String,
    mine: bool,
    pending: bool,
    request: Option<HandoffRequest>,
    error: String,
}
impl HandoffCard {
    /// A task paused with the agent.
    #[must_use]
    pub fn new(agent: impl AsRef<str>, task: impl AsRef<str>) -> Self {
        Self {
            shell: Shell::new(),
            agent: named(agent.as_ref(), "Agent"),
            task: named(task.as_ref(), "Untitled task"),
            progress: String::new(),
            next: String::new(),
            mine: false,
            pending: false,
            request: None,
            error: String::new(),
        }
    }
    /// Already completed work.
    #[must_use]
    pub fn with_progress(mut self, text: impl AsRef<str>) -> Self {
        self.progress = bounded(text.as_ref(), MAX_TEXT);
        self
    }
    /// What the person needs to do next.
    #[must_use]
    pub fn with_next(mut self, text: impl AsRef<str>) -> Self {
        self.next = bounded(text.as_ref(), MAX_TEXT);
        self
    }
    /// Whether the host confirmed that the person has the task.
    #[must_use]
    pub fn is_mine(&self) -> bool {
        self.mine
    }
    /// Consume a request once. The control waits for [Self::resolve].
    pub fn take_request(&mut self) -> Option<HandoffRequest> {
        self.request.take()
    }
    /// Finish the outstanding request. A failure leaves the original owner in place.
    pub fn resolve(&mut self, result: Result<(), &str>) {
        if !self.pending {
            return;
        }
        self.pending = false;
        self.request = None;
        match result {
            Ok(()) => self.mine = !self.mine,
            Err(reason) => self.error = named(reason, "Transfer failed"),
        }
        self.shell.nav.focus_on(self.key());
    }
    fn key(&self) -> u64 {
        if self.mine { 2 } else { 1 }
    }
}
impl Model for HandoffCard {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "HandoffCard"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group).named(format!("Handoff from {}", self.agent))
    }
    fn activate(&mut self, key: u64, _: &UiContext<'_>) -> EventResponse {
        if self.pending || key != self.key() {
            return EventResponse::IGNORED;
        }
        self.error.clear();
        self.pending = true;
        self.request = Some(if self.mine {
            HandoffRequest::HandBack
        } else {
            HandoffRequest::TakeOver
        });
        EventResponse::HANDLED_REPAINT
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let status = match (self.mine, self.pending) {
            (true, true) => "Handing back…",
            (false, true) => "Taking over…",
            (true, false) => "In your hands",
            (false, false) => "Waiting for you",
        };
        let mut r = Report::new(o, w, ctx, status, &self.task);
        announce(
            &mut r.doc,
            7,
            Rect::new(
                r.x,
                o.y + r.m.pad,
                r.w,
                font::line_height(t.type_scale.heading),
            ),
            status,
        );
        let mut avatar = AgentAvatar::new(&self.agent)
            .with_size(AvatarSize::Sm)
            .with_status(if self.mine {
                ActivityState::Idle
            } else {
                ActivityState::NeedsInput
            });
        let size = avatar
            .measure(crate::Constraints::loose(crate::Size::new(r.w, r.w)), ctx)
            .width;
        let x = r.x + size + s.s3;
        let width = (r.w - size - s.s3).max(1.);
        let start = r.y;
        avatar.layout(Rect::new(r.x, start, size, size), ctx);
        r.doc.draw(move |c, ctx| avatar.paint(c, ctx));
        let from = format!("From {}", self.agent);
        let height = super::super::common::para_height(&from, r.m.copy, width);
        let top = start + ((size - height) * 0.5).max(0.);
        r.doc.para(x, top, width, &from, r.m.copy, p.text);
        r.doc.stop(
            Stop::new(3, Rect::new(x, top, width, height), from).passive(AccessRole::StaticText),
        );
        let mut y = start + size.max(height) + s.s3;
        for (key, label, text) in [
            (4, "Already done", &self.progress),
            (5, "Next step", &self.next),
        ] {
            if text.is_empty() {
                continue;
            }
            let top = y;
            let lh = font::line_height(r.m.label);
            r.doc
                .strong(Rect::new(x, y, width, lh), label, r.m.label, p.muted);
            y += lh + s.s1;
            y += r.doc.para(x, y, width, text, r.m.copy, p.text);
            r.doc.stop(
                Stop::new(
                    key,
                    Rect::new(x, top, width, y - top),
                    format!("{label}. {text}"),
                )
                .passive(AccessRole::StaticText),
            );
            y += s.s3;
        }
        r.y = y;
        let name = if self.mine { "Hand back" } else { "Take over" };
        let look = if self.mine {
            ButtonVariant::Secondary
        } else {
            ButtonVariant::Primary
        };
        let bw = super::button_width(name, &r.m, ctx);
        let stacked = ctx.compact || r.w < bw + s.s8 * 9.;
        let mut failure = String::new();
        if !self.error.is_empty() {
            let title = if self.mine {
                "Couldn’t hand back"
            } else {
                "Couldn’t take over"
            };
            failure = format!("{title}. {}", self.error);
            let width = if stacked { r.w } else { r.w - bw - s.s4 };
            let top = r.y;
            let lh = font::line_height(r.m.label);
            r.doc
                .strong(Rect::new(r.x, top, width, lh), title, r.m.label, p.danger);
            let h = r
                .doc
                .para(r.x, top + lh + s.s1, width, &self.error, r.m.copy, p.text);
            let rect = Rect::new(r.x, top, width, lh + s.s1 + h);
            announce(&mut r.doc, 6, rect, &failure);
            r.y = if stacked {
                rect.bottom() + s.s3
            } else {
                (rect.bottom() - r.m.row).max(top)
            };
        }
        let mut button = r.space(r.m.row);
        if !stacked {
            button.width = bw;
            button.x = r.x + r.w - bw;
        }
        let mut action = Stop::new(self.key(), button, name)
            .chrome(Chrome::Button(look))
            .disabled(self.pending);
        if !failure.is_empty() {
            action = action.described(failure);
        }
        r.doc.stop(action);
        r.finish()
    }
}
model_widget!(HandoffCard);
