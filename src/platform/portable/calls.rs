//! Requests to the page or app around a portable surface, whose answers come later: choosing and
//! reading files, saving, waiting. The numbers are part of `mobile/ABI.md`.
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

/// What a request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Choose files. `a` 1: several. Data: the accepted extensions, `.png,.jpg`.
    Choose = 1,
    /// Bytes `a..a + b` of file `id`.
    Read = 2,
    /// Nobody needs file `id` any more. Has no answer.
    Forget = 3,
    /// A destination for `a` bytes, negative when that is unknown. `b` 1: the person says where.
    /// Data: the name.
    Save = 4,
    /// Data goes to byte `a` of destination `id`.
    Write = 5,
    /// Destination `id` has all its bytes. `b` 0: hand them to the person, 1: keep them as a
    /// file. Data: the media type.
    Finish = 6,
    /// Throw destination `id` away. Has no answer.
    Discard = 7,
    /// Answer after `a` milliseconds.
    Pause = 8,
    /// Open sound or video `id` from file `a`, or from the address or path in the data when `a` is 0.
    Media = 9,
    /// Player `id` is called what the data says, for the lock screen. Has no answer.
    Title = 10,
    /// The device taps back: `id` is a [`Haptic`](crate::Haptic). Has no answer.
    Haptic = 11,
    /// Open the address in the data, in the app of the system for it.
    Open = 12,
    /// A film takes the whole screen: `id` is 1 for one that is wider than high, 2 for another and 0
    /// when it is over. Has no answer.
    Screen = 13,
}

/// Hands one request to the host: its number, what it asks for, the id of what it is about, two
/// numbers and data, which is only there during the call. The host answers later with event 30.
pub type Request = fn(number: u32, what: i32, id: u32, a: f64, b: f64, data: &[u8]);

/// Drives a player of the host: its number, what to do or to ask, and a number with it. Answers at once
/// and never calls back.
pub type Media = fn(id: u32, what: i32, value: f64) -> f64;

type Take = Box<dyn FnOnce(Result<Vec<u8>, String>)>;

thread_local! {
    static HOST: Cell<Option<Request>> = const { Cell::new(None) };
    static MEDIA: Cell<Option<Media>> = const { Cell::new(None) };
    static OPEN: RefCell<HashMap<u32, Take>> = RefCell::new(HashMap::new());
    static LAST: Cell<u32> = const { Cell::new(0) };
}

/// Registers what answers requests for files on the current UI thread. A browser needs none, its
/// host has the import `rg_request`. Without one, choosing files uses the system's own dialogs.
pub fn set_requests(host: Option<Request>) {
    HOST.set(host);
    OPEN.take();
}

/// Registers what plays sound and video on the current UI thread. It also needs [`set_requests`], which
/// opens the files. A browser needs none, its host has the import `rg_media`.
pub fn set_media(host: Option<Media>) {
    MEDIA.set(host);
}

/// [`Request`] as a function of the C ABI.
pub type HostRequest = unsafe extern "C" fn(
    number: u32,
    what: i32,
    id: u32,
    a: f64,
    b: f64,
    data: *const u8,
    len: u32,
);
/// [`Media`] as a function of the C ABI.
pub type HostMedia = unsafe extern "C" fn(id: u32, what: i32, value: f64) -> f64;
/// Asks a host to send event 28 soon, from its own thread. Any thread may call it.
pub type HostWake = unsafe extern "C" fn();

thread_local! {
    static HOST_C: Cell<(Option<HostRequest>, Option<HostMedia>)> = const { Cell::new((None, None)) };
}
static WAKE: Mutex<Option<HostWake>> = Mutex::new(None);

