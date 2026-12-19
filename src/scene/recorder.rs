//! Owned `Scene`, `DrawCommand`, clip/transform tables, and closure-scoped `SceneBuilder`.

use crate::color::Color;
use crate::core::{ClipId, LayerId, TransformId};
use crate::geometry::{CornerRadii, Point, Rect};
use crate::scene::batch::{Batch, build_batches};
use crate::scene::primitive::{
    CirclePrim, ImagePrim, LinePrim, Primitive, Quad, Shadow, TextRun, point_is_finite,
    rect_is_finite, translate_rect,
};
use crate::theme::ThemeMode;

/// A recorded clip region in logical window coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Clip {
    /// Effective axis-aligned clip rectangle in window space (`None` means unclipped).
    pub bounds: Option<Rect>,
    /// Parent clip entry in `Scene::clips`, if any.
    pub parent: Option<ClipId>,
}

impl Clip {
    /// Unbounded root clip entry stored at `ClipId(0)`.
    pub const UNCLIPPED: Self = Self {
        bounds: None,
        parent: None,
    };
}

/// A recorded 2D translation transform in logical window coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Transform {
    /// Cumulative translation offset in logical pixels.
    pub translation: Point,
    /// Parent transform entry in `Scene::transforms`, if any.
    pub parent: Option<TransformId>,
}

impl Transform {
    /// Identity transform stored at `TransformId(0)`.
    pub const IDENTITY: Self = Self {
        translation: Point::ZERO,
        parent: None,
    };
}

/// A single ordered, backend-independent drawing operation inside a [`Scene`].
#[derive(Debug, Clone, PartialEq)]
pub struct DrawCommand {
    /// Primitive payload in local coordinates.
    pub primitive: Primitive,
    /// Resolved conservative visual bounding box in logical window coordinates (clipped).
    pub bounds: Rect,
    /// Active clip index into `Scene::clips`.
    pub clip: ClipId,
    /// Active transform index into `Scene::transforms`.
    pub transform: TransformId,
    /// Z-ordering layer identifier.
    pub layer: LayerId,
    /// Monotonic insertion order used to break ties within the same [`LayerId`].
    pub order: u32,
}

/// An owned, backend-independent rendering scene that can be replayed after the view is dropped.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Ordered draw commands sorted by `(layer, order)`.
    pub commands: Vec<DrawCommand>,
    /// Clip table indexed by [`ClipId`]; index `0` is always [`Clip::UNCLIPPED`].
    pub clips: Vec<Clip>,
    /// Transform table indexed by [`TransformId`]; index `0` is always [`Transform::IDENTITY`].
    pub transforms: Vec<Transform>,
    /// Surface clear background color.
    pub background: Color,
}

impl Default for Scene {
    fn default() -> Self {
        Self::empty(Color::TRANSPARENT)
    }
}

impl Scene {
    /// Creates an empty scene with the given clear background color.
    #[must_use]
    pub fn empty(background: Color) -> Self {
        Self {
            commands: Vec::new(),
            clips: vec![Clip::UNCLIPPED],
            transforms: vec![Transform::IDENTITY],
            background,
        }
    }

    /// Resolves the effective window-space clip rectangle for `id`, or `None` if unclipped.
    #[must_use]
    pub fn clip_rect(&self, id: ClipId) -> Option<Rect> {
        self.clips.get(id.0 as usize).and_then(|c| c.bounds)
    }

    /// Resolves the cumulative translation offset for `id` (defaults to `Point::ZERO`).
    #[must_use]
    pub fn transform_offset(&self, id: TransformId) -> Point {
        self.transforms
            .get(id.0 as usize)
            .map_or(Point::ZERO, |t| t.translation)
    }

    /// Groups consecutive compatible commands into draw [`Batch`]es while preserving
    /// strict painter order for overlapping translucent primitives.
    #[must_use]
    pub fn batches(&self) -> Vec<Batch> {
        build_batches(&self.commands)
    }
}

/// Closure-scoped recorder producing an owned [`Scene`].
///
/// Using closures for [`SceneBuilder::with_clip`], [`SceneBuilder::with_transform`], and
/// [`SceneBuilder::with_layer`] structurally prevents unmatched push/pop leaks.
#[derive(Debug)]
pub struct SceneBuilder {
    commands: Vec<DrawCommand>,
    clips: Vec<Clip>,
    transforms: Vec<Transform>,
    background: Color,
    clip_stack: Vec<ClipId>,
    transform_stack: Vec<TransformId>,
    layer_stack: Vec<LayerId>,
    next_order: u32,
    resets: u32,
}

