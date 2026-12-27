//! Wrapping formatting commands, either standalone or paired with a rich editor.
use crate::{
    AccessAction, ButtonVariant, Canvas, Constraints, Event, EventResponse, LayoutNode, Rect,
    RichTextEditor, RouteItem, Router, Size, Toggled, Toolbar, UiContext, Widget, WidgetId,
    WidgetRole,
    richtext::{BlockKind, ClearScope, Editor, FormatState, Mark, Selection},
};

/// A toolbar command. The host supplies the destination for a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormatCommand {
    /// Toggle an inline style.
    Toggle(Mark),
    /// Toggle a text block kind. Pictures and rules are insertions, so the bar omits them.
    Block(BlockKind),
    /// Ask for a link destination.
    Link,
    /// Clear inline or all styling.
    Clear(ClearScope),
    /// Reverse the last edit.
    Undo,
    /// Reapply an undone edit.
    Redo,
}

impl FormatCommand {
    fn name(&self) -> String {
        match self {
            Self::Toggle(mark) => match mark {
                Mark::Bold => "Bold",
                Mark::Italic => "Italic",
                Mark::Underline => "Underline",
                Mark::Strike => "Strike",
                Mark::Code => "Code",
            },
            Self::Block(kind) => match kind {
                BlockKind::Paragraph => "Paragraph",
                BlockKind::Heading(level) => return format!("Heading {level}"),
                BlockKind::Quote => "Quote",
                BlockKind::Bullet => "Bullets",
                BlockKind::Numbered => "Numbers",
                BlockKind::Task { .. } => "Tasks",
                BlockKind::Code { .. } => "Code block",
                BlockKind::Rule | BlockKind::Image { .. } => "",
            },
            Self::Link => "Link",
            Self::Clear(ClearScope::All) => "Clear formatting",
            Self::Clear(ClearScope::Inline) => "Clear styles",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
        }
        .to_owned()
    }
    fn state(&self, e: &Editor) -> Option<FormatState> {
        Some(match self {
            Self::Toggle(m) => e.formatting_state(*m),
            Self::Block(k) => e.block_state(k),
            Self::Link => e.link_state(),
            _ => return None,
        })
    }
    fn apply(self, e: &mut Editor) {
        match self {
            Self::Toggle(m) => e.toggle_mark(m),
            Self::Block(k) => e.toggle_block(k),
            Self::Clear(s) => {
                e.clear_formatting(s);
            }
            Self::Undo => {
                e.undo();
            }
            Self::Redo => {
                e.redo();
            }
            Self::Link => {}
        }
    }
}

struct Entry {
    command: FormatCommand,
    hint: Option<String>,
    state: Option<FormatState>,
    bounds: Rect,
}

/// One Tab stop with arrow navigation. Use [Self::with_editor] for automatic
/// synchronization, command dispatch and focus return.
pub struct FormatBar {
    toolbar: Toolbar,
    entries: Vec<Entry>,
    enabled: bool,
    selection: Option<(WidgetId, u64, Selection)>,
}

