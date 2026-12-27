//! Host-resolved images with per-request identity.
use super::{
    ActionStrip, ContentFit, Image, Text,
    card::{child_ctx, full},
};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    Insets, LayoutNode, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    scene::ImageData, untrusted::display_text,
};
use std::sync::Arc;

/// Opaque ticket for one load attempt. A new source or retry gets a fresh ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PictureToken(WidgetId);

/// Result delivered by the host. No address is resolved by the widget.
pub enum ImageState {
    /// The host is still loading the image.
    Loading,
    /// Successfully decoded pixels.
    Ready(Arc<ImageData>),
    /// Temporary failure, with a retry action.
    Retryable,
    /// Permanent failure, with only the alternative description.
    Unavailable,
}

/// Requested host work, tagged with the corresponding picture generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureAction {
    /// Load the same source again and reply to this new token.
    Retry(PictureToken),
    /// Open the current image.
    Open(PictureToken),
    /// Copy the current image.
    Copy(PictureToken),
}

/// An image with a reserved loading area, alternative text and host actions.
/// Give the host [Self::token] when starting work and check [Self::set_state]
/// before accepting a response. Hosts own paste, storage and address policy.
pub struct PictureBlock {
    id: WidgetId,
    key: String,
    alt: String,
    token: PictureToken,
    state: ImageState,
    removed: bool,
    image: Option<Image>,
    caption: Text,
    show_caption: bool,
    message: Text,
    actions: ActionStrip,
    pending: Option<PictureAction>,
    frame: Rect,
    max_height: Option<f32>,
    upscale: bool,
}

impl PictureBlock {
    /// Create a pending image with an opaque host key and alternative description.
    pub fn new(key: impl Into<String>, alt: impl AsRef<str>) -> Self {
        let alt = display_text(alt.as_ref());
        let alt = if alt.trim().is_empty() {
            "Picture"
        } else {
            alt.as_ref()
        };
        Self {
            id: WidgetId::next(),
            key: key.into(),
            alt: alt.to_owned(),
            token: PictureToken(WidgetId::next()),
            state: ImageState::Loading,
            removed: false,
            image: None,
            show_caption: false,
            caption: Text::new(alt).ellipsis(true).center_single_line(),
            message: Text::new("Loading picture…")
                .weight(FontWeight::Medium)
                .center_single_line(),
            actions: ActionStrip::new(),
            pending: None,
            frame: Rect::ZERO,
            max_height: None,
            upscale: false,
        }
    }

    /// Maximum height of the image itself, in logical pixels.
    #[must_use]
    pub fn with_max_height(mut self, height: f32) -> Self {
        if height.is_finite() && height > 0. {
            self.max_height = Some(height);
        }
        self
    }

    /// Permit enlargement of small pictures. Defaults to scale-down only.
    #[must_use]
    pub fn with_upscaling(mut self, allow: bool) -> Self {
        self.upscale = allow;
        if let Some(image) = self.image.take() {
            self.image = Some(image.with_fit(self.fit()));
        }
        self
    }

    fn fit(&self) -> ContentFit {
        if self.upscale {
            ContentFit::Contain
        } else {
            ContentFit::ScaleDown
        }
    }

    /// Key supplied by the host.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Current generation, unique even between widgets for the same key.
    pub fn token(&self) -> PictureToken {
        self.token
    }

    /// Change the source or document and invalidate outstanding requests.
    pub fn set_source(&mut self, key: impl Into<String>, alt: impl AsRef<str>) -> PictureToken {
        let next = Self::new(key, alt);
        *self = Self {
            id: self.id,
            max_height: self.max_height,
            upscale: self.upscale,
            ..next
        };
        self.token
    }

    /// Stop accepting responses and clear the image and pending actions.
    pub fn remove(&mut self) {
        self.removed = true;
        self.token = PictureToken(WidgetId::next());
        self.state = ImageState::Unavailable;
        self.image = None;
        self.pending = None;
        self.actions = ActionStrip::new();
    }

    /// Resolve a pending request once. Returns false after replacement, removal
    /// or an earlier terminal response to the same request.
    pub fn set_state(&mut self, token: PictureToken, state: ImageState) -> bool {
        if self.removed || self.token != token || !matches!(self.state, ImageState::Loading) {
            return false;
        }
        self.pending = None;
        match &state {
            ImageState::Ready(data) if data.is_empty() => {
                return self.set_state(token, ImageState::Unavailable);
            }
            ImageState::Ready(data) => {
                self.image = Some(
                    Image::new(data.clone())
                        .with_fit(self.fit())
                        .with_alt(&self.alt),
                );
                self.actions = ActionStrip::new()
                    .action("open", "Open", None, false)
                    .action("copy", "Copy", None, false);
            }
            ImageState::Retryable => {
                self.message.set_text("Could not load picture");
                self.actions = ActionStrip::new().action("retry", "Retry", None, false);
            }
            ImageState::Unavailable => self.message.set_text("Picture unavailable"),
            ImageState::Loading => {}
        }
        self.state = state;
        true
    }

