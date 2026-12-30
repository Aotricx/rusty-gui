//! Rich text editor: formatted blocks, lists, tasks, quotes, code, links, pictures and `@` mentions.
//!
//! The document model, Markdown and HTML live in [`crate::richtext`]; this widget lays the
//! blocks out, draws them and turns keyboard, pointer and input-method events into edits.

use crate::accessibility::text_edit::{self, TextEdit};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use super::{blink::Blink, card::ink};
use crate::clipboard::{Clipboard, SystemClipboard};
use crate::font::{self, FontRole, FontStyle, FontWeight};
use crate::input::{CursorIcon, StillPress};
use crate::overlay::{scrolled_height, uncovered};
use crate::richtext::{
    Block, BlockKind, Doc, Editor, ImageSyntax, Mark, Marks, Pos, Selection, html, markdown,
    prosemirror,
};
use crate::scene::ImageData;
use crate::spelling::{Passage, Spelling, Typed, underline};
use crate::text::{
    Affinity, Direction, StyleRun, TextLayout, TextPosition, WrapMode, bidi, common_ends,
};
use crate::widget::{LayerEntry, LayerKind, LayerStack};
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, ImeEvent, Insets,
    Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId,
    WidgetRole,
};

const MAX_SUGGESTIONS: usize = 6;
/// Largest clipboard flavor, in bytes, that a paste reads.
const MAX_PASTE: usize = 4 * 1024 * 1024;

/// A person who can be mentioned with `@`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    /// Stable identifier stored with the mention.
    pub id: String,
    /// Name inserted after the `@`.
    pub label: String,
}

#[derive(Clone)]
struct Seg {
    range: Range<usize>,
    marks: Marks,
    preedit: bool,
}

struct Geo {
    y: f32,
    height: f32,
    text_x: f32,
    top: f32,
    size: f32,
    weight: FontWeight,
    mono: bool,
    text: String,
    segs: Vec<Seg>,
    layout: Option<TextLayout>,
    /// The width its lines were broken at.
    text_w: f32,
    /// Number shown for a numbered item.
    number: usize,
    /// Whether the block runs from right to left, with its marker on the right.
    rtl: bool,
    image: Option<Rect>,
}

impl Geo {
    /// Whether it was built from the text of `block`, with nothing being composed in it.
    fn shows(&self, block: &Block) -> bool {
        let runs = block.runs.iter().filter(|r| !r.text.is_empty());
        let mut at = 0;
        let same = self.segs.iter().zip(runs.clone()).all(|(seg, run)| {
            at = seg.range.end;
            !seg.preedit && seg.marks == run.marks && self.text[seg.range.clone()] == run.text
        });
        same && at == self.text.len() && self.segs.len() == runs.count()
    }

    /// The bytes that are not the same in `now`, by their letters or by how they look. Only the
    /// part before and the part after are left out.
    fn changed(&self, now: &Self) -> Range<usize> {
        let (a, b) = (&self.text, &now.text);
        let (mut head, mut tail) = common_ends(a, b);
        for (x, y) in self.segs.iter().zip(&now.segs) {
            if x.marks != y.marks || x.range != y.range {
                let same = x.marks == y.marks && x.range.start == y.range.start;
                let end = x.range.end.min(y.range.end);
                let start = x.range.start.min(y.range.start);
                head = head.min(if same { end } else { start });
                break;
            }
        }
        for (x, y) in self.segs.iter().rev().zip(now.segs.iter().rev()) {
            let before = |r: &Range<usize>, text: &str| (text.len() - r.start, text.len() - r.end);
            let (x, y) = (
                (&x.marks, before(&x.range, a)),
                (&y.marks, before(&y.range, b)),
            );
            if x != y {
                let same = x.0 == y.0 && x.1.1 == y.1.1;
                tail = tail.min(if same {
                    x.1.0.min(y.1.0)
                } else {
                    x.1.1.min(y.1.1)
                });
                break;
            }
        }
        head..a.len() - tail.min(a.len().min(b.len()) - head)
    }
}

/// A link of a reader: its address and the boxes its text covers, in content coordinates.
struct ReaderLink {
    url: String,
    rects: Vec<Rect>,
}

struct Suggest {
    block: usize,
    start: usize,
    items: Vec<Mention>,
    selected: usize,
}

/// Multi-line editor for formatted text.
pub struct RichTextEditor {
    id: WidgetId,
    editor: Editor,
    clipboard: Rc<RefCell<dyn Clipboard>>,
    layers: Rc<RefCell<LayerStack>>,
    placeholder: String,
    disabled: bool,
    reader: bool,
    people: Vec<Mention>,
    images: HashMap<String, Arc<ImageData>>,
    bounds: Rect,
    content: Rect,
    geo: Vec<Geo>,
    content_h: f32,
    geo_key: Option<(u64, u32, u32, bool, u64, u64)>,
    scroll_y: f32,
    blink: Blink,
    dragging: bool,
    still: StillPress,
    goal_x: Option<f32>,
    reveal_command: bool,
    /// Which letter the caret belongs to at a place where two directions meet.
    side: (Pos, Affinity),
    preedit: Option<(String, Option<Range<usize>>)>,
    /// Replacement target and layout copy, only when composing over existing text or elsewhere.
    composed_over: Option<(Selection, Box<Editor>)>,
    suggest: Option<Suggest>,
    popup: Rect,
    suggest_dismissed: Option<(usize, usize)>,
    hovered_link: bool,
    seen_revision: u64,
    link_requested: bool,
    activated: Option<String>,
    /// A reader's keyboard-selected link.
    reader_focus: Option<usize>,
    /// The reader link the pointer went down on.
    pressed_link: Option<usize>,
    pasted_image: Option<Vec<u8>>,
    layout_rev: u64,
    /// The geometry before [`Self::forget_layout`], of which most is still right.
    old_geo: Vec<Geo>,
    plain: RefCell<Option<(u64, Rc<str>)>>,
    spelling: Spelling,
    /// The revision whose words were checked.
    seen_words: u64,
    /// The text that was checked last and its number.
    checked: (String, u64),
}

impl Default for RichTextEditor {
    fn default() -> Self {
        Self::new()
    }
}

