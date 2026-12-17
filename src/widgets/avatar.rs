//! Deterministic initials, OKLCH tints and shape-coded presence.
use super::{badge::Tone, label};
use crate::{
    Canvas, Color, Constraints, Event, EventResponse, LayoutNode, Oklch, Point, Rect, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole,
};

/// Uppercase first and last initials, or a question mark for a blank name.
pub fn avatar_initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let Some(first) = words.next() else {
        return "?".into();
    };
    [Some(first), words.next_back()]
        .into_iter()
        .flatten()
        .filter_map(|s| s.chars().next())
        .filter_map(|c| c.to_uppercase().next())
        .collect()
}
/// Maps a UTF-8 seed through FNV-1a to a hue, retaining theme text contrast.
pub fn avatar_tint(seed: &str, theme: &Theme) -> Color {
    let hash = seed.bytes().fold(0x811c9dc5_u32, |hash, b| {
        (hash ^ u32::from(b)).wrapping_mul(0x01000193)
    });
    let p = &theme.palette;
    let l = p.neutral_scale.step(5).to_oklch().l;
    let chroma = p.accent.to_oklch().c;
    let tint = Color::from_oklch(Oklch::new(l, chroma, (hash % 360) as f32));
    for i in 0..=10 {
        let bg = tint.mix(p.surface, i as f32 / 10.);
        if bg.contrast_ratio(p.text) >= 4.5 {
            return bg;
        }
    }
    p.surface
}
/// Avatar diameter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AvatarSize {
    /// 24 logical pixels.
    Sm,
    /// 32 logical pixels.
    #[default]
    Md,
    /// 48 logical pixels.
    Lg,
}
/// Presence encoded by both silhouette and color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AvatarStatus {
    /// Solid disk.
    Online,
    /// Crescent.
    Idle,
    /// Disk with a horizontal bar.
    Busy,
    /// Hollow ring.
    Offline,
}
impl AvatarStatus {
    fn color(self, t: &Theme) -> Color {
        match self {
            Self::Online => Tone::Success,
            Self::Idle => Tone::Warning,
            Self::Busy => Tone::Danger,
            Self::Offline => Tone::Neutral,
        }
        .color(t)
    }
}
/// Circular monogram with optional status.
#[derive(Debug)]
pub struct Avatar {
    id: WidgetId,
    bounds: Rect,
    name: String,
    initials: String,
    size: AvatarSize,
    status: Option<AvatarStatus>,
}
impl Avatar {
    /// Creates a medium avatar using the full name as the tint seed.
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            initials: avatar_initials(&name),
            name,
            size: AvatarSize::Md,
            status: None,
        }
    }
    /// Chooses the diameter.
    #[must_use]
    pub fn with_size(mut self, size: AvatarSize) -> Self {
        self.size = size;
        self
    }
    /// Shows the specified presence.
    #[must_use]
    pub fn with_status(mut self, status: AvatarStatus) -> Self {
        self.status = Some(status);
        self
    }
    fn marker(&self, t: &Theme) -> Rect {
        let r = self.bounds;
        let d = match self.size {
            AvatarSize::Sm => t.spacing.s1_5,
            AvatarSize::Md => t.spacing.s2 + t.spacing.s0_5,
            AvatarSize::Lg => t.spacing.s3,
        }
        .min(r.width);
        Rect::new(r.right() - d, r.bottom() - d, d, d)
    }
}
impl Widget for Avatar {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let d = match self.size {
            AvatarSize::Sm => t.control_heights.xs,
            AvatarSize::Md => t.control_heights.md,
            AvatarSize::Lg => t.control_heights.xs * 2.,
        };
        c.constrain(Size::new(d, d))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let size = self.measure(Constraints::loose(r.size()), ctx);
        let d = size.width.min(size.height);
        self.bounds = Rect::new(r.center().x - d * 0.5, r.center().y - d * 0.5, d, d);
        let mut n = LayoutNode::new(self.id, &self.name, WidgetRole::Surface, self.bounds)
            .with_contrast(t.palette.text, avatar_tint(&self.name, t), false);
        if let Some(status) = self.status {
            n.children.push(
                LayoutNode::new(
                    self.id,
                    format!("{status:?}"),
                    WidgetRole::Surface,
                    self.marker(t),
                )
                .with_contrast(status.color(t), t.palette.bg, true),
            );
        }
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.bounds;
        c.fill_circle(r.center(), r.width * 0.5, avatar_tint(&self.name, t));
        let size = match self.size {
            AvatarSize::Sm => t.type_scale.label,
            AvatarSize::Md => t.type_scale.copy,
            AvatarSize::Lg => t.type_scale.heading,
        };
        label(c, r, &self.initials, size, p.text, true);
        if let Some(status) = self.status {
            let b = self.marker(t);
            let center = b.center();
            let radius = b.width * 0.5;
            c.fill_circle(center, radius + t.focus_width, p.bg);
            c.fill_circle(center, radius, status.color(t));
            match status {
                AvatarStatus::Online => {}
                AvatarStatus::Idle => c.fill_circle(
                    Point::new(center.x - radius * 0.4, center.y - radius * 0.4),
                    radius * 0.8,
                    p.bg,
                ),
                AvatarStatus::Busy => c.fill_rect(
                    Rect::new(
                        center.x - radius * 0.65,
                        center.y - t.focus_width * 0.5,
                        radius * 1.3,
                        t.focus_width,
                    ),
                    p.bg,
                ),
                AvatarStatus::Offline => c.fill_circle(center, radius - t.focus_width, p.bg),
            }
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
