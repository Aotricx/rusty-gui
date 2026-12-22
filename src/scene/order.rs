//! Z-order independent batching: every primitive gets the lowest *level* that still draws above
//! every earlier primitive it overlaps, so primitives of one level never overlap and may be
//! drawn in any order (or as a single instanced draw) without changing a pixel.
//!
//! This is the same idea as GPUI's `BoundsTree`, implemented in house with a uniform grid
//! index. Both the CPU renderer and the GPU backends consume the resulting [`RenderPlan`], so
//! the reordering semantics are shared.

use std::ops::Range;

use crate::geometry::Rect;
use crate::scene::batch::{PipelineKind, batch_key_for};
use crate::scene::primitive::{TextureId, rect_is_finite};
use crate::scene::recorder::{DrawCommand, Scene};

/// Logical-pixel margin added around bounds for overlap tests, covering anti-aliasing fringes
/// and sub-pixel rounding so "non-overlapping" is conservative.
const OVERLAP_MARGIN: f32 = 1.0;

/// Edge length of one grid cell in logical pixels.
const CELL: f32 = 64.0;

/// Rectangles covering more cells than this live in a flat "large" list instead of the grid.
const MAX_CELLS_PER_ENTRY: usize = 24;

/// Upper bound on grid cells; larger scenes fall back to a coarser cell size.
const MAX_GRID_CELLS: usize = 1 << 18;

fn overlap(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

/// Spatial index of already-placed rectangles, each tagged with its level, answering
/// "what is the highest level among rectangles overlapping this one?".
#[derive(Debug)]
pub struct BoundsIndex {
    origin_x: f32,
    origin_y: f32,
    cell: f32,
    cols: usize,
    rows: usize,
    cells: Vec<Vec<(Rect, u32, u32)>>,
    large: Vec<(Rect, u32, u32)>,
}

impl BoundsIndex {
    /// Creates an index able to hold rectangles inside `extent`. Rectangles outside the extent
    /// are clamped onto its border cells, which stays correct (only slower).
    #[must_use]
    pub fn new(extent: Rect) -> Self {
        let extent = if rect_is_finite(extent) && !extent.is_empty() {
            extent
        } else {
            Rect::new(0.0, 0.0, 1.0, 1.0)
        };
        let mut cell = CELL;
        let (cols, rows) = loop {
            let cols = (extent.width / cell).ceil().max(1.0) as usize;
            let rows = (extent.height / cell).ceil().max(1.0) as usize;
            if cols.saturating_mul(rows) <= MAX_GRID_CELLS {
                break (cols, rows);
            }
            cell *= 2.0;
        };
        Self {
            origin_x: extent.x,
            origin_y: extent.y,
            cell,
            cols,
            rows,
            cells: vec![Vec::new(); cols * rows],
            large: Vec::new(),
        }
    }

    fn cell_range(&self, r: Rect) -> (usize, usize, usize, usize) {
        let to = |v: f32, origin: f32, n: usize| -> usize {
            (((v - origin) / self.cell).floor().max(0.0) as usize).min(n - 1)
        };
        (
            to(r.x, self.origin_x, self.cols),
            to(r.y, self.origin_y, self.rows),
            to(r.right(), self.origin_x, self.cols),
            to(r.bottom(), self.origin_y, self.rows),
        )
    }

    /// Highest level among stored rectangles overlapping `rect`, or `None` when none do.
    #[must_use]
    pub fn max_level_overlapping(&self, rect: Rect) -> Option<u32> {
        let mut best: Option<u32> = None;
        let mut consider = |(r, level, _): &(Rect, u32, u32)| {
            if best.is_none_or(|b| *level > b) && overlap(*r, rect) {
                best = Some(*level);
            }
        };
        self.large.iter().for_each(&mut consider);
        let (x0, y0, x1, y1) = self.cell_range(rect);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.cells[y * self.cols + x].iter().for_each(&mut consider);
            }
        }
        best
    }

    /// Calls `visit(id)` for every stored rectangle overlapping `rect`. An id may be visited
    /// more than once when its rectangle spans several grid cells.
    pub fn for_each_overlapping(&self, rect: Rect, mut visit: impl FnMut(u32)) {
        let mut consider = |(r, _, id): &(Rect, u32, u32)| {
            if overlap(*r, rect) {
                visit(*id);
            }
        };
        self.large.iter().for_each(&mut consider);
        let (x0, y0, x1, y1) = self.cell_range(rect);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.cells[y * self.cols + x].iter().for_each(&mut consider);
            }
        }
    }

    /// Stores `rect` at `level` under caller-chosen `id`.
    pub fn insert(&mut self, rect: Rect, level: u32, id: u32) {
        let (x0, y0, x1, y1) = self.cell_range(rect);
        if (x1 - x0 + 1) * (y1 - y0 + 1) > MAX_CELLS_PER_ENTRY {
            self.large.push((rect, level, id));
            return;
        }
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.cells[y * self.cols + x].push((rect, level, id));
            }
        }
    }
}

