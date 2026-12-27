//! The PDF view as a person uses it. The documents and the reader are the real ones, but the reader
//! works on this thread, so nothing waits for a clock.
#[path = "common/finger.rs"]
mod finger;
use rusty_gui::{
    clipboard::{Clipboard, MemoryClipboard},
    error::ClipboardError,
    image::ImageData,
    pdf::*,
    platform::headless::HeadlessHost,
    widgets::{PdfView, PdfViewEvent, PdfZoom},
    *,
};
use std::{cell::RefCell, collections::VecDeque, rc::Rc, sync::Arc};

const SAMPLE: &[u8] = include_bytes!("../examples/pdf_view/lagoon.pdf");
const LOCKED: &[u8] = include_bytes!("fixtures/pdf/locked.pdf");

/// Answers at once, with empty paper for the pictures. `silent` never opens, and `asked` keeps the parts of the last drawing.
struct Desk {
    bytes: Vec<u8>,
    document: Option<PdfDocument>,
    news: VecDeque<PdfNews>,
    asked: Rc<RefCell<Vec<PdfPart>>>,
}
impl Desk {
    fn new(bytes: &[u8]) -> Self {
        let mut desk = Self {
            bytes: bytes.to_vec(),
            document: None,
            news: VecDeque::new(),
            asked: Rc::default(),
        };
        desk.open("", false);
        desk
    }
    fn silent() -> Self {
        let mut desk = Self::new(SAMPLE);
        desk.news.clear();
        desk
    }
    fn open(&mut self, password: &str, tried: bool) {
        self.news.push_back(
            match PdfDocument::open_with_password(self.bytes.clone(), password) {
                Ok(doc) => {
                    let summary = PdfSummary {
                        sizes: (0..doc.page_count())
                            .filter_map(|n| doc.page_size(n))
                            .collect(),
                        title: doc.title(),
                        headings: doc.headings(),
                    };
                    self.document = Some(doc);
                    PdfNews::Opened(summary)
                }
                Err(PdfError::Password) => PdfNews::Locked { wrong: tried },
                Err(why) => PdfNews::Failed(why.to_string()),
            },
        );
    }
}
impl PdfSource for Desk {
    fn ask(&mut self, ask: PdfAsk) {
        if let PdfAsk::Unlock(password) = &ask {
            return self.open(password, true);
        }
        let Some(doc) = &self.document else { return };
        match ask {
            PdfAsk::Draw(parts) => {
                self.asked.borrow_mut().clone_from(&parts);
                for part in parts {
                    let p = ImageData::from_solid(part.width, part.height, Color::WHITE);
                    self.news.push_back(PdfNews::Drawn(part, Arc::new(p)));
                }
            }
            PdfAsk::Read(page) => {
                let text = Arc::new(doc.text(page).unwrap_or_default());
                self.news
                    .push_back(PdfNews::Read(page, text, doc.links(page)));
            }
            PdfAsk::Find(what) => {
                self.news
                    .retain(|n| !matches!(n, PdfNews::Found { .. } | PdfNews::Searched(_)));
                for page in 0..doc.page_count() {
                    let text = doc.text(page).unwrap_or_default();
                    let places: Vec<_> = text
                        .find(&what)
                        .into_iter()
                        .map(|r| text.rects(r))
                        .collect();
                    if !places.is_empty() {
                        let what = what.clone();
                        self.news.push_back(PdfNews::Found { what, page, places });
                    }
                }
                self.news.push_back(PdfNews::Searched(what));
            }
            PdfAsk::Unlock(_) => {}
        }
    }
    fn news(&mut self) -> Option<PdfNews> {
        self.news.pop_front()
    }
}

const SHIFT: Modifiers = Modifiers {
    shift: true,
    ctrl: false,
    alt: false,
    meta: false,
};
fn primary() -> Modifiers {
    Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Modifiers::default()
    }
}

#[derive(Clone, Default)]
struct Board(Rc<RefCell<MemoryClipboard>>);
impl Board {
    fn text(&self) -> String {
        self.0.borrow().as_deref().unwrap_or_default().to_owned()
    }
}
impl Clipboard for Board {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        self.0.borrow_mut().read_text()
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.0.borrow_mut().write_text(text)
    }
}

