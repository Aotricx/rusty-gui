//! Reactive scheduling probe. Run with tests/web_runtime.mjs on wasm32.
use rusty_gui::{
    Pace, WindowId,
    runtime::{Application, ApplicationHost, ReactiveApp, Subscription, SubscriptionId, Task},
    tree::Element,
    widgets::transition::Transition,
};
use std::time::Duration;

struct Counter(u32);
impl ReactiveApp for Counter {
    type Message = u32;
    fn new() -> (Self, Task<u32>) {
        let mut first = true;
        let work = std::future::poll_fn(move |cx| {
            if std::mem::take(&mut first) {
                cx.waker().wake_by_ref();
                std::task::Poll::Pending
            } else {
                std::task::Poll::Ready(1)
            }
        });
        (
            Self(0),
            Task::batch([
                Task::perform(work, |n| n),
                Task::after(Duration::from_millis(25), 10),
                Task::blocking(|| 2),
            ]),
        )
    }
    fn update(&mut self, message: u32) -> Task<u32> {
        self.0 += message;
        Task::none()
    }
    fn subscription(&self) -> Subscription<u32> {
        if self.0 < 200 {
            Subscription::every(SubscriptionId(4), Duration::from_millis(50), |_| 100)
        } else {
            Subscription::none()
        }
    }
}
impl Application for Counter {
    fn view(&self, _window: WindowId) -> Element<'_, u32> {
        Transition::element(0.5, Pace::Slow)
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::*;
    use rusty_gui::platform::portable::PortableHost;
    use std::{
        cell::RefCell,
        task::{Poll, Waker},
    };
    thread_local! {
        static SURFACE: RefCell<PortableHost<ApplicationHost<Counter>>> = RefCell::new({
            let host=ApplicationHost::new(WindowId(2));
            let theme=host.theme();
            PortableHost::new(host,theme)
        });
        static PENDING:RefCell<Option<Waker>> = const { RefCell::new(None) };
        static APP:RefCell<ApplicationHost<Counter>> = RefCell::new(ApplicationHost::new(WindowId(1)));
    }

    /// Both used to reach `SystemTime::now`, which traps on wasm32.
    #[unsafe(no_mangle)]
    pub extern "C" fn wall_clock_reads() -> u64 {
        drop(rusty_gui::diagram::DiagramState::default());
        rusty_gui::civil::unix_now() as u64
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn pointer_timestamp() -> u64 {
        rusty_gui::PointerInfo::now().time_ms
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn portable_count(start: bool) -> u32 {
        SURFACE.with_borrow_mut(|surface| {
            let flags = if start {
                surface.resize(320., 200., 2., true)
            } else {
                surface.event(28, 0., 0., 0., 0., 0)
            };
            assert_ne!(flags & 2, 0, "a runtime update must invalidate the surface");
            assert_ne!(surface.frame() & 2, 0);
            assert_eq!(surface.frame() & 2, 0, "no redundant paint");
            surface.host.widget.app().0
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn schedule_external() {
        APP.with_borrow_mut(|host| {
            let mut started = false;
            host.submit_task(Task::perform(
                std::future::poll_fn(move |cx| {
                    if std::mem::replace(&mut started, true) {
                        Poll::Ready(7)
                    } else {
                        PENDING.replace(Some(cx.waker().clone()));
                        Poll::Pending
                    }
                }),
                |n| n,
            ));
        });
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn wake_external() {
        if let Some(waker) = PENDING.take() {
            waker.wake_by_ref();
            waker.wake();
        }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn mailbox() {
        APP.with_borrow(|host| {
            host.sender().send(1);
            host.sender().send(1);
        });
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn reset() {
        APP.replace(ApplicationHost::new(WindowId(1)));
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn render_count() -> u32 {
        APP.with_borrow_mut(|host| {
            assert!(
                host.render(240, 44, 1., true)
                    .is_ok_and(|frame| frame.width == 240)
            );
            host.app().0
        })
    }
}

fn main() {
    let mut host = ApplicationHost::<Counter>::new(WindowId(1));
    assert!(host.render(240, 44, 1., true).is_ok());
}