    /// Consume a request without accessing files, the network or the clipboard.
    pub fn take_action(&mut self) -> Option<PictureAction> {
        self.pending.take()
    }

    fn has_actions(&self) -> bool {
        matches!(self.state, ImageState::Ready(_) | ImageState::Retryable)
    }

    fn height(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        if self.removed {
            return 0.;
        }
        let t = ctx.theme;
        let h = t.control_heights.md;
        let image = if let ImageState::Ready(data) = &self.state {
            let scale = width / data.width() as f32;
            let scale = if self.upscale { scale } else { scale.min(1.) };
            let natural = data.height() as f32 * scale + 2. * t.border_width();
            natural.min(self.max_height.unwrap_or(h * 15.))
        } else {
            (h * 4.).max(ctx.control_height() * 2. + t.spacing.s4)
        };
        image
            + if self.has_actions() {
                ctx.control_height() + t.spacing.touch_gap
            } else {
                0.
            }
    }
}
impl Widget for PictureBlock {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        full(c, self.height(c.max_width, ctx), ctx.theme)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let root = LayoutNode::new(self.id, "Picture", WidgetRole::Container, r);
        if self.removed {
            return root;
        }
        let t = ctx.theme;
        let h = ctx.control_height();
        let footer = if self.has_actions() {
            h + t.spacing.touch_gap
        } else {
            0.
        };
        self.frame = Rect::new(
            r.x,
            r.y,
            r.width,
            self.height(r.width, ctx).min(r.height) - footer,
        );
        let mut children = Vec::new();
        if let Some(image) = &mut self.image {
            children.push(
                image
                    .layout(self.frame, ctx)
                    .with_semantics(Semantics::new(AccessRole::Image).named(&self.alt)),
            );
        } else {
            let inner = self.frame.inset(Insets::all(t.spacing.s2));
            let mid = inner.center().y;
            let line = h.min(inner.height * 0.5);
            let status = Rect::new(inner.x, mid - line, inner.width, line);
            children.push(self.message.layout(status, ctx));
            let alt = Rect::new(inner.x, mid, inner.width, line);
            children.push(
                self.caption
                    .layout(alt, ctx)
                    .with_semantics(Semantics::new(AccessRole::Image).named(&self.alt)),
            );
        }
        if self.has_actions() {
            let size = super::copy_size(ctx);
            let width = |label| (super::card::width(label, size).ceil() + 2. * t.spacing.s2).max(h);
            let w = if self.image.is_some() {
                width("Open").max(width("Copy")) * 2. + t.spacing.touch_gap
            } else {
                width("Retry")
            }
            .min(r.width);
            let area = Rect::new(
                r.right() - w,
                self.frame.bottom() + t.spacing.touch_gap,
                w,
                h,
            );
            let sub = child_ctx(ctx, self.id, self.actions.id());
            children.push(self.actions.layout(area, &sub));
            if self.image.is_some() {
                let available = r.width - w - t.spacing.touch_gap;
                self.show_caption = available > h;
                if self.show_caption {
                    children.push(
                        self.caption
                            .layout(Rect::new(r.x, area.y, available, h), ctx),
                    );
                }
            }
        }
        root.with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.removed {
            return;
        }
        if let Some(image) = &self.image {
            image.paint(c, ctx);
            if self.show_caption {
                self.caption.paint(c, ctx);
            }
        } else {
            c.fill_rounded_rect(
                self.frame,
                CornerRadii::all(ctx.theme.radii.lg),
                ctx.theme.palette.surface_sunken,
            );
            self.message.paint(c, ctx);
            self.caption.paint(c, ctx);
        }
        if self.has_actions() {
            Widget::paint(
                &self.actions,
                c,
                &child_ctx(ctx, self.id, self.actions.id()),
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.has_actions() {
            return EventResponse::IGNORED;
        }
        let sub = child_ctx(ctx, self.id, self.actions.id());
        let resp = self.actions.handle_event(e, &sub);
        if let Some(key) = self.actions.take_action() {
            self.pending = match key.as_str() {
                "open" => Some(PictureAction::Open(self.token)),
                "copy" => Some(PictureAction::Copy(self.token)),
                "retry" => {
                    self.token = PictureToken(WidgetId::next());
                    self.message.set_text("Loading picture…");
                    self.state = ImageState::Loading;
                    self.actions = ActionStrip::new();
                    Some(PictureAction::Retry(self.token))
                }
                _ => None,
            };
        }
        resp
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if matches!(action, AccessAction::Press) {
            if let Some(node) = self.actions.nodes().iter().find(|n| n.id == target) {
                return crate::widget::pointer_action(self, node.bounds.center(), ctx);
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
}
