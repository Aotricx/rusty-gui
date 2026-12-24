//! Requests to the page or app around a portable surface, whose answers come later: choosing and
//! reading files, saving, waiting. The numbers are part of `mobile/ABI.md`.
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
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
    /// Open sound or video `id` from file `a`, or from the address in the data when `a` is 0.
    /// `b` 1: only good with pictures.
    Media = 9,
}

/// Hands one request to the host: its number, what it asks for, the id of what it is about, two
/// numbers and data, which is only there during the call. The host answers later with event 30.
pub type Request = fn(number: u32, what: i32, id: u32, a: f64, b: f64, data: &[u8]);

type Take = Box<dyn FnOnce(Result<Vec<u8>, String>)>;

thread_local! {
    static HOST: Cell<Option<Request>> = const { Cell::new(None) };
    static OPEN: RefCell<HashMap<u32, Take>> = RefCell::new(HashMap::new());
    static LAST: Cell<u32> = const { Cell::new(0) };
}

/// Registers what answers requests for files on the current UI thread. A browser needs none, its
/// host has the import `rg_request`. Without one, choosing files uses the system's own dialogs.
pub fn set_requests(host: Option<Request>) {
    HOST.set(host);
    OPEN.take();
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
    if hosted() {
        send(0, what, id, 0., 0., &[]);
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
