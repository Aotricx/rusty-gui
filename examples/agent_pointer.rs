//! Standalone local computer-use demo. Run with --compact, --light or --snapshot PATH.
use rusty_gui::{platform::headless::HeadlessHost, scene::ImageData, *};

const FILES: [&str; 3] = ["Brief", "Maps", "Exports"];
const APPS: [(IconName, &str); 5] = [
    (IconName::Folder, "Files"),
    (IconName::Search, "Search"),
    (IconName::Calendar, "Calendar"),
    (IconName::Edit, "Notes"),
    (IconName::Settings, "Settings"),
];

fn targets(size: Size, t: &Theme) -> [Point; 8] {
    let s = t.spacing;
    let pitch = t.control_heights.touch + s.touch_gap;
    std::array::from_fn(|i| {
        if i < 3 {
            Point::new((i as f32 + 0.5) / 3., 0.32)
        } else {
            Point::new(
                0.5 + (i as f32 - 5.) * pitch / size.width,
                1. - (s.s4 + s.s2 + t.control_heights.touch * 0.5) / size.height,
            )
        }
    })
}

// A synthetic screenshot, cached until the viewport or theme changes. No live input is sent.
fn wallpaper(width: u32, height: u32, t: &Theme) -> Option<ImageData> {
    let mut pix = Pixmap::new(width, height, 2.);
    let p = t.palette;
    let s = t.spacing;
    let size = Size::new(width as f32, height as f32);
    let points = targets(size, t);
    let mut c = pix.canvas();
    let [sky, glow, sea, violet] = [0, 1, 2, 6].map(|i| data_color(t, i));
    let night = t.mode == ThemeMode::Dark;
    let tone = if night { 0.33 } else { 0.5 };
    let base = p.surface.mix(sky, tone);
    let horizon = p.surface.mix(glow, tone);
    for y in 0..height {
        let row = Rect::new(0., y as f32, size.width, 1.);
        c.fill_rect(row, base.mix(horizon, y as f32 / size.height * 1.6));
    }
    c.fill_circle(
        Point::new(size.width * 0.74, size.height * 0.58),
        size.height * 0.112,
        p.surface.mix(glow, 0.85),
    );
    for (layer, ink) in [violet, sky, sea, sky].into_iter().enumerate() {
        let level = layer as f32;
        let color = p.surface.mix(ink, tone + 0.14 - level * 0.1);
        for x in 0..width * 2 {
            let u = x as f32 * 0.5 / size.width;
            let y = size.height
                * (0.53
                    + level * 0.09
                    + 0.065 * (u * 7. + level * 1.7).sin()
                    + 0.032 * (u * 11. + level).sin());
            c.fill_rect(Rect::new(x as f32 * 0.5, y, 0.5, size.height - y), color);
        }
    }
    for (i, color) in [sky, sea, violet].into_iter().enumerate() {
        let pt = points[i];
        let center = Point::new(pt.x * size.width, pt.y * size.height);
        let body = Rect::new(center.x - s.s6, center.y - s.s4, 2. * s.s6, s.s8);

        let curve = CornerRadii::all(t.radii.sm);
        let back = color.mix(p.surface, 0.3);
        c.draw_elevation_shadow(body, curve, 2, t.mode);
        c.fill_rounded_rect(Rect::new(body.x, body.y - s.s1_5, s.s6, s.s4), curve, back);
        c.fill_rounded_rect(body, curve, back);
        let front = Rect::new(body.x, body.y + s.s1, body.width, body.height - s.s1);
        c.fill_rounded_rect(front, curve, color);
        c.stroke_rounded_rect(front, curve, t.border_width(), p.surface.with_alpha(0.42));
    }
    let side = t.control_heights.touch;
    let dock = Rect::new(
        points[3].x * size.width - side * 0.5 - s.s2,
        points[3].y * size.height - side * 0.5 - s.s2,
        5. * side + 4. * s.touch_gap + 2. * s.s2,
        side + 2. * s.s2,
    );
    let radius = CornerRadii::all(t.radii.xl);
    c.draw_elevation_shadow(dock, radius, 2, t.mode);
    c.fill_rounded_rect(dock, radius, p.surface);
    for (i, (icon, _)) in APPS.iter().enumerate() {
        let pt = points[i + 3];
        let r = Rect::new(
            pt.x * size.width - side * 0.5,
            pt.y * size.height - side * 0.5,
            side,
            side,
        );
        let color = data_color(t, [0, 2, 4, 1, 6][i]);
        let inset = t.border_width();
        c.fill_rounded_rect(r, radius.inner(s.s2), p.surface.mix(color, 0.12));
        widgets::draw_icon(
            &mut c,
            r.inflate(-s.s2 - inset),
            *icon,
            t.focus_width,
            if color.contrast_ratio(p.surface.mix(color, 0.12)) >= 3. {
                color
            } else {
                p.text
            },
        );
    }
    ImageData::new(pix.width, pix.height, pix.data)
}

