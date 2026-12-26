//! What a press on a scroll bar means.
//!
//! A bar takes presses in a rail 24 px wide (44 px in a compact layout), far wider than the line
//! it paints, so the rail lies over whatever stands at the edge of the view. A press there is
//! held until it shows what it is: once it travels it drags the thumb, and released in place it
//! is a tap for the control below. Only a mouse on the painted line works the bar at once.

use std::cell::Cell;

use crate::{
    CornerRadii, Event, EventResponse, Insets, Modifiers, MouseButton, Point, Rect, UiContext,
    input::finger_slop, layout_engine::ScrollbarGeometry,
};

/// Taken, with nothing new to paint.
pub(super) const HANDLED: EventResponse = EventResponse {
    handled: true,
    ..EventResponse::IGNORED
};

/// The bars of a view, the vertical one first.
pub(super) type Bars = [Option<ScrollbarGeometry>; 2];

/// A thumb that follows the pointer.
#[derive(Clone, Copy)]
pub(super) struct Drag {
    /// Which bar.
    pub vertical: bool,
    /// Where in the thumb it is held.
    pub grab: f32,
}

/// A press that may still turn out to be a tap.
#[derive(Clone, Copy)]
pub(super) struct Press {
    drag: Drag,
    at: Point,
    modifiers: Modifiers,
    /// The click count, once the platform reported a second or third click.
    count: Option<u8>,
}

impl Press {
    /// Where the press landed, and the drag it would have been.
    pub(super) fn target(&self) -> (Drag, Point) {
        (self.drag, self.at)
    }
    /// Replays the press in the order a control expects it: press, click count, release.
    pub(super) fn replay(&self, mut send: impl FnMut(&Event) -> EventResponse) -> EventResponse {
        let (pos, button, modifiers) = (self.at, MouseButton::Left, self.modifiers);
        let mut response = send(&Event::PointerDown {
            pos,
            button,
            modifiers,
        });
        if let Some(count) = self.count {
            response = response.merge(send(&Event::MultiClick {
                pos,
                button,
                count,
                modifiers,
            }));
        }
        response.merge(send(&Event::PointerUp {
            pos,
            button,
            modifiers,
        }))
    }
}

/// What an event means for the bars.
pub(super) enum Step {
    /// Not theirs.
    Pass,
    /// Theirs, with nothing to do yet.
    Hold,
    /// The thumb moves to the pointer. `start` is set when the drag begins with this event.
    Move {
        /// The bar and the grip.
        drag: Drag,
        /// The pointer.
        to: Point,
        /// Whether this event begins the drag.
        start: bool,
    },
    /// It was a tap: replay it to what lies below.
    Tap(Press),
}

/// The press or drag in progress on the bars of one view.
#[derive(Default)]
pub(super) struct Rail {
    drag: Option<Drag>,
    press: Option<Press>,
    /// Where the thumbs were when nothing scrolled, so that only the ones that moved show.
    rest: Cell<[Rect; 2]>,
}

/// The visible line of a bar inside its rail `r`.
fn line(r: Rect, vertical: bool, thin: f32) -> Rect {
    if vertical {
        Rect::new(r.right() - thin, r.y, thin, r.height)
    } else {
        Rect::new(r.x, r.bottom() - thin, r.width, thin)
    }
}

/// The bar under `pos`, and where its thumb is held from there.
fn grip(bars: &Bars, pos: Point) -> Option<(Drag, Rect)> {
    let [v, h] = bars;
    for (vertical, bar) in [(true, v), (false, h)] {
        if let Some(b) = bar.filter(|b| b.track.contains_half_open(pos)) {
            let (offset, length) = if vertical {
                (pos.y - b.thumb.y, b.thumb.height)
            } else {
                (pos.x - b.thumb.x, b.thumb.width)
            };
            let held = b.thumb.contains_half_open(pos);
            let grab = if held { offset } else { length * 0.5 };
            return Some((Drag { vertical, grab }, b.track));
        }
    }
    None
}

/// Whether a mouse at `pos` is on the painted line of the bar it holds. No such spot in a
/// compact layout, where every press waits to become a tap or a drag.
fn painted((drag, track): (Drag, Rect), pos: Point, c: &UiContext<'_>) -> bool {
    !c.compact && line(track, drag.vertical, c.theme.spacing.s2).contains_half_open(pos)
}

/// Whether a mouse at `pos` would work a bar at once, so that nothing below it is under the
/// pointer.
pub(super) fn covers(bars: &Bars, pos: Point, c: &UiContext<'_>) -> bool {
    grip(bars, pos).is_some_and(|held| painted(held, pos, c))
}

impl Rail {
    /// Forgets a press or drag.
    pub(super) fn reset(&mut self) {
        self.drag = None;
        self.press = None;
    }

