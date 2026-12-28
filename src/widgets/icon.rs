//! 24-unit crisp vector icon set (`Icon`) and accessible `IconButton`.

mod app;
use super::button::{animate_hover, fast_animation, sample};
use super::{Avatar, Control};
use crate::{
    Animated, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, LayoutNode, Point,
    Rect, Size, UiContext, Widget, WidgetId, WidgetRole,
};

/// Outlined symbols drawn on a square 24-unit grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconName {
    /// Plus symbol.
    Plus,
    /// Minus symbol.
    Minus,
    /// Close symbol.
    Close,
    /// Check symbol.
    Check,
    /// Search symbol.
    Search,
    /// Chevron down symbol.
    ChevronDown,
    /// Chevron up symbol.
    ChevronUp,
    /// Chevron left symbol.
    ChevronLeft,
    /// Chevron right symbol.
    ChevronRight,
    /// Settings symbol.
    Settings,
    /// Sun symbol.
    Sun,
    /// Moon symbol.
    Moon,
    /// Palette symbol.
    Palette,
    /// Copy symbol.
    Copy,
    /// Trash symbol.
    Trash,
    /// Edit symbol.
    Edit,
    /// Refresh symbol.
    Refresh,
    /// Info symbol.
    Info,
    /// Warning symbol.
    Warning,
    /// Alert circle symbol.
    AlertCircle,
    /// Folder symbol.
    Folder,
    /// File symbol.
    File,
    /// An open book.
    Book,
    /// Calendar symbol.
    Calendar,
    /// Sliders symbol.
    Sliders,
    /// Menu symbol.
    Menu,
    /// More horizontal symbol.
    MoreHorizontal,
    /// Play symbol.
    Play,
    /// Pause symbol.
    Pause,
    /// Loudspeaker.
    Volume,
    /// Loudspeaker that is off.
    VolumeOff,
    /// Words below a picture.
    Captions,
    /// Stop symbol.
    Stop,
    /// Sparkles symbol.
    Sparkles,
    /// Microphone for dictation.
    Microphone,
    /// Voice waveform.
    Waveform,
    /// Laptop computer.
    Laptop,
    /// Arrow up symbol.
    ArrowUp,
    /// Arrow down symbol.
    ArrowDown,
    /// Chain link symbol.
    Link,
    /// Node-and-edge diagram symbol (one parent, two children).
    Diagram,
    /// Source-control branch symbol.
    Branch,
    /// Five-point star outline.
    Star,
    /// Reply arrow symbol.
    Reply,
    /// Code brackets symbol (`</>`).
    Code,
    /// Maximize symbol (corners pointing outward).
    Maximize,
    /// Minimize symbol (corners pointing inward).
    Minimize,
    /// Status mark: circle with a check (success, done).
    CheckCircle,
    /// Status mark: circle with a cross (failed, rejected).
    CrossCircle,
    /// Status mark: clock (pending, scheduled).
    Clock,
    /// Status mark: empty circle (idle, not started).
    Circle,
    /// Open box with an arrow leaving its top-right corner (open externally).
    ExternalLink,
    /// Rounded rectangle split into three equal vertical columns (board view).
    Columns,
    /// Lid bar over a box with a handle slot (archive).
    Archive,
    /// Speech bubble symbol for messages.
    Chat,
    /// Framed landscape symbol for pictures.
    Picture,
    /// A house, for the first page of an app.
    Home,
    /// An envelope.
    Mail,
    /// A tray for what came in.
    Inbox,
    /// A paper plane.
    Send,
    /// A paper clip.
    Attachment,
    /// A bell, for alerts.
    Bell,
    /// A crossed out bell.
    BellOff,
    /// A drawing pin.
    Pin,
    /// A flag on its pole.
    Flag,
    /// One person.
    Person,
    /// Several people.
    People,
    /// A smiling face, for symbols and reactions.
    Smile,
    /// A written page.
    Note,
    /// Four squares, for all apps or extensions.
    Grid,
    /// An arrow into a tray.
    Download,
    /// An open eye.
    Eye,
    /// A crossed out eye.
    EyeOff,
    /// A closed padlock.
    Lock,
    /// An arrow that turns back.
    Undo,
    /// An arrow that turns forward again.
    Redo,
    /// Two arrows back, for an answer to everybody.
    ReplyAll,
    /// An arrow onward, the mirror image of a reply.
    Forward,
}