type Host = HeadlessHost<PdfView>;
fn mount(view: PdfView, theme: Theme, (w, h): (u32, u32), compact: bool) -> Host {
    let mut h = HeadlessHost::new(view, theme, w, h, 2., compact).with_padding(Insets::ZERO);
    h.focused = Some(h.widget.id());
    h.layout();
    settle(&mut h);
    h
}
/// Some frames, enough for all that the desk answers. A caret goes on blinking after them.
fn settle(h: &mut Host) {
    for _ in 0..8 {
        h.dispatch(&Event::Tick { dt_ms: 50. });
        h.layout();
    }
}
fn desktop() -> (Host, Board) {
    let board = Board::default();
    let view = PdfView::new(Desk::new(SAMPLE)).with_clipboard(board.clone());
    (mount(view, Theme::default_dark(), (860, 700), false), board)
}
fn place(h: &mut Host, label: &str) -> Rect {
    fn find(n: &LayoutNode, label: &str) -> Option<Rect> {
        if n.label == label {
            return Some(n.bounds);
        }
        n.children.iter().find_map(|c| find(c, label))
    }
    let root = h.layout();
    find(&root, label).unwrap_or_else(|| panic!("{label} is not there: {root:#?}"))
}
fn pointer(h: &mut Host, pos: Point, down: bool) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    h.dispatch(&if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    });
}
fn click_at(h: &mut Host, pos: Point) {
    pointer(h, pos, true);
    pointer(h, pos, false);
    settle(h);
}
fn click(h: &mut Host, label: &str) {
    let at = place(h, label).center();
    click_at(h, at);
}
fn press(h: &mut Host, key: Key, modifiers: Modifiers) {
    h.dispatch(&Event::KeyDown {
        key,
        modifiers,
        keypad: false,
    });
    h.layout();
    settle(h);
}
fn key(h: &mut Host, k: Key) {
    press(h, k, Modifiers::default());
}
fn command(h: &mut Host, c: char) {
    press(h, Key::Character(c), primary());
}
fn write(h: &mut Host, text: &str) {
    h.dispatch(&Event::TextInput(text.into()));
    h.layout();
    settle(h);
}
fn events(h: &mut Host) -> Vec<PdfViewEvent> {
    std::iter::from_fn(|| h.widget.take_event()).collect()
}

#[test]
fn every_state_fits_in_every_look_and_width() {
    type Start = fn() -> Desk;
    let states: [(&str, Start); 5] = [
        ("open", || Desk::new(SAMPLE)),
        ("search", || Desk::new(SAMPLE)),
        ("locked", || Desk::new(LOCKED)),
        ("failed", || Desk::new(b"nothing")),
        ("opening", Desk::silent),
    ];
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (compact, size) in [
            (true, (320, 480)),
            (true, (390, 720)),
            (false, (320, 300)),
            (false, (900, 700)),
        ] {
            for (name, desk) in states {
                let mut h = HeadlessHost::new(
                    PdfView::new(desk()),
                    theme.clone(),
                    size.0,
                    size.1,
                    2.,
                    compact,
                )
                .with_padding(Insets::ZERO);
                h.focused = Some(h.widget.id());
                h.layout();
                for _ in 0..20 {
                    h.dispatch(&Event::Tick { dt_ms: 50. });
                    h.layout();
                }
                if name == "search" {
                    h.widget.go_to(1, None);
                    h.widget.find("tide");
                    settle(&mut h);
                }
                let found = h.audit();
                assert!(found.is_empty(), "{name} {size:?} {compact}: {found:#?}");
            }
        }
    }
}

#[test]
fn it_opens_at_the_width_of_the_window_and_then_rests() {
    let (mut h, _) = desktop();
    assert_eq!(events(&mut h), [PdfViewEvent::Opened]);
    assert_eq!(h.widget.title(), Some("A Day at the Lagoon"));
    assert!(!h.is_tick_armed(), "an open document takes no time");
    // The page goes to the sides: the ground left of it, its colour a little further in. The ring
    // of the keyboard has the outermost points.
    let p = h.render();
    let (ground, paper) = (p.pixel(12, 300), p.pixel(60, 300));
    assert_ne!(ground, paper);
    assert_eq!(p.pixel(860 * 2 - 12, 300), ground);
    assert_ne!(p.pixel(860 * 2 - 60, 300), ground);
}

