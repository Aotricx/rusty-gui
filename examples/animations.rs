//! Motion studio. Run interactively or pass `--snapshot <path.png> [--light]`.
use rusty_gui::{
    animation::{AnimationTimeline, Keyframe, Spring, stagger_delay},
    font,
    platform::headless::HeadlessHost,
    prelude::*,
    widgets::animated::{Collapse, Crossfade, Fade, Slide, SlideDirection},
};

const WIDTH: u32 = 1024;
const HEIGHT: u32 = 680;

#[derive(Clone, Copy)]
enum Pattern {
    Orbit,
    Spectrum,
    Wave,
    Grid,
}

// A passive illustration for each wrapper. Every mark uses the current
// theme's data palette, including when the same example runs in light mode.
struct Artwork {
    id: WidgetId,
    bounds: Rect,
    pattern: Pattern,
}
impl Artwork {
    fn new(pattern: Pattern) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            pattern,
        }
    }
}
impl Widget for Artwork {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext) -> Size {
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 6.,
            ctx.theme.spacing.s8 * 3.,
        ))
    }
    fn layout(&mut self, r: Rect, _: &UiContext) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, "Preview", WidgetRole::Surface, r)
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext) -> EventResponse {
        EventResponse::IGNORED
    }
    fn paint(&self, c: &mut Canvas, ctx: &UiContext) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.bounds;
        let center = r.center();
        let span = r.width.min(s.s8 * 6.);
        c.push_clip(r);
        match self.pattern {
            Pattern::Orbit => {
                let radius = (r.height * 0.4).min(span * 0.2);
                let a = data_color(t, 0);
                let b = data_color(t, 6);
                for i in 0..=8 {
                    let p = i as f32 / 8.;
                    let x = center.x + (p - 0.5) * radius * 2.8;
                    let origin = Point::new(x, center.y);
                    let ink = a.mix(b, p);
                    c.fill_circle(origin, radius, ink.with_alpha(0.15));
                    c.fill_circle(origin, radius - s.s0_5, t.palette.surface);
                    c.fill_circle(origin, radius - s.s0_5, ink.with_alpha(0.08 + p * 0.4));
                    c.stroke_rounded_rect(
                        Rect::new(x - radius, center.y - radius, radius * 2., radius * 2.),
                        CornerRadii::all(radius),
                        t.focus_width,
                        ink,
                    );
                }
            }
            Pattern::Spectrum => {
                let a = data_color(t, 2);
                let b = data_color(t, 0);
                for i in 0..21 {
                    let p = i as f32 / 20.;
                    let h = (0.18 + 0.64 * (p * std::f32::consts::PI).sin() * (p * 9.).sin().abs())
                        * r.height;
                    let w = span / 32.;
                    let x = center.x + (p - 0.5) * span;
                    c.fill_rounded_rect(
                        Rect::new(x - w / 2., center.y - h / 2., w, h),
                        CornerRadii::all(w / 2.),
                        a.mix(b, p),
                    );
                }
            }
            Pattern::Wave | Pattern::Grid => {
                let grid = matches!(self.pattern, Pattern::Grid);
                let (a, b) = if grid {
                    (data_color(t, 6), data_color(t, 0))
                } else {
                    (data_color(t, 1), data_color(t, 4))
                };
                for col in 0..17 {
                    let p = col as f32 / 16.;
                    let x = center.x + (p - 0.5) * span;
                    for row in -3..=3 {
                        let y = row as f32;
                        let distance = if grid {
                            y.abs()
                        } else {
                            (y - (p * std::f32::consts::TAU).sin() * 2.).abs()
                        };
                        let strength = (1. - distance / 4.).max(0.);
                        c.fill_circle(
                            Point::new(x, center.y + y * s.s3),
                            s.s1 * (0.4 + 0.6 * strength),
                            a.mix(b, p).with_alpha(0.2 + strength * 0.8),
                        );
                    }
                }
            }
        }
        c.pop_clip();
    }
}