impl RichTextEditor {
    /// An empty, enabled editor.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            editor: Editor::new(Doc::default()),
            clipboard: Rc::new(RefCell::new(SystemClipboard::new())),
            layers: Rc::default(),
            placeholder: String::new(),
            disabled: false,
            reader: false,
            people: Vec::new(),
            images: HashMap::new(),
            bounds: Rect::ZERO,
            content: Rect::ZERO,
            geo: Vec::new(),
            content_h: 0.,
            geo_key: None,
            scroll_y: 0.,
            blink: Blink::default(),
            dragging: false,
            still: StillPress::default(),
            goal_x: None,
            reveal_command: false,
            side: (Pos::default(), Affinity::Downstream),
            preedit: None,
            composed_over: None,
            suggest: None,
            popup: Rect::ZERO,
            suggest_dismissed: None,
            hovered_link: false,
            seen_revision: 0,
            link_requested: false,
            activated: None,
            reader_focus: None,
            pressed_link: None,
            pasted_image: None,
            layout_rev: 0,
            old_geo: Vec::new(),
            plain: RefCell::default(),
            spelling: Spelling::default(),
            seen_words: 0,
            checked: (String::new(), 0),
        }
    }
    /// Starts from Markdown (the attachment tag `[IMAGE:url]` is understood too).
    #[must_use]
    pub fn with_markdown(mut self, source: &str) -> Self {
        self.set_markdown(source);
        self
    }
    /// Uses `clipboard` instead of the system clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Rc::new(RefCell::new(clipboard));
        self
    }
    /// Shares the host's dismissal stack so Escape closes the mention list before anything below it.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layers = layers;
        self
    }
    /// Assigns the widget's identifier.
    #[must_use]
    pub fn with_id(mut self, id: WidgetId) -> Self {
        self.id = id;
        self
    }
    /// Text shown while the document is empty.
    #[must_use]
    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }
    /// The people `@` offers.
    #[must_use]
    pub fn with_people(mut self, people: Vec<Mention>) -> Self {
        self.people = people;
        self
    }
    /// Shows the document as flowing text only, for reading a stored description or comment: no
    /// box, border or padding, no caret or selection, no focus, and a plain click on a link
    /// activates it ([`Self::take_activated_link`]). Text is drawn on the surrounding `surface`.
    #[must_use]
    pub fn with_reader(mut self) -> Self {
        self.reader = true;
        self.disabled = true;
        self
    }
    /// Height of the laid-out document in logical pixels, valid after a layout at the current
    /// width. A reader is exactly this tall.
    #[must_use]
    pub fn content_height(&self) -> f32 {
        self.content_h
    }
    /// Enables or disables editing.
    pub fn set_disabled(&mut self, disabled: bool) {
        if disabled {
            self.settle_preedit();
        }
        self.disabled = disabled || self.reader;
        self.dragging = false;
        self.close_suggestions();
    }
    /// Replaces the people `@` offers.
    pub fn set_people(&mut self, people: Vec<Mention>) {
        self.people = people;
        self.close_suggestions();
    }
    /// Supplies the decoded picture for blocks whose source is `src`.
    pub fn set_image(&mut self, src: &str, image: Arc<ImageData>) {
        self.images.insert(src.to_owned(), image);
        self.layout_rev += 1;
    }
    /// Replaces the document with Markdown, clearing undo history.
    pub fn set_markdown(&mut self, source: &str) {
        self.editor.set_doc(markdown::parse(source));
        self.forget_layout();
        self.seen_revision = self.editor.revision();
        self.scroll_y = 0.;
        self.reveal_command = false;
        self.preedit = None;
        self.composed_over = None;
        self.close_suggestions();
    }
    /// Replaces the document with an HTML fragment, clearing undo history.
    pub fn set_html(&mut self, source: &str) {
        self.set_doc(html::parse(source));
    }
    /// Replaces the document with ProseMirror JSON text. Returns `false`, leaving the document
    /// untouched, when the text is not a `doc` node.
    pub fn set_prosemirror(&mut self, source: &str) -> bool {
        match prosemirror::parse_str(source) {
            Some(doc) => {
                self.set_doc(doc);
                true
            }
            None => false,
        }
    }
    /// Replaces the document, clearing undo history.
    pub fn set_doc(&mut self, doc: Doc) {
        self.editor.set_doc(doc);
        self.forget_layout();
        self.seen_revision = self.editor.revision();
        self.scroll_y = 0.;
        self.reveal_command = false;
        self.preedit = None;
        self.composed_over = None;
        self.close_suggestions();
    }
    /// The document as ProseMirror JSON text.
    #[must_use]
    pub fn prosemirror(&self) -> String {
        prosemirror::render_string(self.editor.doc())
    }
    /// The document as Markdown.
    #[must_use]
    pub fn markdown(&self, images: ImageSyntax) -> String {
        markdown::render(self.editor.doc(), images)
    }
    /// The document as an HTML fragment.
    #[must_use]
    pub fn html(&self) -> String {
        html::render(self.editor.doc())
    }
    /// The document.
    #[must_use]
    pub fn doc(&self) -> &Doc {
        self.editor.doc()
    }
    /// Whether an input method owns the unconfirmed text, including the start of preedit.
    #[must_use]
    pub fn is_composing(&self) -> bool {
        self.preedit.is_some() || self.composed_over.is_some()
    }

    /// Whether a toolbar or completion can currently edit this document.
    #[must_use]
    pub fn can_edit_committed(&self) -> bool {
        !self.disabled && !self.reader && !self.is_composing()
    }

    /// Runs a command only on the requested committed document. Returns whether it ran.
    /// Moving the selection alone does not change the revision. Compare the selection too
    /// before applying a delayed command that depends on a particular range.
    pub fn try_edit_committed(&mut self, revision: u64, command: impl FnOnce(&mut Editor)) -> bool {
        if !self.can_edit_committed() || revision != self.editor.revision() {
            return false;
        }
        self.close_suggestions();
        self.goal_x = None;
        self.blink.restart();
        command(self.editor_mut());
        self.reveal_command = true;
        true
    }

    /// The editor, for toolbars and commands. Changes made through it show on the next layout.
    pub fn editor_mut(&mut self) -> &mut Editor {
        self.layout_rev += 1;
        self.forget_layout();
        &mut self.editor
    }
    /// The editor.
    #[must_use]
    pub fn editor(&self) -> &Editor {
        &self.editor
    }
    /// Whether the document changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        let changed = self.editor.revision() != self.seen_revision;
        self.seen_revision = self.editor.revision();
        changed
    }
    pub(super) fn request_link(&mut self) {
        self.link_requested = true;
    }
    /// Whether the user asked to edit a link (Mod+K) since the last call.
    pub fn take_link_request(&mut self) -> bool {
        std::mem::take(&mut self.link_requested)
    }
    /// The web or mail address of a link activated with Mod+click since the last call.
    pub fn take_activated_link(&mut self) -> Option<String> {
        self.activated.take()
    }
    /// PNG bytes pasted from the clipboard, for the host to store and insert with
    /// [`Editor::insert_image`].
    pub fn take_pasted_image(&mut self) -> Option<Vec<u8>> {
        self.pasted_image.take()
    }
    /// Screen rectangle of the open mention list, if any.
    #[must_use]
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.suggest.as_ref().map(|_| self.popup)
    }

    /// Drops block geometry that no longer describes the document; the next event or layout
    /// builds it again.
    fn forget_layout(&mut self) {
        if !self.geo.is_empty() {
            self.old_geo = std::mem::take(&mut self.geo);
        }
        self.plain.take();
        self.reader_focus = None;
        self.pressed_link = None;
    }

    /// The text without its looks, made once for every change.
    fn plain_text(&self) -> Rc<str> {
        let now = self.editor.revision();
        let mut known = self.plain.borrow_mut();
        match &*known {
            Some((revision, text)) if *revision == now => text.clone(),
            _ => {
                let text: Rc<str> = self.editor.doc().plain_text().into();
                *known = Some((now, text.clone()));
                text
            }
        }
    }

    /// What the block geometry was built from.
    fn geo_stamp(&self, ctx: &UiContext<'_>) -> (u64, u32, u32, bool, u64, u64) {
        let mut composed = DefaultHasher::new();
        if let Some((text, _)) = &self.preedit {
            let at = self.display_editor().selection().head;
            (text, at.block, at.offset).hash(&mut composed);
            if let Some((target, _)) = self.preview() {
                (target.end().block, target.end().offset).hash(&mut composed);
            }
        }
        (
            self.editor.revision(),
            self.content.width.round() as u32,
            ctx.theme.type_scale.copy.to_bits(),
            ctx.compact,
            font::generation(),
            self.layout_rev ^ composed.finish(),
        )
    }

    // ---- metrics ----

    fn target(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.control_heights.touch
        } else {
            ctx.theme.control_heights.xs
        }
    }
    fn pad_of(&self, ctx: &UiContext<'_>) -> Insets {
        if self.reader {
            Insets::ZERO
        } else {
            Self::pad(ctx)
        }
    }
    fn pad(ctx: &UiContext<'_>) -> Insets {
        let s = &ctx.theme.spacing;
        let v = if ctx.compact { s.s2 } else { s.s1_5 };
        Insets {
            top: v,
            right: s.s3,
            bottom: v,
            left: s.s3,
        }
    }
    fn copy(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.type_scale.copy_lg
        } else {
            ctx.theme.type_scale.copy
        }
    }
    fn block_font(kind: &BlockKind, ctx: &UiContext<'_>) -> (f32, FontWeight) {
        let t = &ctx.theme.type_scale;
        match kind {
            BlockKind::Heading(1) => (t.heading, FontWeight::SemiBold),
            BlockKind::Heading(2) => (t.copy_lg.max(Self::copy(ctx)), FontWeight::SemiBold),
            BlockKind::Heading(_) => (Self::copy(ctx), FontWeight::SemiBold),
            _ => (Self::copy(ctx), FontWeight::Regular),
        }
    }

    /// Builds the geometry of the blocks. Those that did not change keep theirs, and of a changed
    /// one only the lines around the change are laid out.
    fn build(&mut self, ctx: &UiContext<'_>) {
        let stamp = self.geo_stamp(ctx);
        let looks = |k: (u64, u32, u32, bool, u64, u64)| (k.1, k.2, k.3, k.4);
        let mut old = std::mem::take(&mut self.old_geo);
        if !self.geo.is_empty() {
            old = std::mem::take(&mut self.geo);
        }
        if self.geo_key.map(looks) != Some(looks(stamp)) {
            old.clear();
        }
        self.geo_key = Some(stamp);
        let t = ctx.theme;
        let s = &t.spacing;
        let width = self.content.width.max(1.);
        let caret = self.display_editor().selection().head;
        let preedit = self.preedit.as_ref().map(|p| p.0.clone());
        let step = s.s5;
        let gutter = s.s6;
        let doc = self.display_editor().doc();
        let mut y = 0.;
        let mut counters = [0usize; 6];
        let mut prev: Option<&Block> = None;
        let mut side = Direction::LeftToRight;
        let mut out = Vec::with_capacity(doc.blocks.len());
        let composing = preedit.is_some().then_some(caret.block);
        let (count, before) = (doc.blocks.len(), old.len());
        let head = (0..count.min(before))
            .take_while(|&i| composing != Some(i) && old[i].shows(&doc.blocks[i]))
            .count();
        let tail = (1..=count.min(before) - head)
            .take_while(|&i| {
                composing != Some(count - i) && old[before - i].shows(&doc.blocks[count - i])
            })
            .count();
        let mut old: Vec<_> = old.into_iter().map(Some).collect();
        for (i, block) in doc.blocks.iter().enumerate() {
            if let Some(p) = prev {
                y += if p.kind.is_list() && block.kind.is_list() {
                    s.s0_5
                } else if p.kind == BlockKind::Quote && block.kind == BlockKind::Quote {
                    s.s1
                } else {
                    s.s2
                };
            }
            if block.kind == BlockKind::Numbered {
                counters[block.indent as usize] += 1;
                for c in counters.iter_mut().skip(block.indent as usize + 1) {
                    *c = 0;
                }
            } else {
                counters = [0; 6];
            }
            let (size, weight) = Self::block_font(&block.kind, ctx);
            let mono = matches!(block.kind, BlockKind::Code { .. });
            let (mut text_x, mut top) = (0., 0.);
            let mut text_w = width;
            match &block.kind {
                k if k.is_list() => {
                    let lead = block.indent as f32 * step + gutter;
                    text_x = lead;
                    text_w = (width - lead).max(1.);
                }
                BlockKind::Quote => {
                    text_x = s.s4;
                    text_w = (width - s.s4).max(1.);
                }
                BlockKind::Code { .. } => {
                    text_x = s.s2;
                    top = s.s2;
                    text_w = (width - 2. * s.s2).max(1.);
                }
                _ => {}
            }
            let mut geo = Geo {
                y,
                height: 0.,
                text_x,
                top,
                size,
                weight,
                mono,
                text: String::new(),
                segs: Vec::new(),
                layout: None,
                text_w,
                number: counters[block.indent as usize],
                image: None,
                rtl: false,
            };
            if block.kind.has_text() {
                let same = i < head || i >= count - tail;
                let known = if i >= count - tail {
                    old[i + before - count].take()
                } else if i < before - tail {
                    old[i].take()
                } else {
                    None
                };
                let fits =
                    |g: &Geo| (g.size, g.weight, g.mono, g.text_w) == (size, weight, mono, text_w);
                let mut known = known.filter(fits);
                if let Some(old) = known.as_mut().filter(|_| same) {
                    geo.text = std::mem::take(&mut old.text);
                    geo.segs = std::mem::take(&mut old.segs);
                } else {
                    let mut at = 0;
                    let mut inserted = false;
                    for run in &block.runs {
                        let end = at + run.text.len();
                        let caret_in = i == caret.block
                            && preedit.is_some()
                            && !inserted
                            && caret.offset >= at
                            && caret.offset <= end;
                        if caret_in {
                            let cut = caret.offset - at;
                            for (piece, pre) in [
                                (&run.text[..cut], false),
                                (preedit.as_deref().unwrap_or(""), true),
                                (&run.text[cut..], false),
                            ] {
                                push_seg(&mut geo, piece, &run.marks, pre);
                            }
                            inserted = true;
                        } else {
                            push_seg(&mut geo, &run.text, &run.marks, false);
                        }
                        at = end;
                    }
                    if i == caret.block && preedit.is_some() && !inserted {
                        push_seg(
                            &mut geo,
                            preedit.as_deref().unwrap_or(""),
                            &Marks::default(),
                            true,
                        );
                    }
                }
                let style = |seg: &Seg| {
                    let w = if seg.marks.bold {
                        FontWeight::Bold
                    } else {
                        weight
                    };
                    let role = if mono || seg.marks.code {
                        FontRole::Mono
                    } else {
                        FontRole::Ui
                    };
                    let slant = if seg.marks.italic {
                        FontStyle::Italic
                    } else {
                        FontStyle::Normal
                    };
                    StyleRun::new(seg.range.clone(), w)
                        .with_font(role, slant)
                        .with_padding(if seg.marks.code { s.s1 } else { 0. })
                };
                let lay_out = || {
                    let styles = || geo.segs.iter().map(style).collect::<Vec<_>>();
                    if let Some(old) = known {
                        let changed = (!same).then(|| old.changed(&geo));
                        if let Some(mut layout) = old.layout {
                            let done = changed
                                .is_none_or(|part| layout.change(&geo.text, part, &styles()));
                            if done {
                                return layout;
                            }
                        }
                    }
                    let (wrap, styles) = (WrapMode::Word, styles());
                    TextLayout::styled(&geo.text, size, weight, wrap, Some(text_w), &styles)
                };
                let mut layout = if mono {
                    font::with_text_style(FontRole::Mono, FontStyle::Normal, lay_out)
                } else {
                    lay_out()
                };
                // Code starts on the left. A block without letters goes on like the one before.
                if !mono {
                    side = bidi::strong(&geo.text).unwrap_or(side);
                    layout.begin_from(side);
                    layout.align_to(text_w);
                }
                if !mono && side.is_rtl() {
                    geo.rtl = true;
                    geo.text_x = 0.;
                    if !layout.has_rtl() {
                        geo.text_x = text_w - layout.size.width;
                    }
                }
                let text_h = layout.size.height.max(font::line_height(size));
                let mut h = text_h;
                if block.kind.is_list() && matches!(block.kind, BlockKind::Task { .. }) {
                    h = h.max(Self::target(ctx));
                    // Text sits centered beside the box in a touch-sized row.
                    geo.top = top + (h - text_h) * 0.5;
                }
                geo.height = h + 2. * top;
                geo.layout = Some(layout);
            } else if let BlockKind::Image { src, .. } = &block.kind {
                let (w, h) = match self.images.get(src) {
                    Some(img) if img.width() > 0 => {
                        let w = (img.width() as f32).min(width).min(s.s8 * 12.);
                        (
                            w,
                            (w * img.height() as f32 / img.width() as f32).min(s.s8 * 8.),
                        )
                    }
                    _ => (width.min(s.s8 * 6.), s.s8 * 2.),
                };
                geo.image = Some(Rect::new(0., 0., w, h));
                geo.height = h;
            } else {
                geo.height = s.s3;
            }
            y += geo.height;
            out.push(geo);
            prev = Some(block);
        }
        self.content_h = y;
        self.geo = out;
    }

    fn view_h(&self) -> f32 {
        self.content.height
    }
    fn clamp_scroll(&mut self) {
        self.scroll_y = self.scroll_y.clamp(
            0.,
            (scrolled_height(self.content_h, self.content) - self.view_h()).max(0.),
        );
    }
    fn origin(&self) -> Point {
        Point::new(self.content.x, self.content.y - self.scroll_y)
    }
    fn disp(&self, block: usize, offset: usize) -> usize {
        match (&self.preedit, self.display_editor().selection().head) {
            (Some(p), c) if c.block == block && offset > c.offset => offset + p.0.len(),
            _ => offset,
        }
    }
    fn undisp(&self, block: usize, offset: usize) -> usize {
        match (&self.preedit, self.display_editor().selection().head) {
            (Some(p), c) if c.block == block && offset > c.offset => {
                if offset <= c.offset + p.0.len() {
                    c.offset
                } else {
                    offset - p.0.len()
                }
            }
            _ => offset,
        }
    }
    /// Caret rectangle in content coordinates (unscrolled).
    fn caret_rect(&self, pos: Pos, width: f32) -> Option<Rect> {
        let g = self.geo.get(pos.block)?;
        let Some(layout) = &g.layout else {
            return Some(Rect::new(g.text_x, g.y, width, g.height));
        };
        let mut off = self.disp(pos.block, pos.offset);
        if let (Some(p), true) = (&self.preedit, pos == self.display_editor().selection().head) {
            off = pos.offset + p.1.as_ref().map_or(p.0.len(), |r| r.end.min(p.0.len()));
        }
        let affinity = if self.side.0 == pos {
            self.side.1
        } else {
            Affinity::Downstream
        };
        let at = TextPosition::new(off.min(layout.text().len()), affinity);
        let r = layout.caret_rect(at, width);
        Some(Rect::new(
            g.text_x + r.x,
            g.y + g.top + r.y,
            r.width,
            r.height,
        ))
    }
    fn pos_at(&self, p: Point) -> Pos {
        self.place_at(p).0
    }
    fn place_at(&self, p: Point) -> (Pos, Affinity) {
        let Some(mut at) = self.geo.len().checked_sub(1) else {
            return Default::default();
        };
        for (i, g) in self.geo.iter().enumerate() {
            let next = self
                .geo
                .get(i + 1)
                .map_or(f32::INFINITY, |n| (g.y + g.height + n.y) * 0.5);
            if p.y < next {
                at = i;
                break;
            }
        }
        let g = &self.geo[at];
        let Some(layout) = &g.layout else {
            return (Pos::new(at, 0), Affinity::Downstream);
        };
        let q = Point::new(p.x - g.text_x, (p.y - g.y - g.top).max(0.));
        let found = layout.hit_test(q);
        // The end of a wrapped line is the start of the next one here.
        let affinity = if layout.has_rtl() {
            found.affinity
        } else {
            Affinity::Downstream
        };
        (self.pos_in(at, found.byte), affinity)
    }
    /// The place of a byte of the text shown for `block`.
    fn pos_in(&self, block: usize, byte: usize) -> Pos {
        let len = self
            .display_editor()
            .doc()
            .blocks
            .get(block)
            .map_or(0, Block::len);
        Pos::new(block, self.undisp(block, byte).min(len))
    }
    fn runs_left(&self, block: usize) -> bool {
        self.geo.get(block).is_some_and(|g| g.rtl)
    }
    /// Moves one letter to the left or right as the eyes see it.
    fn step(&mut self, right: bool, extend: bool) {
        let sel = self.editor.selection();
        let rtl = self.runs_left(sel.head.block);
        let onward = right != rtl;
        if !extend && !sel.is_collapsed() {
            let (start, end) = (sel.start(), sel.end());
            let layout = self.geo.get(start.block).and_then(|g| g.layout.as_ref());
            let place = |pos: Pos, affinity| {
                let byte = self.disp(pos.block, pos.offset);
                layout.map(|l| l.caret_rect(TextPosition::new(byte, affinity), 0.))
            };
            let from = place(start, Affinity::Downstream);
            let to = place(end, Affinity::Upstream);
            let to_end = match (from, to) {
                (Some(a), Some(b)) if start.block == end.block && a.y == b.y => {
                    right == (b.x >= a.x)
                }
                _ => onward,
            };
            if to_end {
                self.side = (end, Affinity::Upstream);
            }
            return self.editor.step(to_end, false);
        }
        let head = sel.head;
        let affinity = if self.side.0 == head {
            self.side.1
        } else {
            Affinity::Downstream
        };
        let from = TextPosition::new(self.disp(head.block, head.offset), affinity);
        let layout = self.geo.get(head.block).and_then(|g| g.layout.as_ref());
        match layout.and_then(|l| l.step(from, right)) {
            Some(to) if to != from => {
                let pos = self.pos_in(head.block, to.byte);
                self.side = (pos, to.affinity);
                self.editor.move_to(pos, extend);
            }
            // Over the edge, to the block before or after.
            Some(_) => {
                let blocks = &self.editor.doc().blocks;
                let edge = if onward { blocks[head.block].len() } else { 0 };
                if (onward && head.block + 1 < blocks.len()) || (!onward && head.block > 0) {
                    self.editor.move_to(Pos::new(head.block, edge), extend);
                    self.editor.step(onward, extend);
                }
            }
            None => self.editor.step(onward, extend),
        }
    }
    fn reveal(&mut self, ctx: &UiContext<'_>) {
        let width = ctx.theme.focus_width * 0.75;
        if let Some(c) = self.caret_rect(self.display_editor().selection().head, width) {
            let h = uncovered(self.content).height;
            if c.y < self.scroll_y {
                self.scroll_y = c.y;
            } else if c.bottom() > self.scroll_y + h {
                self.scroll_y = c.bottom() - h;
            }
            self.clamp_scroll();
        }
    }

    // ---- mentions ----

    fn close_suggestions(&mut self) {
        if self.suggest.take().is_some() {
            self.layers.borrow_mut().remove(self.id);
        }
    }
    fn refresh_suggestions(&mut self) {
        let sel = self.editor.selection();
        let found = (|| {
            if self.is_composing() || self.people.is_empty() || !sel.is_collapsed() {
                return None;
            }
            let h = sel.head;
            let text = self.editor.doc().blocks[h.block].text();
            let before = &text[..h.offset];
            let at = before.rfind('@')?;
            if at > 0 && !before[..at].ends_with(char::is_whitespace) {
                return None;
            }
            let query = &before[at + 1..];
            if query.contains('\n') || query.chars().count() > 24 {
                return None;
            }
            let q = query.to_lowercase();
            let items: Vec<Mention> = self
                .people
                .iter()
                .filter(|m| m.label.to_lowercase().contains(&q))
                .take(MAX_SUGGESTIONS)
                .cloned()
                .collect();
            (!items.is_empty() && self.suggest_dismissed != Some((h.block, at)))
                .then_some((h.block, at, items))
        })();
        match found {
            Some((block, start, items)) => {
                let selected = self
                    .suggest
                    .as_ref()
                    .filter(|s| s.block == block && s.start == start)
                    .map_or(0, |s| s.selected.min(items.len() - 1));
                if self.suggest.is_none() {
                    self.layers.borrow_mut().push(LayerEntry {
                        id: self.id,
                        kind: LayerKind::Popover,
                        inside_rects: vec![self.popup],
                        dismiss_on_escape: true,
                        dismiss_on_outside: true,
                    });
                }
                self.suggest = Some(Suggest {
                    block,
                    start,
                    items,
                    selected,
                });
            }
            None => {
                if self.suggest.is_none() {
                    return;
                }
                self.close_suggestions();
            }
        }
    }
    fn accept_suggestion(&mut self, index: usize) {
        let Some(s) = self.suggest.take() else { return };
        self.layers.borrow_mut().remove(self.id);
        let Some(m) = s.items.get(index) else { return };
        let end = self.editor.selection().head.offset;
        self.editor
            .set_selection(Selection::caret(Pos::new(s.block, end)));
        self.editor
            .insert_mention(s.start..end, &m.id, &format!("@{}", m.label));
    }

    // ---- commands ----

    fn copy_selection(&mut self, cut: bool) {
        if self.editor.selection().is_collapsed() {
            return;
        }
        let fragment = self.editor.selected_doc();
        let text = markdown::render(&fragment, ImageSyntax::Markdown);
        let copied = self
            .clipboard
            .borrow_mut()
            .write_rich(&text, &html::render(&fragment))
            .is_ok();
        if cut && copied {
            self.editor.delete_forward();
        }
    }
    fn paste(&mut self, plain: bool) {
        let (rich, text, image) = {
            let mut c = self.clipboard.borrow_mut();
            (
                c.read_html().ok().flatten(),
                c.read_text().ok().flatten(),
                c.read_image().ok().flatten(),
            )
        };
        match (rich, text, image) {
            (Some(h), _, _) if !plain && h.len() <= MAX_PASTE && !h.trim().is_empty() => {
                let doc = html::parse(&h);
                self.editor.insert_doc(&doc);
            }
            (_, Some(t), _) if t.len() <= MAX_PASTE => {
                if plain {
                    self.editor.insert_text(&t);
                } else {
                    self.editor
                        .insert_doc(&Doc::from_plain(&t.replace("\r\n", "\n")));
                }
            }
            (_, None, Some(png)) => self.pasted_image = Some(png),
            _ => {}
        }
    }
    fn line_edge(&self, start: bool) -> Pos {
        let h = self.editor.selection().head;
        let Some(layout) = self.geo.get(h.block).and_then(|g| g.layout.as_ref()) else {
            return h;
        };
        let off = self.disp(h.block, h.offset);
        let line = layout.line_index_for_position(TextPosition::at(off));
        let l = &layout.lines[line];
        Pos::new(
            h.block,
            self.undisp(h.block, if start { l.range.start } else { l.range.end }),
        )
    }
    fn vertical(&mut self, down: bool, extend: bool, pages: bool, ctx: &UiContext<'_>) {
        let h = self.editor.selection().head;
        let Some(c) = self.caret_rect(h, 1.) else {
            return;
        };
        let gx = *self.goal_x.get_or_insert(c.x);
        let dy = if pages { self.view_h() } else { c.height };
        let y = if down {
            c.bottom() + dy * 0.5 + if pages { 0. } else { 0.1 }
        } else {
            c.y - dy * 0.5
        };
        let pos = if y < 0. {
            Pos::default()
        } else if y > self.content_h {
            self.editor.doc().end()
        } else {
            self.side = self.place_at(Point::new(gx, y));
            self.side.0
        };
        let keep = self.goal_x;
        self.editor.move_to(pos, extend);
        self.goal_x = keep;
        if pages {
            self.scroll_y += if down { dy } else { -dy };
            self.clamp_scroll();
        }
        self.reveal(ctx);
    }

    fn key(&mut self, key: Key, m: crate::Modifiers, ctx: &UiContext<'_>) -> bool {
        let (key, m) = super::text_editor::older_key(key, m, crate::input::Os::current());
        let primary = crate::event::is_shortcut(m);
        let e = &mut self.editor;
        let mut keep_goal = false;
        // The mention list takes navigation keys first.
        if let Some(s) = self.suggest.as_mut() {
            match key {
                Key::ArrowDown | Key::ArrowUp => {
                    let n = s.items.len();
                    s.selected = if key == Key::ArrowDown {
                        (s.selected + 1) % n
                    } else {
                        (s.selected + n - 1) % n
                    };
                    return true;
                }
                Key::Enter | Key::Tab if !primary => {
                    let i = s.selected;
                    self.accept_suggestion(i);
                    return true;
                }
                Key::Escape => {
                    let (b, st) = (s.block, s.start);
                    if self.layers.borrow().handle_escape() == Some(self.id)
                        || self.layers.borrow().top_interactive().is_none()
                    {
                        self.suggest_dismissed = Some((b, st));
                        self.close_suggestions();
                    }
                    return true;
                }
                _ => {}
            }
        }
        match key {
            Key::Character(ch) if primary => {
                let c = ch.to_ascii_lowercase();
                match (c, m.shift, m.alt) {
                    ('a', _, _) => e.select_all(),
                    ('x' | 's', true, false) => e.toggle_mark(Mark::Strike),
                    ('c' | '©', _, true) => e.toggle_block(BlockKind::Code {
                        lang: String::new(),
                    }),
                    ('c', _, _) => self.copy_selection(false),
                    ('x', _, _) => self.copy_selection(true),
                    ('v', shift, _) => self.paste(shift),
                    ('z', false, _) => {
                        e.undo();
                    }
                    ('z', true, _) | ('y', _, _) => {
                        e.redo();
                    }
                    ('b', _, _) => e.toggle_mark(Mark::Bold),
                    ('i', _, _) => e.toggle_mark(Mark::Italic),
                    ('u', _, _) => e.toggle_mark(Mark::Underline),
                    ('e', _, _) => e.toggle_mark(Mark::Code),
                    ('k', _, _) => self.link_requested = true,
                    ('7' | '&', true, _) => e.toggle_block(BlockKind::Numbered),
                    ('8' | '*', true, _) => e.toggle_block(BlockKind::Bullet),
                    ('9' | '(', true, _) => e.toggle_block(BlockKind::Task { checked: false }),
                    ('.' | '>', true, _) => e.toggle_block(BlockKind::Quote),
                    ('1' | '¡', _, true) => e.toggle_block(BlockKind::Heading(1)),
                    ('2' | '™', _, true) => e.toggle_block(BlockKind::Heading(2)),
                    ('3' | '£', _, true) => e.toggle_block(BlockKind::Heading(3)),
                    (']', _, _) => {
                        e.indent(1);
                    }
                    ('[', _, _) => {
                        e.indent(-1);
                    }
                    _ => return false,
                }
            }
            Key::Enter if primary => {
                let b = e.selection().head.block;
                e.toggle_task(b);
            }
            Key::Enter if m.shift => e.line_break(),
            Key::Enter => e.enter(),
            Key::Tab if m.shift => {
                if !e.indent(-1) {
                    return false;
                }
            }
            Key::Tab => {
                if matches!(e.block_kind(), BlockKind::Code { .. }) {
                    e.insert_text("  ");
                } else if !e.indent(1) {
                    return false;
                }
            }
            Key::Backspace if m.alt || (m.ctrl && !m.meta) => e.backspace_word(),
            Key::Backspace if m.meta => {
                let h = e.selection().head;
                let line = self.line_edge(true);
                self.editor.delete_in_block(line.offset..h.offset);
            }
            Key::Backspace => e.backspace(),
            Key::Delete if m.alt || (m.ctrl && !m.meta) => e.delete_word_forward(),
            Key::Delete => e.delete_forward(),
            Key::ArrowLeft | Key::ArrowRight if m.alt || (m.ctrl && !m.meta) => {
                let rtl = self.runs_left(self.editor.selection().head.block);
                let onward = (key == Key::ArrowRight) != rtl;
                self.editor.step_word(onward, m.shift);
                if rtl && onward {
                    self.side = (self.editor.selection().head, Affinity::Upstream);
                }
            }
            Key::ArrowLeft | Key::Home if m.meta || key == Key::Home => {
                let p = if primary && key == Key::Home {
                    Pos::default()
                } else {
                    let rtl = self.runs_left(self.editor.selection().head.block);
                    self.line_edge(key == Key::Home || !rtl)
                };
                self.editor.move_to(p, m.shift);
            }
            Key::ArrowRight | Key::End if m.meta || key == Key::End => {
                let p = if primary && key == Key::End {
                    self.editor.doc().end()
                } else {
                    let rtl = self.runs_left(self.editor.selection().head.block);
                    self.line_edge(key == Key::ArrowRight && rtl)
                };
                self.editor.move_to(p, m.shift);
            }
            Key::ArrowLeft => self.step(false, m.shift),
            Key::ArrowRight => self.step(true, m.shift),
            Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => {
                let down = matches!(key, Key::ArrowDown | Key::PageDown);
                if m.meta && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                    let p = if down {
                        self.editor.doc().end()
                    } else {
                        Pos::default()
                    };
                    self.editor.move_to(p, m.shift);
                } else {
                    self.vertical(
                        down,
                        m.shift,
                        matches!(key, Key::PageUp | Key::PageDown),
                        ctx,
                    );
                    keep_goal = true;
                }
            }
            _ => return false,
        }
        if !keep_goal {
            self.goal_x = None;
        }
        true
    }
}

