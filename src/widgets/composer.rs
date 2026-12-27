//! Ready-to-use message composers assembled from the standard editor and toolbar controls.
use super::{
    Button, ButtonVariant, Chip, CompletionEditor, CompletionIntent, IconButton, IconName,
    PickList, Submission, TextEditor, copy_size, label,
};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, Key,
    LayerStack, LayoutNode, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font,
};
use std::{cell::RefCell, collections::VecDeque, ops::Range, rc::Rc};

/// Arrangement of the tools around a multiline draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerStyle {
    /// Device and project on a raised tab above the message.
    Workspace,
    /// Inline options, fast mode, queue and keyboard hints.
    Command,
    /// A quiet editing surface with settings in a separate footer.
    Minimal,
}

/// Configurable selectors shared across composer styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerSetting {
    /// Execution environment.
    Device,
    /// Project or folder context.
    Project,
    /// Assistant model.
    Model,
    /// Access policy, selected by the host application.
    Access,
}

impl ComposerSetting {
    fn name(self) -> &'static str {
        match self {
            Self::Device => "Device",
            Self::Project => "Project",
            Self::Model => "Model",
            Self::Access => "Access",
        }
    }
}

/// A request for the host application. No network, file or microphone access is performed.
#[derive(Debug, PartialEq, Eq)]
pub enum ComposerAction {
    /// Open the host's attachment picker, then call [`Composer::add_attachment`].
    Attach,
    /// Preview the named attachment without removing it.
    Preview(String),
    /// Begin dictation.
    Dictate,
    /// Open voice conversation.
    Voice,
    /// Send the current draft or steer an active response.
    Send(Submission),
    /// Enqueue the draft for later.
    Queue(Submission),
    /// Interrupt the active response.
    Stop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Draft,
    Attach,
    Dictate,
    Voice,
    Fast,
    Stop,
    Queue,
    Send,
    Pick(ComposerSetting),
    Tool(usize),
    File(usize),
    Remove(usize),
}

#[derive(Default, Debug)]
struct Plan {
    header: Option<Rect>,
    frame: Rect,
    hint: Option<Rect>,
    items: Vec<(Part, Rect)>,
    height: f32,
}

/// A multiline editor with a responsive toolbar. Enter submits, Shift+Enter adds a
/// line, and Command/Ctrl+Enter queues in [`ComposerStyle::Command`]. Tab moves
/// among controls. Paint after siblings while [`Self::is_open`] is true.
///
/// Read [`Self::take_action`] after dispatch. The host owns the actual work and
/// signals its progress with [`Self::set_generating`].
///
/// Inside a [`Completion`](crate::Completion) it offers people, commands or files at the caret.
pub struct Composer {
    id: WidgetId,
    style: ComposerStyle,
    editor: TextEditor,
    attach: IconButton,
    dictate: IconButton,
    voice: IconButton,
    send: IconButton,
    stop: Button,
    queue: Button,
    fast: Chip,
    choices: [PickList; 4],
    layers: Rc<RefCell<LayerStack>>,
    files: Vec<(String, Button, IconButton)>,
    tools: Vec<Box<dyn Widget>>,
    generating: bool,
    audio: bool,
    footer: bool,
    focus: Part,
    plan: Plan,
    actions: VecDeque<ComposerAction>,
}
impl std::fmt::Debug for Composer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Composer")
            .field("style", &self.style)
            .field("generating", &self.generating)
            .finish_non_exhaustive()
    }
}

