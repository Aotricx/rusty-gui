//! Frame-to-frame visual damage representation and `DamageTracker`.

use std::sync::Arc;

use crate::geometry::Rect;
use crate::scene::primitive::rect_is_finite;
use crate::scene::recorder::{DrawCommand, Scene};

/// Conservative logical-pixel inflation added around damaged primitive bounds
/// to guarantee anti-aliasing fringes, strokes, shadows, and subpixel rounding are covered.
const DAMAGE_AA_INFLATE: f32 = 2.0;

/// Maximum number of disjoint damage rectangles before coalescing to stay bounded.
const MAX_DAMAGE_REGIONS: usize = 32;

/// Describes which portion of a rendering surface must be re-rasterized for a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Damage {
    /// No pixels changed; the renderer can skip rasterization completely.
    None,
    /// Entire surface must be cleared and re-rendered.
    Full,
    /// Only tiles intersecting one or more of these logical rectangles need re-rasterization.
    Regions(Vec<Rect>),
}

impl Damage {
    /// Returns `true` if no rasterization is required.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            Self::None => true,
            Self::Full => false,
            Self::Regions(rects) => rects.iter().all(Rect::is_empty),
        }
    }
}

/// Computes minimal conservative [`Damage`] regions between consecutive [`Scene`] frames.
///
/// Tracks `previous_bounds ∪ current_bounds` inflated for anti-aliasing fringes, strokes,
/// focus rings, and shadows so moving overlays or shadows never leave residual pixels.
#[derive(Debug, Clone, Default)]
pub struct DamageTracker {
    previous: Option<Arc<Scene>>,
    force_full: bool,
    font_generation: u64,
}

impl DamageTracker {
    /// Creates a new damage tracker (the first frame always reports [`Damage::Full`]).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            previous: None,
            force_full: false,
            font_generation: 0,
        }
    }

    /// Forces the next call to [`DamageTracker::compute`] to return [`Damage::Full`]
    /// (for example after a surface resize or scale-factor change).
    pub fn invalidate_all(&mut self) {
        self.force_full = true;
    }

    /// Clears the stored previous scene and resets the tracker.
    pub fn reset(&mut self) {
        self.previous = None;
        self.force_full = false;
    }

    /// Compares `current` against the previously tracked scene, updates internal state,
    /// and returns the resulting [`Damage`]. The scene is copied only when it changed;
    /// a caller that already owns it can use [`Self::compute_shared`] and copy nothing.
    #[must_use]
    pub fn compute(&mut self, current: &Scene) -> Damage {
        let damage = self.damage_to(current);
        if damage != Damage::None {
            self.previous = Some(Arc::new(current.clone()));
        }
        damage
    }

    /// Like [`Self::compute`], keeping a reference to `current` instead of a copy.
    #[must_use]
    pub fn compute_shared(&mut self, current: Arc<Scene>) -> Damage {
        let damage = self.damage_to(&current);
        self.previous = Some(current);
        damage
    }

    fn damage_to(&mut self, current: &Scene) -> Damage {
        // Text primitives retain their strings when the selected family changes.
        let generation = crate::font::generation();
        let fonts_changed = self.font_generation != generation;
        self.font_generation = generation;
        let damage = if self.force_full || fonts_changed {
            self.force_full = false;
            Damage::Full
        } else if let Some(prev) = &self.previous {
            Self::diff(prev, current)
        } else {
            Damage::Full
        };
        damage
    }

    /// Purely compares two scenes and computes the conservative [`Damage`] required
    /// to transition a surface from `previous` to `current`.
    #[must_use]
    pub fn diff(previous: &Scene, current: &Scene) -> Damage {
        Self::diff_with_comparisons(previous, current).0
    }

    /// Like [`Self::diff`], also reporting rectangle overlap comparisons for profiling.
    pub fn diff_with_comparisons(previous: &Scene, current: &Scene) -> (Damage, usize) {
        if previous.background != current.background {
            return (Damage::Full, 0);
        }

        let prev_cmds = &previous.commands;
        let curr_cmds = &current.commands;
        let min_len = prev_cmds.len().min(curr_cmds.len());

        // 1. Strip identical common prefix.
        let mut prefix = 0;
        while prefix < min_len
            && resolved_command_eq(previous, &prev_cmds[prefix], current, &curr_cmds[prefix])
        {
            prefix += 1;
        }

        // Identical scenes!
        if prefix == prev_cmds.len() && prefix == curr_cmds.len() {
            return (Damage::None, 0);
        }

        // 2. Strip identical common suffix (keeps middle/overlay insertions localized).
        let mut suffix = 0;
        let max_suffix = min_len - prefix;
        while suffix < max_suffix
            && resolved_command_eq(
                previous,
                &prev_cmds[prev_cmds.len() - 1 - suffix],
                current,
                &curr_cmds[curr_cmds.len() - 1 - suffix],
            )
        {
            suffix += 1;
        }

        let prev_end = prev_cmds.len() - suffix;
        let curr_end = curr_cmds.len() - suffix;

        // Independent edits (e.g. hover and a blinking caret) can bracket
        // a whole unchanged panel. Aligned equal commands retain their
        // relative order. Any insertion or removal that shifts the rest
        // conservatively damages both sides until they line up again.
        let old = &prev_cmds[prefix..prev_end];
        let new = &curr_cmds[prefix..curr_end];
        let changed = (0..old.len().max(new.len()))
            .flat_map(|index| match (old.get(index), new.get(index)) {
                (Some(a), Some(b)) if resolved_command_eq(previous, a, current, b) => [None, None],
                (a, b) => [a, b],
            })
            .flatten()
            .map(|cmd| cmd.bounds)
            .filter(|r| rect_is_finite(*r) && !r.is_empty())
            .map(|r| r.inflate(DAMAGE_AA_INFLATE));
        merge_damage_rects(changed)
    }
}

