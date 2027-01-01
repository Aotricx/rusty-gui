//! The fingers on a phone or tablet. What they do is in [`crate::platform::touch`].
use super::PortableHost;
pub use crate::platform::touch::TouchFeel;
use crate::{
    input::{CursorIcon, PointerInfo, marks::Marks},
    platform::touch::{Hand, Surface},
    scene::{Scene, SceneBuilder},
    *,
};

impl<W: Widget> Surface for PortableHost<W> {
    fn send(&mut self, event: &Event, info: PointerInfo) -> bool {
        self.host.input.pointer = Some(info);
        let shift = |m: &Modifiers| i32::from(m.shift);
        let flags = match event {
            Event::PointerMove(p) => self.event(1, p.x, p.y, 0., 0., 0),
            Event::PointerDown { pos, modifiers, .. } => {
                self.event(2, pos.x, pos.y, 0., 0., shift(modifiers))
            }
            Event::PointerUp { pos, .. } => self.event(3, pos.x, pos.y, 0., 0., 0),
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } => self.event(4, pos.x, pos.y, *delta_x, *delta_y, 0),
            Event::ContextMenu { pos } => self.event(18, pos.x, pos.y, 0., 0., 0),
            Event::MultiClick { pos, count, .. } => {
                self.event(19, pos.x, pos.y, 0., f32::from(*count), 0)
            }
            Event::Magnify { pos, delta } => self.event(22, pos.x, pos.y, *delta, 0., 0),
            _ => return self.deliver(event) & 1 != 0,
        };
        self.given |= flags & 17;
        flags & 1 != 0
    }
    fn shown(&self) -> Option<&LayoutNode> {
        self.host.current_layout()
    }
    fn layout(&mut self) -> LayoutNode {
        self.host.layout()
    }
    fn cursor(&self) -> CursorIcon {
        self.host.cursor()
    }
    fn caret(&self) -> Option<Rect> {
        self.caret
    }
    fn is_empty_field(&mut self) -> bool {
        self.part().is_some_and(|part| part.text.is_empty())
    }
    fn width(&self) -> f32 {
        self.host.viewport().width
    }
    fn reduced(&self) -> bool {
        self.host.theme.motion.reduced
    }
    fn target(&self) -> f32 {
        self.host.theme.control_heights.touch
    }
    fn repaint(&mut self) {
        self.dirty = true;
    }
    fn can_go_back(&self) -> bool {
        PortableHost::can_go_back(self)
    }
    fn go_back(&mut self, phase: BackPhase) {
        PortableHost::go_back(self, phase);
    }
}