#[test]
fn keys_and_buttons_go_through_the_pages() {
    let (mut h, _) = desktop();
    key(&mut h, Key::End);
    assert_eq!(h.widget.page(), 5);
    key(&mut h, Key::Home);
    assert_eq!(h.widget.page(), 0);
    click(&mut h, "Next page");
    click(&mut h, "Next page");
    assert_eq!(h.widget.page(), 2);
    click(&mut h, "Previous page");
    assert_eq!(h.widget.page(), 1);
    for _ in 0..3 {
        key(&mut h, Key::PageDown);
    }
    assert!(h.widget.page() > 1);
    // A number and Enter go straight there, and a number too high to the last page.
    click(&mut h, "TextBox(Page number)");
    command(&mut h, 'a');
    write(&mut h, "4");
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.page(), 3);
    click(&mut h, "TextBox(Page number)");
    command(&mut h, 'a');
    write(&mut h, "99");
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.page(), 5);
}

#[test]
fn zoom_keeps_the_place_and_asks_only_for_what_is_seen() {
    let desk = Desk::new(SAMPLE);
    let asked = desk.asked.clone();
    let mut h = mount(PdfView::new(desk), Theme::default_dark(), (860, 700), false);
    h.widget.go_to(2, None);
    settle(&mut h);
    click(&mut h, "Actual size");
    assert_eq!(h.widget.zoom(), PdfZoom::Scale(1.));
    assert_eq!(h.widget.page(), 2);
    for _ in 0..30 {
        key(&mut h, Key::Character('+'));
    }
    assert_eq!(h.widget.page(), 2, "the page stays");
    let PdfZoom::Scale(scale) = h.widget.zoom() else {
        panic!()
    };
    assert!(scale >= 8.);
    // Pixels asked for at eight times the size: near those of the window, far from the whole page.
    let pixels: u64 = asked
        .borrow()
        .iter()
        .map(|p| u64::from(p.width) * u64::from(p.height))
        .sum();
    assert!(pixels < 860 * 700 * 4 * 6, "{pixels}");
    key(&mut h, Key::Character('9'));
    assert_eq!(h.widget.zoom(), PdfZoom::Page);
    key(&mut h, Key::Character('0'));
    assert_eq!(h.widget.zoom(), PdfZoom::Width);
    key(&mut h, Key::Character('r'));
    assert_eq!(h.widget.page(), 2, "a turn keeps the page");
}

#[test]
fn a_search_goes_from_place_to_place_and_around() {
    let (mut h, _) = desktop();
    command(&mut h, 'f');
    write(&mut h, "high tide");
    let first = h.widget.page();
    place(&mut h, "1 of 2");
    key(&mut h, Key::Enter);
    place(&mut h, "2 of 2");
    press(&mut h, Key::Enter, SHIFT);
    place(&mut h, "1 of 2");
    press(&mut h, Key::Enter, SHIFT);
    place(&mut h, "2 of 2");
    click(&mut h, "Next place");
    place(&mut h, "1 of 2");
    assert_eq!(h.widget.page(), first);
    command(&mut h, 'f');
    write(&mut h, "whale");
    place(&mut h, "Nothing found");
    key(&mut h, Key::Escape);
    let bar = h.layout();
    assert!(
        !format!("{bar:?}").contains("Search in the document"),
        "Escape ends the search"
    );
}

#[test]
fn pages_that_move_under_a_press_that_rests_are_not_marked() {
    let (mut h, _) = desktop();
    h.widget.go_to(2, Some(140.));
    settle(&mut h);
    let pos = place(&mut h, "Pages").center();
    pointer(&mut h, pos, true);
    h.dispatch(&Event::Scroll {
        pos,
        delta_x: 0.,
        delta_y: 90.,
        modifiers: Modifiers::default(),
    });
    h.layout();
    let to = Point::new(pos.x + 1., pos.y);
    h.dispatch(&Event::PointerMove(to));
    pointer(&mut h, to, false);
    settle(&mut h);
    assert_eq!(h.widget.selected_text(), "");
}