pub(super) fn square(r: Rect, side: f32) -> Rect {
    let side = side.min(r.width).min(r.height);
    Rect::new(
        r.center().x - side * 0.5,
        r.center().y - side * 0.5,
        side,
        side,
    )
}

/// Centers a vector symbol in the given rectangle using a logical-pixel stroke.
pub fn draw_icon(c: &mut Canvas<'_>, rect: Rect, icon: IconName, stroke_width: f32, color: Color) {
    use IconName::*;
    let scale = rect.width.min(rect.height) / 24.;
    if scale <= 0. || stroke_width <= 0. {
        return;
    }
    let at = |x: f32, y: f32| {
        Point::new(
            rect.center().x + (x - 12.) * scale,
            rect.center().y + (y - 12.) * scale,
        )
    };
    let w = stroke_width.min(scale * 3.);
    let path = |c: &mut Canvas<'_>, points: &[(u8, u8)]| {
        let point = |(x, y): (u8, u8)| at(x.into(), y.into());
        for pair in points.windows(2) {
            c.draw_line(point(pair[0]), point(pair[1]), w, color);
        }
    };
    let outline = |c: &mut Canvas<'_>, x: f32, y: f32, a: f32, b: f32, r: f32| {
        let p = at(x, y);
        c.stroke_rounded_rect(
            Rect::new(p.x, p.y, a * scale, b * scale),
            CornerRadii::all(r * scale),
            w,
            color,
        );
    };
    let ring =
        |c: &mut Canvas<'_>, x: f32, y: f32, r: f32| outline(c, x - r, y - r, 2. * r, 2. * r, r);
    let dot = |c: &mut Canvas<'_>, x, y| c.fill_circle(at(x, y), 1.55 * scale, color);
    match icon {
        Plus | Minus => {
            path(c, &[(4, 12), (20, 12)]);
            if icon == Plus {
                path(c, &[(12, 4), (12, 20)]);
            }
        }
        Close => {
            path(c, &[(5, 5), (19, 19)]);
            path(c, &[(5, 19), (19, 5)]);
        }
        Check => path(c, &[(3, 12), (9, 18), (21, 6)]),
        Search => {
            ring(c, 10., 10., 8.);
            path(c, &[(15, 15), (21, 21)]);
        }
        ChevronDown => path(c, &[(5, 9), (12, 16), (19, 9)]),
        ChevronUp => path(c, &[(5, 15), (12, 8), (19, 15)]),
        ChevronLeft => path(c, &[(15, 5), (8, 12), (15, 19)]),
        ChevronRight => path(c, &[(9, 5), (16, 12), (9, 19)]),
        Settings | Sun => {
            for i in 0..8 {
                let (y, x) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                let point = |r: f32| at(12. + x * r, 12. + y * r);
                c.draw_line(
                    point(8.),
                    point(10.),
                    if icon == Settings { w * 1.6 } else { w },
                    color,
                );
            }
            if icon == Settings {
                ring(c, 12., 12., 9.);
                ring(c, 12., 12., 4.);
            } else {
                ring(c, 12., 12., 5.5);
            }
        }
        Moon => {
            // Two circular arcs meet at the tips of the crescent.
            for (center, r, start, sweep) in
                [(12., 9., 0., 270.), (20., 65_f32.sqrt(), -172.875, -104.25)]
            {
                let p = |i: f32| {
                    let (y, x) =
                        ((start + sweep * i / 32.) * std::f32::consts::PI / 180.).sin_cos();
                    at(center + r * x, 24. - center + r * y)
                };
                for i in 0..32 {
                    c.draw_line(p(i as f32), p((i + 1) as f32), w, color);
                }
            }
        }
        Palette => {
            path(
                c,
                &[
                    (12, 21),
                    (7, 20),
                    (3, 16),
                    (2, 11),
                    (4, 6),
                    (9, 3),
                    (15, 3),
                    (20, 6),
                    (22, 10),
                    (21, 14),
                    (18, 15),
                    (14, 15),
                    (13, 17),
                    (14, 20),
                    (12, 21),
                ],
            );
            for (x, y) in [(7., 12.), (10., 8.), (15., 8.), (18., 11.)] {
                dot(c, x, y);
            }
        }
        Copy => {
            outline(c, 8., 8., 14., 14., 3.);
            path(c, &[(15, 5), (15, 3), (4, 3), (3, 4), (3, 15), (5, 15)]);
        }
        Trash => {
            path(c, &[(3, 6), (21, 6)]);
            path(c, &[(9, 6), (9, 3), (15, 3), (15, 6)]);
            path(c, &[(5, 6), (6, 21), (18, 21), (19, 6)]);
            for x in [10, 14] {
                path(c, &[(x, 10), (x, 17)]);
            }
        }
        Edit => {
            path(c, &[(3, 21), (4, 15), (16, 3), (21, 8), (9, 20), (3, 21)]);
            path(c, &[(13, 6), (18, 11)]);
        }
        Refresh => {
            for sign in [-1., 1.] {
                let p = |i: f32| {
                    let (y, x) = (i * std::f32::consts::PI / 24.).sin_cos();
                    at(12. + sign * x * 9., 12. + sign * y * 9.)
                };
                for i in 2..21 {
                    c.draw_line(p(i as f32), p((i + 1) as f32), w, color);
                }
            }
            path(c, &[(3, 21), (3, 15), (9, 15)]);
            path(c, &[(21, 3), (21, 9), (15, 9)]);
        }
        Info | Warning | AlertCircle => {
            if icon == Warning {
                path(c, &[(12, 3), (22, 21), (2, 21), (12, 3)]);
            } else {
                ring(c, 12., 12., 10.5);
            }
            if icon == Info {
                dot(c, 12., 7.5);
                path(c, &[(11, 11), (12, 11), (12, 17)]);
            } else {
                path(c, &[(12, 9), (12, 13)]);
                dot(c, 12., 17.);
            }
        }
        Folder => path(
            c,
            &[(2, 5), (9, 5), (12, 8), (22, 8), (22, 19), (2, 19), (2, 5)],
        ),
        File => {
            path(c, &[(5, 2), (14, 2), (20, 8), (20, 22), (5, 22), (5, 2)]);
            path(c, &[(14, 2), (14, 8), (20, 8)]);
        }
        Book => {
            for edge in [2, 22] {
                let shoulder = (edge + 12) / 2;
                path(
                    c,
                    &[
                        (12, 6),
                        (shoulder, 4),
                        (edge, 4),
                        (edge, 18),
                        (shoulder, 18),
                        (12, 20),
                    ],
                );
            }
            path(c, &[(12, 6), (12, 20)]);
        }
        Calendar => {
            outline(c, 2., 4., 20., 18., 3.);
            path(c, &[(3, 10), (21, 10)]);
            for x in [7, 17] {
                path(c, &[(x, 2), (x, 6)]);
            }
        }
        Sliders => {
            for (x, y) in [(8, 5), (16, 12), (10, 19)] {
                path(c, &[(3, y), (x - 2, y)]);
                path(c, &[(x + 2, y), (21, y)]);
                ring(c, x.into(), y.into(), 3.);
            }
        }
        Menu => {
            for y in [5, 12, 19] {
                path(c, &[(3, y), (21, y)]);
            }
        }
        MoreHorizontal => {
            for x in [5., 12., 19.] {
                dot(c, x, 12.);
            }
        }
        Play => path(c, &[(6, 3), (21, 12), (6, 21), (6, 3)]),
        Pause => {
            for x in [8, 16] {
                path(c, &[(x, 4), (x, 20)]);
            }
        }
        Volume | VolumeOff => {
            path(
                c,
                &[(2, 9), (6, 9), (12, 4), (12, 20), (6, 15), (2, 15), (2, 9)],
            );
            if icon == VolumeOff {
                path(c, &[(16, 9), (22, 15)]);
                path(c, &[(16, 15), (22, 9)]);
            } else {
                path(c, &[(16, 9), (17, 12), (16, 15)]);
                path(c, &[(19, 6), (21, 9), (22, 12), (21, 15), (19, 18)]);
            }
        }
        Captions => {
            outline(c, 2., 4., 20., 16., 3.);
            for (x, end, y) in [(6, 10, 12), (14, 18, 12), (6, 14, 16)] {
                path(c, &[(x, y), (end, y)]);
            }
        }
        Stop => outline(c, 4., 4., 16., 16., 2.),
        Sparkles => {
            path(
                c,
                &[
                    (10, 5),
                    (12, 11),
                    (18, 13),
                    (12, 15),
                    (10, 21),
                    (8, 15),
                    (2, 13),
                    (8, 11),
                    (10, 5),
                ],
            );
            path(c, &[(18, 2), (18, 8)]);
            path(c, &[(15, 5), (21, 5)]);
        }
        Microphone => {
            outline(c, 9., 2., 6., 13., 3.);
            path(
                c,
                &[
                    (5, 11),
                    (5, 13),
                    (6, 16),
                    (9, 18),
                    (12, 19),
                    (15, 18),
                    (18, 16),
                    (19, 13),
                    (19, 11),
                ],
            );
            path(c, &[(12, 19), (12, 22)]);
        }
        Waveform => {
            for (x, h) in [(3, 2), (8, 7), (12, 10), (16, 5), (21, 2)] {
                path(c, &[(x, 12 - h), (x, 12 + h)]);
            }
        }
        Laptop => {
            outline(c, 3., 4., 18., 13., 2.);
            path(
                c,
                &[(3, 17), (1, 19), (2, 20), (22, 20), (23, 19), (21, 17)],
            );
        }
        ArrowUp | ArrowDown => {
            let (y, end) = if icon == ArrowUp { (4, 20) } else { (20, 4) };
            path(c, &[(12, end), (12, y)]);
            path(c, &[(5, 12), (12, y), (19, 12)]);
        }
        Link => {
            outline(c, 2., 8., 11., 8., 4.);
            outline(c, 11., 8., 11., 8., 4.);
            path(c, &[(9, 12), (15, 12)]);
        }
        Diagram => {
            outline(c, 8., 3., 8., 5., 1.5);
            outline(c, 2., 16., 8., 5., 1.5);
            outline(c, 14., 16., 8., 5., 1.5);
            path(c, &[(12, 8), (12, 12)]);
            path(c, &[(6, 16), (6, 12), (18, 12), (18, 16)]);
        }
        Branch => {
            ring(c, 6., 5.5, 2.5);
            ring(c, 6., 18.5, 2.5);
            ring(c, 18., 7.5, 2.5);
            path(c, &[(6, 8), (6, 16)]);
            path(c, &[(18, 10), (18, 12), (15, 15), (6, 15)]);
        }
        Star => path(
            c,
            &[
                (12, 2),
                (15, 9),
                (22, 9),
                (16, 14),
                (18, 21),
                (12, 17),
                (6, 21),
                (8, 14),
                (2, 9),
                (9, 9),
                (12, 2),
            ],
        ),
        Reply => {
            path(c, &[(9, 6), (3, 12), (9, 18)]);
            path(c, &[(3, 12), (14, 12), (21, 18)]);
        }
        Code => {
            path(c, &[(8, 6), (2, 12), (8, 18)]);
            path(c, &[(16, 6), (22, 12), (16, 18)]);
            path(c, &[(14, 4), (10, 20)]);
        }
        Maximize => {
            path(c, &[(3, 9), (3, 3), (9, 3)]);
            path(c, &[(15, 3), (21, 3), (21, 9)]);
            path(c, &[(21, 15), (21, 21), (15, 21)]);
            path(c, &[(9, 21), (3, 21), (3, 15)]);
        }
        Minimize => {
            path(c, &[(9, 3), (9, 9), (3, 9)]);
            path(c, &[(15, 3), (15, 9), (21, 9)]);
            path(c, &[(21, 15), (15, 15), (15, 21)]);
            path(c, &[(3, 15), (9, 15), (9, 21)]);
        }
        CheckCircle => {
            ring(c, 12., 12., 10.);
            path(c, &[(7, 12), (11, 16), (17, 8)]);
        }
        CrossCircle => {
            ring(c, 12., 12., 10.);
            path(c, &[(8, 8), (16, 16)]);
            path(c, &[(16, 8), (8, 16)]);
        }
        Clock => {
            ring(c, 12., 12., 10.);
            path(c, &[(12, 6), (12, 12), (16, 14)]);
        }
        Circle => ring(c, 12., 12., 9.),
        ExternalLink => {
            path(c, &[(11, 5), (4, 5), (4, 20), (19, 20), (19, 13)]);
            path(c, &[(14, 3), (21, 3), (21, 10)]);
            path(c, &[(10, 14), (21, 3)]);
        }
        Columns => {
            outline(c, 3., 3., 18., 18., 2.);
            for x in [9, 15] {
                path(c, &[(x, 3), (x, 21)]);
            }
        }
        Chat => {
            path(
                c,
                &[
                    (8, 17),
                    (4, 21),
                    (4, 17),
                    (3, 15),
                    (3, 6),
                    (5, 4),
                    (19, 4),
                    (21, 6),
                    (21, 15),
                    (19, 17),
                    (8, 17),
                ],
            );
            path(c, &[(8, 9), (16, 9)]);
            path(c, &[(8, 13), (13, 13)]);
        }
        Picture => {
            outline(c, 3., 4., 18., 16., 3.);
            ring(c, 8.5, 9.5, 1.5);
            path(c, &[(4, 18), (10, 13), (13, 16), (17, 11), (21, 15)]);
        }
        Archive => {
            outline(c, 2., 3., 20., 5., 1.5);
            path(c, &[(4, 8), (4, 21), (20, 21), (20, 8)]);
            path(c, &[(10, 12), (14, 12)]);
        }
        icon => app::Pen {
            canvas: c,
            center: rect.center(),
            scale,
            width: w,
            color,
        }
        .draw(icon),
    }
}

