//! Compact artifact preview card with open, copy and download actions.
use super::file_tree::short_name;
use super::kit::{Copier, StopLook, command, focus_ring, panel};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    Theme, UiContext, Widget, WidgetId, WidgetRole,
    clipboard::Clipboard,
    font,
    markdown::Language,
    untrusted::display_text,
    widgets::{CodeBlock, IconName, MarkdownView, Table, TableColumn, TableRow, label},
};

/// What an artifact contains.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactKind {
    /// Source code with syntax highlighting.
    Code,
    /// Tabular data.
    Table,
    /// Rendered Markdown.
    Markdown,
    /// A local raster image.
    Image,
    /// Plain text.
    Text,
}
impl ArtifactKind {
    /// Short badge text.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Code => "Code",
            Self::Table => "Table",
            Self::Markdown => "Markdown",
            Self::Text => "Text",
            Self::Image => "Image",
        }
    }
}

/// Command available on an artifact card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactAction {
    /// Open the artifact in a full view.
    Open,
    /// Copy the artifact's text.
    Copy,
    /// Save the artifact to disk (handled by the host).
    Download,
}

/// The widget inside a card. Markdown keeps its type so its links can reach the host.
enum Preview {
    Markdown(Box<MarkdownView>),
    Other(Box<dyn Widget>),
}
impl std::ops::Deref for Preview {
    type Target = dyn Widget;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Markdown(view) => view.as_ref(),
            Self::Other(widget) => widget.as_ref(),
        }
    }
}
impl std::ops::DerefMut for Preview {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Markdown(view) => view.as_mut(),
            Self::Other(widget) => widget.as_mut(),
        }
    }
}

