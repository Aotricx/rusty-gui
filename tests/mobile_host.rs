//! What the app around a surface on a phone does for it: playing films, and waking an idle screen when
//! work on another thread is done.
#![allow(clippy::expect_used)]
use rusty_gui::{
    files::PickedFile,
    media::{Player, PlayerStage},
    platform::portable::{PortableHost, connect},
    runtime::*,
    *,
};
use std::{
    cell::RefCell,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// The registration is for the whole program, so these tests take turns.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

type Asked = (u32, i32, u32, f64, Vec<u8>);
#[derive(Default)]
struct Phone {
    asked: Vec<Asked>,
    told: Vec<(i32, f64)>,
    flags: f64,
    at: f64,
}
thread_local! {
    static PHONE: RefCell<Phone> = RefCell::default();
}
unsafe extern "C" fn request(
    n: u32,
    what: i32,
    id: u32,
    a: f64,
    _: f64,
    data: *const u8,
    len: u32,
) {
    // SAFETY: the surface lends `len` bytes for this call.
    let data = unsafe { std::slice::from_raw_parts(data, len as usize) }.to_vec();
    PHONE.with_borrow_mut(|p| p.asked.push((n, what, id, a, data)));
}
unsafe extern "C" fn media(_: u32, what: i32, value: f64) -> f64 {
    PHONE.with_borrow_mut(|p| match what {
        10 => p.flags,
        11 => p.at,
        12 => 12.,
        13 => 320.,
        14 => 180.,
        15 => 0.,
        _ => {
            p.told.push((what, value));
            0.
        }
    })
}
fn told() -> Vec<(i32, f64)> {
    PHONE.with_borrow_mut(|p| std::mem::take(&mut p.told))
}
fn kinds(data: &[u8]) -> Vec<(u32, u32)> {
    let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().expect("four bytes"));
    let mut all = vec![];
    let mut at = 4;
    while at < data.len() {
        all.push((word(at), word(at + 88)));
        at += word(at + 4) as usize;
    }
    all
}

#[test]
fn a_film_plays_in_the_player_of_the_phone_and_its_pictures_stay_there() {
    let _turn = alone();
    connect(Some(request), Some(media), None);
    let player = MediaPlayer::new("Reef", Player::open_address("https://example.com/reef.mp4"));
    let mut app = PortableHost::new(player, Theme::default_dark());
    app.resize(390., 400., 3., true);
    let asked = PHONE.with_borrow_mut(|p| std::mem::take(&mut p.asked));
    let (number, _, id, file, data) = asked.iter().find(|a| a.1 == 9).cloned().expect("opened");
    assert_eq!(
        (file, data.as_slice()),
        (0., &b"https://example.com/reef.mp4"[..])
    );
    assert!(
        asked
            .iter()
            .any(|a| a.1 == 10 && a.2 == id && a.4 == b"Reef"),
        "the lock screen"
    );

    app.event(30, 1., 0., number as f32, 0., 0);
    PHONE.with_borrow_mut(|p| p.flags = 1.);
    app.event(0, 0., 0., 16., 0., 0);
    app.frame();
    assert_eq!(app.host.widget.status().stage, PlayerStage::Paused);
    let film: Vec<_> = kinds(app.data()).into_iter().filter(|k| k.0 == 8).collect();
    assert_eq!(film, [(8, id)], "the host shows it, and no pixel crosses");

    // A tap on the film starts it.
    told();
    for kind in [2, 3] {
        app.event(kind, 190., 80., 0., 0., 0);
    }
    assert_eq!(told(), [(1, 0.)]);
    PHONE.with_borrow_mut(|p| p.flags = 3.);
    app.event(0, 0., 0., 16., 0., 0);
    app.frame();
    // It moves by itself: nothing is painted for a picture that is a little later.
    PHONE.with_borrow_mut(|p| p.at = 0.001);
    assert_eq!(app.event(0, 0., 0., 16., 0., 0) & 2, 0);
    // The phone paused it for a call.
    PHONE.with_borrow_mut(|p| p.flags = 1.);
    app.event(28, 0., 0., 0., 0., 0);
    assert_eq!(app.host.widget.status().stage, PlayerStage::Paused);
    drop(app);
    assert!(told().contains(&(6, 0.)), "the decoder is given back");
    connect(None, None, None);
}