pub(super) fn symbol(c: &mut Canvas<'_>, r: Rect, name: IconName, ink: Color, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    let growth = t.growth();
    // The small ones stand beside letters, in a place that does not grow with the text.
    let more = if r.width.min(r.height) <= t.spacing.s5 {
        growth.min(1.25)
    } else {
        1.
    };
    let side = r.width.min(r.height) * more;
    let at = r.center();
    let r = Rect::new(at.x - side * 0.5, at.y - side * 0.5, side, side);
    draw_icon(
        c,
        r,
        name,
        t.focus_width * side / (t.control_heights.xs / growth),
        ink,
    );
}

/// A noninteractive symbol in the current text color.
#[derive(Debug)]
pub struct Icon {
    id: WidgetId,
    name: IconName,
    bounds: Rect,
}
impl Icon {
    /// Creates a standalone icon.
    #[must_use]
    pub fn new(name: IconName) -> Self {
        Self {
            id: WidgetId::next(),
            name,
            bounds: Rect::ZERO,
        }
    }
}
impl Widget for Icon {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let side = ctx.theme.spacing.s5;
        c.constrain(Size::new(side, side))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let p = &ctx.theme.palette;
        LayoutNode::new(self.id, format!("{:?}", self.name), WidgetRole::Surface, r)
            .with_contrast(p.text, p.bg, true)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        symbol(c, self.bounds, self.name, ctx.theme.palette.text, ctx);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

/// Icon buttons share the emphasis levels of labeled buttons.
pub use super::ButtonVariant as IconButtonVariant;

/// Square desktop target sizes. All expand to touch height on compact layouts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IconButtonSize {
    /// Extra small.
    Xs,
    /// Small.
    Sm,
    /// Medium.
    #[default]
    Md,
    /// Large.
    Lg,
}

