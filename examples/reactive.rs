//! Reactive reading tracker. Run with `--snapshot path.png [--light]` for a 2× capture.
use rusty_gui::{
    animation::Pace,
    core::{Invalidation, WindowId},
    error::LayoutError,
    event::Event,
    font::{self, FontWeight},
    geometry::{Constraints, CornerRadii, Insets, Point, Rect, Size},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    platform::{WindowConfig, run_window},
    png, probe,
    runtime::{Application, ApplicationHost, ReactiveApp, Task},
    theme::Theme,
    tree::{DeclarativeWidget, Element, EventStatus, MessageSink, Tree},
    widget::{UiContext, Widget},
    widgets::{Button, ButtonVariant, transition::Transition},
};
use std::{
    any::{Any, TypeId},
    cell::RefCell,
};
const WIDTH: u32 = 480;
const HEIGHT: u32 = 236;
const TOTAL: u8 = 5;
pub(crate) struct Reading(u8);
pub(crate) enum Message {
    Next,
    Progress(u8),
}
impl ReactiveApp for Reading {
    type Message = Message;
    fn new() -> (Self, Task<Message>) {
        (Self(3), Task::none())
    }
    fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Next => {
                Task::done(self.0).then(|n| Task::done(Message::Progress((n + 1) % (TOTAL + 1))))
            }
            Message::Progress(n) => {
                self.0 = n;
                Task::none()
            }
        }
    }
}
impl Application for Reading {
    fn title(&self, _: WindowId) -> String {
        "Reading goal".into()
    }
    fn view(&self, _: WindowId) -> Element<'_, Message> {
        Element::new(Card {
            count: self.0,
            progress: [
                Transition::element(f32::from(self.0) / f32::from(TOTAL), Pace::Slow)
                    .key("chapters"),
            ],
        })
    }
}

