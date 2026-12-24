//! Every widget a person types in, in one window, to try dead keys and input methods.
//!
//! - Live: `cargo run --example typing` (`--light`, and `--log` prints each text as it changes).
//! - Picture: `cargo run --example typing -- --snapshot out.png [--light] [--compact]`
use rusty_gui::{
    font,
    input::{RouteItem, Router},
    platform::headless::HeadlessHost,
    richtext::ImageSyntax,
    syntax::Lang,
    widgets::{
        CodeEditor, ComposerStyle,
        agent::{PromptInput, SecureInput},
    },
    *,
};

/// The names over the fields: a text box, a search field, a combo box, a password, a text editor, a
/// rich text editor, a code editor, a terminal, a composer and a prompt input.
const NAMES: [&str; 10] = [
    "Name", "Look for", "City", "Password", "Message", "Notes", "Source", "Shell", "Reply",
    "Prompt",
];

struct Typing {
    id: WidgetId,
    text: TextBox,
    search: SearchField,
    combo: ComboBox,
    secret: SecureInput,
    editor: TextEditor,
    rich: RichTextEditor,
    code: CodeEditor,
    terminal: Terminal,
    composer: Composer,
    prompt: PromptInput,
    router: Router<usize>,
    labels: [WidgetId; 10],
    at: [(Rect, Rect); 10],
    log: bool,
    sent: String,
    said: [String; 10],
}

impl Typing {
    fn new(log: bool) -> Self {
        let mut router = Router::new();
        router.set_focused(Some(0));
        Self {
            id: WidgetId::next(),
            text: TextBox::new().with_label(NAMES[0]),
            search: SearchField::new().with_label(NAMES[1]),
            combo: ComboBox::new(["Zürich", "京都", "서울"]).with_label(NAMES[2]),
            secret: SecureInput::new(NAMES[3]),
            editor: TextEditor::new().with_label(NAMES[4]),
            rich: RichTextEditor::new(),
            code: CodeEditor::new("let place = \"\";\n", Lang::Rust),
            terminal: Terminal::new(),
            composer: Composer::new(ComposerStyle::Minimal),
            prompt: PromptInput::new().with_label(NAMES[9]),
            router,
            labels: std::array::from_fn(|_| WidgetId::next()),
            at: [(Rect::ZERO, Rect::ZERO); 10],
            log,
            sent: String::new(),
            said: Default::default(),
        }
    }

    fn fields(&mut self) -> [&mut dyn Widget; 10] {
        [
            &mut self.text,
            &mut self.search,
            &mut self.combo,
            &mut self.secret,
            &mut self.editor,
            &mut self.rich,
            &mut self.code,
            &mut self.terminal,
            &mut self.composer,
            &mut self.prompt,
        ]
    }

    fn field(&self, i: usize) -> &dyn Widget {
        [
            &self.text as &dyn Widget,
            &self.search,
            &self.combo,
            &self.secret,
            &self.editor,
            &self.rich,
            &self.code,
            &self.terminal,
            &self.composer,
            &self.prompt,
        ][i]
    }

    /// The terminal has no program, so it shows what was typed itself.
    fn echo(&mut self) {
        let typed = self.terminal.take_input();
        if !typed.is_empty() {
            self.sent.push_str(&String::from_utf8_lossy(&typed));
            self.terminal.feed_bytes(&typed);
        }
    }

    fn report(&mut self) {
        let now = [
            self.text.value().to_owned(),
            self.search.value().to_owned(),
            self.combo.query().to_owned(),
            self.secret.value().to_owned(),
            self.editor.value().to_owned(),
            self.rich.markdown(ImageSyntax::Markdown),
            self.code.text().to_owned(),
            self.sent.clone(),
            self.composer.value().to_owned(),
            self.prompt.value().to_owned(),
        ];
        for (i, now) in now.into_iter().enumerate() {
            if now != self.said[i] {
                println!("{}={now:?}", NAMES[i]);
                self.said[i] = now;
            }
        }
    }
}