#[test]
fn a_drag_selects_letters_a_double_press_a_word_and_copy_takes_them() {
    let (mut h, board) = desktop();
    h.widget.go_to(2, Some(140.));
    settle(&mut h);
    let doc = PdfDocument::open(SAMPLE.to_vec()).unwrap();
    let text = doc.text(2).unwrap();
    let line = text.rects(text.find("the sea fills")[0].clone())[0];
    // Where a point of page 3 is in the window: a word found by a double press tells it.
    let pages = place(&mut h, "Pages");
    let size = doc.page_size(2).unwrap();
    let pad = Theme::default_dark().spacing.s5;
    let k = (pages.width - pad * 2.) / size.width;
    let top = pages.y + pad;
    let on = |x: f32| Point::new(pages.x + pad + x * k, top + (line.center().y - 140.) * k);
    h.widget
        .set_marks(vec![PdfMark::new(7, 2, vec![line], "Highlight")]);
    h.layout();
    pointer(&mut h, on(line.x + 0.5), true);
    h.dispatch(&Event::PointerMove(on(line.right() - 0.5)));
    assert!(h.widget.is_selecting());
    pointer(&mut h, on(line.right() - 0.5), false);
    assert!(!h.widget.is_selecting());
    let ranges = h.widget.selection_ranges();
    assert_eq!(ranges.len(), 1);
    assert_eq!(ranges[0].page, 2);
    assert_eq!(text.slice(ranges[0].range.clone()), "the sea fills");
    assert_eq!(ranges[0].lines, [line]);
    settle(&mut h);
    assert_eq!(h.widget.selected_text(), "the sea fills");
    command(&mut h, 'c');
    assert_eq!(board.text(), "the sea fills");

    let (pos, button) = (on(line.right() - 4.), MouseButton::Left);
    h.dispatch(&Event::MultiClick {
        pos,
        button,
        count: 2,
        modifiers: Modifiers::default(),
    });
    pointer(&mut h, pos, false);
    settle(&mut h);
    assert_eq!(h.widget.selected_text(), "fills");
    // Everything, with pages that were never on the screen.
    command(&mut h, 'a');
    command(&mut h, 'c');
    let all = board.text();
    assert!(
        all.starts_with("A Day at the Lagoon") && all.contains("Back to the contents"),
        "{all}"
    );
}

#[test]
fn links_are_followed_by_pointer_key_and_reader() {
    let (mut h, _) = desktop();
    h.widget.go_to(1, None);
    settle(&mut h);
    events(&mut h);
    click(&mut h, "2 How far the light reaches");
    assert_eq!(h.widget.page(), 3);
    h.widget.go_to(1, None);
    settle(&mut h);
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.page(), 2);
    // An address is told to the app, which decides.
    h.widget.go_to(5, None);
    settle(&mut h);
    events(&mut h);
    let link = "aotricx.dev/rusty-gui";
    fn node(n: &AccessibilityNode, name: &str) -> Option<WidgetId> {
        (n.label == name)
            .then_some(n.id)
            .or_else(|| n.children.iter().find_map(|c| node(c, name)))
    }
    let tree = h.accessibility_tree();
    let id = node(&tree.root, link).expect("the link in the tree");
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert!(events(&mut h).contains(&PdfViewEvent::Address(
        "https://aotricx.dev/rusty-gui".into()
    )));
}

#[test]
fn a_locked_document_asks_until_the_password_is_right() {
    let mut h = mount(
        PdfView::new(Desk::new(LOCKED)),
        Theme::default_dark(),
        (640, 480),
        false,
    );
    assert_eq!(h.widget.page_count(), 0);
    assert!(h.widget.reading_position().is_none());
    assert!(h.widget.fit_scale().is_none());
    assert!(h.widget.visible_pages().is_empty());
    write(&mut h, "guess");
    key(&mut h, Key::Enter);
    let shown = format!("{:?}", h.layout());
    assert!(
        shown.contains("not the password") || shown.contains("wrong"),
        "{shown}"
    );
    assert!(!shown.contains("guess"));
    write(&mut h, "user");
    click(&mut h, "Open");
    assert!(h.widget.page_count() > 0);
    assert_eq!(events(&mut h), [PdfViewEvent::Opened]);
}