impl<W: Widget> PortableHost<W> {
    /// Lets the fingers act. What they send comes back in as events, which find no finger here and
    /// so change nothing about them.
    fn hand<R>(&mut self, act: impl FnOnce(&mut Hand<'_, Self>) -> R) -> R {
        let mut touch = std::mem::take(&mut self.touch);
        let result = act(&mut Hand {
            touch: &mut touch,
            on: self,
        });
        self.touch = touch;
        result
    }
    /// Follows the scrolling and text selection of another system than the one this was built for.
    #[must_use]
    pub fn with_touch_feel(mut self, feel: TouchFeel) -> Self {
        self.set_touch_feel(feel);
        self
    }
    /// Changes whose scrolling and text selection fingers follow.
    pub fn set_touch_feel(&mut self, feel: TouchFeel) {
        self.touch.feel = feel;
        self.touch.bars.get_or_insert(0.);
    }

    /// How many milliseconds a finger rests on something before that opens its menu, selects text or
    /// is picked up. 500 at first. Android lets people choose it.
    pub fn set_hold_time(&mut self, ms: f32) {
        self.touch.rest = f64::from(ms).clamp(100., 10_000.);
    }

    /// One finger: `id` names it while it is down, `phase` is 0 down, 1 moved, 2 up, 3 taken away by
    /// the system, and `time_ms` comes from the clock of the events. Phase 4 says that the menu
    /// for selected text closed, 5 stops all scrolling, 6 shows that menu, after everything was
    /// selected from it, and 7 puts the caret here, as a finger on the space bar steers it. Phase
    /// 8 is [`Self::set_hold_time`] with `x`. Flags as for [`Self::event`].
    pub fn touch(&mut self, id: u32, phase: i32, x: f32, y: f32, time_ms: f64) -> i32 {
        if !x.is_finite() || !y.is_finite() || !time_ms.is_finite() {
            return self.flags();
        }
        self.host.stir();
        self.given = 0;
        self.touch.clock = self.touch.clock.max(time_ms);
        let p = Point::new(x, y);
        match phase {
            0 => self.hand(|hand| hand.finger_down(id.into(), p, time_ms)),
            1 => self.hand(|hand| hand.finger_moved(id.into(), p, time_ms)),
            2 | 3 => self.hand(|hand| hand.finger_up(id.into(), p, time_ms, phase == 3)),
            4 => {
                self.touch.menu = false;
                self.dirty = true;
            }
            5 => self.hand(|hand| hand.halt()),
            6 => {
                self.touch.menu = true;
                self.dirty = true;
            }
            7 => self.hand(|hand| hand.steer_caret(p)),
            8 => self.set_hold_time(x),
            _ => {}
        }
        self.flags() | self.given
    }

    /// Whether a pinch at this place is for a view of the program and not for the page around, see
    /// [`LayoutNode::with_view_gestures`].
    pub fn view_at(&mut self, x: f32, y: f32) -> bool {
        self.hand(|hand| hand.under(Point::new(x, y)).view)
    }

    /// Numbers for the parts the system draws. 0: a menu for the selection is wanted 1, the
    /// magnifier 2, the text can be typed in 4, something is selected 8, the last touch was a tap on
    /// a field and asks for the keyboard 16, going back leaves something in the app 32, a control has the
    /// finger and no page around may scroll with it 64. 1 to 4: x, y, width and height of the
    /// selection. 5 and 6: what the magnifier shows.
    pub fn touch_info(&self, what: i32) -> f32 {
        let t = &self.touch;
        let marks = t.marks.filter(|_| t.marked);
        let shown = |m: Marks| {
            let (first, last, _) = m.ordered();
            let same = (first.y - last.y).abs() < 0.5;
            let (x, right) = if same {
                (first.x, last.x)
            } else {
                (m.clip.x, m.clip.right())
            };
            // A caret has no width, and would lie in nothing.
            let width = (right - x).max(1.);
            let all = Rect::new(x, first.y, width, last.bottom() - first.y);
            all.intersection(&m.clip)
        };
        // What is scrolled away or under the keyboard has no menu.
        let window = self.host.viewport().inset(self.host.covered);
        let found = marks
            .and_then(shown)
            .filter(|r| r.intersection(&window).is_some());
        let rect = found.unwrap_or(Rect::ZERO);
        match what {
            0 => {
                let still = t.rests();
                let on = |b: bool, n: u8| if b { f32::from(n) } else { 0. };
                on(t.menu && still && found.is_some(), 1)
                    + on(t.loupe.is_some(), 2)
                    + on(marks.is_some_and(|m| m.editable), 4)
                    + on(marks.is_some_and(|m| !m.collapsed()), 8)
                    + on(t.typed, 16)
                    + on(self.can_go_back(), 32)
                    + on(t.holds(), 64)
            }
            1 => rect.x,
            2 => rect.y,
            3 => rect.width,
            4 => rect.height,
            5 | 6 => {
                let Some(mut p) = t.loupe else { return 0. };
                // The line of the end that moves, which the finger covers or hangs below.
                if let Some(m) = marks {
                    let head = m.head.center();
                    p = Point::new(p.x.clamp(head.x - 20., head.x + 20.), head.y);
                }
                if what == 5 { p.x } else { p.y }
            }
            _ => 0.,
        }
    }

    /// Another way of input came in: what belongs to the finger goes.
    pub(super) fn touch_interrupted(&mut self, kind: i32) {
        match kind {
            4 => self.touch.show_bars(),
            // Typing and moving by keys.
            7 | 9..=13 | 17 | 23 | 25 => {
                self.touch.menu = false;
                self.dirty |= self.touch.until.take().is_some();
                self.touch.hint = None;
            }
            2 | 19 => {
                self.touch.menu = false;
                self.touch.marked = false;
            }
            14 => self.hand(|hand| hand.halt()),
            _ => {}
        }
    }

    /// The keyboard went away. The next tap brings it back and asks for nothing else.
    pub(super) fn keyboard_went(&mut self) {
        self.touch.into = false;
    }

    /// Scrolls the place where a person types out from under the keyboard.
    pub(super) fn keep_caret(&mut self) {
        let Some(caret) = self.caret else {
            return;
        };
        let bottom = self.host.viewport().bottom() - self.host.covered.bottom;
        let room = self.host.theme.spacing.s4;
        let hidden = caret.bottom() + room - bottom;
        if hidden <= 0. {
            return;
        }
        let scrolls = self.hand(|hand| hand.under(caret.center()).scrolls);
        let long = scrolls.iter().find(|s| s.2).or(scrolls.first());
        let Some((view, ..)) = long.copied() else {
            return;
        };
        // The area is shorter now, so it is lifted first and moved then.
        self.host.layout();
        let y = view.y + (view.bottom().min(bottom) - view.y) * 0.5;
        let at = Point::new(caret.x.clamp(view.x, view.right() - 1.), y);
        self.hand(|hand| hand.put(4, at, 0., hidden));
    }

    /// Advances what goes on by itself. Runs before the tick of the widgets.
    pub(super) fn touch_tick(&mut self, dt: f32) {
        self.hand(|hand| hand.tick(dt));
    }
    /// Takes what a frame said about the selection, and draws what lies over the program.
    pub(super) fn touch_over(&mut self, marks: Option<Marks>) -> Option<Scene> {
        self.touch.listed = self.host.input.listed;
        self.touch.take_marks(marks);
        if !self.touch.covers() {
            return None;
        }
        let size = self.host.viewport().size();
        let mut builder = SceneBuilder::with_background(Color::TRANSPARENT);
        let scale = self.host.scale_factor;
        let mut c = Canvas::record_scaled(&mut builder, size.width, size.height, scale);
        self.touch.paint(&mut c, size, &self.host.theme);
        drop(c);
        Some(builder.finish())
    }
}