pub(crate) struct Studio {
    id: WidgetId,
    focus: Option<WidgetId>,
    bounds: Rect,
    cards: [Rect; 6],
    card_ids: [WidgetId; 6],
    reduced: Switch,
    play: Button,
    switches: [Switch; 4],
    actions: [Button; 3],
    fade: Fade<Artwork>,
    slide: Slide<Artwork>,
    views: Crossfade<Artwork, Artwork>,
    panel: Collapse<Notice>,
    spring: Spring,
    transition: Transition,
    tracks: [AnimationTimeline<f32>; 3],
    pub(crate) bars: [ProgressBar; 3],
    right: bool,
    high: bool,
}
impl Studio {
    pub(crate) fn new(theme: &Theme) -> Self {
        let ends = [0.88, 0.64, 0.42];
        let tracks = std::array::from_fn(|i| {
            let mut track = AnimationTimeline::new(0., Pace::Normal)
                .with_keyframe(Keyframe::new(0.4, ends[i] * 0.32, Easing::EaseInOutCubic))
                .with_keyframe(Keyframe::new(1., ends[i], Easing::EaseOutCubic))
                .with_delay(stagger_delay(
                    i,
                    theme.motion.fast_ms / 4.,
                    theme.motion.slow_ms - theme.motion.normal_ms,
                ));
            track.advance(theme.motion.slow_ms, &theme.motion);
            track
        });
        Self {
            id: WidgetId::next(),
            focus: None,
            bounds: Rect::ZERO,
            cards: [Rect::ZERO; 6],
            card_ids: std::array::from_fn(|_| WidgetId::next()),
            reduced: Switch::new("Reduced motion").with_checked(theme.motion.reduced),
            play: Button::new("Play all").with_variant(ButtonVariant::Primary),
            switches: [
                Switch::new("Fade").with_checked(true),
                Switch::new("Slide up").with_checked(true),
                Switch::new("Crossfade"),
                Switch::new("Collapse panel").with_checked(true),
            ],
            actions: [
                Button::new("Move"),
                Button::new("Reverse"),
                Button::new("Replay"),
            ],
            fade: Fade::new(Artwork::new(Pattern::Orbit)).pace(Pace::Fast),
            slide: Slide::new(Artwork::new(Pattern::Spectrum), SlideDirection::Up),
            views: Crossfade::new(Artwork::new(Pattern::Wave), Artwork::new(Pattern::Grid)),
            panel: Collapse::new(Notice::new(
                "Inside the accordion",
                "The panel keeps its full height as the visible area shrinks. Turn on reduced motion to skip the reveal.",
            )),
            spring: Spring::new(0.28),
            transition: Transition::new(0.72).pace(Pace::Slow),
            tracks,
            bars: std::array::from_fn(|i| {
                ProgressBar::new(ends[i], 1.).with_tone(
                    [
                        ProgressTone::Accent,
                        ProgressTone::Success,
                        ProgressTone::Warning,
                    ][i],
                )
            }),
            right: false,
            high: true,
        }
    }

    fn controls(&mut self) -> [&mut dyn Widget; 9] {
        let [fade, slide, views, panel] = &mut self.switches;
        let [spring, transition, replay] = &mut self.actions;
        [
            &mut self.reduced,
            &mut self.play,
            fade,
            slide,
            views,
            spring,
            transition,
            replay,
            panel,
        ]
    }

