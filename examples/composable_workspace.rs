//! An interactive audio-control layout. Use --snapshot <file.png> [--light].
use rusty_gui::{
    layout_engine::{Axis, Length, Sizing},
    platform::headless::HeadlessHost,
    widgets::{
        combo_box::ComboBox, containers::Column, pane_grid::PaneGrid, popover::Popover, rule::Rule,
        scrollable::Scrollable, themer::Themer, vertical_slider::VerticalSlider,
        virtual_list::VirtualList,
    },
    *,
};
use std::{cell::RefCell, env, process, rc::Rc};

const WIDTH: u32 = 920;
const HEIGHT: u32 = 544;

fn text(canvas: &mut Canvas<'_>, r: Rect, label: &str, size: f32, color: Color) {
    let weight = FontWeight::Medium;
    let height = font::measure_text(label, size, weight).height;
    canvas.push_clip(r);
    canvas.draw_text(
        label,
        Point::new(r.x, r.center().y - height * 0.5),
        size,
        weight,
        color,
    );
    canvas.pop_clip();
}
struct Panel<W> {
    bounds: Rect,
    title: &'static str,
    detail: String,
    child: W,
}
impl<W: Widget> Panel<W> {
    fn new(title: &'static str, detail: &str, child: W) -> Self {
        Self {
            bounds: Rect::ZERO,
            title,
            detail: detail.into(),
            child,
        }
    }
}
impl<W: Widget> Widget for Panel<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.child.measure(l, c)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let s = c.theme.spacing;
        let mut body = r.inset(Insets::all(s.s5));
        let header = s.s8 * 2.;
        body.y += header;
        body.height = (body.height - header).max(0.);
        LayoutNode::new(self.id(), self.title, WidgetRole::Surface, r)
            .with_children(vec![self.child.layout(body, c)])
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let s = t.spacing;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.xl);
        canvas.fill_rounded_rect(self.bounds, radii, p.surface);
        canvas.stroke_rounded_rect(self.bounds, radii, t.focus_width * 0.5, p.border);
        let mut line = self.bounds.inset(Insets::all(s.s5));
        line.height = s.s6;
        text(canvas, line, self.title, t.type_scale.heading, p.text);
        line.y += s.s6;
        text(canvas, line, &self.detail, t.type_scale.copy, p.muted);
        self.child.paint(canvas, c);
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        self.child.handle_event(e, c)
    }
}