impl Composer {
    /// Builds a composer with editable example choices. Replace them with [`Self::with_options`].
    #[must_use]
    pub fn new(style: ComposerStyle) -> Self {
        use ComposerSetting::*;
        let layers = Rc::new(RefCell::new(LayerStack::default()));
        let mut editor = TextEditor::new()
            .with_label("Message")
            .with_placeholder(match style {
                ComposerStyle::Workspace => "What would you like to work on?",
                ComposerStyle::Command => "Give the agent a task",
                ComposerStyle::Minimal => "How can I help today?",
            });
        editor.embedded = true;
        let quiet = |icon, name| IconButton::new(icon, name).with_variant(ButtonVariant::Ghost);
        let pick = |setting, options| Self::picker(style, setting, options, &layers);
        Self {
            id: WidgetId::next(),
            style,
            editor,
            attach: quiet(IconName::Plus, "Attach file"),
            dictate: quiet(IconName::Microphone, "Dictate"),
            voice: IconButton::new(IconName::Waveform, "Voice chat")
                .with_round(true)
                .with_variant(if style == ComposerStyle::Minimal {
                    ButtonVariant::Ghost
                } else {
                    ButtonVariant::Secondary
                }),
            send: IconButton::new(IconName::ArrowUp, "Send message")
                .with_round(true)
                .with_variant(ButtonVariant::Primary),
            stop: Button::new("Stop").with_variant(ButtonVariant::Ghost),
            queue: Button::new("Queue").with_variant(ButtonVariant::Ghost),
            fast: Chip::new("Fast"),
            choices: [
                pick(Device, ["This computer", "Remote"]),
                pick(Project, ["Choose project", "Coastal survey"]),
                pick(Model, ["Balanced", "Reasoning"]),
                pick(Access, ["Ask first", "Read only"]),
            ],
            layers,
            files: vec![],
            tools: vec![],
            generating: false,
            audio: true,
            footer: true,
            focus: Part::Draft,
            plan: Plan::default(),
            actions: VecDeque::new(),
        }
    }
    fn picker(
        style: ComposerStyle,
        setting: ComposerSetting,
        options: impl IntoIterator<Item = impl Into<String>>,
        layers: &Rc<RefCell<LayerStack>>,
    ) -> PickList {
        let picker = PickList::new(options)
            .with_label(setting.name())
            .with_layers(layers.clone())
            .with_quiet(style != ComposerStyle::Command);
        match setting {
            ComposerSetting::Device => picker.with_icon(IconName::Laptop),
            ComposerSetting::Project => picker.with_icon(IconName::Folder),
            _ => picker,
        }
    }
    /// Sets the selector's options in display order. The first is selected initially.
    #[must_use]
    pub fn with_options(
        mut self,
        setting: ComposerSetting,
        options: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.choices[setting as usize] = Self::picker(self.style, setting, options, &self.layers);
        self
    }
    /// Connects all menus to a shared overlay stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.choices = self
            .choices
            .map(|choice| choice.with_layers(layers.clone()));
        self.layers = layers;
        self
    }
    /// Sets the empty editor hint.
    #[must_use]
    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        self.editor = self.editor.with_placeholder(text);
        self
    }
    /// Shows or hides voice and dictation actions on workspace and minimal composers.
    #[must_use]
    pub fn with_audio(mut self, enabled: bool) -> Self {
        self.audio = enabled;
        self
    }
    /// Toggle the project, model and access row below a minimal editor.
    #[must_use]
    pub fn with_footer(mut self, enabled: bool) -> Self {
        self.footer = enabled;
        self
    }
    /// Limits open menus to the visible region of the host window.
    pub fn set_viewport(&mut self, rect: Rect) {
        for choice in &mut self.choices {
            choice.set_viewport(rect);
        }
    }
    /// True while any selector owns a popup.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.choices.iter().any(PickList::is_open)
    }
    /// Closes any open selector.
    pub fn close(&mut self) {
        for choice in &mut self.choices {
            choice.close();
        }
    }
    /// Selected index for a setting.
    #[must_use]
    pub fn selected(&self, setting: ComposerSetting) -> Option<usize> {
        self.choices[setting as usize].selected()
    }
    /// Whether the fast-mode chip is selected.
    #[must_use]
    pub fn fast(&self) -> bool {
        self.fast.is_selected()
    }
    /// Adds a button or another control beside the one for files, such as one that opens a
    /// catalog of emoji. Keep a [`shared`](crate::shared) handle to hear of a press.
    #[must_use]
    pub fn with_tool(mut self, tool: impl Widget + 'static) -> Self {
        self.tools.push(Box::new(tool));
        self
    }
    /// The field of the draft, to read its caret and selection.
    #[must_use]
    pub fn editor(&self) -> &TextEditor {
        &self.editor
    }
    /// Puts text where the caret stands, in place of a selection, as one step to undo.
    pub fn insert(&mut self, text: &str) {
        self.editor
            .replace_completion(self.editor.selected_range(), text);
        self.focus = Part::Draft;
    }
    /// Current draft.
    #[must_use]
    pub fn value(&self) -> &str {
        self.editor.value()
    }
    /// Replaces the current draft.
    pub fn set_value(&mut self, text: impl Into<String>) {
        self.editor.set_value(text);
        self.editor.set_caret(self.editor.value().len());
    }
    /// Stages a removable file by display name. The host retains the file data.
    pub fn add_attachment(&mut self, name: impl Into<String>) {
        let name = name.into();
        self.files.push((
            name.clone(),
            Button::new(name.clone()).with_round(true),
            IconButton::new(IconName::Close, format!("Remove {name}"))
                .with_variant(ButtonVariant::Ghost)
                .with_round(true),
        ));
    }
    /// Names still staged in this draft, in submission order. Hosts can check
    /// limits before adding another file, including after a removal.
    pub fn attachments(&self) -> impl ExactSizeIterator<Item = &str> {
        self.files.iter().map(|(name, ..)| name.as_str())
    }
    /// Displays Stop while a response is in progress.
    pub fn set_generating(&mut self, generating: bool) {
        self.generating = generating;
    }
    /// Consumes the oldest pending host request; call until `None` to drain them.
    pub fn take_action(&mut self) -> Option<ComposerAction> {
        self.actions.pop_front()
    }
    fn ready(&self) -> bool {
        !self.value().trim().is_empty() || !self.files.is_empty()
    }
    fn submit(&mut self, queue: bool) {
        if !self.ready() {
            return;
        }
        let draft = Submission {
            text: self.value().to_owned(),
            attachments: self.files.drain(..).map(|(name, ..)| name).collect(),
        };
        self.editor.set_value("");
        self.focus = Part::Draft;
        self.actions.push_back(if queue {
            ComposerAction::Queue(draft)
        } else {
            ComposerAction::Send(draft)
        });
    }
    fn hint(&self) -> &'static str {
        match (self.generating, cfg!(target_os = "macos")) {
            (true, true) => "Enter to steer   ·   ⌘Enter to queue",
            (true, false) => "Enter to steer   ·   Ctrl+Enter to queue",
            (false, true) => "Enter to send   ·   ⌘Enter to queue",
            (false, false) => "Enter to send   ·   Ctrl+Enter to queue",
        }
    }
    fn child(&self, part: Part) -> &dyn Widget {
        match part {
            Part::Draft => &self.editor,
            Part::Attach => &self.attach,
            Part::Dictate => &self.dictate,
            Part::Voice => &self.voice,
            Part::Fast => &self.fast,
            Part::Stop => &self.stop,
            Part::Queue => &self.queue,
            Part::Send => &self.send,
            Part::Pick(s) => &self.choices[s as usize],
            Part::Tool(i) => &*self.tools[i],
            Part::File(i) => &self.files[i].1,
            Part::Remove(i) => &self.files[i].2,
        }
    }
    fn child_mut(&mut self, part: Part) -> &mut dyn Widget {
        match part {
            Part::Draft => &mut self.editor,
            Part::Attach => &mut self.attach,
            Part::Dictate => &mut self.dictate,
            Part::Voice => &mut self.voice,
            Part::Fast => &mut self.fast,
            Part::Stop => &mut self.stop,
            Part::Queue => &mut self.queue,
            Part::Send => &mut self.send,
            Part::Pick(s) => &mut self.choices[s as usize],
            Part::Tool(i) => &mut *self.tools[i],
            Part::File(i) => &mut self.files[i].1,
            Part::Remove(i) => &mut self.files[i].2,
        }
    }
    fn width(&self, part: Part, ctx: &UiContext<'_>) -> f32 {
        if let Part::Pick(s) = part {
            self.choices[s as usize].preferred_width(ctx)
        } else {
            self.child(part)
                .measure(
                    Constraints::loose(Size::new(f32::INFINITY, ctx.control_height())),
                    ctx,
                )
                .width
        }
    }
    // Wrap only at control boundaries. A trailing group stays right aligned.
    fn row(
        &self,
        plan: &mut Plan,
        area: Rect,
        left: &[Part],
        right: &[Part],
        ctx: &UiContext<'_>,
    ) -> f32 {
        let gap = ctx.theme.spacing.s2.max(ctx.theme.spacing.touch_gap);
        let h = ctx.control_height();
        let mut x = area.x;
        let mut y = area.y;
        for (group, trailing) in [(left, false), (right, true)] {
            if group.is_empty() {
                continue;
            }

            let total = if trailing {
                group.iter().map(|&p| self.width(p, ctx) + gap).sum::<f32>() - gap
            } else {
                0.
            };
            if trailing && total <= area.width {
                if x + total > area.right() {
                    y += h + gap;
                }
                x = area.right() - total;
            }
            for &part in group {
                let w = self.width(part, ctx).min(area.width);
                if x > area.x && x + w > area.right() + f32::EPSILON {
                    x = area.x;
                    y += h + gap;
                }
                plan.items.push((part, Rect::new(x, y, w, h)));
                x += w + gap;
            }
        }
        y + h
    }

    fn plan(&self, r: Rect, ctx: &UiContext<'_>) -> Plan {
        use ComposerSetting::*;
        use Part::*;
        let t = ctx.theme;
        let s = t.spacing;
        let gap = s.s2.max(s.touch_gap);
        let pad = s.s3;
        let area = |y| {
            Rect::new(
                r.x + pad,
                y,
                (r.width - 2. * pad).max(0.),
                ctx.control_height(),
            )
        };
        let mut plan = Plan::default();
        let mut y = r.y;
        if self.style == ComposerStyle::Workspace {
            y = self.row(
                &mut plan,
                area(y + s.s1),
                &[Pick(Device), Pick(Project)],
                &[],
                ctx,
            ) + gap;
            plan.header = Some(Rect::new(
                r.x + s.s3,
                r.y,
                r.width - 2. * s.s3,
                y - r.y + t.radii.xl,
            ));
        }
        let top = y;
        y += s.s2;
        if !self.files.is_empty() {
            let row = area(y);
            let h = row.height;
            let mut x = row.x;
            for i in 0..self.files.len() {
                let w = self.width(File(i), ctx).min((row.width - h - gap).max(0.));
                if x > row.x && x + w + gap + h > row.right() {
                    x = row.x;
                    y += h + gap;
                }
                plan.items.push((File(i), Rect::new(x, y, w, h)));
                plan.items
                    .push((Remove(i), Rect::new(x + w + gap, y, h, h)));
                x += w + h + gap * 2.;
            }
            y += h + gap;
        }
        let line = font::line_height(copy_size(ctx));
        let draft = self
            .editor
            .height_at_width(r.width - s.s1 * 2., ctx)
            .min(line * 5.);
        let h = (draft + s.s4).max(ctx.control_height() + s.s3);
        let editor = Rect::new(r.x + s.s1, y, r.width - 2. * s.s1, h);
        plan.items.push((Draft, editor));
        y = editor.bottom() + gap;
        let command = self.style == ComposerStyle::Command;
        let mut lead = vec![Attach];
        lead.extend((0..self.tools.len()).map(Tool));
        let mut actions = vec![];
        if self.generating {
            actions.push(Stop);
        }
        if command {
            actions.extend([Queue, Send]);
            lead.extend([Fast, Pick(Model), Pick(Access)]);
            y = self.row(&mut plan, area(y), &lead, &actions, ctx);
            // The keyboard on the screen has no such keys.
            if !ctx.compact {
                plan.hint = Some(Rect::new(
                    r.x + s.s4,
                    y + s.s1,
                    r.width - 2. * s.s4,
                    t.control_heights.xs,
                ));
                y += s.s1 + t.control_heights.xs;
            }
        } else {
            if self.style == ComposerStyle::Workspace {
                lead.push(Pick(Access));
                actions.push(Pick(Model));
            }
            if self.audio {
                actions.push(Dictate);
            }
            if !self.generating || self.ready() {
                actions.push(if self.audio && !self.ready() {
                    Voice
                } else {
                    Send
                });
            }
            y = self.row(&mut plan, area(y), &lead, &actions, ctx);
        }
        y += s.s3;
        plan.frame = Rect::new(r.x, top, r.width, y - top);
        if self.style == ComposerStyle::Minimal && self.footer {
            y = self.row(
                &mut plan,
                area(y + gap),
                &[Pick(Project)],
                &[Pick(Model), Pick(Access)],
                ctx,
            );
        }
        plan.height = y - r.y;
        plan
    }

    fn popup(&self) -> Option<Part> {
        self.plan.items.iter().find_map(|&(part, _)| match part {
            Part::Pick(s) if self.choices[s as usize].is_open() => Some(part),
            _ => None,
        })
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: if ctx.is_focused(self.id) {
                Some(self.child(self.focus).id())
            } else {
                None
            },
            ..*ctx
        }
    }
    fn collect(&mut self) {
        if self.attach.was_clicked() {
            self.actions.push_back(ComposerAction::Attach);
        }
        if self.dictate.was_clicked() {
            self.actions.push_back(ComposerAction::Dictate);
        }
        if self.voice.was_clicked() {
            self.actions.push_back(ComposerAction::Voice);
        }
        if self.stop.was_clicked() {
            self.actions.push_back(ComposerAction::Stop);
        }
        if self.send.was_clicked() {
            self.submit(false);
        }
        if self.queue.was_clicked() {
            self.submit(true);
        }
        for (name, preview, _) in &mut self.files {
            if preview.was_clicked() {
                self.actions
                    .push_back(ComposerAction::Preview(name.clone()))
            }
        }
        if let Some(i) = self.files.iter_mut().position(|(_, _, b)| b.was_clicked()) {
            self.files.remove(i);
            self.focus = Part::Draft;
        }
        self.plan.items.retain(
            |&(part, _)| !matches!(part, Part::File(i)|Part::Remove(i) if i>=self.files.len()),
        );
    }
    fn tab(&mut self, back: bool) -> EventResponse {
        let items = self
            .plan
            .items
            .iter()
            .map(|&(p, _)| p)
            .filter(|&p| self.ready() || !matches!(p, Part::Send | Part::Queue));
        let next = if back {
            items.rev().skip_while(|&p| p != self.focus).nth(1)
        } else {
            items.skip_while(|&p| p != self.focus).nth(1)
        };
        if let Some(next) = next {
            self.focus = next;
            EventResponse::HANDLED_REPAINT
        } else {
            self.focus = Part::Draft;
            EventResponse::IGNORED
        }
    }
}