/// Registers what a native host does for the program: see `rg_connect` in `mobile/ABI.md`. `None` takes
/// it away.
pub fn connect(request: Option<HostRequest>, media: Option<HostMedia>, wake: Option<HostWake>) {
    HOST_C.set((request, media));
    set_requests(request.map(|_| -> Request {
        |number, what, id, a, b, data| {
            if let Some(host) = HOST_C.get().0 {
                // SAFETY: the host gave this function for exactly this. It reads `len` bytes during
                // the call.
                unsafe { host(number, what, id, a, b, data.as_ptr(), data.len() as u32) };
            }
        }
    }));
    set_media(media.map(|_| -> Media {
        |id, what, value| {
            // SAFETY: the host gave this function for exactly this. It takes numbers alone.
            HOST_C
                .get()
                .1
                .map_or(0., |host| unsafe { host(id, what, value) })
        }
    }));
    *WAKE.lock().unwrap_or_else(PoisonError::into_inner) = wake;
}

/// Asks the host for event 28, from any thread. Without a host that takes it nothing happens.
pub(super) fn wake_host() {
    let host = *WAKE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(host) = host {
        // SAFETY: the host promised that any thread may call it. It takes nothing.
        unsafe { host() };
    }
}

/// Whether the page or app around this surface plays sound and video.
pub(crate) fn plays() -> bool {
    cfg!(target_arch = "wasm32") || (MEDIA.get().is_some() && HOST.get().is_some())
}

/// Does or asks something of a player of the host.
pub(crate) fn media(id: u32, what: i32, value: f64) -> f64 {
    #[cfg(target_arch = "wasm32")]
    {
        #[link(wasm_import_module = "env")]
        unsafe extern "C" {
            fn rg_media(id: u32, what: i32, value: f64) -> f64;
        }
        // SAFETY: a synchronous import that takes numbers and never calls back.
        unsafe { rg_media(id, what, value) }
    }
    #[cfg(not(target_arch = "wasm32"))]
    MEDIA.get().map_or(0., |host| host(id, what, value))
}

/// Whether a page or app around this surface answers requests.
pub(crate) fn hosted() -> bool {
    cfg!(target_arch = "wasm32") || HOST.get().is_some()
}

/// A number that no other request, file or player of this surface has. Exact as an `f32`.
pub(crate) fn number() -> u32 {
    let next = LAST.get() % 0xff_ffff + 1;
    LAST.set(next);
    next
}

fn send(number: u32, what: Ask, id: u32, a: f64, b: f64, data: &[u8]) {
    #[cfg(target_arch = "wasm32")]
    {
        #[link(wasm_import_module = "env")]
        unsafe extern "C" {
            fn rg_request(
                number: u32,
                what: i32,
                id: u32,
                a: f64,
                b: f64,
                ptr: *const u8,
                len: u32,
            );
        }
        // SAFETY: a synchronous import that never calls back and copies `len` bytes at `ptr`.
        unsafe {
            rg_request(
                number,
                what as i32,
                id,
                a,
                b,
                data.as_ptr(),
                data.len() as u32,
            );
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(host) = HOST.get() {
        host(number, what as i32, id, a, b, data);
    }
}

/// Asks the host, and hands its answer to `take` in a later turn.
pub(crate) fn ask(
    what: Ask,
    id: u32,
    a: f64,
    b: f64,
    data: &[u8],
    take: impl FnOnce(Result<Vec<u8>, String>) + 'static,
) {
    let number = number();
    OPEN.with_borrow_mut(|open| open.insert(number, Box::new(take)));
    send(number, what, id, a, b, data);
}

/// Asks for something that has no answer.
pub(crate) fn tell(what: Ask, id: u32) {
    note(what, id, 0., &[]);
}
/// [`tell`] with a number and data.
pub(crate) fn note(what: Ask, id: u32, a: f64, data: &[u8]) {
    if hosted() {
        send(0, what, id, a, 0., data);
    }
}

/// The host's answer. One that nobody asked for is ignored.
pub(super) fn answer(number: u32, ok: bool, data: Vec<u8>) {
    let take = OPEN.with_borrow_mut(|open| open.remove(&number));
    if let Some(take) = take {
        take(if ok {
            Ok(data)
        } else {
            Err(String::from_utf8_lossy(&data).into_owned())
        });
    }
}
