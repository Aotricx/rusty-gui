//! Interactive project brief. Run with `--snapshot <file.png> [--light]` for an audited 2x PNG.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::widgets::*;
use rusty_gui::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, Insets, Key, LayoutNode,
    Point, Rect, Size, Theme, UiContext, Widget, WidgetId, WidgetRole, WindowConfig, font,
    run_window,
};
use std::{env, process};

const WIDTH: u32 = 752;
const HEIGHT: u32 = 608;

struct Caption {
    id: WidgetId,
    text: String,
    rect: Rect,
    size: f32,
    weight: FontWeight,
}

impl Default for Caption {
    fn default() -> Self {
        Self {
            id: WidgetId::next(),
            text: String::new(),
            rect: Rect::ZERO,
            size: 0.,
            weight: FontWeight::Medium,
        }
    }
}

#[derive(Clone)]
struct Brief {
    title: String,
    team: usize,
    notes: String,
    alerts: bool,
    sync: bool,
    public: bool,
    percent: f32,
}

struct Showcase {
    id: WidgetId,
    focus: Option<WidgetId>,
    bounds: Rect,
    captions: [Caption; 9],
    divider: f32,
    title: TextBox,
    team: PickList,
    notes: TextEditor,
    alerts: Checkbox,
    sync: Switch,
    private: Radio,
    public: Radio,
    slider: Slider,
    progress: ProgressBar,
    clear: Button,
    reset: Button,
    select: Button,
    save: Button,
    saved: Brief,
    status: &'static str,
}

impl Showcase {
    fn new() -> Self {
        let initial=Brief{title:"Field guide".into(),team:0,
            notes:"Collect illustrations and notes from the coastal survey.\nPair each species with its habitat, season and a short description.\n\nNext step: review the first set of sketches.".into(),
            alerts:true,sync:true,public:false,percent:65.};
        let mut demo = Self {
            id: WidgetId::next(),
            focus: None,
            bounds: Rect::ZERO,
            captions: Default::default(),
            divider: 0.,
            title: TextBox::new().with_placeholder("Untitled project"),
            team: PickList::new(["Design studio", "Editorial", "Research", "Production"]),
            notes: TextEditor::new()
                .with_label("Notes")
                .with_placeholder("Add project notes"),
            alerts: Checkbox::new("Notify team"),
            sync: Switch::new("Auto-sync"),
            private: Radio::new("Private"),
            public: Radio::new("Public"),
            slider: Slider::new(0., 100., 0.)
                .with_label("Completion")
                .with_step(5.),
            progress: ProgressBar::new(0., 100.),
            clear: Button::new("Clear notes").with_variant(ButtonVariant::Danger),
            reset: Button::new("Revert").with_variant(ButtonVariant::Ghost),
            select: Button::new("Select notes"),
            save: Button::new("Save draft").with_variant(ButtonVariant::Primary),
            saved: initial,
            status: "Edit the project details and save a draft for this session.",
        };
        demo.restore();
        demo
    }

    fn restore(&mut self) {
        self.title.set_value(&self.saved.title);
        self.team.set_selected(self.saved.team);
        self.notes.set_value(&self.saved.notes);
        self.alerts.set_checked(self.saved.alerts);
        self.sync.set_checked(self.saved.sync);
        self.private.set_selected(!self.saved.public);
        self.public.set_selected(self.saved.public);
        self.slider.set_value(self.saved.percent);
        self.progress.set_value(self.slider.value());
    }

    fn controls(&mut self) -> [&mut dyn Widget; 12] {
        [
            &mut self.title,
            &mut self.team,
            &mut self.notes,
            &mut self.alerts,
            &mut self.sync,
            &mut self.private,
            &mut self.public,
            &mut self.slider,
            &mut self.clear,
            &mut self.reset,
            &mut self.select,
            &mut self.save,
        ]
    }