impl Widget for Composer {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.spacing.s8 * 22.
        };
        let plan = self.plan(Rect::new(0., 0., width, 0.), ctx);
        c.constrain(Size::new(width, plan.height))
    }
    fn layout(&mut self, rect: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.queue.set_disabled(!self.ready());
        self.send.set_disabled(!self.ready());
        let plan = self.plan(rect, ctx);
        if !plan.items.iter().any(|&(p, _)| p == self.focus) {
            self.focus = Part::Draft;
        }
        let child_ctx = self.context(ctx);
        let mut nodes = Vec::new();
        for &(part, b) in &plan.items {
            let mut node = self.child_mut(part).layout(b, &child_ctx);
            if let Part::Pick(setting) = part {
                node.label = setting.name().into();
            }
            if matches!(
                part,
                Part::Voice | Part::Send | Part::Attach | Part::Dictate | Part::Fast
            ) {
                let role = if part == Part::Fast {
                    AccessRole::Checkbox
                } else {
                    AccessRole::Button
                };
                let mut sem = Semantics::new(role)
                    .named(node.label.clone())
                    .disabled(!node.interactive);
                if part == Part::Fast {
                    sem = sem.selected(self.fast());
                }
                node.semantics = Some(sem);
            }
            nodes.push(node);
        }
        self.plan = plan;
        LayoutNode::new(self.id, "Composer", WidgetRole::Container, rect)
            .with_semantics(Semantics::new(AccessRole::Group).named("Message composer"))
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        if let Some(header) = self.plan.header {
            c.fill_rounded_rect(header, CornerRadii::all(t.radii.xl), p.surface_sunken);
        }
        let frame = self.plan.frame;
        let radius = CornerRadii::all(if self.style == ComposerStyle::Command {
            t.radii.lg
        } else {
            t.radii.xxl
        });
        let child_ctx = self.context(ctx);
        let editing = child_ctx.is_focused(self.editor.id());
        c.fill_rounded_rect(frame, radius, p.surface);
        let border = if editing {
            p.focus
        } else {
            p.field_border(self.editor.is_hovered())
        };
        c.stroke_rounded_rect(
            frame,
            radius,
            if editing {
                t.input_border_width()
            } else {
                t.border_width()
            },
            border,
        );
        if editing && ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(frame, radius, t.focus_width, t.focus_offset, p.focus);
        }
        if let Some(hint) = self.plan.hint {
            label(c, hint, self.hint(), t.type_scale.label, p.muted, false);
        }
        let popup = self.popup();
        for &(part, _) in &self.plan.items {
            if Some(part) != popup {
                self.child(part).paint(c, &child_ctx);
            }
        }
        if let Some(part) = popup {
            self.child(part).paint(c, &child_ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let child_ctx = self.context(ctx);
        if let Some(popup) = self.popup() {
            if !matches!(e, Event::Tick { .. } | Event::Resize(_) | Event::FocusLost) {
                let mut result = self.child_mut(popup).handle_event(e, &child_ctx);
                if let Event::KeyDown {
                    key: Key::Tab,
                    modifiers,
                    ..
                } = e
                {
                    return result.merge(self.tab(modifiers.shift));
                }
                result.handled = true;
                return result;
            }
        }
        if let Event::KeyDown { key, modifiers, .. } = e {
            if ctx.is_focused(self.id) {
                if *key == Key::Tab {
                    return self.tab(modifiers.shift);
                }
                if self.focus == Part::Draft
                    && *key == Key::Enter
                    && !modifiers.shift
                    && !modifiers.alt
                    && self.editor.composition().is_none()
                {
                    self.submit(
                        self.style == ComposerStyle::Command && (modifiers.meta || modifiers.ctrl),
                    );
                    self.collect();
                    return EventResponse::HANDLED_REPAINT;
                }
            }
        }
        let mut result = EventResponse::IGNORED;
        for i in 0..self.plan.items.len() {
            let part = self.plan.items[i].0;
            let response = self.child_mut(part).handle_event(e, &child_ctx);
            if response.request_focus {
                self.focus = part;
            }
            result = result.merge(response);
        }
        self.collect();
        result.release_focus &= !result.request_focus;
        result
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let caret = self.editor.ime_cursor_rect(&self.context(ctx))?;
        crate::input::set_ime_kind(crate::input::TextKind::Message);
        Some(caret)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child_ctx = self.context(ctx);
        for i in 0..self.plan.items.len() {
            let part = self.plan.items[i].0;
            let response = self
                .child_mut(part)
                .handle_accessibility_action(target, action, &child_ctx);
            if response.request_focus {
                self.focus = part;
            }
            if response.request_focus || response.handled {
                self.collect();
                return response;
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
}

impl CompletionEditor for Composer {
    fn completion_revision(&self, range: Range<usize>) -> Option<u64> {
        let writing = self.focus == Part::Draft;
        writing.then(|| self.editor.completion_revision(range))?
    }
    fn insert_completion(&mut self, intent: &CompletionIntent, text: &str, mention: bool) -> bool {
        self.editor.insert_completion(intent, text, mention)
    }
}