fn resolved_command_eq(
    prev_scene: &Scene,
    prev_cmd: &DrawCommand,
    curr_scene: &Scene,
    curr_cmd: &DrawCommand,
) -> bool {
    prev_cmd.layer == curr_cmd.layer
        && prev_cmd.bounds == curr_cmd.bounds
        && prev_scene.clip_rect(prev_cmd.clip) == curr_scene.clip_rect(curr_cmd.clip)
        && prev_scene.transform_offset(prev_cmd.transform)
            == curr_scene.transform_offset(curr_cmd.transform)
        && prev_cmd.primitive == curr_cmd.primitive
}

fn rect_union(a: Rect, b: Rect) -> Rect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.right().max(b.right());
    let y1 = a.bottom().max(b.bottom());
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn rects_touch_or_overlap(a: Rect, b: Rect) -> bool {
    a.x <= b.right() && b.x <= a.right() && a.y <= b.bottom() && b.y <= a.bottom()
}

fn merge_damage_rects(mut rects: impl Iterator<Item = Rect>) -> (Damage, usize) {
    let mut regions = Vec::with_capacity(MAX_DAMAGE_REGIONS);
    let mut comparisons = 0;
    while let Some(mut incoming) = rects.next() {
        let mut index = 0;
        while index < regions.len() {
            comparisons += 1;
            if rects_touch_or_overlap(incoming, regions[index]) {
                incoming = rect_union(incoming, regions.swap_remove(index));
                // Growth may bridge a region we previously skipped.
                index = 0;
            } else {
                index += 1;
            }
        }
        if regions.len() == MAX_DAMAGE_REGIONS {
            let total = regions.into_iter().chain(rects).fold(incoming, rect_union);
            return (Damage::Regions(vec![total]), comparisons);
        }
        regions.push(incoming);
    }
    (
        if regions.is_empty() {
            Damage::None
        } else {
            Damage::Regions(regions)
        },
        comparisons,
    )
}

#[cfg(test)]
mod retention_tests {
    use super::*;
    use crate::Color;

    fn scene(shade: u8) -> Scene {
        Scene::empty(Color::rgb(shade, shade, shade))
    }

    #[test]
    fn a_shared_scene_is_kept_without_a_copy() {
        let mut tracker = DamageTracker::new();
        let first = Arc::new(scene(1));
        assert_eq!(tracker.compute_shared(Arc::clone(&first)), Damage::Full);
        assert_eq!(Arc::strong_count(&first), 2);
        assert_eq!(tracker.compute(&scene(1)), Damage::None);
        // An unchanged scene is not copied over the one already held.
        assert_eq!(Arc::strong_count(&first), 2);
        assert_eq!(tracker.compute(&scene(2)), Damage::Full);
        assert_eq!(Arc::strong_count(&first), 1);
    }
}