/// Opaque marker returned by [`SceneBuilder::begin_group`] and consumed by
/// [`SceneBuilder::end_group`].
#[derive(Debug, Clone, Copy)]
pub struct GroupMark {
    commands: usize,
    clips: usize,
    transforms: usize,
    clip_depth: usize,
    transform_depth: usize,
    layer_depth: usize,
    order: u32,
    resets: u32,
    context: FragmentContext,
}

/// The recording context a fragment was captured in. A fragment can only be re-inserted into
/// an identical context (see [`SceneBuilder::insert_fragment`]).
#[derive(Debug, Clone, Copy, PartialEq)]
struct FragmentContext {
    clip: Option<Rect>,
    translation: Point,
    layer: LayerId,
}

/// An owned, relocatable slice of recorded commands: everything one subtree drew between
/// [`SceneBuilder::begin_group`] and [`SceneBuilder::end_group`].
///
/// Clip and transform references are stored relative to the group (`0` = the enclosing clip or
/// transform at the insertion point, `n` = the `n`-th table entry the group created), so a
/// fragment can be re-inserted at any later point of any [`SceneBuilder`] whose active clip
/// rectangle, translation and layer equal those it was captured under. Fragments are
/// **not** translated: a subtree that moved must be re-recorded (`insert_fragment` refuses).
#[derive(Debug, Clone, PartialEq)]
pub struct SceneFragment {
    commands: Vec<DrawCommand>,
    clips: Vec<Clip>,
    transforms: Vec<Transform>,
    context: FragmentContext,
}

impl SceneFragment {
    /// Number of draw commands in the fragment.
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    /// `true` when the fragment holds no commands.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
}

impl Default for SceneBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl SceneBuilder {
    /// Creates a new builder with a transparent background.
    #[must_use]
    pub fn new() -> Self {
        Self::with_background(Color::TRANSPARENT)
    }

    /// Creates a new builder initialized with `background`.
    #[must_use]
    pub fn with_background(background: Color) -> Self {
        Self {
            commands: Vec::new(),
            clips: vec![Clip::UNCLIPPED],
            transforms: vec![Transform::IDENTITY],
            background,
            clip_stack: vec![ClipId(0)],
            transform_stack: vec![TransformId(0)],
            layer_stack: vec![LayerId::BASE],
            next_order: 0,
            resets: 0,
        }
    }

    /// Sets the clear background color for the resulting [`Scene`].
    pub fn set_background(&mut self, color: Color) -> &mut Self {
        self.background = color;
        self
    }

    /// Returns the currently active clip ID.
    #[must_use]
    pub fn current_clip(&self) -> ClipId {
        self.clip_stack.last().copied().unwrap_or(ClipId(0))
    }

    /// Returns the currently active transform ID.
    #[must_use]
    pub fn current_transform(&self) -> TransformId {
        self.transform_stack
            .last()
            .copied()
            .unwrap_or(TransformId(0))
    }

    /// Returns the currently active [`LayerId`].
    #[must_use]
    pub fn current_layer(&self) -> LayerId {
        self.layer_stack.last().copied().unwrap_or(LayerId::BASE)
    }

    /// Executes `draw` with an additional rectangular clip intersected with the current clip.
    ///
    /// `rect` is specified in the current local coordinate space (translated by the active
    /// transform). The previous clip is always restored when `draw` returns.
    pub fn with_clip<R>(&mut self, rect: Rect, draw: impl FnOnce(&mut Self) -> R) -> R {
        self.push_clip(rect);
        let result = draw(self);
        self.pop_clip();
        result
    }

    /// Imperative clip push used by [`crate::Canvas`]'s recording target, which mirrors the
    /// pixmap canvas push/pop API. Every push is matched by the canvas's own pop.
    pub(crate) fn push_clip(&mut self, rect: Rect) {
        let parent_id = self.current_clip();
        let offset = self.current_translation();
        let world_rect = if rect_is_finite(rect) && !rect.is_empty() && point_is_finite(offset) {
            Rect::new(
                rect.x + offset.x,
                rect.y + offset.y,
                rect.width,
                rect.height,
            )
        } else {
            Rect::ZERO
        };

        let parent_bounds = self.clips.get(parent_id.0 as usize).and_then(|c| c.bounds);
        let effective = match parent_bounds {
            Some(parent_rect) => parent_rect.intersection(&world_rect).unwrap_or(Rect::ZERO),
            None => world_rect,
        };

        let id = ClipId(self.clips.len() as u32);
        self.clips.push(Clip {
            bounds: Some(effective),
            parent: Some(parent_id),
        });
        self.clip_stack.push(id);
    }

    /// Restores the clip active before the matching [`SceneBuilder::push_clip`].
    pub(crate) fn pop_clip(&mut self) {
        if self.clip_stack.len() > 1 {
            self.clip_stack.pop();
        }
    }

