//! Voice chat panel: presence orb, level meter, captions and call controls.
use super::{
    kit::{StopLook, command, focus_ring, panel, row_focus},
    orb::{Orb, OrbSize, OrbState},
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    Theme, UiContext, Widget, WidgetId, WidgetRole, font,
    widgets::{IconName, data_viz::arc, label},
};

/// How the microphone button starts and stops capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TalkMode {
    /// Press once to start and again to stop.
    #[default]
    Toggle,
    /// Capture only while the button, Space or Enter is held.
    PushToTalk,
}
impl TalkMode {
    /// Label shown on the mode control.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Toggle => "Toggle",
            Self::PushToTalk => "Push to talk",
        }
    }
    fn other(self) -> Self {
        match self {
            Self::Toggle => Self::PushToTalk,
            Self::PushToTalk => Self::Toggle,
        }
    }
}

/// Something the host application should react to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceEvent {
    /// The user started transmitting.
    TalkStart,
    /// The user stopped transmitting.
    TalkEnd,
    /// Mute changed; `true` means muted.
    Muted(bool),
    /// The talk mode changed.
    ModeChanged(TalkMode),
    /// The user ended the call.
    EndCall,
}

/// One caption line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceCaption {
    /// Who is speaking.
    pub speaker: String,
    /// Transcribed text.
    pub text: String,
    /// Still being transcribed and likely to change.
    pub interim: bool,
}

const MAX_CAPTIONS: usize = 3;
const METER_SEGMENTS: usize = 16;
const MIC: usize = 0;
const MUTE: usize = 1;
const MODE: usize = 2;
const END: usize = 3;

