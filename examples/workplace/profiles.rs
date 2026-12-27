//! Park the other window tree with its data. Drafts, undo, navigation and
//! in-flight work belong to the profile that started them.
use super::*;
use rusty_gui::platform::Waker;

struct Inactive {
    data: Box<Data>,
    place: &'static str,
    frame: Box<Frame>,
    root: Box<Root>,
}

pub(super) fn build(screen: &str, wake: Option<Waker>) -> App {
    let store = Rc::new(RefCell::new(sample::sample()));
    let place = Rc::new(RefCell::new("home"));
    let busy = Rc::new(Cell::new(false));
    let (mut frame, root, desktop) = assemble(
        screen,
        wake.clone(),
        store.clone(),
        place.clone(),
        busy.clone(),
    );
    let mut inactive: Option<Inactive> = None;
    let root = root.on_event(move |root, event| {
        frame.react(root, event);
        if !std::mem::take(&mut frame.me.switch_profile) {
            return;
        }
        // Only the active tree receives events. Keep the app's handles pointing
        // at the active profile even as its widgets and data change together.
        let first = inactive.is_none();
        let other = inactive.get_or_insert_with(|| {
            let store = frame.desk.store.clone();
            let data = store.replace(sample::private());
            let place = frame.place.replace("mail");
            let (next, mut window, _) = assemble(
                "mail",
                wake.clone(),
                store.clone(),
                frame.place.clone(),
                frame.busy.clone(),
            );
            if let Some(theme) = root.theme() {
                window.set_theme(theme.clone());
            }
            Inactive {
                data: Box::new(data),
                place,
                frame: Box::new(next),
                root: Box::new(window),
            }
        });
        if !first {
            std::mem::swap(&mut *frame.desk.store.borrow_mut(), &mut *other.data);
            std::mem::swap(&mut *frame.place.borrow_mut(), &mut other.place);
        }
        std::mem::swap(&mut frame, &mut *other.frame);
        std::mem::swap(root, &mut *other.root);
        // The checker belongs to the thread, the dictionary to the profile.
        let data = frame.desk.store.borrow();
        if data.settings.spelling != other.data.settings.spelling {
            rusty_gui::spelling::set_enabled(data.settings.spelling);
        }
        if wake.is_none() {
            rusty_gui::spelling::use_checker(data.spelling.checker(&frame.desk.store));
        }
        drop(data);
        frame.react(root, &Event::Wake);
        root.repaint();
    });
    App {
        root,
        store,
        place,
        busy,
        desktop,
    }
}
