//! A finger on the window of a computer, with a clock that is turned by hand.
#![allow(dead_code)]
use rusty_gui::{event::TouchPhase, input::PointerKind, platform::headless::HeadlessHost, *};

pub struct Hand<W: Widget> {
    pub host: HeadlessHost<W>,
    pub now: u64,
    pub at: Point,
}
impl<W: Widget> Hand<W> {
    pub fn new(widget: W) -> Self {
        let mut host = HeadlessHost::new(widget, Theme::default_dark(), 600, 400, 1., false)
            .with_padding(Insets::ZERO);
        host.layout();
        Self {
            host,
            now: 1000,
            at: Point::ZERO,
        }
    }
    pub fn finger(&mut self, id: u64, phase: TouchPhase, pos: Point) -> EventResponse {
        let info = PointerInfo::new(self.now, PointerKind::Touch);
        let event = Event::Touch { id, phase, pos };
        let response = self.host.dispatch_pointer(&event, info);
        self.host.layout();
        response
    }
    pub fn down(&mut self, at: Point) -> EventResponse {
        self.at = at;
        self.finger(1, TouchPhase::Started, at)
    }
    pub fn up(&mut self) {
        self.finger(1, TouchPhase::Ended, self.at);
    }
    /// Moves in steps of one frame.
    pub fn drag(&mut self, dx: f32, dy: f32, frames: u16) {
        for _ in 0..frames {
            self.at.x += dx / f32::from(frames);
            self.at.y += dy / f32::from(frames);
            self.wait(1);
            self.finger(1, TouchPhase::Moved, self.at);
        }
    }
    /// Lets frames go by, as long as the window asks for them.
    pub fn wait(&mut self, frames: u16) {
        for _ in 0..frames {
            self.now += 16;
            self.host.step_tick(16.);
            self.host.layout();
        }
    }
    pub fn tap(&mut self, at: Point) {
        self.down(at);
        self.wait(2);
        self.up();
        self.wait(6);
    }
    /// Presses and lets go with the mouse.
    pub fn click(&mut self, pos: Point) {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        self.host.dispatch(&Event::PointerMove(pos));
        for event in [
            Event::PointerDown {
                pos,
                button,
                modifiers,
            },
            Event::PointerUp {
                pos,
                button,
                modifiers,
            },
        ] {
            self.host.dispatch(&event);
        }
    }
}