    fn input(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        let mut focus = self.focus;
        let mut response = EventResponse::IGNORED;
        let controls = self.controls();
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            let n = controls.len();
            let current = controls.iter().position(|w| Some(w.id()) == focus);
            let next = if modifiers.shift {
                (current.unwrap_or(0) + n - 1) % n
            } else {
                current.map_or(0, |i| (i + 1) % n)
            };
            focus = Some(controls[next].id());
            response = EventResponse::HANDLED_REPAINT;
        } else {
            for control in controls {
                let r = control.handle_event(e, ctx);
                if r.request_focus {
                    focus = Some(control.id());
                }
                if r.release_focus && focus == Some(control.id()) {
                    focus = None;
                }
                response = response.merge(r);
            }
        }
        self.focus = focus;
        response.request_focus = focus.is_some();
        response.release_focus = focus.is_none() && ctx.focused.is_some();
        response
    }

    fn demo(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        let all = self.play.was_clicked();
        if all {
            for switch in &mut self.switches {
                switch.set_checked(!switch.is_checked());
            }
        }
        let mut response = self
            .fade
            .set_visible(self.switches[0].is_checked(), ctx)
            .merge(self.slide.set_visible(self.switches[1].is_checked(), ctx))
            .merge(self.views.set_second(self.switches[2].is_checked(), ctx))
            .merge(self.panel.set_expanded(self.switches[3].is_checked(), ctx));
        let m = &ctx.theme.motion;
        if self.actions[0].was_clicked() || all {
            self.right = !self.right;
            self.spring
                .set_target(if self.right { 0.86 } else { 0.14 }, m);
        }
        if self.actions[1].was_clicked() || all {
            self.high = !self.high;
            response = response.merge(
                self.transition
                    .set_target(if self.high { 0.88 } else { 0.24 }, ctx),
            );
        }
        if self.actions[2].was_clicked() || all {
            for track in &mut self.tracks {
                track.restart(m);
            }
        }

        // Only the latest samples determine demand. A setter may have armed a
        // frame that the current tick or a reduced-motion change already finished.
        response.request_tick = false;
        let wrappers: [&mut dyn Widget; 5] = [
            &mut self.fade,
            &mut self.slide,
            &mut self.views,
            &mut self.panel,
            &mut self.transition,
        ];
        for w in wrappers {
            response = response.merge(w.handle_event(e, ctx));
        }
        let dt = match e {
            Event::Tick { dt_ms } => *dt_ms,
            _ => 0.,
        };
        response.needs_repaint |= self.spring.active();
        response.request_tick |= self.spring.advance(dt, m);
        for (track, bar) in self.tracks.iter_mut().zip(&mut self.bars) {
            response.request_tick |= track.advance(dt, m);
            response.needs_repaint |= bar.value() != track.value();
            bar.set_value(track.value());
        }
        response
    }
}

fn text(c: &mut Canvas, r: Rect, label: &str, size: f32, ink: Color, weight: FontWeight) {
    let h = font::measure_text(label, size, weight).height;
    c.push_clip(r);
    c.draw_text(
        label,
        Point::new(r.x, r.center().y - h / 2.),
        size,
        weight,
        ink,
    );
    c.pop_clip();
}