/// Named icon action with an optional externally controlled toggle state.
#[derive(Debug)]
pub struct IconButton {
    control: Control,
    hover_anim: Animated<f32>,
    name: IconName,
    label: String,
    size: IconButtonSize,
    variant: IconButtonVariant,
    round: bool,
    pressed: bool,
    clicked: bool,
    icon: Rect,
    avatar: Option<Avatar>,
}
impl IconButton {
    /// Creates a medium neutral action with an accessible name.
    #[must_use]
    pub fn new(name: IconName, label: impl Into<String>) -> Self {
        Self {
            control: Control::new(),
            hover_anim: fast_animation(0.),
            name,
            label: label.into(),
            size: IconButtonSize::default(),
            variant: IconButtonVariant::default(),
            round: false,
            pressed: false,
            clicked: false,
            icon: Rect::ZERO,
            avatar: None,
        }
    }
    control_accessors!();
    /// Shows a face instead of the icon, for the menu of the person who uses the app. The button
    /// is round then.
    #[must_use]
    pub fn with_avatar(mut self, avatar: Avatar) -> Self {
        self.round = true;
        self.avatar = Some(avatar);
        self
    }
    /// Changes the face, as after a new photo or status. The keyboard stays where it is.
    pub fn set_avatar(&mut self, avatar: Avatar) {
        self.round = true;
        self.avatar = Some(avatar);
    }
    /// Sets the desktop target size.
    #[must_use]
    pub fn with_size(mut self, size: IconButtonSize) -> Self {
        self.size = size;
        self
    }
    /// Sets the visual emphasis.
    #[must_use]
    pub fn with_variant(mut self, v: IconButtonVariant) -> Self {
        self.variant = v;
        self
    }
    /// Uses a circular surface and focus ring.
    #[must_use]
    pub fn with_round(mut self, round: bool) -> Self {
        self.round = round;
        self
    }
    /// Initializes the toggle state.
    #[must_use]
    pub fn with_pressed(mut self, pressed: bool) -> Self {
        self.set_pressed(pressed);
        self
    }
    /// Updates the persistent toggle state.
    pub fn set_pressed(&mut self, pressed: bool) {
        self.pressed = pressed;
    }
    /// Persistent toggle state, independent of the momentary pointer press.
    #[must_use]
    pub fn pressed(&self) -> bool {
        self.pressed
    }
    /// Accessible action name.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
    /// The whole target at the last layout, to put a menu or a dialog beside it.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        self.control.bounds
    }
    /// Last centered icon box.
    #[must_use]
    pub fn icon_bounds(&self) -> Rect {
        self.icon
    }
    /// Consumes the pending activation.
    pub fn was_clicked(&mut self) -> bool {
        std::mem::take(&mut self.clicked)
    }
    fn colors(&self, ctx: &UiContext<'_>) -> (Color, Color, Option<Color>) {
        use IconButtonVariant::*;
        let p = &ctx.theme.palette;
        if self.is_disabled() {
            if self.variant == Ghost {
                return (p.muted, p.bg.with_alpha(0.), None);
            }
            return (p.muted, p.bg, Some(p.border_subtle));
        }
        let down = self.is_pressed() && self.is_hovered();
        let bg = self.variant.fill(
            ctx.theme,
            sample(&self.hover_anim, f32::from(self.is_hovered()), ctx.theme),
            down,
            self.pressed,
        );
        if self.variant == Primary {
            return (
                p.accent_text,
                bg,
                (self.is_hovered() || self.pressed).then_some(p.accent_text),
            );
        }
        let border = match self.variant {
            Danger => Some(p.danger),
            Ghost if !self.pressed && !down => None,
            _ => Some(p.control_border(self.is_hovered() || self.pressed)),
        };
        let ink = if self.variant == Danger && p.danger.contrast_ratio(bg) >= 3. {
            p.danger
        } else {
            p.text
        };
        (ink, bg, border)
    }
}
impl Widget for IconButton {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let h = ctx.theme.control_heights;
        let side = if ctx.compact {
            h.touch
        } else {
            match self.size {
                IconButtonSize::Xs => h.xs,
                IconButtonSize::Sm => h.sm,
                IconButtonSize::Md => h.md,
                IconButtonSize::Lg => h.lg,
            }
        };
        c.constrain(Size::new(side, side))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let s = ctx.theme.spacing;
        self.icon = square(
            r,
            match self.size {
                IconButtonSize::Xs | IconButtonSize::Sm => s.s4,
                _ => s.s5,
            },
        );
        let (ink, bg, _) = self.colors(ctx);
        LayoutNode::new(self.id(), self.label(), WidgetRole::Control, r)
            .with_interactive(!self.is_disabled())
            .with_content_bounds(self.icon)
            .with_contrast(ink, bg, true)
            .with_children(self.avatar.iter_mut().map(|a| a.layout(r, ctx)).collect())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (ink, bg, border) = self.colors(ctx);
        let mut r = self.control.visual(ctx);
        if let Some(avatar) = &self.avatar {
            // The target may be wider than the face, as on a phone.
            r = avatar.bounds();
        }
        let radii = CornerRadii::all(if self.round {
            t.radii.pill
        } else {
            t.radii.control()
        });
        if !self.is_disabled() && ctx.is_focus_visible(self.id()) {
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, t.palette.focus);
        }
        if bg.a != 0 {
            c.fill_rounded_rect(r, radii, bg);
        }
        if let Some(color) = border {
            let width = if self.pressed || self.is_pressed() && self.is_hovered() {
                t.focus_width
            } else {
                t.border_width()
            };
            c.stroke_rounded_rect(r, radii, width, color);
        }
        if let Some(avatar) = &self.avatar {
            avatar.paint(c, ctx);
            if self.is_hovered() && !self.is_disabled() {
                let width = if self.is_pressed() {
                    t.focus_width
                } else {
                    t.border_width()
                };
                c.stroke_rounded_rect(r, radii, width, t.palette.control_border(true));
            }
            return;
        }
        let mut icon = self.icon;
        icon.y += r.y - self.control.bounds.y;
        symbol(c, icon, self.name, ink, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (response, clicked) = self.control.interact(e, ctx);
        self.clicked |= clicked;
        response.merge(animate_hover(&self.control, &mut self.hover_anim, e, ctx))
    }
}