    /// Whether a thumb is in hand.
    pub(super) fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Follows one event.
    pub(super) fn feed(&mut self, e: &Event, bars: &Bars, c: &UiContext<'_>) -> Step {
        let direct = e.pointer_info().is_some_and(|p| p.kind.is_direct());
        // A mouse stays where it is pressed; a finger or a pen rolls.
        let slop = if direct {
            finger_slop(c.compact)
        } else {
            c.theme.spacing.s1
        };
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
            } => {
                self.reset();
                let Some((drag, track)) = grip(bars, pos) else {
                    return Step::Pass;
                };
                if !direct && painted((drag, track), pos, c) {
                    self.drag = Some(drag);
                    return Step::Move {
                        drag,
                        to: pos,
                        start: true,
                    };
                }
                self.press = Some(Press {
                    drag,
                    at: pos,
                    modifiers,
                    count: None,
                });
                Step::Hold
            }
            Event::MultiClick {
                button: MouseButton::Left,
                count,
                ..
            } => match &mut self.press {
                Some(press) => {
                    press.count = Some(count);
                    Step::Hold
                }
                None if self.drag.is_some() => Step::Hold,
                None => Step::Pass,
            },
            // Far outside stands for a pointer that left: nothing to follow there.
            Event::PointerMove(to) if to.y == f32::MIN && self.press.is_some() => Step::Hold,
            Event::PointerMove(to) => match self.press {
                Some(press) if !strayed(press.at, to, slop) => Step::Hold,
                Some(_) => self.begin(to),
                None => self.follow(to, false),
            },
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let step = match self.press {
                    Some(_) if pos.y == f32::MIN => Step::Hold,
                    Some(press) if !strayed(press.at, pos, slop) => Step::Tap(press),
                    Some(_) => self.begin(pos),
                    None => self.follow(pos, false),
                };
                self.reset();
                step
            }
            Event::FocusLost => {
                self.reset();
                Step::Pass
            }
            _ => Step::Pass,
        }
    }

    /// Turns the held press into a drag.
    fn begin(&mut self, to: Point) -> Step {
        let Some(press) = self.press.take() else {
            return Step::Pass;
        };
        self.drag = Some(press.drag);
        self.follow(to, true)
    }

    fn follow(&self, to: Point, start: bool) -> Step {
        self.drag
            .map_or(Step::Pass, |drag| Step::Move { drag, to, start })
    }

    /// Paints the lines of the bars. The thumb in hand is darker.
    pub(super) fn paint(&self, canvas: &mut crate::Canvas<'_>, bars: &Bars, c: &UiContext<'_>) {
        if let Some(shown) = crate::input::marks::bars() {
            return self.paint_moving(canvas, bars, shown, c);
        }
        let t = c.theme;
        let thin = t.spacing.s2;
        let radius = CornerRadii::all(thin * 0.5);
        let pad = t.focus_width * 0.5;
        for (vertical, bar) in [(true, bars[0]), (false, bars[1])] {
            let Some(b) = bar else { continue };
            // A bar at rest is a hint, not a control to look at: no channel, and a quiet thumb.
            let held = self.drag.is_some_and(|d| d.vertical == vertical);
            if held {
                canvas.fill_rounded_rect(
                    line(b.track, vertical, thin),
                    radius,
                    t.palette.surface_sunken,
                );
            }
            canvas.fill_rounded_rect(
                line(b.thumb, vertical, thin).inset(Insets::all(pad)),
                radius.inner(pad),
                if held {
                    t.palette.muted
                } else {
                    t.palette.field_edge
                },
            );
        }
    }

    /// Under a finger a bar only tells the place: a thin line, and only while the view moves.
    fn paint_moving(
        &self,
        canvas: &mut crate::Canvas<'_>,
        bars: &Bars,
        shown: f32,
        c: &UiContext<'_>,
    ) {
        let now = bars.map(|bar| bar.map_or(Rect::ZERO, |b| b.thumb));
        if shown <= 0. {
            self.rest.set(now);
            return;
        }
        let (s, before) = (c.theme.spacing, self.rest.get());
        for (i, vertical) in [true, false].into_iter().enumerate() {
            if now[i] == before[i] || now[i].is_empty() {
                continue;
            }
            let wide = line(now[i], vertical, s.s1 + s.s0_5);
            let (across, along) = (s.s0_5, s.s1);
            let thumb = wide.inset(if vertical {
                Insets {
                    top: along,
                    right: across,
                    bottom: along,
                    left: 0.,
                }
            } else {
                Insets {
                    top: 0.,
                    right: along,
                    bottom: across,
                    left: along,
                }
            });
            canvas.fill_rounded_rect(
                thumb,
                CornerRadii::all(c.theme.radii.pill),
                c.theme.palette.muted.with_alpha(shown),
            );
        }
    }
}

/// Whether a press at `from` has travelled too far to be a tap.
fn strayed(from: Point, to: Point, slop: f32) -> bool {
    (to.x - from.x).hypot(to.y - from.y) >= slop
}