#[test]
fn a_file_that_is_no_document_says_so() {
    let mut h = mount(
        PdfView::new(Desk::new(b"nothing")),
        Theme::default_dark(),
        (640, 480),
        false,
    );
    assert!(matches!(&events(&mut h)[..], [PdfViewEvent::Failed(_)]));
    assert!(format!("{:?}", h.layout()).contains("cannot be shown"));
}

/// Its connection is away for the first password.
struct Away(Desk, bool);
impl PdfSource for Away {
    fn ask(&mut self, ask: PdfAsk) {
        if matches!(ask, PdfAsk::Unlock(_)) && !std::mem::replace(&mut self.1, true) {
            return self.0.news.push_back(PdfNews::Locked { wrong: false });
        }
        self.0.ask(ask);
    }
    fn news(&mut self) -> Option<PdfNews> {
        self.0.news()
    }
}

#[test]
fn a_password_that_was_not_tried_is_not_typed_again() {
    let mut h = mount(
        PdfView::new(Away(Desk::new(LOCKED), false)),
        Theme::default_dark(),
        (640, 480),
        false,
    );
    write(&mut h, "user");
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.page_count(), 0);
    key(&mut h, Key::Enter);
    assert!(h.widget.page_count() > 0);
    h.widget.open_search();
    h.layout();
    write(&mut h, "zz-nowhere");
    assert!(format!("{:?}", h.layout()).contains("Nothing found"));
}

/// The reader that apps use, with its own thread.
#[test]
fn the_reader_opens_reads_draws_and_searches() {
    let mut reader = PdfReader::from_bytes(SAMPLE.to_vec());
    let mut next = || loop {
        if let Some(news) = reader.news() {
            return news;
        }
        std::thread::yield_now();
    };
    let PdfNews::Opened(summary) = next() else {
        panic!("not open")
    };
    assert_eq!(summary.sizes.len(), 6);
    let part = PdfPart::whole(1, summary.sizes[1], 1.);
    reader.ask(PdfAsk::Draw(vec![part]));
    reader.ask(PdfAsk::Read(1));
    reader.ask(PdfAsk::Find("moray".into()));
    let (mut drawn, mut read, mut found) = (false, false, None);
    loop {
        match reader.news() {
            Some(PdfNews::Drawn(p, picture)) => drawn = p == part && picture.width() == part.width,
            Some(PdfNews::Read(1, text, links)) => {
                read = text.text().contains("Contents") && links.len() == 4
            }
            Some(PdfNews::Found { page, .. }) => found = Some(page),
            Some(PdfNews::Searched(_)) if drawn && read => break,
            Some(PdfNews::Searched(_)) => panic!("the search is the last"),
            _ => std::thread::yield_now(),
        }
    }
    assert_eq!(found, Some(4));
}

#[test]
fn a_held_finger_takes_a_word_drags_on_and_gets_the_menu_to_copy() {
    let board = Board::default();
    let view = PdfView::new(Desk::new(SAMPLE)).with_clipboard(board.clone());
    let mut f = finger::Finger::new(view, platform::portable::TouchFeel::Ios);
    f.wait(20);
    let mut found = None;
    'all: for y in (60..590).step_by(8) {
        for x in (30..360).step_by(16) {
            f.down(x as f32, y as f32);
            f.wait(40);
            if !f.app.host.widget.selected_text().is_empty() {
                found = Some((x as f32, y as f32));
                break 'all;
            }
            f.up();
        }
    }
    assert!(found.is_some(), "the first page has words");
    let (x, y) = found.expect("a word");
    let word = f.app.host.widget.selected_text();
    assert!(!word.contains(' '), "{word}");
    // The finger goes on over the words beside it.
    f.drag(150., 0., 10);
    let more = f.app.host.widget.selected_text();
    assert!(more.len() > word.len(), "{word}: {more}");
    f.up();
    assert_eq!(f.app.touch_info(0) as i32 & 1, 1, "the menu of the system");
    f.app.event(24, 0., 0., 0., 0., 0);
    assert_eq!(board.text(), more);
    // The handle at the end takes it back.
    let end = [1, 2, 3, 4].map(|n| f.app.touch_info(n));
    f.down(end[0] + end[2], end[1] + end[3]);
    f.wait(2);
    f.drag(x + 20. - end[0] - end[2], y - end[1] - end[3] * 0.5, 10);
    f.up();
    let less = f.app.host.widget.selected_text();
    assert!(
        less.len() < more.len() && !less.is_empty(),
        "{more}: {less}"
    );
}