impl Widget for Studio {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext) -> Size {
        c.constrain(Size::new(WIDTH as f32, HEIGHT as f32))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        let ctx = UiContext {
            focused: self.focus,
            ..*ctx
        };
        let input = self.input(e, &ctx);
        let mut theme = ctx.theme.clone();
        theme.motion.reduced |= self.reduced.is_checked();
        input.merge(self.demo(
            e,
            &UiContext {
                theme: &theme,
                ..ctx
            },
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let h = ctx.control_height();
        let mut root = LayoutNode::new(self.id, "Motion studio", WidgetRole::Container, r);
        let mut right = r.right();
        for control in [&mut self.play as &mut dyn Widget, &mut self.reduced] {
            let width = control.measure(Constraints::loose(r.size()), ctx).width + s.s4;
            right -= width;
            root.children
                .push(control.layout(Rect::new(right, r.y + (s.s8 * 2. - h) / 2., width, h), ctx));
            right -= s.s3;
        }
        let column = (r.width - 2. * s.s4) / 3.;
        let y = r.y + s.s8 * 2. + s.s5;
        let top_h = s.s8 * 6. + s.s4;
        let track_h = s.s8 * 5. + s.s2;
        let mut previews: [&mut dyn Widget; 3] = [&mut self.fade, &mut self.slide, &mut self.views];
        for (i, preview) in previews.iter_mut().enumerate() {
            let x = r.x + i as f32 * (column + s.s4);
            let top = Rect::new(x, y, column, top_h);
            let bottom = Rect::new(x, top.bottom() + s.s4, column, track_h);
            self.cards[i] = top;
            self.cards[3 + i] = bottom;
            let mut node =
                LayoutNode::new(self.card_ids[i], "Preview card", WidgetRole::Surface, top);
            let slot = top.inset(Insets::all(s.s4));
            let w = self.switches[i]
                .measure(Constraints::loose(slot.size()), ctx)
                .width;
            node.children
                .push(self.switches[i].layout(Rect::new(slot.x, slot.y, w, h), ctx));
            node.children.push(preview.layout(
                Rect::new(
                    slot.x,
                    slot.y + h + s.s3,
                    slot.width,
                    slot.height - h - s.s3,
                ),
                ctx,
            ));
            root.children.push(node);
            let mut node = LayoutNode::new(
                self.card_ids[i + 3],
                "Track card",
                WidgetRole::Surface,
                bottom,
            );
            let slot = bottom.inset(Insets::all(s.s5));
            let w = self.actions[i]
                .measure(Constraints::loose(slot.size()), ctx)
                .width;
            node.children
                .push(self.actions[i].layout(Rect::new(slot.right() - w, slot.y, w, h), ctx));
            let center = slot.bottom() - s.s8;
            if i == 1 {
                node.children.push(
                    self.transition
                        .layout(Rect::new(slot.x, center - s.s1, slot.width, s.s2), ctx),
                );
            }
            if i == 2 {
                for (j, bar) in self.bars.iter_mut().enumerate() {
                    node.children.push(bar.layout(
                        Rect::new(
                            slot.x,
                            center + (j as f32 - 1.) * s.s5 - s.s1,
                            slot.width,
                            s.s2,
                        ),
                        ctx,
                    ));
                }
            }
            root.children.push(node);
        }
        let y = self.cards[5].bottom() + s.s4;
        let w = self.switches[3]
            .measure(Constraints::loose(r.size()), ctx)
            .width;
        root.children
            .push(self.switches[3].layout(Rect::new(r.x, y, w, h), ctx));
        let y = y + h + s.s2;
        let size = self
            .panel
            .measure(Constraints::loose(Size::new(r.width, r.bottom() - y)), ctx);
        root.children.push(
            self.panel
                .layout(Rect::new(r.x, y, r.width, size.height), ctx),
        );
        root
    }

    fn paint(&self, c: &mut Canvas, host: &UiContext) {
        let ctx = &UiContext {
            focused: self.focus,
            ..*host
        };
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let ty = t.type_scale;
        let h = ctx.control_height();
        let r = self.bounds;
        text(
            c,
            Rect::new(r.x, r.y, r.width, s.s8),
            "Motion studio",
            ty.display,
            p.text,
            FontWeight::SemiBold,
        );
        text(
            c,
            Rect::new(r.x, r.y + s.s8 + s.s1, r.width, s.s6),
            "Toggle a preview or play all seven animations together.",
            ty.copy_lg,
            p.muted,
            FontWeight::Regular,
        );
        self.play.paint(c, ctx);
        self.reduced.paint(c, ctx);
        for (i, card) in self.cards.iter().enumerate() {
            let radii = CornerRadii::all(t.radii.xl);
            c.fill_rounded_rect(*card, radii, p.surface);
            c.stroke_rounded_rect(*card, radii, t.focus_width / 2., p.border_subtle);
            if i < 3 {
                self.switches[i].paint(c, ctx);
                let pace = if i == 0 { Pace::Fast } else { Pace::Normal };
                let ms = if self.reduced.is_checked() {
                    0.
                } else {
                    pace.duration(&t.motion)
                };
                let label = format!("{ms:.0} ms");
                let w = font::measure_text(&label, ty.copy, FontWeight::Medium).width + s.s1;
                text(
                    c,
                    Rect::new(card.right() - s.s5 - w, card.y + s.s4, w, h),
                    &label,
                    ty.copy,
                    p.muted,
                    FontWeight::Medium,
                );
            } else {
                let j = i - 3;
                let slot = card.inset(Insets::all(s.s5));
                text(
                    c,
                    Rect::new(slot.x, slot.y, slot.width, h),
                    ["Spring", "Transition", "Keyframes"][j],
                    ty.copy_lg,
                    p.text,
                    FontWeight::SemiBold,
                );
                self.actions[j].paint(c, ctx);
                if j == 0 {
                    let y = slot.bottom() - s.s8;
                    let x = slot.x + s.s3;
                    let width = slot.width - 2. * s.s3;
                    c.draw_line(
                        Point::new(x, y),
                        Point::new(x + width, y),
                        t.focus_width,
                        p.border_strong,
                    );
                    for n in 0..=20 {
                        let x = x + n as f32 * width / 20.;
                        let half = if n % 5 == 0 { s.s3 } else { s.s1 };
                        c.draw_line(
                            Point::new(x, y - half),
                            Point::new(x, y + half),
                            t.focus_width / 2.,
                            p.muted,
                        );
                    }
                    let dot = Point::new(x + self.spring.value() * width, y);
                    c.fill_circle(dot, s.s3, data_color(t, 6));
                    c.fill_circle(dot, s.s1, p.surface);
                }
            }
        }
        self.fade.paint(c, ctx);
        self.slide.paint(c, ctx);
        self.views.paint(c, ctx);
        self.transition.paint(c, ctx);
        for bar in &self.bars {
            bar.paint(c, ctx);
        }
        self.switches[3].paint(c, ctx);
        self.panel.paint(c, ctx);
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let studio = Studio::new(&theme);
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let path = args.get(i + 1).ok_or("Missing snapshot path")?;
        let mut host = HeadlessHost::new(studio, theme, WIDTH, HEIGHT, 2., false);
        let findings = host.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        host.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    run_window(
        WindowConfig::desktop("Motion studio", WIDTH, HEIGHT, theme),
        studio,
    )
}

#[test]
fn studio_controls_drive_all_tracks_and_return_to_idle() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut host = HeadlessHost::new(
                Studio::new(&theme),
                theme.clone(),
                WIDTH,
                HEIGHT,
                2.,
                compact,
            );
            let root = host.layout();
            let findings = host.audit();
            assert!(findings.is_empty(), "{findings:?}");
            let Some(play) = root.children.iter().find(|n| n.id == host.widget.play.id()) else {
                panic!("missing play button")
            };
            let pos = play.bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            assert!(
                host.dispatch(&Event::PointerDown {
                    pos,
                    button,
                    modifiers
                })
                .handled
            );
            assert!(
                host.dispatch(&Event::PointerUp {
                    pos,
                    button,
                    modifiers
                })
                .request_tick
            );
            assert!(!host.widget.fade.is_visible());
            assert!(!host.widget.slide.is_visible());
            assert!(host.widget.views.is_second());
            assert!(!host.widget.panel.is_visible());
            assert!(host.widget.spring.active());
            assert!(host.widget.tracks.iter().all(AnimationTimeline::active));
            host.step_tick(90.);
            assert!(host.audit().is_empty());
            assert!(host.widget.transition.progress() < 0.72);
            let key = |key| Event::KeyDown {
                keypad: false,
                key,
                modifiers,
            };
            host.dispatch(&Event::KeyDown {
                keypad: false,
                key: Key::Tab,
                modifiers: Modifiers {
                    shift: true,
                    ..modifiers
                },
            });
            assert!(host.dispatch(&key(Key::Enter)).handled);
            assert!(host.widget.reduced.is_checked());
            assert!(!host.is_tick_armed());
            assert!(!host.widget.spring.active());
            assert!(host.widget.tracks.iter().all(|t| !t.active()));
            host.dispatch(&key(Key::Enter));
            host.dispatch(&key(Key::Tab));
            assert!(host.dispatch(&key(Key::Enter)).request_tick);
            host.step_tick(240.);
            assert!(!host.is_tick_armed());
            assert!(host.audit().is_empty());
        }
    }
}

#[test]
fn live_system_preference_finishes_studio_animation() {
    let mut theme = Theme::default_light();
    let mut studio = Studio::new(&theme);
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        compact: false,
        scale_factor: 2.,
        focus_visible: true,
    };
    let tree = studio.layout(Rect::new(0., 0., WIDTH as f32, HEIGHT as f32), &ctx);
    let Some(play) = tree.children.iter().find(|n| n.id == studio.play.id()) else {
        panic!("missing play")
    };
    let pos = play.bounds.center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    studio.handle_event(
        &Event::PointerDown {
            pos,
            button,
            modifiers,
        },
        &ctx,
    );
    assert!(
        studio
            .handle_event(
                &Event::PointerUp {
                    pos,
                    button,
                    modifiers
                },
                &ctx
            )
            .request_tick
    );
    theme.motion.reduced = true;
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        compact: false,
        scale_factor: 2.,
        focus_visible: true,
    };
    assert!(
        !studio
            .handle_event(&Event::Tick { dt_ms: 0. }, &ctx)
            .request_tick
    );
    assert!(!studio.spring.active());
}
