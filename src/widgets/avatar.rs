//! Deterministic initials, OKLCH tints and shape-coded presence.
use super::{ContentFit, badge::Tone, label};
use crate::{
    AccessRole, CornerRadii, FontWeight, Semantics, font::measure_text, scene::ImageData,
    untrusted::display_text,
};
use crate::{
    Canvas, Color, Constraints, Event, EventResponse, LayoutNode, Oklch, Point, Rect, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole,
};
use std::sync::Arc;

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
    status_label: Option<String>,
    image: Option<Arc<ImageData>>,
    image_key: WidgetId,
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
            status_label: None,
            image: None,
            image_key: WidgetId::next(),
        }
    }
    /// Uses a shared decoded image in place of the initials.
    #[must_use]
    pub fn with_image(mut self, image: Arc<ImageData>) -> Self {
        self.set_image(Some(image));
        self
    }
    /// Replaces the picture without changing layout. An empty picture restores the initials.
    pub fn set_image(&mut self, image: Option<Arc<ImageData>>) {
        self.image = image.filter(|data| !data.is_empty());
    }
    /// Identifies this binding of the face to a person. Save it with a photo request.
    #[must_use]
    pub fn image_key(&self) -> WidgetId {
        self.image_key
    }
    /// Applies a background result only if the row still shows the requested person.
    pub fn set_image_for(&mut self, key: WidgetId, image: Option<Arc<ImageData>>) -> bool {
        if self.image_key != key {
            return false;
        }
        self.set_image(image);
        true
    }
    /// Reuses the control for a different person, even one with the same name.
    /// Clears the previous picture and presence and retires outstanding photo requests.
    pub fn set_identity(&mut self, name: impl Into<String>) {
        self.name = name.into();
        self.initials = avatar_initials(&self.name);
        self.image_key = WidgetId::next();
        self.image = None;
        self.status = None;
        self.status_label = None;
    }
    /// Chooses a spoken description for the presence shape.
    #[must_use]
    pub fn with_status_label(mut self, label: impl Into<String>) -> Self {
        self.status_label = Some(label.into());
        self
    }
    // A cloned suggestion shares photo pixels but owns a new node and photo binding.
    fn letter_size(&self, t: &Theme) -> f32 {
        match self.size {
            AvatarSize::Sm => t.type_scale.label,
            AvatarSize::Md => t.type_scale.copy,
            AvatarSize::Lg => t.type_scale.heading,
        }
    }
    fn paint_face(&self, letters: &str, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.bounds;
        c.fill_circle(r.center(), r.width * 0.5, avatar_tint(&self.name, t));
        if let Some(image) = &self.image {
            let natural = Size::new(image.width() as f32, image.height() as f32);
            c.draw_shared_image(
                image,
                ContentFit::Cover.bounds(natural, r),
                r,
                CornerRadii::all(r.width * 0.5),
                1.,
            );
        } else {
            label(c, r, letters, self.letter_size(t), p.text, true);
        }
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
    pub(super) fn duplicate(&self) -> Self {
        Self {
            size: self.size,
            status: self.status,
            status_label: self.status_label.clone(),
            image: self.image.clone(),
            ..Self::new(&self.name)
        }
    }
    pub(super) fn layout_row(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.size = if ctx.compact {
            AvatarSize::Lg
        } else {
            AvatarSize::Md
        };
        self.layout(r, ctx)
    }
    pub(super) fn presence(&self) -> Option<String> {
        self.status.map(|_| self.description())
    }
    fn description(&self) -> String {
        self.status_label
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.status.map_or_else(String::new, |s| format!("{s:?}")))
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
    pub(super) fn bounds(&self) -> Rect {
        self.bounds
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
        // Images are leaves in the accessibility tree. Include presence in the
        // image name so the shape does not need a second reading stop.
        let name = if self.status.is_some() {
            format!("{}, {}", self.name, self.description())
        } else {
            self.name.clone()
        };
        let mut n = LayoutNode::new(self.id, &self.name, WidgetRole::Surface, self.bounds)
            .with_semantics(
                Semantics::new(AccessRole::Image).named(display_text(&name).into_owned()),
            )
            .with_contrast(t.palette.text, avatar_tint(&self.name, t), false);
        if let Some(status) = self.status {
            n.children.push(
                LayoutNode::new(
                    self.image_key,
                    self.description(),
                    WidgetRole::Surface,
                    self.marker(t),
                )
                .with_contrast(status.color(t), t.palette.bg, true),
            );
        }
        n
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.paint_face(&self.initials, c, ctx);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

/// Two overlapping faces with a single accessible group name. Use a plain
/// [`Avatar`] for one member. The enclosing row owns any interaction.
#[derive(Debug)]
pub struct AvatarPair {
    id: WidgetId,
    members: [Avatar; 2],
    label: Option<String>,
}
impl AvatarPair {
    // Overlap by one eighth of a face, keeping both initials legible.
    const WIDTH_RATIO: f32 = 1.875;
    /// Draws the second member in front. Both use the first member's size.
    pub fn new(first: Avatar, mut second: Avatar) -> Self {
        second.size = first.size;
        Self {
            id: WidgetId::next(),
            members: [first, second],
            label: None,
        }
    }
    pub(super) fn duplicate(&self) -> Self {
        let [a, b] = &self.members;
        Self {
            label: self.label.clone(),
            ..Self::new(a.duplicate(), b.duplicate())
        }
    }
    /// Names the group instead of reading the members in order.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Sets both face diameters.
    #[must_use]
    pub fn with_size(mut self, size: AvatarSize) -> Self {
        for face in &mut self.members {
            face.size = size;
        }
        self
    }
    /// Access a member for a late photo or identity change, back face first.
    pub fn member_mut(&mut self, index: usize) -> Option<&mut Avatar> {
        self.members.get_mut(index)
    }
    fn diameter(&self, room: Size, ctx: &UiContext<'_>) -> f32 {
        let available = Size::new(room.width / Self::WIDTH_RATIO, room.height);
        let face = self.members[0].measure(Constraints::loose(available), ctx);
        face.width.min(face.height)
    }
}
impl Widget for AvatarPair {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let d = self.diameter(Size::new(c.max_width, c.max_height), ctx);
        c.constrain(Size::new(d * Self::WIDTH_RATIO, d))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let d = self.diameter(r.size(), ctx);
        let w = d * Self::WIDTH_RATIO;
        let bounds = Rect::new(r.center().x - w / 2., r.center().y - d / 2., w, d);
        let [back, front] = &mut self.members;
        back.layout(Rect::new(bounds.x, bounds.y, d, d), ctx);
        front.layout(Rect::new(bounds.right() - d, bounds.y, d, d), ctx);
        let label = self
            .label
            .clone()
            .unwrap_or_else(|| format!("{} and {}", back.name, front.name));
        let name = display_text(&label);
        LayoutNode::new(self.id, name.as_ref(), WidgetRole::Surface, bounds)
            .with_semantics(Semantics::new(AccessRole::Image).named(name.as_ref()))
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let [back, front] = &self.members;
        // Small faces have room for one letter beside the face in front, both then show one.
        let tight = self.members.iter().any(|face| {
            let size = face.letter_size(ctx.theme);
            let letters = measure_text(&face.initials, size, FontWeight::Regular).width;
            face.image.is_none() && letters > face.bounds.width * 0.7
        });
        let letters = |face: &Avatar| {
            let count = if tight { 1 } else { usize::MAX };
            face.initials.chars().take(count).collect::<String>()
        };
        back.paint_face(&letters(back), c, ctx);
        let r = front.bounds;
        c.fill_circle(
            r.center(),
            r.width / 2. + ctx.theme.border_width(),
            ctx.theme.palette.bg,
        );
        front.paint_face(&letters(front), c, ctx);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