#[test]
fn page_geometry_tracks_a_rotated_selection_through_zoom_and_resize() {
    let view = PdfView::new(Desk::new(SAMPLE));
    assert!(view.fit_scale().is_none());
    assert!(view.reading_position().is_none());
    let mut h = mount(view, Theme::default_dark(), (860, 700), false);
    h.widget.go_to(2, None);
    settle(&mut h);
    let text = PdfDocument::open(SAMPLE.to_vec()).unwrap().text(2).unwrap();
    let line = text.rects(text.find("the sea fills")[0].clone())[0];
    let pos = h.widget.page_rect(2, line).unwrap().center();
    h.dispatch(&Event::LongPress { pos });
    let selection = h.widget.selected_text();
    assert!(!selection.is_empty());
    for _ in 0..4 {
        key(&mut h, Key::Character('r'));
        key(&mut h, Key::Character('9'));
        h.width -= 50;
        settle(&mut h);
        let (page, point) = h.widget.reading_position().unwrap();
        assert!(h.widget.visible_pages().contains(&page));
        let view = place(&mut h, "Pages");
        let projected = h
            .widget
            .page_rect(page, Rect::new(point.x, point.y, 1., 1.))
            .unwrap();
        assert!((projected.y - view.y - view.height / 3.).abs() < 3.);
        let selected = &h.widget.selection_ranges()[0];
        assert_eq!(text.slice(selected.range.clone()), selection);
        let r = h
            .widget
            .page_rect(selected.page, selected.lines[0])
            .unwrap();
        assert!(view.contains(r.center()));
        assert!(h.widget.fit_scale().unwrap() > 0.);
        assert!(h.widget.page_rect(99, line).is_none());
    }
}

#[test]
fn grouped_notes_keep_their_author_and_follow_the_sheet() {
    let text = PdfDocument::open(SAMPLE.to_vec()).unwrap().text(2).unwrap();
    let lines = text.rects(text.find("the sea fills")[0].clone());
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (compact, width) in [(true, 320), (true, 390), (false, 860)] {
            let mut h = mount(
                PdfView::new(Desk::new(SAMPLE)),
                theme.clone(),
                (width, 700),
                compact,
            );
            h.widget.set_marks(vec![
                PdfMark::new(1, 2, lines.clone(), "Check tides").with_author("Ada Lovelace"),
                PdfMark::new(2, 2, lines.clone(), "Check date"),
                PdfMark::new(3, 5, lines.clone(), "Later"),
            ]);
            h.widget.go_to(2, None);
            settle(&mut h);
            assert!(h.widget.mark_anchor(3).is_none());
            let pin = place(&mut h, "2 notes");
            assert!(pin.height >= if compact { 44. } else { 24. });
            click_at(&mut h, pin.center());
            place(&mut h, "Check tides · Ada Lovelace");
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let next = place(&mut h, "Next note");
            let highlight = h.widget.page_rect(2, lines[0]).unwrap();
            assert!(next.bottom() <= highlight.y || next.y >= highlight.bottom());
            click(&mut h, "Next note");
            let id = h
                .accessibility_tree()
                .find_by_name("Check date")
                .unwrap()
                .id;
            h.perform_accessibility_action(id, &AccessAction::Press);
            assert_eq!(h.widget.take_mark_action(), Some((2, pin)));
            h.widget.turn();
            h.widget.set_zoom(PdfZoom::Page);
            settle(&mut h);
            let new_pin = h.widget.mark_anchor(1).unwrap();
            assert_ne!(new_pin, pin);
            click_at(&mut h, new_pin.center());
            key(&mut h, Key::Tab);
            key(&mut h, Key::Enter);
            key(&mut h, Key::Enter);
            assert_eq!(h.widget.take_mark_action(), Some((2, new_pin)));
            h.widget.set_marks(vec![]);
            h.layout();
            assert_eq!(h.widget.mark_anchor(1), None);
        }
    }
}