impl FormatBar {
    /// Places the requested controls in order. Whole controls wrap to the next row.
    #[must_use]
    pub fn new(commands: impl IntoIterator<Item = FormatCommand>) -> Self {
        let entries = commands
            .into_iter()
            .filter(|c| !matches!(c, FormatCommand::Block(k) if !k.has_text()))
            .map(|command| Entry {
                command,
                hint: None,
                state: None,
                bounds: Rect::ZERO,
            })
            .collect();
        let mut bar = Self {
            toolbar: Toolbar::new(Vec::new()),
            entries,
            enabled: true,
            selection: None,
        };
        bar.rebuild();
        bar
    }
    fn rebuild(&mut self) {
        let labels = self
            .entries
            .iter()
            .map(|entry| {
                let name = entry.command.name();
                match &entry.hint {
                    Some(hint) => format!("{name}  {hint}"),
                    None => name,
                }
            })
            .collect();
        self.toolbar = Toolbar::new(labels).with_label("Formatting");
        for b in self.toolbar.buttons_mut() {
            b.set_variant(ButtonVariant::Ghost);
            b.set_disabled(!self.enabled);
        }
    }
    /// Adds a visible and spoken shortcut hint from the host's keymap. Does not bind a key.
    #[must_use]
    pub fn with_shortcut(mut self, command: FormatCommand, hint: impl Into<String>) -> Self {
        if let Some(e) = self.entries.iter_mut().find(|e| e.command == command) {
            e.hint = Some(hint.into());
            self.rebuild();
        }
        self
    }
    /// Reflects the current selection and editability without changing either.
    pub fn sync(&mut self, editor: &RichTextEditor) {
        let model = editor.editor();
        // Pointer moves and caret ticks should not rescan a long selection.
        // A collapsed caret can change typing marks without changing revision.
        let key = (!model.selection().is_collapsed()).then_some((
            editor.id(),
            model.revision(),
            model.selection(),
        ));
        let enabled = editor.can_edit_committed();
        if key.is_some() && self.selection == key && self.enabled == enabled {
            return;
        }
        self.selection = key;
        self.enabled = enabled;
        for (entry, b) in self.entries.iter_mut().zip(self.toolbar.buttons_mut()) {
            entry.state = entry.command.state(editor.editor());
            b.set_disabled(!self.enabled);
        }
        if !self.enabled {
            self.toolbar.take_action();
        }
    }
    /// Takes the last activation when using the bar separately.
    pub fn take_command(&mut self) -> Option<FormatCommand> {
        let i = self.toolbar.take_action()?;
        Some(self.entries.get(i)?.command.clone())
    }
    /// Pairs these controls with an editor and returns focus to it on activation.
    #[must_use]
    pub fn with_editor(mut self, editor: RichTextEditor) -> FormattedEditor {
        self.sync(&editor);
        FormattedEditor {
            id: WidgetId::next(),
            bar: self,
            editor,
            router: Router::new(),
            top: Rect::ZERO,
            body: Rect::ZERO,
            bar_was_enabled: false,
        }
    }
}

