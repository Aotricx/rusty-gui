//! Finds where a synthesized click lands on a target, for widgets that do not take
//! [`crate::AccessAction::Press`] themselves.
//!
//! A click carries only a point. A target scrolled out of view shares its point with whatever
//! is drawn there, so it is scrolled into view first; one that is gone or cannot be reached is
//! not clicked at all.
use super::tree::Located;
use crate::{AccessibilityTree, Event, LayoutNode, Modifiers, Point, Rect, WidgetId};

/// How many scrolls may be spent on one press: nested viewports need one each, and a list that
/// measures its rows as they appear a few more.
const MAX_SCROLLS: usize = 8;

/// The visible extent that is enough to click, unless the target is smaller.
const ENOUGH: f32 = 8.;

enum Reach {
    Click(Point),
    Scroll(Event),
    Hidden,
}

/// The point to click for `target`. `step` applies an event, if given, and returns the layout.
pub(crate) fn press_point(
    target: WidgetId,
    step: impl FnMut(Option<&Event>) -> Option<LayoutNode>,
) -> Option<Point> {
    bring(target, ENOUGH, step)
}

/// Scrolls until all of `target` is seen, or as much of it as fits, its beginning first.
pub(crate) fn reveal(
    target: WidgetId,
    step: impl FnMut(Option<&Event>) -> Option<LayoutNode>,
) -> bool {
    bring(target, f32::INFINITY, step).is_some()
}

/// Scrolls until `enough` of `target` is seen, and says where.
fn bring(
    target: WidgetId,
    enough: f32,
    mut step: impl FnMut(Option<&Event>) -> Option<LayoutNode>,
) -> Option<Point> {
    let mut found = AccessibilityTree::locate(&step(None)?, target)?;
    for _ in 0..MAX_SCROLLS {
        match reach(&found, enough) {
            Reach::Click(at) => return Some(at),
            Reach::Hidden => return None,
            Reach::Scroll(event) => {
                let next = AccessibilityTree::locate(&step(Some(&event))?, target)?;
                if next.bounds == found.bounds {
                    return None; // Already at its end, or the viewport ignores the wheel.
                }
                found = next;
            }
        }
    }
    None
}

fn reach(found: &Located, wanted: f32) -> Reach {
    let bounds = found.bounds;
    let Some(&outer) = found.path.first() else {
        return Reach::Click(bounds.center());
    };
    let mut clip = outer;
    for (depth, viewport) in found.path.iter().enumerate() {
        let Some(seen) = clip.intersection(viewport) else {
            return Reach::Hidden;
        };
        clip = seen;
        // What fills the view shows as much as it can. Rounding is no reason to scroll.
        let fits = |part: f32, all: f32, view: f32| part + 0.5 >= all.min(wanted).min(view);
        let enough = bounds.intersection(&clip).is_some_and(|part| {
            fits(part.width, bounds.width, clip.width)
                && fits(part.height, bounds.height, clip.height)
        });
        if !enough {
            // The wheel goes to the innermost viewport under it, so stay off the others.
            let outside = &found.path[..=depth];
            let others = |p: Point| {
                found
                    .viewports
                    .iter()
                    .any(|v| !outside.contains(v) && v.contains_half_open(p))
            };
            let Some(pos) = spots(clip).into_iter().find(|&p| !others(p)) else {
                return Reach::Hidden;
            };
            return Reach::Scroll(Event::Scroll {
                pos,
                delta_x: shift(bounds.x, bounds.right(), clip.x, clip.right()),
                delta_y: shift(bounds.y, bounds.bottom(), clip.y, clip.bottom()),
                modifiers: Modifiers::default(),
            });
        }
    }
    let center = bounds.center();
    if clip.contains_half_open(center) {
        return Reach::Click(center);
    }
    bounds
        .intersection(&clip)
        .map_or(Reach::Hidden, |part| Reach::Click(part.center()))
}

/// How far to scroll so that `start..end` shows within `from..to`, its start first.
fn shift(start: f32, end: f32, from: f32, to: f32) -> f32 {
    if start < from {
        start - from
    } else if end > to {
        (end - to).min(start - from)
    } else {
        0.
    }
}

/// Places in `r` to put the wheel: its center, then near its edges.
fn spots(r: Rect) -> [Point; 5] {
    let c = r.center();
    let (dx, dy) = (r.width.min(4.) * 0.5, r.height.min(4.) * 0.5);
    [
        c,
        Point::new(r.x + dx, c.y),
        Point::new(r.right() - dx, c.y),
        Point::new(c.x, r.y + dy),
        Point::new(c.x, r.bottom() - dy),
    ]
}