#[test]
fn a_touch_pin_over_a_long_document_opens_only_its_own_note() {
    let mut view = PdfView::new(Desk::new(SAMPLE));
    let marks = (0..100_000)
        .map(|i| {
            PdfMark::new(
                i,
                i as usize,
                vec![Rect::new(50., 80., 90., 24.)],
                "Note".repeat(10),
            )
        })
        .collect();
    view.set_marks(marks);
    let mut finger = finger::Finger::new(view, platform::portable::TouchFeel::Ios);
    finger.wait(12);
    let at = finger.app.host.widget.mark_anchor(0).unwrap();
    finger.tap(at.center().x, at.center().y);
    assert_eq!(finger.app.host.widget.take_mark_action(), Some((0, at)));
}

#[test]
fn custom_search_accepts_only_current_replies_and_wraps_in_page_order() {
    let (mut h, _) = desktop();
    let doc = PdfDocument::open(SAMPLE.to_vec()).unwrap();
    let text = doc.text(2).unwrap();
    let session = h.widget.search_session_mut();
    let old = session.start("the sea fills", SearchOptions::default());
    let now = session.start(
        "the sea fills",
        SearchOptions {
            case_sensitive: true,
            join_hyphens: false,
        },
    );
    assert!(!session.supply(old, 0, Some(&text)));
    assert!(session.supply(now, 4, Some(&text)));
    session.supply(now, 3, None);
    session.supply(now, 2, Some(&text));
    session.supply(now, 1, Some(&PdfText::default()));
    session.supply(now, 2, Some(&text));
    let p = session.progress();
    assert_eq!((p.completed, p.searchable, p.failed, p.total), (4, 2, 1, 2));
    key(&mut h, Key::function(3));
    assert_eq!(h.widget.search_session().current().unwrap().page, 2);
    assert_eq!(h.widget.search_session().progress().current, Some(1));
    assert!(
        h.widget
            .search_session()
            .visible_hits(&h.widget)
            .iter()
            .any(|hit| hit.active)
    );
    press(&mut h, Key::function(3), SHIFT);
    assert_eq!(h.widget.search_session().current().unwrap().page, 4);
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.search_session().current().unwrap().page, 2);
    let session = h.widget.search_session_mut();
    session.supply(now, 2, None);
    assert_eq!(session.progress().total, 1);
    assert!(session.current().is_none());
    session.cancel();
    assert!(!session.supply(now, 3, Some(&text)));
    let blank = session.start("　", SearchOptions::default());
    assert!(!session.supply(blank, 3, Some(&text)));
    assert_eq!(session.progress().completed, 0);
    assert!(h.audit().is_empty());
}

/// First delivery of page zero fails while the remaining sheets are available.
struct Interrupted {
    desk: Desk,
    fail: bool,
    issues: VecDeque<PageIssue>,
}
impl Interrupted {
    fn new() -> Self {
        Self {
            desk: Desk::new(SAMPLE),
            fail: true,
            issues: VecDeque::new(),
        }
    }
}
impl PdfSource for Interrupted {
    fn news(&mut self) -> Option<PdfNews> {
        self.desk.news()
    }
    fn take_page_issue(&mut self) -> Option<PageIssue> {
        self.issues.pop_front()
    }
    fn ask(&mut self, mut ask: PdfAsk) {
        if let PdfAsk::Find(what) = &ask {
            if what == "the sea fills" {
                self.issues.push_back(PageIssue::new(
                    2,
                    PageOperation::Search(what.clone()),
                    "Search interrupted",
                ));
                self.desk.news.push_back(PdfNews::Searched(what.clone()));
                return;
            }
        }
        if self.fail {
            match &mut ask {
                PdfAsk::Read(0) => {
                    self.issues.push_back(PageIssue::new(
                        0,
                        PageOperation::Read,
                        "Text unavailable",
                    ));
                    self.fail = false;
                    return;
                }
                PdfAsk::Draw(parts) => parts.retain(|part| {
                    if part.page != 0 {
                        return true;
                    }
                    self.issues.push_back(PageIssue::new(
                        0,
                        PageOperation::Draw(*part),
                        "Image unavailable",
                    ));
                    false
                }),
                _ => {}
            }
        }
        self.desk.ask(ask);
    }
}