#[test]
fn a_chosen_file_with_a_path_is_read_where_it_is() {
    let _turn = alone();
    connect(Some(request), Some(media), None);
    let path = std::env::temp_dir().join(format!("rusty-gui-chosen-{}", std::process::id()));
    std::fs::write(&path, b"turtle").expect("a file");
    let mut chosen = FileDialog::new().choose_file();
    let mut app = PortableHost::new(Text::new(""), Theme::default_dark());
    app.resize(100., 100., 1., true);
    let (number, ..) = PHONE.with_borrow_mut(|p| p.asked.pop()).expect("asked");
    let row = format!(
        r#"[{{"file":7,"name":"a.txt","size":6,"type":"text/plain","path":{:?}}}]"#,
        path.to_string_lossy()
    );
    app.buffer(row.len()).copy_from_slice(row.as_bytes());
    app.event(30, 1., 0., number as f32, 0., 0);
    let file: PickedFile = chosen
        .take()
        .expect("answered")
        .expect("no error")
        .expect("one");
    let mut bytes = file.read_all();
    while !bytes.is_ready() {
        std::thread::yield_now();
    }
    assert_eq!(bytes.take(), Some(Ok(b"turtle".to_vec())));
    drop((file, bytes));
    let last = PHONE.with_borrow_mut(|p| p.asked.pop()).map(|a| (a.1, a.2));
    assert_eq!(last, Some((3, 7)), "the host may forget it");
    let _ = std::fs::remove_file(path);
    connect(None, None, None);
}

static WOKEN: (Mutex<u32>, Condvar) = (Mutex::new(0), Condvar::new());
unsafe extern "C" fn wake() {
    *WOKEN.0.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    WOKEN.1.notify_all();
}
fn wait_for_wake() {
    let count = WOKEN.0.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut count, late) = WOKEN
        .1
        .wait_timeout_while(count, Duration::from_secs(20), |n| *n == 0)
        .unwrap_or_else(PoisonError::into_inner);
    assert!(!late.timed_out(), "nothing woke the screen");
    *count = 0;
}

struct News(String);
impl ReactiveApp for News {
    type Message = String;
    fn new() -> (Self, Task<String>) {
        (Self("Waiting".into()), Task::none())
    }
    fn update(&mut self, news: String) -> Task<String> {
        self.0 = news;
        Task::none()
    }
}
struct Line(String);
impl tree::DeclarativeWidget<String> for Line {
    fn tag(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
    fn size(&self) -> Size {
        Size::new(100., 20.)
    }
    fn layout(
        &self,
        tree: &mut tree::Tree,
        _: Constraints,
        _: &UiContext<'_>,
    ) -> Result<LayoutNode, error::LayoutError> {
        let area = Rect::from_origin_size(Point::ZERO, self.size());
        let node = LayoutNode::new(tree.id(), "News", WidgetRole::Text, area);
        Ok(node.with_semantics(Semantics::new(AccessRole::StaticText).named(&self.0)))
    }
    fn event(
        &self,
        _: &mut tree::Tree,
        _: &LayoutNode,
        _: &Event,
        _: &UiContext<'_>,
        _: &mut dyn tree::MessageSink<String>,
    ) -> tree::EventStatus {
        tree::EventStatus::Ignored
    }
    fn draw(&self, _: &tree::Tree, _: &LayoutNode, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
}
impl Application for News {
    fn view(&self, _: core::WindowId) -> tree::Element<'_, String> {
        tree::Element::new(Line(self.0.clone()))
    }
}

#[test]
fn an_answer_from_another_thread_shows_while_nobody_touches_the_phone() {
    let _turn = alone();
    connect(None, None, Some(wake));
    let app = ApplicationHost::<News>::new(core::WindowId(1));
    let mut app = PortableHost::reactive(app, Theme::default_dark());
    app.resize(200., 100., 1., true);
    app.frame();
    let sender = app.host.widget.sender();
    std::thread::spawn(move || sender.send("The build is done".into()));
    wait_for_wake();
    assert_ne!(app.event(28, 0., 0., 0., 0., 0) & 2, 0);
    app.frame();
    assert!(String::from_utf8_lossy(app.access()).contains("The build is done"));
    connect(None, None, None);
}

#[test]
fn a_posted_event_reaches_a_plain_widget() {
    let _turn = alone();
    connect(None, None, Some(wake));
    let mut app = PortableHost::new(Text::new("x"), Theme::default_dark());
    app.resize(100., 100., 1., true);
    app.frame();
    let handle: Arc<WindowHandle> = Arc::new(app.host.handle());
    std::thread::spawn(move || handle.request_redraw());
    wait_for_wake();
    assert_ne!(app.event(28, 0., 0., 0., 0., 0) & 2, 0);
    connect(None, None, None);
}

#[test]
fn a_reader_of_the_screen_hears_each_thing_once() {
    let _turn = alone();
    connect(None, None, None);
    let mut app = PortableHost::new(Button::new("Send"), Theme::default_dark());
    app.resize(200., 80., 1., true);
    app.frame();
    let nodes = std::str::from_utf8(app.access()).expect("text").to_owned();
    let heard = nodes.split("},{").filter(|n| !n.contains("\"hush\":true"));
    assert_eq!(
        heard.filter(|n| n.contains("\"label\":\"Send\"")).count(),
        1
    );
}