    fn actions(&mut self) {
        self.progress.set_value(self.slider.value());
        if self.public.is_selected() && self.private.is_selected() {
            self.public
                .set_selected(self.focus == Some(self.public.id()));
            self.private.set_selected(!self.public.is_selected());
        }
        if self.clear.was_clicked() {
            self.notes.set_value("");
            self.status = "Notes cleared. Revert restores the saved draft.";
        }
        if self.reset.was_clicked() {
            self.restore();
            self.status = "Restored the saved draft.";
        }
        if self.select.was_clicked() {
            self.notes.select_all();
            self.focus = Some(self.notes.id());
            self.status = "Notes selected. Copy or type to replace them.";
        }
        if self.save.was_clicked() {
            self.saved = Brief {
                title: self.title.value().into(),
                team: self.team.selected().unwrap_or_default(),
                notes: self.notes.value().into(),
                alerts: self.alerts.is_checked(),
                sync: self.sync.is_checked(),
                public: self.public.is_selected(),
                percent: self.slider.value(),
            };
            self.status = "Draft saved for this session.";
        }
    }
}

impl Widget for Showcase {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(WIDTH as f32, HEIGHT as f32))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let ctx = &UiContext {
            focused: self.focus,
            ..*ctx
        };
        let t = ctx.theme;
        let s = t.spacing;
        let pad = Insets::all(s.s6);
        let inner = r.inset(pad);
        let x = inner.x;
        let w = inner.width;
        let col = (w - s.s8) * 0.5;
        let right = inner.right() - col;
        let h = ctx.control_height();
        let ts = t.type_scale;
        let mut y = inner.y;
        let mut children = Vec::new();
        let mut captions = self.captions.iter_mut();
        let mut caption = |text: &str, x, y, width, size, weight| {
            let height = font::line_height(size);
            if let Some(cap) = captions.next() {
                cap.text = text.into();
                cap.size = size;
                cap.weight = weight;
                cap.rect = Rect::new(x, y, width, height);
            }
            height
        };
        y += caption("Project brief", x, y, w, ts.display, FontWeight::SemiBold) + s.s1;
        y += caption(self.status, x, y, w, ts.copy, FontWeight::Regular) + s.s6;
        caption("Project name", x, y, col, ts.label, FontWeight::Medium);
        y += caption("Team", right, y, col, ts.label, FontWeight::Medium) + s.s2;
        children.push(self.title.layout(Rect::new(x, y, col, h), ctx));
        self.team.set_viewport(r);
        children.push(self.team.layout(Rect::new(right, y, col, h), ctx));
        y += h + s.s5;
        y += caption("Notes", x, y, w, ts.label, FontWeight::Medium) + s.s2;
        let notes_h = (inner.bottom()
            - y
            - 2. * (s.s5 + font::line_height(ts.label) + s.s2 + h)
            - s.s6
            - s.s5
            - h)
            .max(h);
        children.push(self.notes.layout(Rect::new(x, y, w, notes_h), ctx));
        y += notes_h + s.s5;
        caption("Updates", x, y, col, ts.label, FontWeight::Medium);
        y += caption("Visibility", right, y, col, ts.label, FontWeight::Medium) + s.s2;
        let half = (col - s.s2) * 0.5;
        for (widget, left) in [
            (&mut self.alerts as &mut dyn Widget, x),
            (&mut self.sync, x + half + s.s2),
            (&mut self.private, right),
            (&mut self.public, right + half + s.s2),
        ] {
            children.push(widget.layout(Rect::new(left, y, half, h), ctx));
        }
        y += h + s.s5;
        caption("Completion", x, y, col, ts.label, FontWeight::Medium);
        y += caption(
            &format!("Progress  {:.0}%", self.progress.value()),
            right,
            y,
            col,
            ts.label,
            FontWeight::Medium,
        ) + s.s2;
        children.push(self.slider.layout(Rect::new(x, y, col, h), ctx));
        children.push(self.progress.layout(Rect::new(right, y, col, h), ctx));
        self.divider = y + h + s.s6;
        y = self.divider + s.s5;
        let constraints = Constraints::loose(inner.size());
        let width = self.clear.measure(constraints, ctx).width;
        children.push(self.clear.layout(Rect::new(x, y, width, h), ctx));
        let mut edge = inner.right();
        for button in [&mut self.save, &mut self.select, &mut self.reset] {
            let width = button.measure(constraints, ctx).width;
            edge -= width;
            children.push(button.layout(Rect::new(edge, y, width, h), ctx));
            edge -= s.s3;
        }
        for cap in &self.captions {
            let ink = if cap.weight == FontWeight::Regular {
                t.palette.muted
            } else {
                t.palette.text
            };
            children.push(
                LayoutNode::new(cap.id, &cap.text, WidgetRole::Text, cap.rect).with_contrast(
                    ink,
                    t.palette.surface,
                    false,
                ),
            );
        }
        LayoutNode::new(self.id, "Project brief", WidgetRole::Surface, r)
            .with_padding(pad)
            .with_children(children)
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let ctx = &UiContext {
            focused: self.focus,
            ..*ctx
        };
        let t = ctx.theme;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.xl);
        c.draw_elevation_shadow(self.bounds, radii, 2, t.mode);
        c.fill_rounded_rect(self.bounds, radii, p.surface);
        c.stroke_rounded_rect(self.bounds, radii, t.focus_width * 0.5, p.border);
        for cap in &self.captions {
            let color = if cap.weight == FontWeight::Regular {
                p.muted
            } else {
                p.text
            };
            c.push_clip(cap.rect);
            c.draw_text(
                &cap.text,
                Point::new(cap.rect.x, cap.rect.y),
                cap.size,
                cap.weight,
                color,
            );
            c.pop_clip();
        }
        let inset = t.spacing.s6;
        c.draw_line(
            Point::new(self.bounds.x + inset, self.divider),
            Point::new(self.bounds.right() - inset, self.divider),
            t.focus_width * 0.5,
            p.border_subtle,
        );
        let widgets: [&dyn Widget; 13] = [
            &self.title,
            &self.notes,
            &self.alerts,
            &self.sync,
            &self.private,
            &self.public,
            &self.slider,
            &self.progress,
            &self.clear,
            &self.reset,
            &self.select,
            &self.save,
            &self.team,
        ];
        for w in widgets {
            w.paint(c, ctx);
        }
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let ctx = &UiContext {
            focused: self.focus,
            ..*ctx
        };
        let mut combined = EventResponse::IGNORED;
        let mut target = None;
        let open = self.team.is_open();
        if open {
            combined = self.team.handle_event(event, ctx);
            if combined.handled || self.team.is_open() {
                return combined;
            }
        }
        for widget in self.controls() {
            if open && Some(widget.id()) == ctx.focused {
                continue;
            }
            let resp = widget.handle_event(event, ctx);
            if resp.request_focus {
                target = Some(widget.id());
            }
            combined = combined.merge(resp);
        }
        if !combined.handled {
            if let Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } = event
            {
                let widgets = self.controls();
                let n = widgets.len();
                let current = widgets.iter().position(|w| Some(w.id()) == ctx.focused);
                let next = if modifiers.shift {
                    (current.unwrap_or(0) + n - 1) % n
                } else {
                    current.map_or(0, |i| (i + 1) % n)
                };
                target = Some(widgets[next].id());
                combined = EventResponse::HANDLED_REPAINT;
            }
        }
        if target.is_some() || combined.release_focus {
            self.focus = target;
        }
        self.actions();
        EventResponse {
            request_focus: target.is_some(),
            release_focus: self.focus.is_none() && combined.release_focus,
            ..combined
        }
    }
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let demo = Showcase::new();
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let Some(path) = args.get(i + 1) else {
            eprintln!("Missing PNG path");
            process::exit(2)
        };
        let mut host = HeadlessHost::new(demo, theme, WIDTH, HEIGHT, 2., false);
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("{findings:#?}");
            process::exit(1);
        }
        if let Err(e) = host.render_to_png(path) {
            eprintln!("{e}");
            process::exit(1);
        }
    } else if let Err(e) = run_window(
        WindowConfig::desktop("Widget showcase", WIDTH, HEIGHT, theme),
        demo,
    ) {
        eprintln!("{e}");
        process::exit(1);
    }
}