#[test]
fn page_errors_are_optional_and_separate_from_document_failures() {
    let mut source = Interrupted::new();
    assert!(source.desk.take_page_issue().is_none());
    assert!(matches!(source.news(), Some(PdfNews::Opened(_))));
    source.ask(PdfAsk::Read(0));
    source.ask(PdfAsk::Read(1));
    let issue = source.take_page_issue().unwrap();
    assert_eq!((issue.page, issue.operation), (0, PageOperation::Read));
    assert!(matches!(source.news(), Some(PdfNews::Read(1, _, _))));
    source.ask(PdfAsk::Read(0));
    assert!(matches!(source.news(), Some(PdfNews::Read(0, _, _))));
    assert!(source.take_page_issue().is_none());
}

#[test]
fn a_failed_page_stops_polling_and_retry_restores_just_that_page() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [(320, true), (390, true), (860, false)] {
            let mut h = mount(
                PdfView::new(Interrupted::new()),
                theme.clone(),
                (width, 700),
                compact,
            );
            assert!(h.widget.take_issue_change());
            assert!(!h.widget.take_issue_change());
            assert!(!h.widget.wants_tick());
            assert_eq!(h.widget.page_issues().count(), 2);
            assert!(!h.widget.retry_page(1));
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            if compact {
                click(&mut h, "Retry page 1");
            } else {
                let id = h
                    .accessibility_tree()
                    .find_by_name("Retry page 1")
                    .unwrap()
                    .id;
                h.perform_accessibility_action(id, &AccessAction::Press);
                settle(&mut h);
            }
            assert!(h.widget.take_issue_change());
            assert_eq!(h.widget.page_issues().count(), 0);
            assert!(!h.widget.wants_tick());
            assert!(
                h.accessibility_tree()
                    .find_by_name("Retry page 1")
                    .is_none()
            );
            command(&mut h, 'a');
            assert!(h.widget.selected_text().contains("Lagoon"));
        }
    }
}

#[test]
fn a_turn_replaces_the_failed_image_and_search_retries_read_just_one_sheet() {
    let mut h = mount(
        PdfView::new(Interrupted::new()),
        Theme::default_dark(),
        (860, 700),
        false,
    );
    h.widget.turn();
    settle(&mut h);
    assert_eq!(
        h.widget
            .page_issues()
            .map(|i| &i.operation)
            .collect::<Vec<_>>(),
        [&PageOperation::Read]
    );
    key(&mut h, Key::Tab);
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.page_issues().count(), 0);
    h.widget.find("the sea fills");
    settle(&mut h);
    assert!(h.widget.retry_page(2));
    settle(&mut h);
    place(&mut h, "1 of 1");
    assert_eq!(h.widget.page_issues().count(), 0);
    h.widget.find("");
    h.widget.find("the sea fills");
    h.widget.find("high tide");
    settle(&mut h);
    assert_eq!(h.widget.page_issues().count(), 0);
    place(&mut h, "1 of 2");
}

#[test]
fn an_assistive_press_on_a_deleted_note_cannot_open_its_replacement() {
    let (mut h, _) = desktop();
    let note = |key, title| PdfMark::new(key, 0, vec![Rect::new(50., 80., 90., 24.)], title);
    h.widget.set_marks(vec![note(1, "First note")]);
    let old = h
        .accessibility_tree()
        .find_by_name("First note")
        .unwrap()
        .id;
    h.widget.set_marks(vec![note(2, "Second note")]);
    let new = h
        .accessibility_tree()
        .find_by_name("Second note")
        .unwrap()
        .id;
    h.perform_accessibility_action(old, &AccessAction::Press);
    assert!(h.widget.take_mark_action().is_none());
    h.perform_accessibility_action(new, &AccessAction::Press);
    assert_eq!(h.widget.take_mark_action().unwrap().0, 2);
}

#[test]
fn a_new_viewer_is_loading_before_it_is_laid_out() {
    assert!(PdfView::new(PdfReader::from_bytes(SAMPLE.to_vec())).wants_tick());
}