fn union_rect(acc: Option<Rect>, r: Rect) -> Rect {
    match acc {
        None => r,
        Some(e) => {
            let x0 = e.x.min(r.x);
            let y0 = e.y.min(r.y);
            Rect::new(
                x0,
                y0,
                e.right().max(r.right()) - x0,
                e.bottom().max(r.bottom()) - y0,
            )
        }
    }
}

fn draws(cmd: &DrawCommand) -> bool {
    rect_is_finite(cmd.bounds) && !cmd.bounds.is_empty()
}

/// Assigns every command its level (see module docs). Commands that draw nothing (empty or
/// non-finite bounds) get level `0` and never constrain others.
#[must_use]
pub fn assign_levels(commands: &[DrawCommand]) -> Vec<u32> {
    let mut extent: Option<Rect> = None;
    for cmd in commands {
        if rect_is_finite(cmd.bounds) && !cmd.bounds.is_empty() {
            extent = Some(match extent {
                None => cmd.bounds,
                Some(e) => {
                    let x0 = e.x.min(cmd.bounds.x);
                    let y0 = e.y.min(cmd.bounds.y);
                    let x1 = e.right().max(cmd.bounds.right());
                    let y1 = e.bottom().max(cmd.bounds.bottom());
                    Rect::new(x0, y0, x1 - x0, y1 - y0)
                }
            });
        }
    }
    let mut levels = vec![0; commands.len()];
    let Some(extent) = extent else {
        return levels;
    };
    let mut index = BoundsIndex::new(extent.inflate(OVERLAP_MARGIN));
    for (i, cmd) in commands.iter().enumerate() {
        if !rect_is_finite(cmd.bounds) || cmd.bounds.is_empty() {
            continue;
        }
        let rect = cmd.bounds.inflate(OVERLAP_MARGIN);
        let level = index.max_level_overlapping(rect).map_or(0, |l| l + 1);
        levels[i] = level;
        index.insert(rect, level, i as u32);
    }
    levels
}

type DrawKey = (DrawClass, Option<u64>);

/// Backend-neutral draw class: lines and circles share the analytical quad pipeline on GPUs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DrawClass {
    /// Quads, circles and lines.
    Quad,
    /// Soft shadows.
    Shadow,
    /// Glyph runs.
    Text,
    /// Textured images (one texture per batch).
    Image,
}

impl DrawClass {
    fn of(kind: PipelineKind) -> Self {
        match kind {
            PipelineKind::Quad
            | PipelineKind::Line
            | PipelineKind::Circle
            | PipelineKind::Polygon => Self::Quad,
            PipelineKind::Shadow => Self::Shadow,
            PipelineKind::Text => Self::Text,
            PipelineKind::Image | PipelineKind::Composite => Self::Image,
        }
    }
}

/// A run of commands in a [`RenderPlan`] that may be drawn as one instanced call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedBatch {
    /// Highest non-overlap level among the batch's commands.
    pub level: u32,
    /// Draw class shared by the batch.
    pub class: DrawClass,
    /// Bound texture for [`DrawClass::Image`] batches.
    pub texture: Option<TextureId>,
    /// Half-open range into [`RenderPlan::order`].
    pub range: Range<usize>,
}

/// Reordered draw plan for a [`Scene`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderPlan {
    /// Indices of commands that draw something, in draw order: a dependency-respecting
    /// schedule grouped by batch key.
    pub order: Vec<usize>,
    /// Level of each command, indexed by command index.
    pub levels: Vec<u32>,
    /// Batches covering `order` contiguously.
    pub batches: Vec<PlannedBatch>,
}

