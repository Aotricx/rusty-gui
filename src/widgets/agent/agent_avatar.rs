//! Deterministic generative avatars for agents.
use crate::{
    AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, LayoutNode, Point, Rect,
    Semantics, Size, Theme, UiContext, Widget, WidgetId, WidgetRole, data_color,
    widgets::{
        AvatarSize,
        activity::{ActivityState, draw_status},
        data_viz::arc,
    },
};

/// Number of cells along each side of the generated pattern.
pub const PATTERN_CELLS: usize = 5;

/// 5×5 mirrored pattern for `seed`. Cells are `0` (empty), `1` (primary hue) or `2` (secondary).
/// The result is a pure function of the seed, so the same name always yields the same face.
#[must_use]
pub fn agent_avatar_pattern(seed: &str) -> [[u8; PATTERN_CELLS]; PATTERN_CELLS] {
    let mut h = seed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    // Finalizer spreads short seeds across all bits.
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    let mut grid = [[0_u8; PATTERN_CELLS]; PATTERN_CELLS];
    let half = PATTERN_CELLS.div_ceil(2);
    let mut bits = h;
    for row in grid.iter_mut() {
        for x in 0..half {
            let v = match bits & 3 {
                0 | 1 => 0,
                2 => 1,
                _ => 2,
            };
            bits >>= 2;
            row[x] = v;
            row[PATTERN_CELLS - 1 - x] = v;
        }
    }
    if grid.iter().flatten().all(|v| *v == 0) {
        grid[PATTERN_CELLS / 2][PATTERN_CELLS / 2] = 1;
    }
    grid
}

/// Data-palette indices `(primary, secondary)` for `seed`; the two never coincide.
#[must_use]
pub fn agent_avatar_hues(seed: &str) -> (usize, usize) {
    let h = seed.bytes().fold(0x811c_9dc5_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(0x0100_0193)
    });
    let a = (h % 8) as usize;
    let b = (a + 3 + ((h >> 8) % 3) as usize) % 8;
    (a, b)
}

/// A generated circular avatar with an optional agent status ring and glyph.
#[derive(Debug)]
pub struct AgentAvatar {
    id: WidgetId,
    bounds: Rect,
    seed: String,
    name: String,
    size: AvatarSize,
    status: Option<ActivityState>,
}
impl AgentAvatar {
    /// Creates an avatar whose look is derived from `seed`; the seed is also the accessible name.
    #[must_use]
    pub fn new(seed: impl Into<String>) -> Self {
        let seed = seed.into();
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            name: seed.clone(),
            seed,
            size: AvatarSize::Md,
            status: None,
        }
    }
    /// Overrides the accessible name without changing the look.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
    /// Chooses the diameter: 32, 48 or 64 logical pixels.
    #[must_use]
    pub fn with_size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }
    /// Shows agent status as a coded ring plus a glyph badge.
    #[must_use]
    pub fn with_status(mut self, status: ActivityState) -> Self {
        self.status = Some(status);
        self
    }
    /// Updates the status.
    pub fn set_status(&mut self, status: Option<ActivityState>) {
        self.status = status;
    }
    /// Seed used for generation.
    #[must_use]
    pub fn seed(&self) -> &str {
        &self.seed
    }
    /// The 5×5 cell pattern drawn for this avatar.
    #[must_use]
    pub fn pattern(&self) -> [[u8; PATTERN_CELLS]; PATTERN_CELLS] {
        agent_avatar_pattern(&self.seed)
    }
    fn diameter(&self, t: &Theme) -> f32 {
        match self.size {
            AvatarSize::Sm => t.control_heights.md,
            AvatarSize::Md => t.control_heights.xs * 2.,
            AvatarSize::Lg => t.spacing.s8 * 2.,
        }
    }
    fn accessible_name(&self) -> String {
        match self.status {
            Some(s) => format!("{}, {}", self.name, s.label().to_lowercase()),
            None => self.name.clone(),
        }
    }
}
impl Widget for AgentAvatar {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let d = self.diameter(ctx.theme);
        c.constrain(Size::new(d, d))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let d = self.diameter(t).min(r.width).min(r.height);
        self.bounds = Rect::new(r.center().x - d * 0.5, r.center().y - d * 0.5, d, d);
        let (a, _) = agent_avatar_hues(&self.seed);
        LayoutNode::new(
            self.id,
            self.accessible_name(),
            WidgetRole::Surface,
            self.bounds,
        )
        .with_contrast(data_color(t, a), t.palette.surface, true)
        .with_semantics(Semantics::new(AccessRole::Image).named(self.accessible_name()))
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.bounds;
        if r.is_empty() {
            return;
        }
        let center = r.center();
        let radius = r.width * 0.5;
        c.fill_circle(center, radius, p.surface);
        c.stroke_rounded_rect(r, CornerRadii::all(radius), t.focus_width * 0.5, p.border);
        let (ha, hb) = agent_avatar_hues(&self.seed);
        let colors = [data_color(t, ha), data_color(t, hb)];
        let grid = self.pattern();
        let cell = r.width * 0.15;
        let gap = r.width * 0.025;
        let pitch = cell + gap;
        let origin = Point::new(
            center.x - pitch * PATTERN_CELLS as f32 * 0.5 + gap * 0.5,
            center.y - pitch * PATTERN_CELLS as f32 * 0.5 + gap * 0.5,
        );
        let corner = CornerRadii::all(t.radii.xs.min(cell * 0.4));
        for (y, row) in grid.iter().enumerate() {
            for (x, v) in row.iter().enumerate() {
                if *v == 0 {
                    continue;
                }
                let cr = Rect::new(
                    origin.x + x as f32 * pitch,
                    origin.y + y as f32 * pitch,
                    cell,
                    cell,
                );
                let d = ((cr.center().x - center.x).powi(2) + (cr.center().y - center.y).powi(2))
                    .sqrt();
                if d + cell * 0.5 > radius - t.focus_width {
                    continue;
                }
                c.fill_rounded_rect(cr, corner, colors[usize::from(*v - 1)]);
            }
        }
        if let Some(state) = self.status {
            // Ring coding: solid = running/finished, dashed = waiting on you, dotted = queued.
            let ink = match state {
                ActivityState::Idle | ActivityState::Queued => p.muted,
                ActivityState::Working => p.accent_ink,
                ActivityState::NeedsInput => p.warning,
                ActivityState::Done => p.success,
                ActivityState::Failed => p.danger,
            };
            let ring = r.inflate(-t.focus_width * 0.5);
            let (segments, fill) = match state {
                ActivityState::Idle => (0, 0.),
                ActivityState::Queued => (16, 0.35),
                ActivityState::NeedsInput => (8, 0.6),
                _ => (1, 1.),
            };
            for i in 0..segments {
                let start = i as f32 / segments as f32;
                let seg = Rect::new(ring.x, ring.y, ring.width, ring.height);
                arc(c, seg, t.focus_width, start, fill / segments as f32, ink);
            }
            let badge = t.spacing.s2;
            let at = Point::new(r.right() - badge * 0.75, r.bottom() - badge * 0.75);
            c.fill_circle(at, badge, p.surface);
            draw_status(c, at, state, false, t);
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