    /// Discards every recorded command and sets a new background, mirroring a full-surface
    /// overwrite of a pixmap.
    pub(crate) fn reset(&mut self, background: Color) {
        self.commands.clear();
        self.background = background;
        self.resets = self.resets.wrapping_add(1);
    }

    /// Executes `draw` with an additional 2D translation composed onto the current transform.
    ///
    /// The previous transform is always restored when `draw` returns.
    pub fn with_transform<R>(
        &mut self,
        translation: Point,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let parent_id = self.current_transform();
        let base = self.current_translation();
        let combined = if point_is_finite(translation) {
            Point::new(base.x + translation.x, base.y + translation.y)
        } else {
            base
        };

        let id = TransformId(self.transforms.len() as u32);
        self.transforms.push(Transform {
            translation: combined,
            parent: Some(parent_id),
        });
        self.transform_stack.push(id);
        let result = draw(self);
        self.transform_stack.pop();
        result
    }

    /// Executes `draw` targeting Z-ordering `layer`, restoring the previous layer afterward.
    pub fn with_layer<R>(&mut self, layer: LayerId, draw: impl FnOnce(&mut Self) -> R) -> R {
        self.layer_stack.push(layer);
        let result = draw(self);
        self.layer_stack.pop();
        result
    }

    /// Records a rounded rectangle primitive (fill and/or inner-aligned border).
    pub fn quad(&mut self, quad: Quad) {
        self.push_primitive(Primitive::Quad(quad));
    }

    /// Records a soft drop shadow primitive.
    pub fn shadow(&mut self, shadow: Shadow) {
        self.push_primitive(Primitive::Shadow(shadow));
    }

    /// Convenience helper recording a theme-calibrated elevation shadow (`level` in `1..=4`).
    pub fn elevation_shadow(&mut self, rect: Rect, radii: CornerRadii, level: u8, mode: ThemeMode) {
        self.shadow(Shadow::elevation(rect, radii, level, mode));
    }

    /// Convenience helper expanding an accessible focus ring (`offset` gap, `width` stroke)
    /// into an ordinary stroked [`Quad`] primitive so CPU and GPU backends share exact geometry.
    pub fn focus_ring(
        &mut self,
        rect: Rect,
        radii: CornerRadii,
        width: f32,
        offset: f32,
        color: Color,
    ) {
        if !rect_is_finite(rect)
            || rect.is_empty()
            || !width.is_finite()
            || width <= 0.0
            || !offset.is_finite()
            || color.a == 0
        {
            self.quad(Quad::stroked(Rect::ZERO, CornerRadii::ZERO, color, 0.0));
            return;
        }
        let expansion = offset + width;
        let outer = rect.inflate(expansion);
        let outer_radii = CornerRadii {
            top_left: (radii.top_left + expansion).max(0.0),
            top_right: (radii.top_right + expansion).max(0.0),
            bottom_right: (radii.bottom_right + expansion).max(0.0),
            bottom_left: (radii.bottom_left + expansion).max(0.0),
        };
        self.quad(Quad::stroked(outer, outer_radii, color, width));
    }

    /// Records a single-line owned text run.
    pub fn text(&mut self, run: TextRun) {
        self.push_primitive(Primitive::TextRun(run));
    }

    /// Records an anti-aliased line segment.
    pub fn line(&mut self, line: LinePrim) {
        self.push_primitive(Primitive::Line(line));
    }

    /// Records an anti-aliased filled circle.
    pub fn circle(&mut self, circle: CirclePrim) {
        self.push_primitive(Primitive::Circle(circle));
    }

    /// Records a textured RGBA8 image quad.
    pub fn image(&mut self, image: ImagePrim) {
        self.push_primitive(Primitive::Image(image));
    }

    fn fragment_context(&self) -> FragmentContext {
        FragmentContext {
            clip: self
                .clips
                .get(self.current_clip().0 as usize)
                .and_then(|c| c.bounds),
            translation: self.current_translation(),
            layer: self.current_layer(),
        }
    }

    /// Starts capturing the commands recorded until the matching [`SceneBuilder::end_group`].
    #[must_use]
    pub fn begin_group(&self) -> GroupMark {
        GroupMark {
            commands: self.commands.len(),
            clips: self.clips.len(),
            transforms: self.transforms.len(),
            clip_depth: self.clip_stack.len(),
            transform_depth: self.transform_stack.len(),
            layer_depth: self.layer_stack.len(),
            order: self.next_order,
            resets: self.resets,
            context: self.fragment_context(),
        }
    }