impl RenderPlan {
    /// Builds the plan for `commands`.
    ///
    /// Overlapping commands keep their painter order (an edge earlier -> later); the scheduler
    /// then repeatedly emits every *ready* command of one draw key before switching to the key
    /// with the most ready commands. Ready commands never overlap each other, so any order
    /// among them yields identical pixels.
    #[must_use]
    pub fn build(commands: &[DrawCommand]) -> Self {
        let n = commands.len();
        let keys: Vec<DrawKey> = commands
            .iter()
            .map(|c| {
                let key = batch_key_for(c);
                (DrawClass::of(key.pipeline), key.texture.map(|t| t.0))
            })
            .collect();

        // Levels and dependency edges from one pass over one bounds index.
        let mut extent: Option<Rect> = None;
        for cmd in commands.iter().filter(|c| draws(c)) {
            extent = Some(union_rect(extent, cmd.bounds));
        }
        let mut levels = vec![0u32; n];
        let mut succ: Vec<Vec<u32>> = vec![Vec::new(); n];
        let mut preds = vec![0u32; n];
        if let Some(extent) = extent {
            let mut index = BoundsIndex::new(extent.inflate(OVERLAP_MARGIN));
            let mut stamp = vec![u32::MAX; n];
            for (i, cmd) in commands.iter().enumerate() {
                if !draws(cmd) {
                    continue;
                }
                let rect = cmd.bounds.inflate(OVERLAP_MARGIN);
                let mut level = 0;
                index.for_each_overlapping(rect, |j| {
                    if stamp[j as usize] != i as u32 {
                        stamp[j as usize] = i as u32;
                        succ[j as usize].push(i as u32);
                        preds[i] += 1;
                        level = level.max(levels[j as usize] + 1);
                    }
                });
                levels[i] = level;
                index.insert(rect, level, i as u32);
            }
        }

        // Ready queues per key (keys are few; texture-keyed images may add some).
        let mut queues: Vec<(DrawKey, std::collections::VecDeque<usize>)> = Vec::new();
        let queue_of = |queues: &mut Vec<_>, key| -> usize {
            if let Some(pos) = queues.iter().position(|(k, _)| *k == key) {
                pos
            } else {
                queues.push((key, std::collections::VecDeque::new()));
                queues.len() - 1
            }
        };
        for i in 0..n {
            if draws(&commands[i]) && preds[i] == 0 {
                let q = queue_of(&mut queues, keys[i]);
                queues[q].1.push_back(i);
            }
        }
        let mut order = Vec::new();
        let mut batches: Vec<PlannedBatch> = Vec::new();
        let mut current: Option<usize> = None;
        loop {
            let q = match current.filter(|&q| !queues[q].1.is_empty()) {
                Some(q) => q,
                None => {
                    // Switch to the key with the most ready commands (ties: earliest paint).
                    let best = queues
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, v))| !v.is_empty())
                        .max_by_key(|(_, (_, v))| {
                            (v.len(), std::cmp::Reverse(v.front().copied().unwrap_or(0)))
                        })
                        .map(|(q, _)| q);
                    match best {
                        Some(q) => q,
                        None => break,
                    }
                }
            };
            if current != Some(q) {
                current = Some(q);
                let (class, texture) = queues[q].0;
                batches.push(PlannedBatch {
                    level: 0,
                    class,
                    texture: texture.map(TextureId),
                    range: order.len()..order.len(),
                });
            }
            let Some(i) = queues[q].1.pop_front() else {
                continue;
            };
            order.push(i);
            if let Some(batch) = batches.last_mut() {
                batch.range.end = order.len();
                batch.level = batch.level.max(levels[i]);
            }
            for &j in &succ[i] {
                let j = j as usize;
                preds[j] -= 1;
                if preds[j] == 0 {
                    let target = queue_of(&mut queues, keys[j]);
                    queues[target].1.push_back(j);
                }
            }
        }
        Self {
            order,
            levels,
            batches,
        }
    }

    /// Number of draw calls a GPU needs for this plan (one per batch, ignoring empty commands).
    #[must_use]
    pub fn draw_calls(&self) -> usize {
        self.batches.len()
    }
}

/// Draw calls needed when only *consecutive* compatible commands may merge (strict paint
/// order, no reordering), for comparison with [`RenderPlan::draw_calls`].
#[must_use]
pub fn sequential_draw_calls(commands: &[DrawCommand]) -> usize {
    let mut calls = 0;
    let mut last = None;
    for cmd in commands.iter().filter(|c| draws(c)) {
        let key = batch_key_for(cmd);
        let k = (DrawClass::of(key.pipeline), key.texture);
        if last != Some(k) {
            calls += 1;
            last = Some(k);
        }
    }
    calls
}

impl Scene {
    /// Builds the z-order independent [`RenderPlan`] for this scene.
    #[must_use]
    pub fn render_plan(&self) -> RenderPlan {
        RenderPlan::build(&self.commands)
    }
}
