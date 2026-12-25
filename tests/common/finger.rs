//! A finger on the surface that iOS and Android share.
#![allow(dead_code)]
use rusty_gui::{
    platform::portable::{PortableHost, TouchFeel},
    *,
};

/// A finger with a clock.
pub struct Finger<W: Widget> {
    pub app: PortableHost<W>,
    pub now: f64,
    pub at: (f32, f32),
}
impl<W: Widget> Finger<W> {
    pub fn new(widget: W, feel: TouchFeel) -> Self {
        let mut app = PortableHost::new(widget, Theme::default_dark()).with_touch_feel(feel);
        app.resize(390., 600., 3., true);
        app.frame();
        Self {
            app,
            now: 1000.,
            at: (0., 0.),
        }
    }
    /// What an app does to its widget between two events.
    pub fn change(&mut self, act: impl FnOnce(&mut W, &UiContext<'_>) -> EventResponse) {
        let host = &mut self.app.host;
        let ctx = UiContext {
            theme: &host.theme,
            focused: None,
            scale_factor: 3.,
            compact: true,
            focus_visible: false,
        };
        act(&mut host.widget, &ctx);
        self.app.event(28, 0., 0., 0., 0., 0);
        self.app.frame();
    }
    pub fn down(&mut self, x: f32, y: f32) -> i32 {
        self.at = (x, y);
        self.app.touch(1, 0, x, y, self.now)
    }
    /// Moves in steps of one frame.
    pub fn drag(&mut self, dx: f32, dy: f32, frames: u16) {
        for _ in 0..frames {
            self.at.0 += dx / f32::from(frames);
            self.at.1 += dy / f32::from(frames);
            self.wait(1);
            self.app.touch(1, 1, self.at.0, self.at.1, self.now);
        }
        self.app.frame();
    }
    pub fn up(&mut self) -> i32 {
        let flags = self.app.touch(1, 2, self.at.0, self.at.1, self.now);
        self.app.frame();
        flags
    }
    pub fn wait(&mut self, frames: u16) {
        for _ in 0..frames {
            self.now += 16.;
            self.app.event(0, 0., 0., 16., 0., 0);
            self.app.frame();
        }
    }
    /// A pull that does not end in a throw.
    pub fn pull(&mut self, dx: f32, dy: f32) {
        self.drag(dx, dy, 20);
        self.wait(8);
        self.up();
    }
    /// A quick flick.
    pub fn flick(&mut self, dx: f32, dy: f32) {
        self.drag(dx, dy, 4);
        self.up();
    }
    pub fn tap(&mut self, x: f32, y: f32) {
        self.down(x, y);
        self.wait(2);
        self.up();
    }
    /// Until nothing moves, and how long that took.
    pub fn settle(&mut self) -> u16 {
        for n in 0..600 {
            let more = self.app.event(0, 0., 0., 16., 0., 0) & 4;
            self.app.frame();
            if more == 0 {
                return n;
            }
        }
        panic!("it never stands still");
    }
    /// The words that are drawn, with where they start.
    pub fn words(&self) -> Vec<(String, f32, f32)> {
        let data = self.app.data();
        let word = |at: usize| data[at..at + 4].try_into().expect("four bytes");
        let (mut all, mut at) = (vec![], 4);
        while at < data.len() {
            if u32::from_le_bytes(word(at)) == 3 {
                let len = u32::from_le_bytes(word(at + 88)) as usize;
                let text = String::from_utf8_lossy(&data[at + 96..at + 96 + len]).into_owned();
                let [x, y] = [24, 28].map(|o| f32::from_le_bytes(word(at + o)));
                all.push((text, x, y));
            }
            at += u32::from_le_bytes(word(at + 4)) as usize;
        }
        all
    }
    pub fn place(&self, text: &str) -> Option<f32> {
        self.words().iter().find(|w| w.0 == text).map(|w| w.2)
    }
}