pub(crate) struct ComputerDemo {
    id: WidgetId,
    title: PageHeader,
    view: DesktopView,
    style: SegmentedControl,
    bar: ControlBar,
    next: Button,
    status: Badge,
    cache: Option<(u32, u32, Theme)>,
    step: usize,
    arriving: bool,
    focus: usize,
    standalone: bool,
}
impl ComputerDemo {
    pub(crate) fn new() -> Self {
        let mut pointer = AgentPointer::new("Nova");
        pointer.set_position(Point::new(0.5, 0.32));
        Self {
            id: WidgetId::next(),
            title: PageHeader::new("Computer use"),
            view: DesktopView::new("Local demo desktop", pointer),
            style: SegmentedControl::new(
                ["Bot", "Arrow", "Laser"]
                    .map(|name| SegmentOption::new(name, name))
                    .into(),
            ),
            bar: ControlBar::new(),
            next: Button::new("Next target"),
            status: Badge::new("Pointing at Maps"),
            cache: None,
            step: 1,
            arriving: false,
            focus: 0,
            standalone: false,
        }
    }
    fn plan(&self, x: f32, y: f32, w: f32, ctx: &UiContext<'_>) -> [Rect; 6] {
        let t = ctx.theme;
        let s = t.spacing;
        let limits = Constraints::loose(Size::new(w, f32::INFINITY));
        let style = self.style.measure(limits, ctx);
        let head = self.title.measure(limits, ctx);
        let title_w =
            font::measure_text("Computer use", t.type_scale.display, FontWeight::SemiBold).width;
        let wrap = w < title_w + s.s5 + style.width;
        let heading = Rect::new(
            x,
            y,
            if wrap { w } else { w - style.width - s.s5 },
            if wrap {
                head.height
            } else {
                head.height.max(style.height)
            },
        );
        let switch = if wrap {
            Rect::new(x, heading.bottom() + s.s3, w, style.height)
        } else {
            Rect::new(x + w - style.width, y, style.width, style.height)
        };
        let screen = Rect::new(
            x,
            heading.bottom().max(switch.bottom()) + s.s4,
            w,
            (w * 0.47).max(t.control_heights.touch * 5. + s.s6),
        );
        let bar = Rect::new(
            x,
            screen.bottom() + s.s3,
            w,
            self.bar.measure(limits, ctx).height,
        );
        let next = self.next.measure(limits, ctx);
        let button = Rect::new(
            x + w - next.width,
            bar.bottom() + s.s4,
            next.width,
            next.height,
        );
        let badge = self.status.measure(limits, ctx);
        let status = Rect::new(
            x,
            button.center().y - badge.height * 0.5,
            badge.width.min(button.x - x - s.touch_gap),
            badge.height,
        );
        [heading, switch, screen, bar, status, button]
    }
    fn controls(&mut self) -> [&mut dyn Widget; 4] {
        [
            &mut self.style,
            &mut self.view,
            &mut self.bar,
            &mut self.next,
        ]
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let ids = [
            self.style.id(),
            self.view.id(),
            self.bar.id(),
            self.next.id(),
        ];
        UiContext {
            focused: ctx.is_focused(self.id).then_some(ids[self.focus]),
            ..*ctx
        }
    }
    fn report(&mut self, message: impl Into<String>) {
        self.status = Badge::new(message).with_live(LivePoliteness::Polite);
    }
    fn update(
        &mut self,
        ctx: &UiContext<'_>,
        mut out: EventResponse,
        keyboard: bool,
    ) -> EventResponse {
        let t = ctx.theme;
        if self.style.take_changed() {
            self.view
                .pointer_mut()
                .set_style(match self.style.selected() {
                    Some("Laser") => PointerStyle::Laser,
                    Some("Arrow") => PointerStyle::Arrow,
                    _ => PointerStyle::Bot,
                });
        }
        if self.bar.take_action().is_some() {
            let state = self.bar.state();
            let user = state == ControlState::UserControl;
            self.view.set_interactive(user);
            let marker = self.view.pointer_mut();
            marker.set_name(if user { "You" } else { "Nova" });
            marker.set_position(marker.position());
            self.arriving = false;
            self.next.set_disabled(matches!(
                state,
                ControlState::Paused | ControlState::UserControl
            ));
            match state {
                ControlState::Working => self.report("Ready for next target"),
                ControlState::UserControl => self.report("Click the desktop"),
                ControlState::Paused => self.report("Pointer paused"),
                ControlState::Ended => {
                    self.next = Button::new("Restart");
                    self.focus = 3;
                    self.report("Demo stopped");
                }
            }
        }
        let size = self.view.screen_bounds().size();
        let points = targets(size, t);
        let name = |i: usize| if i < 3 { FILES[i] } else { APPS[i - 3].1 };
        if let Some(pt) = self.view.take_click() {
            let item = points.iter().position(|p| {
                ((p.x - pt.x) * size.width).abs() <= t.control_heights.touch * 0.5
                    && ((p.y - pt.y) * size.height).abs() <= t.control_heights.touch * 0.5
            });
            if let Some(i) = item {
                self.report(format!("Selected {}", name(i)));
            } else {
                self.report(format!("{:.0}% × {:.0}%", pt.x * 100., pt.y * 100.));
            }
        }
        if self.next.was_clicked() {
            if self.bar.state() == ControlState::Ended {
                self.next = Button::new("Next target");
                self.bar.set_state(ControlState::Working);
                self.step = 1;
            } else {
                self.step = (self.step + 1) % points.len();
            }
            let pt = points[self.step];
            if keyboard {
                self.view.pointer_mut().set_position(pt);
            } else {
                out = out.merge(self.view.pointer_mut().move_to(pt, t));
            }
            self.arriving = true;
            self.report(format!("Target · {}", name(self.step)));
        }
        if self.arriving && self.view.pointer().position() == points[self.step] {
            self.arriving = false;
            out = out.merge(self.view.pointer_mut().click(t));
        }
        if out.request_focus {
            out.release_focus = false;
        }
        out
    }
}
impl Widget for ComputerDemo {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = c.max_width.min(ctx.theme.spacing.s8 * 25.);
        c.constrain(Size::new(w, self.plan(0., 0., w, ctx)[5].bottom()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let child = &self.context(ctx);
        let [heading, switch, screen, bar, status, button] = self.plan(r.x, r.y, r.width, ctx);
        let inner = screen.inflate(-ctx.theme.border_width());
        let (w, h) = (inner.width.round() as u32, inner.height.round() as u32);
        if self
            .cache
            .as_ref()
            .is_none_or(|(a, b, t)| *a != w || *b != h || t != ctx.theme)
        {
            self.view
                .set_frame(wallpaper(w, h, ctx.theme).map(Into::into));
            self.cache = Some((w, h, ctx.theme.clone()));
            if self.bar.state() == ControlState::Working {
                self.view
                    .pointer_mut()
                    .set_position(targets(inner.size(), ctx.theme)[self.step]);
                self.arriving = false;
            }
        }
        LayoutNode::new(self.id, "Computer demo", WidgetRole::Container, r).with_children(vec![
            self.title.layout(heading, child),
            self.style.layout(switch, child),
            self.view.layout(screen, child),
            self.bar.layout(bar, child),
            self.status.layout(status, child),
            self.next.layout(button, child),
        ])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let child = &self.context(ctx);
        self.view.paint_annotated(c, child, |c, screen| {
            let t = ctx.theme;
            let p = t.palette;
            let s = t.spacing;
            let points = targets(screen.size(), t);
            for (i, name) in FILES.iter().enumerate() {
                let center = Point::new(
                    screen.x + points[i].x * screen.width,
                    screen.y + points[i].y * screen.height,
                );
                let fs = t.type_scale.label;
                let text = font::measure_text(name, fs, FontWeight::Medium);
                let tag = Rect::new(
                    center.x - text.width * 0.5 - s.s2,
                    center.y + s.s4 + s.s2,
                    text.width + 2. * s.s2,
                    t.control_heights.xs,
                );
                c.fill_rounded_rect(tag, CornerRadii::all(t.radii.control()), p.surface);
                c.draw_text(
                    name,
                    Point::new(tag.x + s.s2, tag.center().y - text.height * 0.5),
                    fs,
                    FontWeight::Medium,
                    p.text,
                );
            }
        });
        for w in [
            &self.title as &dyn Widget,
            &self.style,
            &self.bar,
            &self.status,
            &self.next,
        ] {
            w.paint(c, child);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let child = &self.context(ctx);
        let mut out = EventResponse::IGNORED;
        let mut focus = self.focus;
        for (i, w) in self.controls().iter_mut().enumerate() {
            let result = w.handle_event(e, child);
            if result.request_focus {
                focus = i;
            }
            out = out.merge(result);
        }
        self.focus = focus;
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            let focused = ctx.is_focused(self.id);
            if !out.handled && (focused || self.standalone) {
                let mut stops = vec![0];
                if self.bar.state() == ControlState::UserControl {
                    stops.push(1);
                }
                if self.bar.state() != ControlState::Ended {
                    stops.push(2);
                }
                if !self.next.is_disabled() {
                    stops.push(3);
                }
                if modifiers.shift {
                    stops.reverse();
                }
                let next = stops.iter().copied().find(|&i| {
                    !focused
                        || if modifiers.shift {
                            i < focus
                        } else {
                            i > focus
                        }
                });
                if let Some(i) = next.or_else(|| self.standalone.then_some(stops[0])) {
                    self.focus = i;
                    out = EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                    let child = self.context(&UiContext {
                        focused: Some(self.id),
                        ..*ctx
                    });
                    out = out.merge(self.controls()[i].handle_event(&Event::FocusGained, &child));
                }
            }
        }
        self.update(ctx, out, matches!(e, Event::KeyDown { .. }))
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.context(ctx);
        for i in 0..4 {
            let r = self.controls()[i].handle_accessibility_action(id, a, &child);
            if r.handled || r.request_focus {
                if r.request_focus {
                    self.focus = i;
                }
                return self.update(ctx, r, true);
            }
        }
        EventResponse::IGNORED
    }
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let mut view = ComputerDemo::new();
    view.standalone = true;
    let mut args = std::env::args().skip(1);
    let mut theme = Theme::default_dark();
    let mut compact = false;
    let mut snapshot = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--light" => theme = Theme::default_light(),
            "--compact" => compact = true,
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot path")?),
            _ => return Err(format!("Unknown option {a}")),
        }
    }
    let width = if compact { 390 } else { 840 };
    if let Some(path) = snapshot {
        let pad = theme.spacing.s5;
        let mut h =
            HeadlessHost::new(view, theme, width, 1, 2., compact).with_padding(Insets::all(pad));
        h.height = (h
            .widget
            .measure(
                Constraints::loose(Size::new(width as f32 - 2. * pad, f32::INFINITY)),
                &h.context(),
            )
            .height
            + 2. * pad)
            .ceil() as u32;
        let findings = h.audit();
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        h.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut config = WindowConfig::desktop("Computer use", width, 720, theme);
    config.compact = compact;
    run_window(config, Scrollable::new(view))
}