impl Widget for Typing {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, b: Rect, ctx: &UiContext) -> LayoutNode {
        let s = ctx.theme.spacing;
        let columns = if ctx.compact { 1 } else { 2 };
        let gap = s.s4;
        let width = (b.width - gap * (columns - 1) as f32) / columns as f32;
        let label = font::line_height(ctx.theme.type_scale.label) + s.s1;
        let rows = 10usize.div_ceil(columns);
        // Fields of one line first, then those with several.
        let small = 4 / columns;
        let line = ctx.control_height();
        let rest = b.height - (label + line) * small as f32 - gap * (rows - 1) as f32;
        // A composer has rows of buttons under its text.
        let share = rest / ((rows - small) as f32 + 1.2);
        let mut y = b.y;
        for (i, at) in self.at.iter_mut().enumerate() {
            let height = match i {
                0..4 => line,
                8 => share * if ctx.compact { 2.2 } else { 1.8 } - label,
                9 if columns == 2 => share * 1.8 - label,
                _ => share - label,
            };
            let x = b.x + (width + gap) * (i % columns) as f32;
            *at = (
                Rect::new(x, y, width, label),
                Rect::new(x, y + label, width, height),
            );
            if i % columns == columns - 1 {
                y += label + height + gap;
            }
        }
        let (at, labels, router, id) = (self.at, self.labels, self.router.clone(), self.id);
        let mut nodes = Vec::new();
        for (i, field) in self.fields().into_iter().enumerate() {
            let child = router.child_ctx(id, &i, field.id(), ctx);
            let p = &ctx.theme.palette;
            nodes.push(
                LayoutNode::new(labels[i], NAMES[i], WidgetRole::Text, at[i].0)
                    .with_contrast(p.muted, p.bg, false),
            );
            nodes.push(field.layout(at[i].1, &child));
        }
        LayoutNode::new(id, "Typing", WidgetRole::Container, b).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas, ctx: &UiContext) {
        let t = ctx.theme;
        // The list of the combo box lies over the fields below it.
        for i in (0..10).filter(|i| *i != 2).chain([2]) {
            let (label, _) = self.at[i];
            c.draw_text(
                NAMES[i],
                Point::new(label.x, label.y),
                t.type_scale.label,
                FontWeight::Medium,
                t.palette.muted,
            );
            let field = self.field(i);
            field.paint(c, &self.router.child_ctx(self.id, &i, field.id(), ctx));
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext) -> Option<Rect> {
        let i = *self.router.focused()?;
        let field = self.field(i);
        field.ime_cursor_rect(&self.router.child_ctx(self.id, &i, field.id(), ctx))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        let (at, id) = (self.at, self.id);
        let mut router = std::mem::take(&mut self.router);
        let mut items: Vec<_> = self
            .fields()
            .into_iter()
            .enumerate()
            .map(|(i, widget)| RouteItem::leaf(i, at[i].1, widget))
            .collect();
        let response = router.route(id, &mut items, e, ctx);
        drop(items);
        self.router = router;
        self.echo();
        if self.log {
            self.report();
        }
        response
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    let theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = has("--compact");
    let (width, height) = if compact { (390, 1560) } else { (860, 800) };
    let mut app = Typing::new(has("--log"));
    let Some(i) = args.iter().position(|a| a == "--snapshot") else {
        return run_window(WindowConfig::desktop("Typing", width, height, theme), app);
    };
    let path = args.get(i + 1).ok_or("Expected a PNG path")?;
    app.router.set_focused(Some(4));
    let mut host = HeadlessHost::new(app, theme, width, height, 2., compact);
    host.focused = Some(host.widget.id());
    host.render();
    // In the middle of a composition in every field.
    for i in 0..10 {
        host.widget.router.set_focused(Some(i));
        host.dispatch(&Event::TextInput("Grüße ".into()));
        host.dispatch(&Event::Ime(ImeEvent::Start));
        host.dispatch(&Event::Ime(ImeEvent::Preedit {
            text: "にほんご".into(),
            selection: Some(12..12),
            replacement: None,
        }));
    }
    let findings = host.audit();
    if !findings.is_empty() {
        return Err(format!("{findings:?}"));
    }
    host.render_to_png(path).map_err(|e| e.to_string())?;
    Ok(())
}