    /// Captures everything recorded since `mark` as an owned [`SceneFragment`].
    ///
    /// Returns `None` when the group is not capturable: the surface was cleared inside it or
    /// the clip/transform/layer stacks are not balanced.
    #[must_use]
    pub fn end_group(&self, mark: GroupMark) -> Option<SceneFragment> {
        if self.resets != mark.resets
            || self.clip_stack.len() != mark.clip_depth
            || self.transform_stack.len() != mark.transform_depth
            || self.layer_stack.len() != mark.layer_depth
            || self.commands.len() < mark.commands
        {
            return None;
        }
        let rel_clip = |id: ClipId| {
            ClipId(if (id.0 as usize) < mark.clips {
                0
            } else {
                id.0 - mark.clips as u32 + 1
            })
        };
        let rel_transform = |id: TransformId| {
            TransformId(if (id.0 as usize) < mark.transforms {
                0
            } else {
                id.0 - mark.transforms as u32 + 1
            })
        };
        let commands = self.commands[mark.commands..]
            .iter()
            .map(|c| DrawCommand {
                clip: rel_clip(c.clip),
                transform: rel_transform(c.transform),
                order: c.order.wrapping_sub(mark.order),
                ..c.clone()
            })
            .collect();
        let clips = self.clips[mark.clips..]
            .iter()
            .map(|c| Clip {
                bounds: c.bounds,
                parent: c.parent.map(rel_clip),
            })
            .collect();
        let transforms = self.transforms[mark.transforms..]
            .iter()
            .map(|t| Transform {
                translation: t.translation,
                parent: t.parent.map(rel_transform),
            })
            .collect();
        Some(SceneFragment {
            commands,
            clips,
            transforms,
            context: mark.context,
        })
    }

    /// Re-inserts a captured fragment at the current position, remapping clip, transform and
    /// order indices. Returns `false` (recording nothing) when the active clip rectangle,
    /// translation or layer differ from those the fragment was captured under, in which case
    /// the caller must record the subtree again.
    pub fn insert_fragment(&mut self, fragment: &SceneFragment) -> bool {
        if fragment.context != self.fragment_context() {
            return false;
        }
        let outer_clip = self.current_clip();
        let outer_transform = self.current_transform();
        let clip_base = self.clips.len() as u32;
        let transform_base = self.transforms.len() as u32;
        let map_clip = |id: ClipId| {
            if id.0 == 0 {
                outer_clip
            } else {
                ClipId(clip_base + id.0 - 1)
            }
        };
        let map_transform = |id: TransformId| {
            if id.0 == 0 {
                outer_transform
            } else {
                TransformId(transform_base + id.0 - 1)
            }
        };
        for clip in &fragment.clips {
            self.clips.push(Clip {
                bounds: clip.bounds,
                parent: clip.parent.map(map_clip),
            });
        }
        for transform in &fragment.transforms {
            self.transforms.push(Transform {
                translation: transform.translation,
                parent: transform.parent.map(map_transform),
            });
        }
        let base = self.next_order;
        let mut highest = 0;
        for command in &fragment.commands {
            highest = highest.max(command.order.saturating_add(1));
            self.commands.push(DrawCommand {
                clip: map_clip(command.clip),
                transform: map_transform(command.transform),
                order: base.saturating_add(command.order),
                ..command.clone()
            });
        }
        self.next_order = base.saturating_add(highest);
        true
    }

    /// Finalizes recording and returns an owned [`Scene`] ordered by `(layer, order)`.
    #[must_use]
    pub fn finish(mut self) -> Scene {
        self.commands.sort_by_key(|cmd| (cmd.layer, cmd.order));
        Scene {
            commands: self.commands,
            clips: self.clips,
            transforms: self.transforms,
            background: self.background,
        }
    }

    fn current_translation(&self) -> Point {
        let id = self.current_transform();
        self.transforms
            .get(id.0 as usize)
            .map_or(Point::ZERO, |t| t.translation)
    }

    fn push_primitive(&mut self, primitive: Primitive) {
        let clip = self.current_clip();
        let transform = self.current_transform();
        let layer = self.current_layer();
        let offset = self.current_translation();

        let local_bounds = primitive.visual_bounds();
        let world_bounds = translate_rect(local_bounds, offset);
        let clipped_bounds = match self.clips.get(clip.0 as usize).and_then(|c| c.bounds) {
            Some(clip_rect) => world_bounds.intersection(&clip_rect).unwrap_or(Rect::ZERO),
            None => world_bounds,
        };

        let order = self.next_order;
        self.next_order = self.next_order.saturating_add(1);

        self.commands.push(DrawCommand {
            primitive,
            bounds: clipped_bounds,
            clip,
            transform,
            layer,
            order,
        });
    }
}