struct Card {
    count: u8,
    progress: [Element<'static, Message>; 1],
}
impl DeclarativeWidget<Message> for Card {
    fn tag(&self) -> TypeId {
        TypeId::of::<Self>()
    }
    fn state(&self) -> Box<dyn Any> {
        Box::new(RefCell::new(
            Button::new("Next chapter").with_variant(ButtonVariant::Primary),
        ))
    }
    fn children(&self) -> &[Element<'_, Message>] {
        &self.progress
    }
    fn size(&self) -> Size {
        Size::new(WIDTH as f32, HEIGHT as f32)
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let theme = ctx.theme;
        let s = theme.spacing;
        let area = Rect::from_origin_size(Point::ZERO, c.constrain(self.size()));
        let card = area.inset(Insets::all(s.s4));
        let body = card.inset(Insets::all(s.s6));
        let id = t.id();
        let Some((button, [progress])) = t.parts_mut::<RefCell<Button>>() else {
            return Err(LayoutError::TreeMismatch {
                expected: 1,
                actual: t.children().len(),
            });
        };
        let mut meter = self.progress[0].layout(
            progress,
            Constraints::tight(Size::new(body.width, s.s2)),
            ctx,
        )?;
        meter.bounds.x = body.x;
        meter.bounds.y = body.center().y - s.s1;
        let mut button = button.borrow_mut();
        let size = button.measure(Constraints::loose(body.size()), ctx);
        let action = button.layout(
            Rect::new(
                body.right() - size.width,
                body.bottom() - size.height,
                size.width,
                size.height,
            ),
            ctx,
        );
        Ok(
            LayoutNode::new(id, "Reading goal", WidgetRole::Surface, card)
                .with_children(vec![meter, action]),
        )
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<Message>,
    ) -> EventStatus {
        self.progress[0].event(&mut t.children_mut()[0], &l.children[0], e, ctx, out);
        let Some(button) = t.state_mut::<RefCell<Button>>() else {
            return EventStatus::Ignored;
        };
        let button = button.get_mut();
        button.layout(l.children[1].bounds, ctx);
        let response = button.handle_event(e, ctx);
        if button.was_clicked() {
            out.emit(Message::Next);
        }
        if response.needs_repaint {
            t.mark_dirty(Invalidation::PAINT);
        }
        if response.handled {
            EventStatus::Captured
        } else {
            EventStatus::Ignored
        }
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        let theme = ctx.theme;
        let p = &theme.palette;
        let body = l.bounds.inset(Insets::all(theme.spacing.s6));
        let radii = CornerRadii::all(theme.radii.xl);
        c.fill_rounded_rect(l.bounds, radii, p.surface);
        c.stroke_rounded_rect(l.bounds, radii, theme.focus_width / 2., p.border_subtle);
        c.push_clip(body.inflate(theme.focus_offset + theme.focus_width));
        let action = l.children[1].bounds;
        let heading = theme.type_scale.heading;
        let heading_size = font::measure_text("Reading goal", heading, FontWeight::SemiBold);
        let caption = format!("{} of {} chapters", self.count, TOTAL);
        let copy = theme.type_scale.copy_lg;
        let label = font::measure_text(&caption, copy, FontWeight::Regular);
        c.draw_text(
            "Reading goal",
            Point::new(body.x, body.y + (action.height - heading_size.height) / 2.),
            heading,
            FontWeight::SemiBold,
            p.text,
        );
        self.progress[0].draw(&t.children()[0], &l.children[0], c, ctx);
        if label.width + theme.spacing.s3 <= action.x - body.x {
            c.draw_text(
                &caption,
                Point::new(body.x, action.center().y - label.height / 2.),
                copy,
                FontWeight::Regular,
                p.muted,
            );
        }
        if let Some(button) = t.state::<RefCell<Button>>() {
            let mut button = button.borrow_mut();
            button.layout(action, ctx);
            button.paint(c, ctx);
        }
        c.pop_clip();
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|v| v == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let mut host = ApplicationHost::<Reading>::new(WindowId::next()).with_theme(theme.clone());
    if let Some(index) = args.iter().position(|v| v == "--snapshot") {
        let path = args.get(index + 1).ok_or("Missing PNG path")?;
        let frame = host
            .render(WIDTH, HEIGHT, 2., false)
            .map_err(|e| e.to_string())?;
        let layout = host.layout_node().ok_or("Missing layout")?;
        let findings = probe::audit_tree(
            layout,
            Rect::new(0., 0., WIDTH as f32, HEIGHT as f32),
            false,
        );
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        return png::write_png(path, &frame).map_err(|e| e.to_string());
    }
    run_window(
        WindowConfig::desktop(host.title(), WIDTH, HEIGHT, theme),
        host,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty_gui::{
        core::RedrawRequest,
        event::{Key, Modifiers, MouseButton},
        platform::headless::HeadlessHost,
        runtime::RuntimeDriver,
    };

    #[test]
    fn interactive_widget_bridge_handles_pointer_keyboard_and_final_frame() -> Result<(), String> {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            for compact in [false, true] {
                let (driver, _) = RuntimeDriver::<Reading>::deterministic();
                let host =
                    ApplicationHost::with_driver(WindowId(1), driver).with_theme(theme.clone());
                let mut window = HeadlessHost::new(host, theme.clone(), WIDTH, HEIGHT, 2., compact)
                    .with_padding(Insets::ZERO);
                let layout = window.layout();
                let pos = layout.children[1].bounds.center();
                assert!(window.audit().is_empty());
                window.render();
                let modifiers = Modifiers::default();
                let button = MouseButton::Left;
                assert!(window.dispatch(&Event::PointerMove(pos)).needs_repaint);
                assert!(
                    window
                        .dispatch(&Event::PointerDown {
                            pos,
                            button,
                            modifiers
                        })
                        .request_focus
                );
                assert!(
                    window
                        .dispatch(&Event::PointerUp {
                            pos,
                            button,
                            modifiers
                        })
                        .handled
                );
                window.render();
                assert_eq!(window.widget.app().0, 4);
                assert_eq!(window.widget.redraw_request(), RedrawRequest::NextFrame);
                assert!(!window.dispatch(&Event::Tick { dt_ms: 240. }).request_tick);
                window.render();
                assert_eq!(window.widget.redraw_request(), RedrawRequest::None);
                for (key, count) in [(Key::Enter, 5), (Key::Character(' '), 0)] {
                    assert!(
                        window
                            .dispatch(&Event::KeyDown {
                                keypad: false,
                                key,
                                modifiers
                            })
                            .handled
                    );
                    window.render();
                    assert_eq!(window.widget.app().0, count);
                }
            }
        }
        Ok(())
    }
}