pub(crate) struct Studio {
    id: WidgetId,
    bounds: Rect,
    focus: Option<WidgetId>,
    grid: PaneGrid,
    rule: Rule,
    gain: Themer<Panel<VerticalSlider>>,
    pub(crate) preset: ComboBox,
    help: Popover<Button, Column>,
}
impl Studio {
    pub(crate) fn new(light: bool) -> Self {
        let layers = Rc::new(RefCell::new(LayerStack::new()));
        let names = [
            "Glass bells",
            "Warm keys",
            "Tape echo",
            "Soft strings",
            "Felt piano",
            "Brush kit",
            "Low brass",
            "Reed organ",
            "Night rain",
            "Deep bass",
        ];
        let samples = VirtualList::new(100_000, move |i| {
            format!("{:06}     {}", i + 1, names[i % names.len()])
        });
        let effects = [
            "Equalizer",
            "Compressor",
            "Tape saturation",
            "Stereo delay",
            "Room reverb",
            "Chorus",
            "Limiter",
            "De-esser",
            "Noise gate",
            "Flanger",
            "Pitch shift",
            "Vibrato",
            "Phaser",
            "Low-pass filter",
            "High-pass filter",
        ];
        let mut rack = Column::new();
        for (i, effect) in effects.iter().enumerate() {
            rack = rack.push_sized(
                Switch::new(*effect).with_checked(matches!(i, 0 | 1 | 4 | 6)),
                Sizing::new(Length::Fill, Length::Shrink),
            );
        }
        let mut grid = PaneGrid::new(Panel::new("Samples", "100,000 recordings", samples))
            .with_minimum(Size::new(220., 160.));
        grid.split(
            grid.first_pane(),
            Axis::Horizontal,
            Panel::new("Effects", "Signal chain", Scrollable::new(rack)),
        );
        let gain = Themer::new(
            Panel::new(
                "Gain",
                "",
                VerticalSlider::new(0., 100., 68.).with_label("Gain"),
            ),
            if light {
                Theme::default_dark()
            } else {
                Theme::default_light()
            },
        );
        let help = Popover::new(
            Button::new("Options"),
            Column::new()
                .push(Checkbox::new("Loop playback"))
                .push(Checkbox::new("Normalize audio")),
        )
        .with_layers(layers.clone());
        let preset = ComboBox::new([
            "Ambient",
            "Acoustic",
            "Clean studio",
            "Concert hall",
            "Lo-fi",
            "Vocal booth",
        ])
        .with_layers(layers);
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            focus: None,
            grid,
            rule: Rule::horizontal(),
            gain,
            preset,
            help,
        }
    }
    fn controls(&mut self) -> [&mut dyn Widget; 4] {
        [
            &mut self.preset,
            &mut self.help,
            &mut self.grid,
            &mut self.gain,
        ]
    }
}
impl Widget for Studio {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, _: &UiContext<'_>) -> Size {
        l.constrain(Size::new(WIDTH as f32, HEIGHT as f32))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let c = &UiContext {
            focused: self.focus,
            ..*c
        };
        let s = c.theme.spacing;
        let h = c.control_height();
        self.preset.set_viewport(r);
        self.help.set_viewport(r);
        let action = Rect::new(r.right() - s.s8 * 3., r.y, s.s8 * 3., h);
        let preset = Rect::new(action.x - s.s3 - s.s8 * 7., r.y, s.s8 * 7., h);
        let line = Rect::new(r.x, r.y + h + s.s5, r.width, s.s0_5);
        let y = line.bottom() + s.s5;
        let mut grid = Rect::new(r.x, y, r.width, r.bottom() - y);
        let gain = Rect::new(r.right() - s.s8 * 4., grid.y, s.s8 * 4., grid.height);
        grid.width = (gain.x - grid.x - s.s6).max(0.);
        self.gain.child.detail = format!("{} percent", self.gain.child.child.value());
        let nodes = vec![
            self.grid.layout(grid, c),
            self.gain.layout(gain, c),
            self.rule.layout(line, c),
            self.preset.layout(preset, c),
            self.help.layout(action, c),
        ];
        LayoutNode::new(self.id, "Studio", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let c = &UiContext {
            focused: self.focus,
            ..*c
        };
        let t = c.theme;
        let s = t.spacing;
        let r = self.bounds;
        let h = c.control_height();
        text(
            canvas,
            Rect::new(r.x, r.y, r.width - s.s8 * 13., h),
            "Sound studio",
            t.type_scale.display,
            t.palette.text,
        );
        text(
            canvas,
            Rect::new(r.right() - s.s8 * 12. - s.s3, r.y, s.s8 * 2., h),
            "Preset",
            t.type_scale.copy,
            t.palette.muted,
        );
        self.rule.paint(canvas, c);
        self.grid.paint(canvas, c);
        self.gain.paint(canvas, c);
        self.preset.paint(canvas, c);
        self.help.paint(canvas, c);
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let c = &UiContext {
            focused: self.focus,
            ..*c
        };
        let open = if self.preset.is_open() {
            Some(self.preset.id())
        } else if self.help.is_open() {
            Some(self.help.id())
        } else {
            None
        };
        let mut result = EventResponse::IGNORED;
        let mut next = self.focus;
        for w in self.controls() {
            if open.is_some() && open != Some(w.id()) {
                continue;
            }
            let response = w.handle_event(e, c);
            if response.request_focus {
                next = Some(w.id());
            } else if response.release_focus && next == Some(w.id()) {
                next = None;
            }
            result = result.merge(response);
            if response.handled {
                break;
            }
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if !result.handled {
                let controls = self.controls();
                let n = controls.len();
                let i = controls.iter().position(|w| Some(w.id()) == next);
                let i = if modifiers.shift {
                    (i.unwrap_or(0) + n - 1) % n
                } else {
                    i.map_or(0, |i| (i + 1) % n)
                };
                next = Some(controls[i].id());
                result = EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        self.focus = next;
        result
    }
}
fn main() {
    let args: Vec<_> = env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let demo = Studio::new(args.iter().any(|a| a == "--light"));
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
        WindowConfig::desktop("Sound studio", WIDTH, HEIGHT, theme),
        demo,
    ) {
        eprintln!("{e}");
        process::exit(1);
    }
}