/// A card with a title, kind badge, actions and a live preview built from existing widgets.
///
/// Code and plain-text previews use [`CodeBlock`], which already provides its own copy control, so
/// the card shows only Open and Download for those kinds.
pub struct ArtifactCard {
    id: WidgetId,
    bounds: Rect,
    title: String,
    kind: ArtifactKind,
    preview: Preview,
    preview_rect: Rect,
    preview_focused: bool,
    preview_height: f32,
    copy_text: String,
    copier: Copier,
    actions: Vec<ArtifactAction>,
    rects: Vec<Rect>,
    cursor: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
    requested: Vec<ArtifactAction>,
}
impl std::fmt::Debug for ArtifactCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArtifactCard")
            .field("title", &self.title)
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}
impl ArtifactCard {
    fn build(title: String, kind: ArtifactKind, preview: Preview, copy_text: String) -> Self {
        let mut actions = vec![ArtifactAction::Open];
        if !matches!(
            kind,
            ArtifactKind::Code | ArtifactKind::Text | ArtifactKind::Image
        ) {
            actions.push(ArtifactAction::Copy);
        }
        actions.push(ArtifactAction::Download);
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            title,
            kind,
            preview,
            preview_rect: Rect::ZERO,
            preview_focused: false,
            preview_height: 0.,
            copy_text,
            copier: Copier::new(),
            rects: vec![Rect::ZERO; actions.len()],
            actions,
            cursor: 0,
            hover: None,
            pressed: None,
            requested: Vec::new(),
        }
    }
    /// Preview an image supplied by the host. No external content is fetched.
    #[must_use]
    pub fn image(title: impl Into<String>, image: crate::Image) -> Self {
        Self::build(
            title.into(),
            ArtifactKind::Image,
            Preview::Other(Box::new(image)),
            String::new(),
        )
    }
    /// Choose the preview height, keeping the preview and its selection alive.
    pub fn set_preview_height(&mut self, height: f32) {
        self.preview_height = height.max(0.);
    }
    /// A syntax-highlighted source file.
    #[must_use]
    pub fn code(title: impl Into<String>, language: Language, source: impl Into<String>) -> Self {
        let source = source.into();
        Self::build(
            title.into(),
            ArtifactKind::Code,
            Preview::Other(Box::new(CodeBlock::new(language, source.clone()))),
            source,
        )
    }
    /// Plain text.
    #[must_use]
    pub fn text(title: impl Into<String>, text: impl Into<String>) -> Self {
        let text = text.into();
        Self::build(
            title.into(),
            ArtifactKind::Text,
            Preview::Other(Box::new(
                CodeBlock::new(Language::Plain, text.clone()).line_numbers(false),
            )),
            text,
        )
    }
    /// A rendered Markdown document.
    #[must_use]
    pub fn markdown(title: impl Into<String>, source: impl Into<String>) -> Self {
        let source = source.into();
        Self::build(
            title.into(),
            ArtifactKind::Markdown,
            Preview::Markdown(Box::new(MarkdownView::new(&source))),
            source,
        )
    }
    /// A data table; copying produces tab-separated text.
    #[must_use]
    pub fn table(title: impl Into<String>, columns: Vec<TableColumn>, rows: Vec<TableRow>) -> Self {
        let mut tsv = columns
            .iter()
            .map(|c| c.header.clone())
            .collect::<Vec<_>>()
            .join("\t");
        for r in &rows {
            tsv.push('\n');
            tsv.push_str(&r.cells.join("\t"));
        }
        Self::build(
            title.into(),
            ArtifactKind::Table,
            Preview::Other(Box::new(Table::new(columns, rows))),
            tsv,
        )
    }
    /// Uses an application-supplied clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.copier.set(clipboard);
        self
    }
    /// Sets the preview height in logical pixels. On an unbounded compact page
    /// text and tables grow past this minimum to scroll with the page.
    #[must_use]
    pub fn with_preview_height(mut self, height: f32) -> Self {
        self.preview_height = height.max(0.);
        self
    }
    /// Artifact title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
    /// Artifact kind.
    #[must_use]
    pub fn kind(&self) -> ArtifactKind {
        self.kind
    }
    /// Text produced by Copy.
    #[must_use]
    pub fn copy_text(&self) -> &str {
        &self.copy_text
    }
    /// Actions shown on the card, left to right.
    #[must_use]
    pub fn actions(&self) -> &[ArtifactAction] {
        &self.actions
    }
    /// Whether a copy was just performed.
    #[must_use]
    pub fn copied(&self) -> bool {
        self.copier.copied()
    }
    /// Hit rectangle of an action after layout.
    #[must_use]
    pub fn action_bounds(&self, action: ArtifactAction) -> Rect {
        self.actions
            .iter()
            .position(|a| *a == action)
            .map_or(Rect::ZERO, |i| self.rects[i])
    }
    /// Takes the link the user followed in a Markdown preview, only ever a safe one. The host
    /// decides whether to open it.
    pub fn take_activated_link(&mut self) -> Option<String> {
        match &mut self.preview {
            Preview::Markdown(view) => view.take_activated_link(),
            Preview::Other(_) => None,
        }
    }
    /// Rectangle of the embedded preview after layout.
    #[must_use]
    pub fn preview_bounds(&self) -> Rect {
        self.preview_rect
    }
    /// Whether keyboard input currently goes to the preview.
    #[must_use]
    pub fn preview_has_focus(&self) -> bool {
        self.preview_focused
    }
    /// Drains actions for the host (Copy is performed internally and also reported).
    pub fn take_actions(&mut self) -> Vec<ArtifactAction> {
        std::mem::take(&mut self.requested)
    }
    fn preview_h(&self, ctx: &UiContext<'_>) -> f32 {
        if self.preview_height > 0. {
            self.preview_height
        } else {
            ctx.theme.spacing.s8 * 7.
        }
    }
    fn action_name(&self, a: ArtifactAction) -> &'static str {
        match a {
            ArtifactAction::Open => "Open",
            ArtifactAction::Copy if self.copier.copied() => "Copied",
            ArtifactAction::Copy if self.copier.failed() => "Copy failed",
            ArtifactAction::Copy => "Copy",
            ArtifactAction::Download => "Download",
        }
    }
    fn action_icon(a: ArtifactAction) -> Option<IconName> {
        match a {
            ArtifactAction::Open => None,
            ArtifactAction::Copy => Some(IconName::Copy),
            ArtifactAction::Download => Some(IconName::ArrowDown),
        }
    }
    fn perform(&mut self, i: usize) {
        let Some(action) = self.actions.get(i).copied() else {
            return;
        };
        if action == ArtifactAction::Copy {
            let text = self.copy_text.clone();
            self.copier.copy(&text);
        }
        self.requested.push(action);
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.rects.iter().position(|r| r.contains_half_open(p))
    }
    fn child_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let mut c = *ctx;
        c.focused = (self.preview_focused && ctx.is_focused(self.id)).then(|| self.preview.id());
        c
    }
    fn header(&self, bounds: Rect, ctx: &UiContext<'_>) -> (Vec<Rect>, f32) {
        let t = ctx.theme;
        let s = t.spacing;
        let gap = s.s2.max(super::chat_kit::gap(ctx));
        let ch = ctx.control_height();
        let inset = s.s1 + s.s3;
        let width = (bounds.width - 2. * inset).max(0.);
        let widths = self.actions.iter().map(|&a| match Self::action_icon(a) {
            Some(_) => ch,
            None => (Self::text_w(self.action_name(a), t) + s.s6).max(ch),
        });
        let (mut buttons, size) = super::kit::flow(Point::ZERO, width, ch, gap, widths);
        let title = font::measure_text(&self.title, t.type_scale.copy_lg, FontWeight::Medium).width;
        let badge = Self::text_w(self.kind.label(), t) + s.s4;
        let wrapped = badge + title + gap * 2. + size.width > width || size.height > ch;
        let offset = if wrapped { ch + gap } else { 0. };
        for button in &mut buttons {
            button.x += bounds.right() - inset - size.width;
            button.y += bounds.y + s.s1 + s.s2 + offset;
        }
        (buttons, size.height + offset)
    }
    fn text_w(text: &str, t: &Theme) -> f32 {
        font::measure_text(text, t.type_scale.label, FontWeight::Medium).width
    }
}
impl Widget for ArtifactCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let width = (s.s8 * 14.).clamp(c.min_width, c.max_width);
        let (_, height) = self.header(Rect::new(0., 0., width, 0.), ctx);
        let mut preview = self.preview_h(ctx);
        if ctx.compact && !c.max_height.is_finite() {
            let inner = (width - 2. * s.s1 - s.s6).max(0.);
            let natural = match &self.preview {
                Preview::Markdown(view) => view.natural_height(inner, ctx),
                Preview::Other(_) if self.kind == ArtifactKind::Image => preview,
                Preview::Other(view) => {
                    let limits = Constraints::loose(Size::new(inner, f32::INFINITY));
                    view.measure(limits, ctx).height
                }
            };
            preview = preview.max(natural.ceil());
        }
        c.constrain(Size::new(
            width,
            s.s1 * 2. + s.s2 + height + s.s2 + preview + s.s3,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let inner = r.inset(Insets::all(s.s1));
        let head_y = inner.y + s.s2;
        let (buttons, height) = self.header(r, ctx);
        self.rects = buttons;
        self.preview_rect = Rect::new(
            inner.x + s.s3,
            head_y + height + s.s2,
            (inner.width - s.s6).max(0.),
            (inner.bottom() - s.s3 - (head_y + height + s.s2)).max(0.),
        );
        let mut node = LayoutNode::new(self.id, "ArtifactCard", WidgetRole::Control, r)
            .with_semantics(Semantics::new(AccessRole::Toolbar).named(format!(
                "{} artifact: {}",
                self.kind.label(),
                self.title
            )))
            .with_contrast(p.text, p.surface, false);
        for (i, a) in self.actions.iter().enumerate() {
            let name = format!("{} {}", self.action_name(*a), self.title);
            node.children.push(
                LayoutNode::new(
                    self.id.derived(i as u32),
                    name.clone(),
                    WidgetRole::Control,
                    self.rects[i],
                )
                .with_semantics(
                    Semantics::new(AccessRole::Button)
                        .named(name)
                        .with_actions(&[AccessActionKind::Press, AccessActionKind::Focus]),
                )
                .with_contrast(
                    p.text,
                    StopLook {
                        hover: self.hover == Some(i),
                        pressed: self.pressed == Some(i),
                        ..StopLook::default()
                    }
                    .fill(t),
                    false,
                ),
            );
        }
        let pr = self.preview_rect;
        let cctx = self.child_ctx(ctx);
        let child = self.preview.layout(pr, &cctx);
        node.children.push(child);
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let ch = ctx.control_height();
        focus_ring(c, self.bounds, t.radii.lg, ctx, self.id);
        panel(c, self.bounds, t);
        let inner = self.bounds.inset(Insets::all(s.s1));
        let head_y = inner.y + s.s2;
        // Kind badge: neutral pill with a text label, so kind never depends on color.
        let badge_w = Self::text_w(self.kind.label(), t) + s.s4;
        let badge = Rect::new(inner.x + s.s3, head_y + (ch - s.s5) * 0.5, badge_w, s.s5);
        c.fill_rounded_rect(badge, CornerRadii::all(t.radii.pill), p.surface_sunken);
        label(
            c,
            badge,
            self.kind.label(),
            t.type_scale.label,
            p.text,
            true,
        );
        let left = badge.right() + s.s2;
        let first_action = self
            .rects
            .first()
            .filter(|r| r.y < head_y + ch)
            .map_or(inner.right() - s.s3 + s.s2, |r| r.x);
        let title_w = (first_action - left - s.s2).max(0.);
        let title = display_text(&self.title);
        let short = short_name(&title, title_w, t.type_scale.copy_lg);
        label(
            c,
            Rect::new(left, head_y, title_w, ch),
            short.as_deref().unwrap_or(&title),
            t.type_scale.copy_lg,
            p.text,
            false,
        );
        for (i, a) in self.actions.iter().enumerate() {
            let icon = Self::action_icon(*a).map(|icon| {
                if *a == ArtifactAction::Copy && self.copier.copied() {
                    IconName::Check
                } else if *a == ArtifactAction::Copy && self.copier.failed() {
                    IconName::Warning
                } else {
                    icon
                }
            });
            command(
                c,
                self.rects[i],
                icon,
                if icon.is_some() {
                    ""
                } else {
                    self.action_name(*a)
                },
                StopLook {
                    hover: self.hover == Some(i),
                    pressed: self.pressed == Some(i),
                    focus: !self.preview_focused
                        && self.cursor == i
                        && ctx.is_focus_visible(self.id),
                    active: *a == ArtifactAction::Copy && self.copier.copied(),
                },
                ctx,
            );
        }
        let cctx = self.child_ctx(ctx);
        c.push_clip(self.preview_rect);
        self.preview.paint(c, &cctx);
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let cctx = self.child_ctx(ctx);
        let in_preview = |p: Point, r: Rect| r.contains_half_open(p);
        match e {
            Event::Tick { dt_ms } => {
                let repaint = self.copier.tick(*dt_ms);
                let child = self.preview.handle_event(e, &cctx);
                return child.merge(EventResponse {
                    needs_repaint: repaint,
                    request_tick: self.copier.pending(),
                    ..EventResponse::IGNORED
                });
            }
            Event::FocusLost | Event::FocusGained | Event::Resize(_) => {
                self.pressed = None;
                self.hover = None;
                return self.preview.handle_event(e, &cctx).merge(EventResponse {
                    needs_repaint: matches!(e, Event::FocusLost),
                    ..EventResponse::IGNORED
                });
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(*pos);
                let child = self.preview.handle_event(e, &cctx);
                return child.merge(EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                });
            }
            Event::PointerDown { pos, button, .. } | Event::MultiClick { pos, button, .. } => {
                if let Some(i) = self.hit(*pos) {
                    // Only the primary button presses the actions.
                    if *button != MouseButton::Left {
                        return EventResponse::IGNORED;
                    }
                    self.hover = Some(i);
                    self.pressed = Some(i);
                    self.cursor = i;
                    self.preview_focused = false;
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                if in_preview(*pos, self.preview_rect) {
                    self.preview_focused = true;
                    let mut cc = self.child_ctx(ctx);
                    cc.focused = Some(self.preview.id());
                    let r = self.preview.handle_event(e, &cc);
                    return r.merge(EventResponse {
                        request_focus: true,
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    });
                }
                self.preview_focused = false;
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.pressed.take() {
                    self.hover = self.hit(*pos);
                    if self.hover == Some(i) {
                        self.perform(i);
                    }
                    return EventResponse {
                        request_tick: self.copier.pending(),
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                return self.preview.handle_event(e, &cctx);
            }
            Event::Scroll { pos, .. } if in_preview(*pos, self.preview_rect) => {
                return self.preview.handle_event(e, &cctx);
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                if self.preview_focused {
                    if *key == Key::Escape {
                        self.preview_focused = false;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    return self.preview.handle_event(e, &cctx);
                }
                match key {
                    Key::ArrowRight => self.cursor = (self.cursor + 1).min(self.actions.len() - 1),
                    Key::ArrowLeft => self.cursor = self.cursor.saturating_sub(1),
                    Key::Home => self.cursor = 0,
                    Key::End => self.cursor = self.actions.len() - 1,
                    Key::ArrowDown => self.preview_focused = true,
                    Key::Enter | Key::Character(' ') => {
                        self.perform(self.cursor);
                        return EventResponse {
                            request_tick: self.copier.pending(),
                            ..EventResponse::HANDLED_REPAINT
                        };
                    }
                    _ => return EventResponse::IGNORED,
                }
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        if self.preview_focused && ctx.is_focused(self.id) {
            return self.preview.handle_event(e, &cctx);
        }
        EventResponse::IGNORED
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = (0..self.actions.len()).find(|&i| self.id.derived(i as u32) == target) {
            self.cursor = i;
            self.preview_focused = false;
            return match action {
                AccessAction::Press => {
                    self.perform(i);
                    EventResponse {
                        request_tick: self.copier.pending(),
                        ..EventResponse::HANDLED_REPAINT
                    }
                }
                AccessAction::Focus => EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                },
                _ => EventResponse::IGNORED,
            };
        }
        if target == self.id {
            return crate::widget::keyboard_action(self, target, action, ctx);
        }
        let cctx = self.child_ctx(ctx);
        let r = self
            .preview
            .handle_accessibility_action(target, action, &cctx);
        if r.request_focus {
            self.preview_focused = true;
        }
        r
    }
}