fn push_seg(g: &mut Geo, piece: &str, marks: &Marks, preedit: bool) {
    if piece.is_empty() {
        return;
    }
    let start = g.text.len();
    g.text.push_str(piece);
    g.segs.push(Seg {
        range: start..g.text.len(),
        marks: marks.clone(),
        preedit,
    });
}

impl Widget for RichTextEditor {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.spacing.s8 * 10.
        };
        if self.reader {
            return c.constrain(Size::new(w, self.content_h.max(Self::copy(ctx) * 1.5)));
        }
        let rows = if ctx.compact { 4. } else { 5. };
        let want = (Self::copy(ctx) * 1.5 * rows).max(ctx.control_height() * 3.);
        let mut h = want;
        if self.content_h > 0. {
            let p = Self::pad(ctx);
            h = h.max(self.content_h + p.top + p.bottom);
        }
        c.constrain(Size::new(w, h))
    }

    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        self.content = bounds.inset(self.pad_of(ctx));
        let stamp = self.geo_stamp(ctx);
        if self.geo_key != Some(stamp) || self.geo.is_empty() {
            self.build(ctx);
        }
        // Also when only the height changed: a box that grew shows its text from the start.
        self.clamp_scroll();
        if std::mem::take(&mut self.reveal_command) {
            self.reveal(ctx);
        }
        let text = self.plain_text();
        self.check_words(&text, ctx.is_focused(self.id));
        let corner = Point::new(bounds.x, bounds.y);
        let words = self
            .spelling
            .told(corner, ctx.theme, |range| self.places(range));
        let fill = if self.reader {
            ctx.theme.palette.surface
        } else if self.disabled {
            ctx.theme.palette.bg
        } else {
            ctx.theme.palette.surface_sunken
        };
        let fg = if self.reader && !self.editor.doc().is_blank() {
            ctx.theme.palette.text
        } else if self.disabled || self.editor.doc().is_blank() {
            ctx.theme.palette.muted
        } else {
            ctx.theme.palette.text
        };
        let (role, name) = if self.reader {
            (AccessRole::Document, "Rich text")
        } else {
            (AccessRole::MultilineTextBox, "Rich text editor")
        };
        LayoutNode::new(self.id, "Rich text editor", WidgetRole::Control, bounds)
            .with_semantics(
                Semantics::new(role)
                    .named(name)
                    .with_text_value(&*text)
                    .with_text_selection(self.selected_range())
                    .with_misspelled(words)
                    .read_only(self.disabled),
            )
            .with_padding(self.pad_of(ctx))
            .with_content_bounds(self.content)
            .with_interactive(!self.disabled)
            .with_contrast(fg, fill, false)
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.bounds.is_empty() {
            return;
        }
        let t = ctx.theme;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.md);
        let focused = ctx.is_focused(self.id) && !self.disabled;
        if ctx.is_focus_visible(self.id) && !self.disabled {
            c.draw_focus_ring(self.bounds, radii, t.focus_width, t.focus_offset, p.focus);
        }
        let fill = if self.reader {
            p.surface
        } else if self.disabled {
            p.bg
        } else {
            p.surface_sunken
        };
        if !self.reader {
            c.fill_rounded_rect(self.bounds, radii, fill);
        }
        let (border, bw) = if self.disabled {
            (p.border_subtle, 1.)
        } else if focused {
            (p.focus, 1.5)
        } else {
            (p.border, 1.)
        };
        if !self.reader {
            c.stroke_rounded_rect(self.bounds, radii, bw, border);
        }
        c.push_clip(self.content);
        let seen = c.current_clip();
        let o = self.origin();
        let sel = self.display_editor().selection();
        let (sa, sb) = (sel.start(), sel.end());
        if ctx.is_focused(self.id) && crate::input::marks::wanted() {
            let at = |pos| {
                let r = self.caret_rect(pos, 0.)?;
                Some(Rect::new(o.x + r.x, o.y + r.y, 0., r.height))
            };
            if let (Some(anchor), Some(head)) = (at(sel.anchor), at(sel.head)) {
                crate::input::marks::report(crate::input::marks::Marks {
                    anchor,
                    head,
                    clip: self.content,
                    editable: !self.reader,
                });
            }
        }
        if self.display_editor().doc().is_blank()
            && !self.placeholder.is_empty()
            && self.preedit.is_none()
            && !self.reader
        {
            c.draw_text(
                &self.placeholder,
                o,
                Self::copy(ctx),
                FontWeight::Regular,
                p.muted,
            );
        }
        let view_top = self.scroll_y;
        let view_bottom = self.scroll_y + self.view_h();
        let doc = self.display_editor().doc();
        for (i, g) in self.geo.iter().enumerate() {
            if g.y + g.height < view_top || g.y > view_bottom {
                continue;
            }
            let Some(block) = doc.blocks.get(i) else {
                break;
            };
            let at = |r: Rect| Rect::new(o.x + r.x, o.y + r.y, r.width, r.height);
            let row = at(Rect::new(0., g.y, self.content.width, g.height));
            let selected_block = !sel.is_collapsed() && i >= sa.block && i <= sb.block;
            let mut text_fill = fill;
            // Block chrome.
            match &block.kind {
                BlockKind::Quote => {
                    let wide = t.spacing.s0_5 * 1.5;
                    let x = if g.rtl {
                        row.right() - t.spacing.s0_5 - wide
                    } else {
                        row.x + t.spacing.s0_5
                    };
                    let bar = Rect::new(x, row.y, wide, row.height);
                    c.fill_rounded_rect(bar, CornerRadii::all(t.spacing.s0_5), p.border_strong);
                }
                BlockKind::Code { .. } => {
                    c.fill_rounded_rect(row, CornerRadii::all(t.radii.sm), self.inset_fill(t));
                    text_fill = self.inset_fill(t);
                }
                BlockKind::Rule => {
                    c.fill_rect(
                        Rect::new(row.x, row.center().y - 0.5, row.width, 1.),
                        p.border_strong,
                    );
                }
                BlockKind::Image { alt, .. } => {
                    let r = g
                        .image
                        .map_or(row, |r| Rect::new(row.x, row.y, r.width, r.height));
                    match doc.blocks[i].kind.clone() {
                        BlockKind::Image { src, .. } if self.images.contains_key(&src) => {
                            if let Some(img) = self.images.get(&src) {
                                c.draw_image(img, r, r, CornerRadii::all(t.radii.sm), 1.);
                            }
                        }
                        _ => {
                            c.fill_rounded_rect(
                                r,
                                CornerRadii::all(t.radii.sm),
                                self.inset_fill(t),
                            );
                            c.stroke_rounded_rect(r, CornerRadii::all(t.radii.sm), 1., p.border);
                            let label = if alt.is_empty() { "Image" } else { alt };
                            let m =
                                font::measure_text(label, t.type_scale.label, FontWeight::Regular);
                            c.draw_text(
                                label,
                                Point::new(
                                    r.center().x - m.width * 0.5,
                                    r.center().y - m.height * 0.5,
                                ),
                                t.type_scale.label,
                                FontWeight::Regular,
                                ink(p.muted, self.inset_fill(t), t),
                            );
                        }
                    }
                    let here =
                        (sel.is_collapsed() && sel.head.block == i && focused) || selected_block;
                    if here {
                        c.stroke_rounded_rect(
                            r,
                            CornerRadii::all(t.radii.sm),
                            t.focus_width,
                            p.focus,
                        );
                    }
                }
                _ => {}
            }
            // List markers.
            if block.kind.is_list() {
                let lead = block.indent as f32 * t.spacing.s5;
                let line_h = g
                    .layout
                    .as_ref()
                    .map_or(g.height, |l| l.lines[0].bounds.height);
                let cx = if g.rtl {
                    row.right() - lead - t.spacing.s6 * 0.5
                } else {
                    row.x + lead + t.spacing.s6 * 0.5
                };
                match &block.kind {
                    BlockKind::Bullet => {
                        c.fill_circle(Point::new(cx, row.y + line_h * 0.5), g.size * 0.15, p.text)
                    }
                    BlockKind::Numbered => {
                        let mut label = format!("{}.", g.number);
                        let m = font::measure_text(&label, g.size, FontWeight::Regular);
                        let x = if g.rtl {
                            label = bidi::on_side(&label, Direction::RightToLeft);
                            row.right() - lead - t.spacing.s6 + t.spacing.s1_5
                        } else {
                            row.x + lead + t.spacing.s6 - t.spacing.s1_5 - m.width
                        };
                        c.draw_text(
                            &label,
                            Point::new(x, row.y + (line_h - m.height) * 0.5),
                            g.size,
                            FontWeight::Regular,
                            ink(p.muted, fill, t),
                        );
                    }
                    BlockKind::Task { checked } => {
                        let side = t.spacing.s4;
                        let box_r = Rect::new(
                            cx - side * 0.5,
                            row.y + g.height.min(Self::target(ctx)) * 0.5 - side * 0.5,
                            side,
                            side,
                        );
                        let br = CornerRadii::all(t.radii.xs);
                        if *checked {
                            c.fill_rounded_rect(box_r, br, p.accent);
                            let w = t.focus_width;
                            let a = Point::new(box_r.x + side * 0.25, box_r.y + side * 0.52);
                            let b = Point::new(box_r.x + side * 0.43, box_r.y + side * 0.7);
                            let d = Point::new(box_r.x + side * 0.75, box_r.y + side * 0.3);
                            c.draw_line(a, b, w, p.accent_text);
                            c.draw_line(b, d, w, p.accent_text);
                        } else {
                            c.stroke_rounded_rect(box_r, br, 1.5, p.border_strong);
                        }
                    }
                    _ => {}
                }
            }
            let Some(layout) = &g.layout else {
                if selected_block && !matches!(block.kind, BlockKind::Image { .. }) {
                    c.fill_rect(row, p.selected);
                }
                continue;
            };
            let origin = Point::new(o.x + g.text_x, o.y + g.y + g.top);
            // Selection.
            if selected_block {
                let from = if i == sa.block {
                    self.disp(i, sa.offset)
                } else {
                    0
                };
                let to = if i == sb.block {
                    self.disp(i, sb.offset)
                } else {
                    layout.text().len()
                };
                let rects = layout.selection_rects(crate::text::Selection::new(from, to.max(from)));
                for r in rects {
                    c.fill_rect(
                        Rect::new(origin.x + r.x, origin.y + r.y, r.width, r.height),
                        p.selected,
                    );
                }
            }
            // Text, segment by segment within each visual line.
            let weight_of = |m: &Marks| if m.bold { FontWeight::Bold } else { g.weight };
            let style = |m: &Marks| {
                (
                    if g.mono || m.code {
                        FontRole::Mono
                    } else {
                        FontRole::Ui
                    },
                    if m.italic {
                        FontStyle::Italic
                    } else {
                        FontStyle::Normal
                    },
                )
            };
            for (li, line) in layout.lines.iter().enumerate() {
                let y = origin.y + line.bounds.y;
                if y > seen.bottom() || y + line.bounds.height < seen.y {
                    continue;
                }
                for seg in &g.segs {
                    let (s, e) = (
                        seg.range.start.max(line.range.start),
                        seg.range.end.min(line.range.end),
                    );
                    if s >= e {
                        continue;
                    }
                    let m = &seg.marks;
                    for piece in layout.pieces(li, s..e) {
                        let pad = if m.code {
                            piece.inset(&seg.range, t.spacing.s1)
                        } else {
                            0.
                        };
                        let rect = Rect::new(
                            origin.x + piece.x,
                            origin.y + line.bounds.y,
                            piece.width,
                            line.bounds.height,
                        );
                        let mut bg = text_fill;
                        if m.code {
                            bg = self.inset_fill(t);
                            c.fill_rounded_rect(rect, CornerRadii::all(t.radii.xs), bg);
                        } else if m.mention.is_some() {
                            bg = p.accent_soft;
                            c.fill_rounded_rect(rect, CornerRadii::all(t.radii.xs), bg);
                        }
                        let fg = if m.link.is_some() || m.mention.is_some() {
                            ink(p.accent_text, bg, t)
                        } else {
                            ink(p.text, bg, t)
                        };
                        let pt = Point::new(rect.x + pad, rect.y);
                        let (role, slant) = style(m);
                        c.draw_text_styled(
                            &piece.text,
                            pt,
                            g.size,
                            weight_of(m),
                            fg,
                            (role, slant),
                        );
                        let thick = t.focus_width * 0.5;
                        if m.underline || m.link.is_some() || seg.preedit {
                            c.fill_rect(
                                Rect::new(rect.x, rect.bottom() - thick - 1., rect.width, thick),
                                fg,
                            );
                        }
                        if m.strike {
                            c.fill_rect(Rect::new(rect.x, rect.center().y, rect.width, thick), fg);
                        }
                    }
                }
            }
            if let BlockKind::Task { checked: true } = block.kind {
                // Done items read as done by shape too: a rule through the text.
                for line in &layout.lines {
                    let w = line.bounds.width;
                    c.fill_rect(
                        Rect::new(
                            origin.x + line.bounds.x,
                            origin.y + line.bounds.center().y,
                            w.max(0.),
                            t.focus_width * 0.5,
                        ),
                        p.muted,
                    );
                }
            }
        }
        for range in self.spelling.shown() {
            for rect in self.places(range) {
                underline(c, rect, t);
            }
        }
        // Caret.
        if focused && self.caret_visible(ctx) {
            if let Some(r) = self.caret_rect(sel.head, t.focus_width * 0.75) {
                if !matches!(
                    doc.blocks[sel.head.block].kind,
                    BlockKind::Image { .. } | BlockKind::Rule
                ) {
                    c.fill_rect(Rect::new(o.x + r.x, o.y + r.y, r.width, r.height), p.focus);
                }
            }
        }
        if self.reader && ctx.is_focus_visible(self.id) {
            let links = self.reader_links();
            if let Some(link) = self.reader_focus.and_then(|i| links.get(i)) {
                for r in &link.rects {
                    let r = Rect::new(o.x + r.x, o.y + r.y, r.width, r.height);
                    c.mark_focus(r);
                    c.stroke_rounded_rect(r, CornerRadii::all(t.radii.xs), t.focus_width, p.focus);
                }
            }
        }
        c.pop_clip();
        // Mention list, above everything.
        if let Some(s) = &self.suggest {
            let row_h = Self::target(ctx);
            let r = self.popup;
            c.fill_rounded_rect(r, CornerRadii::all(t.radii.md), p.surface_overlay);
            c.stroke_rounded_rect(r, CornerRadii::all(t.radii.md), 1., p.border);
            for (i, m) in s.items.iter().enumerate() {
                let row = Rect::new(r.x, r.y + i as f32 * row_h, r.width, row_h);
                let bg = if i == s.selected {
                    p.selected
                } else {
                    p.surface_overlay
                };
                if i == s.selected {
                    c.fill_rounded_rect(
                        row.inset(Insets::all(t.spacing.s0_5)),
                        CornerRadii::all(t.radii.md).inner(t.spacing.s0_5),
                        bg,
                    );
                }
                let mh = font::measure_text(&m.label, Self::copy(ctx), FontWeight::Regular);
                c.draw_text(
                    &m.label,
                    Point::new(row.x + t.spacing.s3, row.center().y - mh.height * 0.5),
                    Self::copy(ctx),
                    FontWeight::Regular,
                    ink(p.text, bg, t),
                );
            }
        }
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.geo.is_empty() && !self.bounds.is_empty() {
            self.build(ctx);
            self.clamp_scroll();
        }
        if self.reader {
            return self.read_event(event, ctx);
        }
        if self.disabled {
            return EventResponse::IGNORED;
        }
        let focused = ctx.is_focused(self.id);
        let before = (
            self.editor.revision(),
            self.composition_target(None),
            self.preedit.clone(),
        );
        let mut response = EventResponse::HANDLED_REPAINT;
        let edited = focused
            .then(|| text_edit::receive(self.id, event, |edit| self.accessible_edit(edit)))
            .flatten();
        match event {
            Event::TextInput(_) if edited == Some(true) => {}
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers,
            } => {
                if self.suggest.is_some() && self.popup.contains_half_open(*pos) {
                    let row_h = Self::target(ctx);
                    self.accept_suggestion(
                        (((pos.y - self.popup.y) / row_h) as usize).min(MAX_SUGGESTIONS),
                    );
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                if self.suggest.is_some() {
                    self.close_suggestions();
                }
                if !self.bounds.contains_half_open(*pos) {
                    return EventResponse::IGNORED;
                }
                response.request_focus = true;
                self.settle_preedit();
                let local = Point::new(pos.x - self.origin().x, pos.y - self.origin().y);
                self.side = self.place_at(local);
                let at = self.side.0;
                let g = &self.geo[at.block];
                // Task checkbox: the marker column of a task row.
                let doc = self.editor.doc();
                if let BlockKind::Task { .. } = doc.blocks[at.block].kind {
                    let lead = doc.blocks[at.block].indent as f32 * ctx.theme.spacing.s5;
                    let middle = lead + ctx.theme.spacing.s6 * 0.5;
                    let middle = if g.rtl {
                        self.content.width - middle
                    } else {
                        middle
                    };
                    let zone = Rect::new(
                        middle - Self::target(ctx) * 0.5,
                        g.y,
                        Self::target(ctx),
                        Self::target(ctx).min(g.height),
                    );
                    if zone.contains_half_open(local) {
                        self.editor.toggle_task(at.block);
                        self.goal_x = None;
                        self.after_edit(true, ctx);
                        return response;
                    }
                }
                if modifiers.meta || modifiers.ctrl {
                    if let Some(url) = self.link_at(at) {
                        self.activated = Some(url);
                        return response;
                    }
                }
                self.editor.move_to(at, modifiers.shift);
                self.dragging = true;
                self.still = StillPress::at(*pos);
                self.goal_x = None;
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count,
                ..
            } if self.bounds.contains_half_open(*pos) => {
                let local = Point::new(pos.x - self.origin().x, pos.y - self.origin().y);
                let at = self.pos_at(local);
                if *count == 2 {
                    self.editor.select_word(at)
                } else {
                    self.editor.select_block(at)
                }
                response.request_focus = true;
            }
            Event::PointerMove(pos) => {
                let local = Point::new(pos.x - self.origin().x, pos.y - self.origin().y);
                if self.dragging {
                    if self.still.moved(*pos) {
                        self.side = self.place_at(local);
                        self.editor.move_to(self.side.0, true);
                        self.reveal(ctx);
                    }
                } else {
                    let over = self.bounds.contains_half_open(*pos);
                    let link = over && self.link_at(self.pos_at(local)).is_some();
                    let changed = link != self.hovered_link;
                    self.hovered_link = link;
                    return EventResponse {
                        cursor: over.then_some(if link {
                            CursorIcon::Pointer
                        } else {
                            CursorIcon::Text
                        }),
                        needs_repaint: changed,
                        ..EventResponse::IGNORED
                    };
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Middle,
                ..
            } if self.bounds.contains_half_open(*pos) => {
                let marked = self.clipboard.borrow_mut().read_selection();
                let Some(text) = marked.filter(|t| t.len() <= MAX_PASTE) else {
                    return EventResponse::IGNORED;
                };
                self.settle_preedit();
                let local = Point::new(pos.x - self.origin().x, pos.y - self.origin().y);
                let at = self.pos_at(local);
                self.editor.move_to(at, false);
                self.editor.insert_text(&text);
                self.goal_x = None;
                self.after_edit(true, ctx);
                response.request_focus = true;
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.dragging => {
                self.dragging = false;
                if !self.editor.selection().is_collapsed() {
                    let marked = self.editor.selected_doc();
                    let text = markdown::render(&marked, ImageSyntax::Markdown);
                    self.clipboard.borrow_mut().offer_selection(&text);
                }
            }
            Event::Scroll { pos, delta_y, .. } if self.bounds.contains_half_open(*pos) => {
                let old = self.scroll_y;
                self.scroll_y += *delta_y;
                self.clamp_scroll();
                return EventResponse {
                    handled: self.scroll_y != old,
                    needs_repaint: self.scroll_y != old,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, modifiers, .. } if focused => {
                // The input method owns confirmation and navigation while marking text.
                if self.is_composing() {
                    return EventResponse::HANDLED_REPAINT;
                }
                if !self.key(*key, *modifiers, ctx) {
                    return EventResponse::IGNORED;
                }
            }
            Event::TextInput(text) if focused => {
                let clean: String = text
                    .chars()
                    .filter(|c| !c.is_control() || *c == '\n')
                    .collect();
                if clean.is_empty() {
                    return EventResponse::IGNORED;
                }
                if self.is_composing() {
                    self.commit_preedit(&clean, None);
                } else {
                    self.editor.insert_text(&clean);
                }
                self.goal_x = None;
            }
            Event::Ime(ime) if focused => match ime {
                ImeEvent::Start => {
                    self.preedit.get_or_insert_with(|| (String::new(), None));
                }
                ImeEvent::Preedit {
                    text,
                    selection,
                    replacement,
                } => {
                    if text.is_empty() {
                        self.cancel_preedit();
                    } else {
                        let target = self.composition_target(replacement.clone());
                        if target.is_collapsed() && target == self.editor.selection() {
                            self.composed_over = None;
                        } else if self.preview().map(|(s, _)| s) != Some(target) {
                            let view = self.editor.preview(target);
                            self.composed_over = Some((target, Box::new(view)));
                        }
                        self.preedit = Some((text.clone(), selection.clone()));
                    }
                }
                ImeEvent::Commit { text, replacement } => {
                    self.commit_preedit(text, replacement.clone());
                }
                ImeEvent::End => self.settle_preedit(),
                ImeEvent::Cancel => self.cancel_preedit(),
            },
            Event::FocusLost => {
                self.settle_preedit();
                self.dragging = false;
                self.close_suggestions();
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::FocusGained => {
                return EventResponse {
                    needs_repaint: true,
                    request_tick: self.wants_frames(true, ctx),
                    ..EventResponse::IGNORED
                };
            }
            Event::Tick { dt_ms } if focused && self.wants_frames(true, ctx) => {
                let blinks = self.wants_blink(true, ctx) && self.blink.advance(*dt_ms);
                return EventResponse {
                    needs_repaint: blinks || self.spelling.has_news(),
                    request_tick: self.wants_frames(true, ctx),
                    ..EventResponse::IGNORED
                };
            }
            _ => {
                return EventResponse {
                    request_tick: self.wants_frames(focused, ctx),
                    ..EventResponse::IGNORED
                };
            }
        }
        let after = (
            self.editor.revision(),
            self.composition_target(None),
            self.preedit.clone(),
        );
        if after != before {
            self.after_edit(after.0 != before.0, ctx);
        }
        self.blink.restart();
        response.request_tick = self.wants_frames(focused || response.request_focus, ctx);
        response
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.disabled || !ctx.is_focused(self.id) {
            return None;
        }
        let doc = self.editor.doc();
        let s = self.editor.selection();
        crate::input::set_editor_document(
            self.id,
            &self.plain_text(),
            doc.flat_offset(s.start())..doc.flat_offset(s.end()),
        );
        crate::input::set_ime_kind(crate::input::TextKind::Prose);
        let head = self.display_editor().selection().head;
        let r = self.caret_rect(head, ctx.theme.focus_width * 0.75)?;
        let o = self.origin();
        Some(Rect::new(o.x + r.x, o.y + r.y, r.width, r.height))
    }

    fn wants_tick(&self) -> bool {
        self.spelling.is_asking()
    }
}

impl RichTextEditor {
    /// Fill of code blocks, inline code and picture frames: a step off the text surface, which is
    /// the sunken well of an editor but the plain card surface of a reader.
    fn inset_fill(&self, t: &Theme) -> Color {
        match (t.mode, self.reader) {
            (crate::ThemeMode::Dark, _) => t.palette.surface_raised,
            (crate::ThemeMode::Light, true) => t.palette.surface_sunken,
            (crate::ThemeMode::Light, false) => t.palette.surface,
        }
    }
    /// The web and mail links of a reader, in document order.
    fn reader_links(&self) -> Vec<ReaderLink> {
        let mut links: Vec<ReaderLink> = Vec::new();
        for (block, g) in self.editor.doc().blocks.iter().zip(&self.geo) {
            let Some(layout) = &g.layout else { continue };
            let mut at = 0;
            // Where the previous link of this block ended, to join runs of one link.
            let mut joined: Option<usize> = None;
            for run in &block.runs {
                let (start, end) = (at, at + run.text.len());
                at = end;
                let Some(url) = run
                    .marks
                    .link
                    .as_deref()
                    .filter(|u| crate::untrusted::is_safe_web_link(u))
                else {
                    continue;
                };
                let rects = layout.lines.iter().enumerate().flat_map(|(i, line)| {
                    let y = g.y + g.top + line.bounds.y;
                    let place = |x, w| Rect::new(g.text_x + x, y, w, line.bounds.height);
                    let pieces = layout.pieces(i, start..end).into_iter();
                    pieces.map(move |p| place(p.x, p.width)).collect::<Vec<_>>()
                });
                match links.last_mut() {
                    Some(last) if joined == Some(start) && last.url == url => {
                        last.rects.extend(rects);
                    }
                    _ => links.push(ReaderLink {
                        url: url.to_owned(),
                        rects: rects.collect(),
                    }),
                }
                joined = Some(end);
            }
        }
        links
    }
    /// What a reader does with an event: a pointer over a link's text shows the pointer cursor,
    /// a press and release on it activates it, and Tab visits the links for Enter or Space.
    fn read_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let at = |s: &Self, pos: Point| {
            if !s.bounds.contains_half_open(pos) {
                return None;
            }
            let local = Point::new(pos.x - s.origin().x, pos.y - s.origin().y);
            s.reader_links()
                .iter()
                .position(|l| l.rects.iter().any(|r| r.contains_half_open(local)))
        };
        let focused = ctx.is_focused(self.id);
        match event {
            Event::PointerMove(pos) => {
                let link = at(self, *pos).is_some();
                let changed = link != self.hovered_link;
                self.hovered_link = link;
                EventResponse {
                    cursor: link.then_some(CursorIcon::Pointer),
                    needs_repaint: changed,
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed_link = at(self, *pos);
                if self.pressed_link.is_some() {
                    EventResponse::HANDLED_REPAINT
                } else {
                    EventResponse::IGNORED
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let Some(pressed) = self.pressed_link.take() else {
                    return EventResponse::IGNORED;
                };
                if at(self, *pos) == Some(pressed) {
                    self.activated = self.reader_links().get(pressed).map(|l| l.url.clone());
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } if !modifiers.ctrl && !modifiers.meta && !modifiers.alt => {
                let count = self.reader_links().len();
                let current = self.reader_focus.filter(|_| focused);
                let next = if modifiers.shift {
                    current.map_or(count.checked_sub(1), |i| i.checked_sub(1))
                } else {
                    Some(current.map_or(0, |i| i + 1)).filter(|&i| i < count)
                };
                self.reader_focus = next;
                if next.is_some() {
                    EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    }
                } else {
                    EventResponse {
                        release_focus: current.is_some(),
                        needs_repaint: current.is_some(),
                        ..EventResponse::IGNORED
                    }
                }
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if focused => {
                let links = self.reader_links();
                let Some(link) = self.reader_focus.and_then(|i| links.get(i)) else {
                    return EventResponse::IGNORED;
                };
                self.activated = Some(link.url.clone());
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } if focused => {
                self.reader_focus = None;
                EventResponse {
                    release_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::FocusLost => {
                self.reader_focus = None;
                self.pressed_link = None;
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            _ => EventResponse::IGNORED,
        }
    }
    fn caret_visible(&self, ctx: &UiContext<'_>) -> bool {
        ctx.theme.motion.reduced || self.blink.shown()
    }
    fn wants_blink(&self, focused: bool, ctx: &UiContext<'_>) -> bool {
        focused && !self.disabled && !ctx.theme.motion.reduced
    }
    /// Whether the caret blinks or the checker still has to answer.
    fn wants_frames(&self, focused: bool, ctx: &UiContext<'_>) -> bool {
        self.wants_blink(focused, ctx)
            || focused && !self.disabled && (self.spelling.is_asking() || self.unchecked())
    }
    /// Whether the text changed since its words were checked.
    fn unchecked(&self) -> bool {
        self.seen_words != self.editor.revision() && self.spelling.waits(self.checked.1)
    }
    /// Lets the words in view be checked. `text` is the plain text of the document.
    fn check_words(&mut self, text: &str, focused: bool) {
        self.seen_words = self.editor.revision();
        if self.reader || self.disabled {
            self.spelling = Spelling::default();
            return;
        }
        let version = self.checked.1;
        let now = if self.checked.0 == text {
            Typed {
                version,
                len: text.len(),
                ..Typed::default()
            }
        } else {
            let now = Typed::after(version, &self.checked.0, text);
            self.checked = (text.to_owned(), now.version);
            now
        };
        let (top, bottom) = (self.scroll_y, self.scroll_y + self.view_h());
        let seen = |g: &Geo| g.y + g.height >= top && g.y <= bottom;
        let first = self.geo.iter().position(seen).unwrap_or(0);
        let last = self.geo.iter().rposition(seen).map_or(0, |at| at + 1);
        let sel = self.editor.selection();
        let doc = self.editor.doc();
        let at = |block| doc.flat_offset(Pos::new(block, 0));
        let now = Typed {
            caret: sel.is_collapsed().then(|| doc.flat_offset(sel.head)),
            view: at(first)..at(last),
            ..now
        };
        self.spelling.follow(self.id, focused, now, || {
            let mut passages = Vec::new();
            for (i, block) in doc.blocks.iter().enumerate().take(last).skip(first) {
                if matches!(block.kind, BlockKind::Code { .. }) {
                    continue;
                }
                let mut skip = Vec::new();
                let mut end = 0;
                for run in &block.runs {
                    let start = end;
                    end += run.text.len();
                    if run.marks.code || run.marks.link.is_some() || run.marks.mention.is_some() {
                        skip.push(start..end);
                    }
                }
                passages.push(Passage {
                    start: at(i),
                    text: block.text().into(),
                    skip,
                });
            }
            passages
        });
    }
    /// Where bytes of the plain text show in the window, cut to the part in view.
    fn places(&self, range: &Range<usize>) -> Vec<Rect> {
        let doc = self.editor.doc();
        let (start, end) = (doc.pos_at(range.start), doc.pos_at(range.end));
        let Some(g) = self.geo.get(start.block) else {
            return Vec::new();
        };
        let Some(layout) = g.layout.as_ref().filter(|_| start.block == end.block) else {
            return Vec::new();
        };
        let place = |pos: Pos| self.disp(pos.block, pos.offset).min(layout.text().len());
        let word = crate::text::Selection::new(place(start), place(end));
        let o = self.origin();
        let origin = Point::new(o.x + g.text_x, o.y + g.y + g.top);
        let rects = layout.selection_rects(word).into_iter();
        let moved = rects.map(|r| Rect::new(origin.x + r.x, origin.y + r.y, r.width, r.height));
        moved
            .filter_map(|r| r.intersection(&self.content))
            .collect()
    }
    /// Direct model edits can invalidate a pending replacement.
    fn preview(&self) -> Option<(Selection, &Editor)> {
        let (target, view) = self.composed_over.as_ref()?;
        (view.revision() == self.editor.revision()).then_some((*target, view))
    }

    fn display_editor(&self) -> &Editor {
        self.preview().map_or(&self.editor, |(_, e)| e)
    }

    fn composition_target(&self, replacement: Option<Range<usize>>) -> Selection {
        match replacement {
            Some(r) => self.editor.flat_selection(r),
            None => self.preview().map_or(self.editor.selection(), |(s, _)| s),
        }
    }

    fn commit_preedit(&mut self, text: &str, replacement: Option<Range<usize>>) {
        let target = self.composition_target(replacement);
        self.cancel_preedit();
        self.editor.commit_preedit(target, text);
    }

    /// Who goes elsewhere in the middle of a word keeps it.
    fn settle_preedit(&mut self) {
        if let Some((text, _)) = self.preedit.take() {
            if !text.is_empty() {
                self.commit_preedit(&text, None);
                return;
            }
        }
        self.cancel_preedit();
    }
    fn cancel_preedit(&mut self) {
        self.preedit = None;
        self.composed_over = None;
    }
    fn link_at(&self, pos: Pos) -> Option<String> {
        let b = self.editor.doc().blocks.get(pos.block)?;
        let mut at = 0;
        for run in &b.runs {
            let end = at + run.text.len();
            if pos.offset >= at && pos.offset < end {
                return run
                    .marks
                    .link
                    .clone()
                    .filter(|u| crate::untrusted::is_safe_web_link(u));
            }
            at = end;
        }
        None
    }
    /// Selected bytes of the plain text, in document order.
    fn selected_range(&self) -> std::ops::Range<usize> {
        let (doc, s) = (self.editor.doc(), self.editor.selection());
        doc.flat_offset(s.start())..doc.flat_offset(s.end())
    }
    /// Applies an edit from assistive technology with the commands typing uses.
    fn accessible_edit(&mut self, edit: TextEdit) -> bool {
        if self.is_composing() {
            return false;
        }
        self.goal_x = None;
        let clean = |text: String| -> String {
            text.chars()
                .filter(|c| !c.is_control() || *c == '\n')
                .collect()
        };
        match edit {
            TextEdit::Select(range) => {
                let doc = self.editor.doc();
                let (anchor, head) = (doc.pos_at(range.start), doc.pos_at(range.end));
                self.editor.set_selection(Selection { anchor, head });
            }
            TextEdit::Insert(text) => {
                let asked = !text.is_empty();
                let value = clean(text);
                if !value.is_empty() {
                    self.editor.insert_text(&value);
                } else if asked {
                    return false;
                } else if !self.editor.selection().is_collapsed() {
                    self.editor.backspace();
                }
            }
            TextEdit::Replace(text) => {
                let value = clean(text);
                if self.editor.doc().plain_text() != value {
                    self.editor.select_all();
                    if value.is_empty() {
                        self.editor.backspace();
                    } else {
                        self.editor.insert_text(&value);
                    }
                }
                let end = self.editor.doc().end();
                self.editor.set_selection(Selection::caret(end));
            }
        }
        true
    }
    fn after_edit(&mut self, edited: bool, ctx: &UiContext<'_>) {
        if self.geo_key != Some(self.geo_stamp(ctx)) || self.geo.is_empty() {
            self.build(ctx);
        }
        let head = self.display_editor().selection().head;
        let layout = self.geo.get(head.block).and_then(|g| g.layout.as_ref());
        if edited && layout.is_some_and(TextLayout::has_rtl) {
            // The caret stays with the letter that was typed.
            self.side = (head, Affinity::Upstream);
        }
        self.clamp_scroll();
        self.refresh_suggestions();
        self.place_popup(ctx);
        self.reveal(ctx);
    }
    fn place_popup(&mut self, ctx: &UiContext<'_>) {
        let Some(s) = &self.suggest else { return };
        let row_h = Self::target(ctx);
        let Some(c) = self.caret_rect(Pos::new(s.block, self.editor.selection().head.offset), 1.)
        else {
            return;
        };
        let o = self.origin();
        let w = ctx.theme.spacing.s8 * 7.;
        let h = s.items.len() as f32 * row_h;
        let x = (o.x + c.x).min(self.bounds.right() - w).max(self.bounds.x);
        self.popup = Rect::new(x, o.y + c.bottom() + ctx.theme.spacing.s1, w, h);
        let mut layers = self.layers.borrow_mut();
        layers.remove(self.id);
        layers.push(LayerEntry {
            id: self.id,
            kind: LayerKind::Popover,
            inside_rects: vec![self.popup, self.bounds],
            dismiss_on_escape: true,
            dismiss_on_outside: true,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::headless::HeadlessHost;

    #[test]
    fn typing_builds_the_geometry_once() {
        let mut h = HeadlessHost::new(
            RichTextEditor::new().with_markdown("one"),
            Theme::default_dark(),
            360,
            240,
            1.,
            false,
        );
        h.focused = Some(h.widget.id());
        h.layout();
        h.dispatch(&Event::TextInput("two".into()));
        // A rebuild would overwrite the mark.
        h.widget.geo[0].number = 99;
        h.layout();
        assert_eq!(h.widget.geo[0].number, 99);
    }

    #[test]
    fn an_edit_gives_the_geometry_of_a_new_editor() {
        let long = "Some **bold words** and `code in it` with *more* text. ".repeat(20);
        let source = format!("# Head\n\n{long}\n\n1. one\n2. two\n\n```\nlet a;\n```\n\n{long}");
        let field = RichTextEditor::new().with_markdown(&source);
        let mut h = HeadlessHost::new(field, Theme::default_dark(), 240, 400, 1., false);
        h.focused = Some(h.widget.id());
        h.layout();
        let ctrl = crate::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        let key = |key, modifiers| Event::KeyDown {
            key,
            modifiers,
            keypad: false,
        };
        let plain = crate::Modifiers::default();
        let composed = |text: &str| {
            Event::Ime(ImeEvent::Preedit {
                text: text.into(),
                selection: None,
                replacement: None,
            })
        };
        let events = [
            Event::TextInput("word ".into()),
            Event::TextInput("a".into()),
            key(Key::Backspace, plain),
            key(Key::Enter, plain),
            key(Key::Backspace, plain),
            composed("ka"),
            composed("kan"),
            composed(""),
            key(Key::Character('b'), ctrl),
            key(Key::Character('z'), ctrl),
            key(Key::Delete, plain),
        ];
        let ends = [
            (0, 2, 2),
            (1, 0, 3),
            (1, 200, 290),
            (1, 640, 641),
            (3, 1, 1),
            (4, 3, 5),
            (5, 11, 60),
        ];
        for (block, from, to) in ends {
            for event in &events {
                let to = if matches!(event, Event::Ime(_)) {
                    from
                } else {
                    to
                };
                if h.widget.preedit.is_none() {
                    h.widget.editor.set_selection(Selection {
                        anchor: Pos::new(block, from),
                        head: Pos::new(block, to),
                    });
                }
                h.dispatch(event);
                h.layout();
                let ctx = UiContext {
                    theme: &h.theme,
                    focused: h.focused,
                    scale_factor: 1.,
                    compact: false,
                    focus_visible: false,
                };
                let show = |field: &RichTextEditor| -> Vec<_> {
                    let geo = field.geo.iter();
                    geo.map(|g| {
                        (
                            g.y,
                            g.height,
                            g.number,
                            g.text.clone(),
                            g.layout.clone().map(|l| (l.lines, l.size)),
                        )
                    })
                    .collect()
                };
                let kept = show(&h.widget);
                h.widget.geo.clear();
                h.widget.old_geo.clear();
                h.widget.build(&ctx);
                assert_eq!(
                    kept,
                    show(&h.widget),
                    "{event:?} in block {block} at {from}"
                );
            }
        }
    }

    /// Inline code used to be measured in the interface font and drawn in the fixed-pitch one,
    /// so it ran into the next word.
    #[test]
    fn inline_code_gets_the_room_it_is_drawn_in() {
        let mut h = HeadlessHost::new(
            RichTextEditor::new().with_markdown("the `legacy` table"),
            Theme::default_light(),
            360,
            240,
            1.,
            false,
        );
        h.layout();
        let geo = &h.widget.geo[0];
        let code = &geo.segs.iter().find(|s| s.marks.code).unwrap().range;
        let layout = geo.layout.as_ref().unwrap();
        let room = layout.x_for_byte(0, code.end) - layout.x_for_byte(0, code.start);
        let drawn = font::measure_text_styled(
            "legacy",
            geo.size,
            geo.weight,
            FontRole::Mono,
            FontStyle::Normal,
        )
        .width;
        assert!(room >= drawn, "the code needs {drawn} and gets {room}");
    }
}
