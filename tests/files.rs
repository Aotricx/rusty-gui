//! Choosing, dropping, reading and saving files, on this computer and through a portable host.
use rusty_gui::files::{
    FileError, PartError, PickedFile, Reply, SaveFile, Transfer, TransferOptions,
};
use rusty_gui::platform::portable::{PortableHost, set_requests};
use rusty_gui::{widgets::DropZone, *};
use std::cell::RefCell;
use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

struct Unpark(std::thread::Thread);
impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}
/// Runs a future to its end on this thread.
fn wait<T>(work: impl Future<Output = T>) -> T {
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut work = pin!(work);
    loop {
        if let Poll::Ready(value) = work.as_mut().poll(&mut Context::from_waker(&waker)) {
            return value;
        }
        std::thread::park_timeout(Duration::from_secs(20));
    }
}
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("rg-files-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn left_in(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
/// A destination the person chose in the dialog.
fn chosen(path: std::path::PathBuf) -> SaveFile {
    let dialog = FileDialog::new().with_default_name("copy.bin");
    let answer = platform::dialogs::with_dialog_runner(
        move |kind, _| {
            assert_eq!(kind, DialogKind::SaveFile);
            Ok(Some(vec![path.clone()]))
        },
        || dialog.choose_destination(None),
    );
    wait(answer).unwrap().unwrap()
}

#[test]
fn chosen_files_are_read_in_parts() {
    let dir = folder("choose");
    std::fs::write(dir.join("notes.txt"), b"0123456789").unwrap();
    std::fs::write(dir.join("empty.txt"), b"").unwrap();
    let paths = vec![dir.join("notes.txt"), dir.join("empty.txt")];
    let files = platform::dialogs::with_dialog_runner(
        move |_, _| Ok(Some(paths.clone())),
        || FileDialog::new().choose_files(),
    );
    let files = wait(files).unwrap();
    assert_eq!(files[0].name(), "notes.txt");
    assert_eq!(files[0].size(), 10);
    assert_eq!(wait(files[0].read(3, 4)).unwrap(), b"3456");
    assert_eq!(wait(files[0].read(8, 100)).unwrap(), b"89", "to the end");
    assert_eq!(wait(files[0].read(50, 5)).unwrap(), b"", "behind the end");
    assert_eq!(wait(files[1].read_all()).unwrap(), b"");
    std::fs::write(dir.join("notes.txt"), b"01").unwrap();
    assert!(wait(files[0].read_all()).is_err(), "it became shorter");

    let none =
        platform::dialogs::with_dialog_runner(|_, _| Ok(None), || FileDialog::new().choose_files());
    assert_eq!(wait(none).unwrap(), [], "the person cancelled");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_saved_file_appears_when_it_is_complete() {
    let dir = folder("save");
    let to = chosen(dir.join("copy.bin"));
    wait(to.write(4, b"5678".to_vec())).unwrap();
    wait(to.write(0, b"1234".to_vec())).unwrap();
    assert!(!dir.join("copy.bin").exists());
    assert_eq!(wait(to.finish()).unwrap(), Some(dir.join("copy.bin")));
    assert_eq!(std::fs::read(dir.join("copy.bin")).unwrap(), b"12345678");

    let given_up = chosen(dir.join("other.bin"));
    wait(given_up.write(0, b"12".to_vec())).unwrap();
    drop(given_up);
    assert_eq!(left_in(&dir), ["copy.bin"], "nothing else stays");

    let kept = chosen(dir.join("film.mp4"));
    wait(kept.write(0, b"film".to_vec())).unwrap();
    let film = wait(kept.keep("video/mp4")).unwrap();
    assert_eq!((film.size(), film.media_type()), (4, "video/mp4"));
    assert_eq!(wait(film.read_all()).unwrap(), b"film");
    drop(film);
    assert_eq!(left_in(&dir), ["copy.bin"], "it goes with its last use");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_download_shows_progress_and_waits_for_a_lost_connection() {
    let dir = folder("receive");
    let whole: Vec<u8> = (0..2500u32).map(|n| n as u8).collect();
    let to = chosen(dir.join("down.bin"));
    let transfer = Transfer::new();
    let lost = AtomicUsize::new(1);
    let seen = Mutex::new(vec![]);
    let options = TransferOptions::default().with_part(1000).with_at_once(2);
    let work = transfer.receive(&to, 2500, options, |at, len| {
        let at = at as usize;
        let fails = at == 1000 && lost.swap(0, Ordering::SeqCst) == 1;
        seen.lock().unwrap().push(transfer.progress());
        let part = whole[at..at + len].to_vec();
        async move {
            if fails {
                Err(PartError::Lost("offline".into()))
            } else {
                Ok(part)
            }
        }
    });
    wait(work).unwrap();
    let last = transfer.progress();
    assert_eq!((last.done, last.total, last.waiting), (2500, 2500, false));
    assert_eq!(last.fraction(), 1.);
    assert!(seen.lock().unwrap().iter().any(|p| p.waiting));
    wait(to.finish()).unwrap();
    assert_eq!(std::fs::read(dir.join("down.bin")).unwrap(), whole);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_question_before_a_transfer_waits_for_a_lost_connection_too() {
    let transfer = Transfer::new();
    let tries = AtomicUsize::new(0);
    let patience = TransferOptions::default().patience;
    let size = wait(transfer.ask(patience, || async {
        match tries.fetch_add(1, Ordering::SeqCst) {
            0 => Err(PartError::Lost("offline".into())),
            _ if transfer.progress().waiting => Ok(2500),
            _ => Err(PartError::Failed("not shown as waiting".into())),
        }
    }));
    assert_eq!((size, transfer.progress().waiting), (Ok(2500), false));

    transfer.cancel();
    let stopped = wait(transfer.ask(patience, std::future::pending::<Result<(), PartError>>));
    assert_eq!(stopped, Err(FileError::Stopped));
}

#[test]
fn an_upload_goes_on_from_what_the_other_side_has() {
    let whole: Vec<u8> = (0..3300u32).map(|n| n as u8).collect();
    let file = PickedFile::from_bytes("up.bin", whole.clone());
    let there = Mutex::new(Vec::new());
    let lost = AtomicUsize::new(0);
    let transfer = Transfer::new();
    let options = TransferOptions::default().with_part(500).with_at_once(3);
    wait(transfer.send(&file, options, |at, part| {
        let (there, lost) = (&there, &lost);
        async move {
            // The third part never arrives the first time.
            if at == 1000 && lost.fetch_add(1, Ordering::SeqCst) == 0 {
                return Err(PartError::Lost("offline".into()));
            }
            let mut there = there.lock().unwrap();
            if there.len() == at as usize {
                there.extend(part);
            }
            Ok(there.len() as u64)
        }
    }))
    .unwrap();
    assert_eq!(*there.lock().unwrap(), whole);
    assert_eq!(transfer.progress().done, 3300);

    let refused = Transfer::new();
    let why = wait(refused.send(&file, options, |_, _| async {
        Err(PartError::Failed("The disk is full".into()))
    }));
    assert_eq!(why, Err(FileError::Failed("The disk is full".into())));
}

#[test]
fn cancel_ends_a_transfer_that_hangs() {
    let dir = folder("cancel");
    let to = chosen(dir.join("never.bin"));
    let transfer = Transfer::new();
    let other = transfer.clone();
    let stopper = std::thread::spawn(move || {
        while other.progress().total == 0 {
            std::thread::yield_now();
        }
        other.cancel();
    });
    let result = wait(
        transfer.receive(&to, 10, TransferOptions::default(), |_, _| {
            std::future::pending()
        }),
    );
    stopper.join().unwrap();
    assert_eq!(result, Err(FileError::Stopped));
    drop(to);
    assert_eq!(left_in(&dir), [""; 0]);
    let _ = std::fs::remove_dir_all(dir);
}

type Asked = (u32, i32, u32, f64, f64, Vec<u8>);
thread_local! {
    static ASKED: RefCell<Vec<Asked>> = const { RefCell::new(vec![]) };
}
/// Stands for the page around a surface.
struct Page;
impl Page {
    fn new() -> Self {
        set_requests(Some(|number, what, id, a, b, data| {
            ASKED.with_borrow_mut(|all| all.push((number, what, id, a, b, data.to_vec())));
        }));
        Self
    }
    fn asked(&self) -> Asked {
        ASKED.with_borrow_mut(|all| all.remove(0))
    }
}
impl Drop for Page {
    fn drop(&mut self) {
        set_requests(None);
        ASKED.take();
    }
}
fn answer<W: Widget>(app: &mut PortableHost<W>, number: u32, ok: bool, data: &[u8]) {
    app.buffer(data.len()).copy_from_slice(data);
    app.event(30, f32::from(u8::from(ok)), 0., number as f32, 0., 0);
}
fn now<T>(reply: &mut Reply<T>) -> Result<T, FileError> {
    reply.take().expect("no answer yet")
}

#[test]
fn a_page_chooses_reads_and_saves_through_its_host() {
    let page = Page::new();
    let mut app = PortableHost::new(Text::new("Files"), Theme::default_dark());
    app.resize(320., 200., 1., false);

    let dialog = FileDialog::new().with_filter(FileFilter::new("Pictures", ["png", "jpg"]));
    let mut files = dialog.choose_files();
    let (number, what, _, many, _, kinds) = page.asked();
    assert_eq!((what, many, &kinds[..]), (1, 1., &b".png,.jpg"[..]));
    assert!(!files.is_ready());
    let rows = br#"[{"file":7,"name":"reef.png","size":2097153,"type":"image/png"}]"#;
    answer(&mut app, number, true, rows);
    let file = now(&mut files).unwrap().remove(0);
    assert_eq!((file.name(), file.media_type()), ("reef.png", "image/png"));

    // More than a megabyte comes in parts, and any byte may be in them.
    let mut bytes = file.read_all();
    let (first, what, id, at, len, _) = page.asked();
    assert_eq!((what, id, at, len), (2, 7, 0., 1048576.));
    answer(&mut app, first, true, &vec![0xff; 1 << 20]);
    let (second, _, _, at, ..) = page.asked();
    assert_eq!(at, 1048576.);
    answer(&mut app, second, true, &vec![0xfe; 1 << 20]);
    let (third, _, _, _, len, _) = page.asked();
    assert_eq!(len, 1.);
    answer(&mut app, third, true, &[0]);
    let bytes = now(&mut bytes).unwrap();
    assert_eq!((bytes.len(), bytes[1 << 20]), (2097153, 0xfe));

    let mut to = SaveFile::in_downloads("../a/b.txt", Some(3));
    let (number, what, _, size, choose, name) = page.asked();
    assert_eq!((what, size, choose), (4, 3., 0.));
    assert_eq!(name, b"b.txt", "a name is never a path");
    answer(&mut app, number, true, b"9");
    let to = now(&mut to).unwrap();
    let mut wrote = to.write(0, b"abc".to_vec());
    let (number, what, id, at, _, data) = page.asked();
    assert_eq!((what, id, at, &data[..]), (5, 9, 0., &b"abc"[..]));
    answer(&mut app, number, false, b"There is no room left");
    assert_eq!(
        now(&mut wrote),
        Err(FileError::Failed("There is no room left".into()))
    );
    drop(to);
    assert_eq!(page.asked().1, 7, "thrown away");
    drop(file);
    assert_eq!(page.asked().1, 3, "forgotten");

    // Kept for the program, as a film that is in memory before it can play.
    let mut to = SaveFile::in_downloads("reef.webm", Some(4));
    answer(&mut app, page.asked().0, true, b"10");
    let mut kept = now(&mut to).unwrap().keep("video/webm");
    let (number, what, id, _, keeps, kind) = page.asked();
    assert_eq!(
        (what, id, keeps, &kind[..]),
        (6, 10, 1., &b"video/webm"[..])
    );
    let row = br#"[{"file":11,"name":"reef.webm","size":4,"type":"video/webm"}]"#;
    answer(&mut app, number, true, row);
    let kept = now(&mut kept).unwrap();
    assert_eq!(
        (kept.name(), kept.size(), kept.media_type()),
        ("reef.webm", 4, "video/webm")
    );
}

#[test]
fn files_dropped_on_a_page_reach_the_drop_zone() {
    let _page = Page::new();
    let zone = DropZone::new("Drop files here");
    let mut app = PortableHost::new(zone, Theme::default_dark());
    app.resize(320., 200., 1., false);
    let mut drag = |phase: f32, data: &str, x: f32| {
        app.buffer(data.len()).copy_from_slice(data.as_bytes());
        let flags = app.event(31, x, 20., phase, 0., 0);
        (
            flags & 1 != 0,
            app.host.widget.is_drag_over(),
            app.host.widget.take_dropped(),
        )
    };
    assert_eq!(drag(0., "", 20.), (true, true, None));
    assert_eq!(drag(1., "", -5.), (false, false, None), "beside it");
    assert_eq!(drag(1., "", 20.), (true, true, None));
    let data = r#"{"files":[{"file":4,"name":"a.csv","size":12,"type":""}],"text":"a.csv"}"#;
    let (handled, over, dropped) = drag(3., data, 20.);
    assert!(handled && !over);
    let files = dropped.unwrap().into_files();
    assert_eq!((files[0].name(), files[0].size()), ("a.csv", 12));
    let (_, _, text) = drag(3., r#"{"files":[],"text":"hello"}"#, 20.);
    assert_eq!(text, Some(DropPayload::Text("hello".into())));
}