/// A voice chat panel. Every control is reachable with the arrow keys once focused.
#[derive(Debug)]
pub struct VoiceSession {
    id: WidgetId,
    bounds: Rect,
    orb: Orb,
    agent: OrbState,
    mode: TalkMode,
    talking: bool,
    muted: bool,
    ended: bool,
    level: f32,
    captions: Vec<VoiceCaption>,
    elapsed: String,
    stops: [Rect; 4],
    meter: Rect,
    cursor: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
    key_held: bool,
    events: Vec<VoiceEvent>,
}
impl Default for VoiceSession {
    fn default() -> Self {
        Self::new()
    }
}
impl VoiceSession {
    /// A connected, idle session in toggle mode.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            orb: Orb::new().with_size(OrbSize::Md).with_caption(true),
            agent: OrbState::Idle,
            mode: TalkMode::Toggle,
            talking: false,
            muted: false,
            ended: false,
            level: 0.,
            captions: Vec::new(),
            elapsed: "00:00".into(),
            stops: [Rect::ZERO; 4],
            meter: Rect::ZERO,
            cursor: MIC,
            hover: None,
            pressed: None,
            key_held: false,
            events: Vec::new(),
        }
    }
    /// Chooses the initial talk mode.
    #[must_use]
    pub fn with_mode(mut self, mode: TalkMode) -> Self {
        self.mode = mode;
        self
    }
    /// Starts the session with the microphone muted (no event is emitted).
    #[must_use]
    pub fn with_muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }
    /// Sets the formatted call clock.
    pub fn set_elapsed(&mut self, text: impl Into<String>) {
        self.elapsed = text.into();
    }
    /// Sets what the agent is doing while the user is not talking.
    pub fn set_agent_state(&mut self, state: OrbState) {
        self.agent = state;
    }
    /// Feeds the current audio level (`0.0..=1.0`) of whichever side is active.
    pub fn set_level(&mut self, level: f32) {
        self.level = if level.is_nan() {
            0.
        } else {
            level.clamp(0., 1.)
        };
    }
    /// Appends a final caption, keeping the most recent three lines.
    pub fn push_caption(&mut self, speaker: impl Into<String>, text: impl Into<String>) {
        self.captions.retain(|c| !c.interim);
        self.captions.push(VoiceCaption {
            speaker: speaker.into(),
            text: text.into(),
            interim: false,
        });
        self.trim();
    }
    /// Replaces the trailing caption with an in-progress transcription.
    pub fn set_interim(&mut self, speaker: impl Into<String>, text: impl Into<String>) {
        self.captions.retain(|c| !c.interim);
        self.captions.push(VoiceCaption {
            speaker: speaker.into(),
            text: text.into(),
            interim: true,
        });
        self.trim();
    }
    fn trim(&mut self) {
        let extra = self.captions.len().saturating_sub(MAX_CAPTIONS);
        self.captions.drain(..extra);
    }
    /// Visible captions, oldest first.
    #[must_use]
    pub fn captions(&self) -> &[VoiceCaption] {
        &self.captions
    }
    /// Current talk mode.
    #[must_use]
    pub fn mode(&self) -> TalkMode {
        self.mode
    }
    /// Whether the user is transmitting.
    #[must_use]
    pub fn is_talking(&self) -> bool {
        self.talking
    }
    /// Whether the microphone is muted.
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.muted
    }
    /// Whether the call has ended.
    #[must_use]
    pub fn is_ended(&self) -> bool {
        self.ended
    }
    /// State shown by the orb: listening while the user talks, muted while the agent waits for a
    /// closed microphone, otherwise the agent's state.
    #[must_use]
    pub fn orb_state(&self) -> OrbState {
        if self.ended {
            OrbState::Idle
        } else if self.talking {
            OrbState::Listening
        } else if self.muted && matches!(self.agent, OrbState::Idle | OrbState::Listening) {
            OrbState::Muted
        } else {
            self.agent
        }
    }
    /// Number of lit meter segments for the current level.
    #[must_use]
    pub fn lit_segments(&self) -> usize {
        (self.level * METER_SEGMENTS as f32).round() as usize
    }
    /// Index of the focused control: 0 mic, 1 mute, 2 mode, 3 end call.
    #[must_use]
    pub fn focused_control(&self) -> usize {
        self.cursor
    }
    /// Hit rectangle of a control after layout (see [`Self::focused_control`] for indices).
    #[must_use]
    pub fn control_bounds(&self, index: usize) -> Rect {
        self.stops.get(index).copied().unwrap_or(Rect::ZERO)
    }
    /// Drains events for the host.
    pub fn take_events(&mut self) -> Vec<VoiceEvent> {
        std::mem::take(&mut self.events)
    }
    fn enabled(&self, stop: usize) -> bool {
        match stop {
            MIC => !self.ended && !self.muted,
            _ => !self.ended,
        }
    }
    fn begin_talk(&mut self) {
        if self.enabled(MIC) && !self.talking {
            self.talking = true;
            self.events.push(VoiceEvent::TalkStart);
        }
    }
    fn end_talk(&mut self) {
        if self.talking {
            self.talking = false;
            self.events.push(VoiceEvent::TalkEnd);
        }
    }
    fn set_muted(&mut self, muted: bool) {
        if self.muted != muted {
            self.muted = muted;
            if muted {
                self.end_talk();
            }
            self.events.push(VoiceEvent::Muted(muted));
        }
    }
    /// Press semantics of a stop used by pointer release, Enter/Space in toggle mode, and AT.
    fn activate(&mut self, stop: usize) {
        if !self.enabled(stop) {
            return;
        }
        match stop {
            MIC => {
                if self.talking {
                    self.end_talk();
                } else {
                    self.begin_talk();
                }
            }
            MUTE => self.set_muted(!self.muted),
            MODE => {
                self.end_talk();
                self.mode = self.mode.other();
                self.events.push(VoiceEvent::ModeChanged(self.mode));
            }
            _ => {
                self.end_talk();
                self.ended = true;
                self.events.push(VoiceEvent::EndCall);
            }
        }
    }
    fn stop_name(&self, stop: usize) -> String {
        match stop {
            MIC => match (self.mode, self.talking) {
                (TalkMode::Toggle, false) => "Start talking".into(),
                (TalkMode::Toggle, true) => "Stop talking".into(),
                (TalkMode::PushToTalk, false) => "Hold to talk".into(),
                (TalkMode::PushToTalk, true) => "Release to send".into(),
            },
            MUTE => if self.muted { "Unmute" } else { "Mute" }.into(),
            MODE => format!("Mode: {}", self.mode.label()),
            _ => "End call".into(),
        }
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.stops.iter().position(|r| r.contains_half_open(p))
    }
    fn look(&self, stop: usize, ctx: &UiContext<'_>) -> StopLook {
        StopLook {
            hover: self.hover == Some(stop) && self.enabled(stop),
            pressed: self.pressed == Some(stop),
            focus: self.cursor == stop && ctx.is_focus_visible(self.id),
            active: match stop {
                MIC => self.talking,
                MUTE => self.muted,
                _ => false,
            },
        }
    }
    fn button_h(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height() + ctx.theme.spacing.s2
    }
    fn caption_line(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s6
    }
    // Reserve the widest state of each label so a mode change or a held
    // microphone never moves a target under the pointer.
    fn controls(width: f32, ctx: &UiContext<'_>) -> ([Rect; 4], f32) {
        let t = ctx.theme;
        let s = t.spacing;
        let gap = if ctx.compact { s.touch_gap } else { s.s2 };
        let bh = Self::button_h(ctx);
        let mute = Self::text_w("Unmute", t).max(Self::text_w("Mute", t)) + s.s6;
        let mode = Self::text_w("Mode: Push to talk", t) + s.s6;
        let end = Self::text_w("End call", t) + s.s4 + s.s2 + s.s6;
        let mic = Self::text_w("Release to send", t) + s.s5 + s.s2 + s.s6;
        let rest = mute + mode + end + gap * 3.;
        if width < rest + mic {
            let cell = ((width - gap) * 0.5).max(0.);
            return (
                std::array::from_fn(|i| {
                    Rect::new(
                        (i % 2) as f32 * (cell + gap),
                        (i / 2) as f32 * (bh + gap),
                        cell,
                        bh,
                    )
                }),
                bh * 2. + gap,
            );
        }
        let mic = (width - rest).min(s.s8 * 6.);
        let mut x = (width - rest - mic) * 0.5;
        let stops = [mic, mute, mode, end].map(|w| {
            let rect = Rect::new(x, 0., w, bh);
            x += w + gap;
            rect
        });
        (stops, bh)
    }
    fn height(width: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let orb = Orb::new().with_size(OrbSize::Md);
        let orb_h = orb
            .measure(Constraints::loose(Size::new(1000., 1000.)), ctx)
            .height;
        s.s4 + s.s6
            + s.s3
            + orb_h
            + s.s3
            + s.s2
            + s.s3
            + Self::caption_line(ctx) * MAX_CAPTIONS as f32
            + s.s3
            + Self::controls(width - 2. * s.s4, ctx).1
            + s.s4
    }
    fn text_w(text: &str, t: &Theme) -> f32 {
        font::measure_text(text, t.type_scale.label, FontWeight::Medium).width
    }
    fn mic_glyph(c: &mut Canvas<'_>, r: Rect, ink: crate::Color, t: &Theme) {
        let g = r.width.min(r.height);
        let w = t.focus_width;
        let cx = r.center().x;
        let cap = Rect::new(cx - g * 0.17, r.y + g * 0.05, g * 0.34, g * 0.5);
        c.stroke_rounded_rect(cap, CornerRadii::all(g * 0.17), w, ink);
        let u = Rect::new(cx - g * 0.32, r.y + g * 0.1, g * 0.64, g * 0.64);
        arc(c, u, w, 0.25, 0.5, ink);
        let base = u.bottom() - w * 0.5;
        c.draw_line(
            Point::new(cx, base),
            Point::new(cx, r.bottom() - g * 0.08),
            w,
            ink,
        );
        c.draw_line(
            Point::new(cx - g * 0.16, r.bottom() - g * 0.08),
            Point::new(cx + g * 0.16, r.bottom() - g * 0.08),
            w,
            ink,
        );
    }
    fn draw_mic(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.stops[MIC];
        let look = self.look(MIC, ctx);
        let enabled = self.enabled(MIC);
        let corners = CornerRadii::all(t.radii.md);
        // The microphone is this panel's single primary action, so it alone uses the accent.
        let fill = if self.talking {
            p.accent
        } else if look.pressed && look.hover {
            p.press
        } else if look.hover {
            p.hover
        } else {
            p.surface_control
        };
        c.fill_rounded_rect(r, corners, fill);
        let (w, color) = if look.focus {
            (t.focus_width, p.focus)
        } else if enabled {
            (
                t.focus_width,
                if self.talking {
                    p.accent_ink
                } else {
                    p.border_strong
                },
            )
        } else {
            (t.border_width(), p.border)
        };
        if look.focus {
            c.mark_focus(r);
        }
        c.stroke_rounded_rect(r, corners, w, color);
        let ink = if !enabled {
            p.muted
        } else if self.talking {
            p.accent_text
        } else {
            p.text
        };
        let glyph = t.spacing.s5;
        let text = self.stop_name(MIC);
        let tw = Self::text_w(&text, t);
        let total = glyph + t.spacing.s2 + tw;
        let x = r.center().x - total * 0.5;
        Self::mic_glyph(
            c,
            Rect::new(x, r.center().y - glyph * 0.5, glyph, glyph),
            ink,
            t,
        );
        label(
            c,
            Rect::new(x + glyph + t.spacing.s2, r.y, tw + 1., r.height),
            &text,
            t.type_scale.label,
            ink,
            false,
        );
        if !enabled && self.cursor == MIC && ctx.is_focus_visible(self.id) {
            row_focus(c, r, corners, t);
        }
    }
}
impl Widget for VoiceSession {
    fn wants_tick(&self) -> bool {
        self.orb.wants_tick()
    }
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = (ctx.theme.spacing.s8 * 14.).clamp(c.min_width, c.max_width);
        c.constrain(Size::new(width, Self::height(width, ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let inner = r.inset(Insets::all(s.s4));
        let (stops, height) = Self::controls(inner.width, ctx);
        self.stops = stops.map(|r| {
            Rect::new(
                inner.x + r.x,
                inner.bottom() - height + r.y,
                r.width,
                r.height,
            )
        });
        let orb_size = self.orb.measure(Constraints::loose(inner.size()), ctx);
        let orb_rect = Rect::new(
            inner.center().x - orb_size.width * 0.5,
            inner.y + s.s6 + s.s3,
            orb_size.width,
            orb_size.height,
        );
        self.orb.set_state(self.orb_state());
        self.orb.set_level(self.level);
        let orb_node = self.orb.layout(orb_rect, ctx);
        let meter_w = (inner.width * 0.5).min(s.s8 * 8.);
        self.meter = Rect::new(
            inner.center().x - meter_w * 0.5,
            orb_rect.bottom() + s.s3,
            meter_w,
            s.s2,
        );
        let caps = Rect::new(
            inner.x,
            self.meter.bottom() + s.s3,
            inner.width,
            Self::caption_line(ctx) * MAX_CAPTIONS as f32,
        );
        let mut node = LayoutNode::new(self.id, "VoiceSession", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::Toolbar)
                    .named("Voice session")
                    .described(format!("{}, {}", self.orb_state().label(), self.elapsed)),
            )
            .with_contrast(p.text, p.surface, false);
        node.children.push(orb_node);
        node.children.push(
            LayoutNode::new(
                self.id.derived(100),
                "Input level",
                WidgetRole::Surface,
                self.meter,
            )
            .with_semantics(
                Semantics::new(AccessRole::ProgressBar)
                    .named("Input level")
                    .with_range(f64::from((self.level * 100.).round()), 0., 100., 0.),
            ),
        );
        let text = self
            .captions
            .iter()
            .map(|c| format!("{}: {}", c.speaker, c.text))
            .collect::<Vec<_>>()
            .join(" ");
        if !self.captions.is_empty() {
            node.children.push(
                LayoutNode::new(
                    self.id.derived(101),
                    format!("Captions: {text}"),
                    WidgetRole::Text,
                    caps,
                )
                .with_contrast(p.text, p.surface, false),
            );
        }
        for i in 0..4 {
            let name = self.stop_name(i);
            let look = StopLook {
                hover: self.hover == Some(i),
                pressed: self.pressed == Some(i),
                ..StopLook::default()
            };
            let mut sem = Semantics::new(AccessRole::Button)
                .named(name.clone())
                .disabled(!self.enabled(i))
                .with_actions(&[AccessActionKind::Press, AccessActionKind::Focus]);
            if i == MIC {
                sem = sem.pressed(self.talking);
            }
            if i == MUTE {
                sem = sem.pressed(self.muted);
            }
            let mut n = LayoutNode::new(
                self.id.derived(i as u32),
                name,
                WidgetRole::Control,
                self.stops[i],
            )
            .with_semantics(sem)
            .with_interactive(self.enabled(i));
            if self.enabled(i) {
                let bg = if i == MIC && self.talking {
                    p.accent
                } else {
                    look.fill(t)
                };
                let fg = if i == MIC && self.talking {
                    p.accent_text
                } else {
                    p.text
                };
                n = n.with_contrast(fg, bg, false);
            }
            node.children.push(n);
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        focus_ring(c, self.bounds, t.radii.lg, ctx, self.id);
        panel(c, self.bounds, t);
        let inner = self.bounds.inset(Insets::all(s.s4));
        let title = Rect::new(inner.x, inner.y, inner.width, s.s6);
        let clock_w = Self::text_w(&self.elapsed, t);
        label(
            c,
            Rect::new(title.right() - clock_w, title.y, clock_w + 1., title.height),
            &self.elapsed,
            t.type_scale.label,
            p.muted,
            false,
        );
        let heading = if self.ended {
            "Call ended"
        } else {
            "Voice session"
        };
        label(
            c,
            Rect::new(
                title.x,
                title.y,
                (title.width - clock_w - s.s3).max(0.),
                title.height,
            ),
            heading,
            t.type_scale.copy_lg,
            p.text,
            false,
        );
        // Orb and children paint via their own widgets.
        self.orb.paint(c, ctx);
        // Segmented level meter: lit count carries the value, color only reinforces it.
        let seg_gap = s.s0_5;
        let seg_w =
            (self.meter.width - seg_gap * (METER_SEGMENTS as f32 - 1.)) / METER_SEGMENTS as f32;
        let lit = if self.muted || self.ended {
            0
        } else {
            self.lit_segments()
        };
        for i in 0..METER_SEGMENTS {
            let x = self.meter.x + i as f32 * (seg_w + seg_gap);
            let on = i < lit;
            c.fill_rounded_rect(
                Rect::new(x, self.meter.y, seg_w, self.meter.height),
                CornerRadii::all(t.radii.xs.min(seg_w * 0.5)),
                if on { p.accent_ink } else { p.border_subtle },
            );
        }
        let line = Self::caption_line(ctx);
        let caps_y = self.meter.bottom() + s.s3;
        let caps_h = line * MAX_CAPTIONS as f32;
        let first = MAX_CAPTIONS - self.captions.len().min(MAX_CAPTIONS);
        for (i, cap) in self.captions.iter().enumerate() {
            let y = caps_y + (first + i) as f32 * line;
            let speaker = format!("{}:", cap.speaker);
            let sw = Self::text_w(&speaker, t);
            label(
                c,
                Rect::new(inner.x, y, sw + 1., line),
                &speaker,
                t.type_scale.label,
                p.muted,
                false,
            );
            let text = if cap.interim {
                format!("{}…", cap.text)
            } else {
                cap.text.clone()
            };
            label(
                c,
                Rect::new(
                    inner.x + sw + s.s2,
                    y,
                    (inner.width - sw - s.s2).max(0.),
                    line,
                ),
                &text,
                t.type_scale.copy,
                if cap.interim { p.muted } else { p.text },
                false,
            );
        }
        if self.captions.is_empty() {
            label(
                c,
                Rect::new(inner.x, caps_y, inner.width, caps_h),
                "Captions appear here",
                t.type_scale.copy,
                p.muted,
                true,
            );
        }
        self.draw_mic(c, ctx);
        for (stop, icon) in [(MUTE, None), (MODE, None), (END, Some(IconName::Close))] {
            let enabled = self.enabled(stop);
            let look = self.look(stop, ctx);
            if enabled {
                command(c, self.stops[stop], icon, &self.stop_name(stop), look, ctx);
                if stop == END && !look.focus {
                    c.stroke_rounded_rect(
                        self.stops[stop],
                        CornerRadii::all(t.radii.md),
                        t.focus_width,
                        p.danger,
                    );
                }
            } else {
                let r = self.stops[stop];
                c.fill_rounded_rect(r, CornerRadii::all(t.radii.md), p.surface_sunken);
                label(
                    c,
                    r,
                    &self.stop_name(stop),
                    t.type_scale.label,
                    p.muted,
                    true,
                );
                if self.cursor == stop && ctx.is_focus_visible(self.id) {
                    row_focus(c, r, CornerRadii::all(t.radii.md), t);
                }
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let own = self.own_event(e, ctx);
        self.orb.set_state(self.orb_state());
        self.orb.set_level(self.level);
        own.merge(self.orb.handle_event(e, ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let r = self.own_action(target, action, ctx);
        self.orb.set_state(self.orb_state());
        r
    }
}
impl VoiceSession {
    fn own_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = EventResponse::IGNORED;
        let old = self.hover;
        match e {
            Event::PointerMove(pos) => self.hover = self.hit(*pos),
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos);
                self.pressed = self.hover.filter(|s| self.enabled(*s));
                return match self.hover {
                    Some(i) => {
                        self.cursor = i;
                        if i == MIC && self.mode == TalkMode::PushToTalk {
                            self.begin_talk();
                        }
                        response.merge(EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        })
                    }
                    None => response.merge(EventResponse {
                        release_focus: ctx.is_focused(self.id),
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    }),
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hover = self.hit(*pos);
                if let Some(i) = self.pressed.take() {
                    if i == MIC && self.mode == TalkMode::PushToTalk {
                        self.end_talk();
                    } else if self.hover == Some(i) {
                        self.activate(i);
                    }
                    return response.merge(EventResponse::HANDLED_REPAINT);
                }
            }
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
                self.key_held = false;
                if self.mode == TalkMode::PushToTalk {
                    self.end_talk();
                }
                return response.merge(EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                });
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                // The cursor stays put while a key holds it down.
                if self.key_held
                    && matches!(key, Key::ArrowRight | Key::ArrowLeft | Key::Home | Key::End)
                {
                    return response.merge(EventResponse::HANDLED_REPAINT);
                }
                match key {
                    Key::ArrowRight => self.cursor = (self.cursor + 1).min(END),
                    Key::ArrowLeft => self.cursor = self.cursor.saturating_sub(1),
                    Key::Home => self.cursor = MIC,
                    Key::End => self.cursor = END,
                    Key::Enter | Key::Character(' ') => {
                        if self.key_held {
                            return response.merge(EventResponse::HANDLED_REPAINT);
                        }
                        self.key_held = true;
                        if self.cursor == MIC && self.mode == TalkMode::PushToTalk {
                            self.begin_talk();
                        } else {
                            self.activate(self.cursor);
                        }
                    }
                    _ => return response,
                }
                return response.merge(EventResponse::HANDLED_REPAINT);
            }
            Event::KeyUp {
                key: Key::Enter | Key::Character(' '),
                ..
            } if self.key_held => {
                self.key_held = false;
                // Wherever the cursor is now: releasing the key always closes the microphone.
                if self.mode == TalkMode::PushToTalk {
                    self.end_talk();
                }
                return response.merge(EventResponse::HANDLED_REPAINT);
            }
            _ => {}
        }
        response.merge(EventResponse {
            needs_repaint: old != self.hover,
            ..EventResponse::IGNORED
        })
    }
    fn own_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let Some(stop) = (0..4).find(|&i| self.id.derived(i as u32) == target) else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        };
        self.cursor = stop;
        match action {
            // Assistive technology has no key-hold gesture, so Press always toggles capture.
            AccessAction::Press => {
                self.activate(stop);
                EventResponse::HANDLED_REPAINT
            }
            AccessAction::Focus => EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            },
            _ => EventResponse::IGNORED,
        }
    }
}