impl Widget for FormatBar {
    fn id(&self) -> WidgetId {
        self.toolbar.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.toolbar.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut node = self.toolbar.layout(r, ctx);
        for (entry, child) in self.entries.iter_mut().zip(&mut node.children) {
            entry.bounds = child.bounds;
            let sem = child.semantics.get_or_insert_default();
            sem.name = Some(entry.command.name());
            sem.shortcut = entry.hint.clone();
            sem.states.pressed = entry.state.map(|s| match s {
                FormatState::On => Toggled::True,
                FormatState::Mixed => Toggled::Mixed,
                FormatState::Off => Toggled::False,
            });
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.toolbar.paint(c, ctx);
        let t = ctx.theme;
        for e in &self.entries {
            let r = e.bounds;
            let w = (r.width - t.spacing.s4).max(0.);
            let y = r.bottom() - t.spacing.s1;
            let ink = if self.enabled {
                t.palette.accent_ink
            } else {
                t.palette.muted
            };
            let mut line = |left, width| c.fill_rect(Rect::new(left, y, width, t.focus_width), ink);
            match e.state {
                Some(FormatState::On) => line(r.center().x - w * 0.5, w),
                Some(FormatState::Mixed) => {
                    let half = (w - t.spacing.s2).max(0.) * 0.5;
                    line(r.center().x - w * 0.5, half);
                    line(r.center().x + t.spacing.s1, half);
                }
                _ => {}
            }
        }
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.enabled {
            return EventResponse::IGNORED;
        }
        self.toolbar.handle_event(event, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if !self.enabled {
            // Do not let the host turn a disabled press into a click that commits preedit.
            if matches!(action, AccessAction::Press)
                && self.toolbar.buttons_mut().iter().any(|b| b.id() == target)
            {
                return EventResponse::HANDLED_REPAINT;
            }
            return EventResponse::IGNORED;
        }
        self.toolbar
            .handle_accessibility_action(target, action, ctx)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Bar,
    Body,
}

/// A [RichTextEditor] and [FormatBar] sharing one selection and focus route.
pub struct FormattedEditor {
    id: WidgetId,
    bar: FormatBar,
    editor: RichTextEditor,
    router: Router<Part>,
    top: Rect,
    body: Rect,
    bar_was_enabled: bool,
}
impl FormattedEditor {
    /// The underlying rich editor.
    pub fn editor(&self) -> &RichTextEditor {
        &self.editor
    }
    /// Access to document loading, guarded commands and editor settings.
    pub fn editor_mut(&mut self) -> &mut RichTextEditor {
        self.bar.selection = None;
        &mut self.editor
    }
    /// Takes a request from the Link control or editor shortcut.
    pub fn take_link_request(&mut self) -> bool {
        self.editor.take_link_request()
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let id = self.router.focused().map(|p| match p {
            Part::Bar => self.bar.id(),
            Part::Body => self.editor.id(),
        });
        self.router.paint_ctx(self.id, id, ctx)
    }
    fn finish(&mut self, mut r: EventResponse) -> EventResponse {
        if let Some(command) = self.bar.take_command() {
            if self.editor.can_edit_committed() {
                if command == FormatCommand::Link {
                    self.editor.request_link();
                } else {
                    self.editor
                        .try_edit_committed(self.editor.editor().revision(), |e| command.apply(e));
                }
                self.router.set_focused(Some(Part::Body));
                r.request_focus = true;
                r.release_focus = false;
                r.needs_repaint = true;
                r.request_tick = true;
            }
        }
        self.bar.sync(&self.editor);
        r
    }
    fn gap(&self, ctx: &UiContext<'_>) -> f32 {
        if self.bar.entries.is_empty() {
            0.
        } else {
            ctx.theme.spacing.touch_gap
        }
    }
}
impl Widget for FormattedEditor {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let space = Constraints::loose(Size::new(c.max_width, c.max_height));
        let top = self.bar.measure(space, ctx);
        let body = self.editor.measure(space, ctx);
        c.constrain(Size::new(
            body.width.max(top.width),
            top.height + self.gap(ctx) + body.height,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bar.sync(&self.editor);
        self.bar_was_enabled = self.bar.enabled;
        let sub = self.context(ctx);
        let h = self
            .bar
            .measure(Constraints::loose(Size::new(r.width, r.height)), ctx)
            .height;
        self.top = Rect::new(r.x, r.y, r.width, h);
        let y = self.top.bottom() + self.gap(ctx);
        self.body = Rect::new(r.x, y, r.width, (r.bottom() - y).max(0.));
        LayoutNode::new(self.id, "Formatted editor", WidgetRole::Container, r).with_children(vec![
            self.bar.layout(self.top, &sub),
            self.editor.layout(self.body, &sub),
        ])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let sub = self.context(ctx);
        self.bar.paint(c, &sub);
        self.editor.paint(c, &sub);
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.bar.sync(&self.editor);
        // Pointer down can arrive just after the host automatically committed marked text.
        if !self.bar_was_enabled
            && matches!(event,Event::PointerDown{pos,..} if self.top.contains_half_open(*pos))
        {
            return EventResponse::HANDLED_REPAINT;
        }
        let bar = self.bar.enabled && !self.bar.entries.is_empty();
        let body = self.editor.can_edit_committed() || self.editor.is_composing();
        let mut items = [
            RouteItem::leaf(Part::Bar, self.top, &mut self.bar).with_focusable(bar),
            RouteItem::leaf(Part::Body, self.body, &mut self.editor).with_focusable(body),
        ];
        let r = self.router.route(self.id, &mut items, event, ctx);
        self.finish(r)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.bar.sync(&self.editor);
        let sub = self.context(ctx);
        let (part, r) = if target == self.editor.id() {
            (
                Part::Body,
                self.editor
                    .handle_accessibility_action(target, action, &sub),
            )
        } else {
            (
                Part::Bar,
                self.bar.handle_accessibility_action(target, action, &sub),
            )
        };
        if r.request_focus {
            self.router.set_focused(Some(part));
        }
        self.finish(r)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.editor.ime_cursor_rect(&self.context(ctx))
    }
    fn wants_tick(&self) -> bool {
        self.editor.wants_tick()
    }
}
