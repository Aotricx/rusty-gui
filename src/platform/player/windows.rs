//! Plays with the media engine of Media Foundation. It runs by itself, and the picture that is due is
//! taken for each frame of the screen.
use super::{fit, picture_of};
use crate::{
    image::ImageData,
    media::{Playback, PlayerCommand, PlayerSource as Source, PlayerStage, PlayerStatus},
    platform::pictures::com::{Com, Guid, Hresult, Scope, create, factory},
};
use std::{
    ffi::{CStr, c_char, c_void},
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

const CLASS_FACTORY: Guid = Guid(
    0xb443_92da,
    0x499b,
    0x446b,
    [0xa4, 0xcb, 0x00, 0x5f, 0xea, 0xd0, 0xe6, 0xd5],
);
const IID_CLASS_FACTORY: Guid = Guid(
    0x4d64_5ace,
    0x26aa,
    0x4688,
    [0x9b, 0xe1, 0xdf, 0x35, 0x16, 0x99, 0x0b, 0x93],
);
const IID_NOTIFY: Guid = Guid(
    0xfee7_c112,
    0xe776,
    0x42b5,
    [0x9b, 0xbf, 0x00, 0x48, 0x52, 0x4e, 0x2b, 0xd5],
);
const IID_UNKNOWN: Guid = Guid(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const CALLBACK: Guid = Guid(
    0xc603_81b8,
    0x83a4,
    0x41f8,
    [0xa3, 0xd0, 0xde, 0x05, 0x07, 0x68, 0x49, 0xa9],
);
const OUTPUT_FORMAT: Guid = Guid(
    0x5066_893c,
    0x8cf9,
    0x42bc,
    [0x8b, 0x8a, 0x47, 0x22, 0x12, 0xe5, 0x27, 0x26],
);
/// `GUID_WICPixelFormat32bppBGR`.
const BGR: Guid = Guid(
    0x6fdd_c324,
    0x4e03,
    0x4bfe,
    [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, 0x0e],
);
/// `DXGI_FORMAT_B8G8R8A8_UNORM`.
const B8G8R8A8: u32 = 87;
/// Of Windows 7 and later.
const MF_VERSION: u32 = 0x0002_0070;
const CACHE_ON_DEMAND: u32 = 1;
const NO_INTERFACE: Hresult = 0x8000_4002_u32 as Hresult;

#[link(name = "oleaut32")]
unsafe extern "system" {
    fn SysAllocString(text: *const u16) -> *mut u16;
    fn SysFreeString(text: *mut u16);
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *const c_void;
}
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;

/// What is needed of `mfplat.dll`. An edition of Windows without media has no such file, and a
/// program linked to it would not even start there.
struct Platform {
    start: unsafe extern "system" fn(u32, u32) -> Hresult,
    stop: unsafe extern "system" fn() -> Hresult,
    attributes: unsafe extern "system" fn(*mut *mut c_void, u32) -> Hresult,
}
fn platform() -> Option<&'static Platform> {
    static PLATFORM: OnceLock<Option<Platform>> = OnceLock::new();
    PLATFORM
        .get_or_init(|| {
            let name: Vec<u16> = "mfplat.dll\0".encode_utf16().collect();
            // SAFETY: a name that ends in zero, looked for only in the folder of the system. The
            // library stays loaded, and each function has the type `mfapi.h` gives it.
            unsafe {
                let module =
                    LoadLibraryExW(name.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
                if module.is_null() {
                    return None;
                }
                let find = |name: &CStr| {
                    let found = GetProcAddress(module, name.as_ptr());
                    (!found.is_null()).then_some(found)
                };
                Some(Platform {
                    start: std::mem::transmute::<
                        *const c_void,
                        unsafe extern "system" fn(u32, u32) -> Hresult,
                    >(find(c"MFStartup")?),
                    stop: std::mem::transmute::<
                        *const c_void,
                        unsafe extern "system" fn() -> Hresult,
                    >(find(c"MFShutdown")?),
                    attributes: std::mem::transmute::<
                        *const c_void,
                        unsafe extern "system" fn(*mut *mut c_void, u32) -> Hresult,
                    >(find(c"MFCreateAttributes")?),
                })
            }
        })
        .as_ref()
}
#[repr(C)]
struct Area {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// The engine refuses to start without somebody to tell. Its state is asked for instead.
#[repr(C)]
struct Deaf {
    table: &'static DeafTable,
    uses: AtomicU32,
}
#[repr(C)]
struct DeafTable {
    query: unsafe extern "system" fn(*mut Deaf, *const Guid, *mut *mut c_void) -> Hresult,
    add: unsafe extern "system" fn(*mut Deaf) -> u32,
    release: unsafe extern "system" fn(*mut Deaf) -> u32,
    notify: unsafe extern "system" fn(*mut Deaf, u32, usize, u32) -> Hresult,
}
static DEAF: DeafTable = DeafTable {
    query: deaf_query,
    add: deaf_add,
    release: deaf_release,
    notify: deaf_notify,
};
impl Deaf {
    /// With one use, which belongs to the caller.
    fn raw() -> *mut c_void {
        Box::into_raw(Box::new(Self {
            table: &DEAF,
            uses: AtomicU32::new(1),
        }))
        .cast()
    }
}
unsafe extern "system" fn deaf_query(
    this: *mut Deaf,
    iid: *const Guid,
    out: *mut *mut c_void,
) -> Hresult {
    // SAFETY: COM passes a live object, an identifier and a place for the answer.
    unsafe {
        if *iid == IID_NOTIFY || *iid == IID_UNKNOWN {
            deaf_add(this);
            *out = this.cast();
            0
        } else {
            *out = null_mut();
            NO_INTERFACE
        }
    }
}
unsafe extern "system" fn deaf_add(this: *mut Deaf) -> u32 {
    // SAFETY: a live object. It may be used from any thread.
    unsafe { (*this).uses.fetch_add(1, Ordering::Relaxed) + 1 }
}
unsafe extern "system" fn deaf_release(this: *mut Deaf) -> u32 {
    // SAFETY: a live object made from a box, which the last user gives back.
    unsafe {
        let left = (*this).uses.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            drop(Box::from_raw(this));
        }
        left
    }
}
unsafe extern "system" fn deaf_notify(_: *mut Deaf, _: u32, _: usize, _: u32) -> Hresult {
    0
}

/// Media Foundation, started for as long as this lives.
struct Started(&'static Platform);
impl Drop for Started {
    fn drop(&mut self) {
        // SAFETY: once for the call that succeeded.
        unsafe { (self.0.stop)() };
    }
}

type This = *mut c_void;
type Do = unsafe extern "system" fn(This) -> Hresult;
type AskNumber = unsafe extern "system" fn(This) -> f64;
type SetNumber = unsafe extern "system" fn(This, f64) -> Hresult;
type GetPair = unsafe extern "system" fn(This, *mut u32, *mut u32) -> Hresult;

pub(super) struct Engine {
    engine: Com,
    /// Makes the places for pictures.
    pictures: Com,
    place: Option<(Com, (u32, u32))>,
    size: Option<(u32, u32)>,
    shown: (u32, u32),
    picture: Option<Arc<ImageData>>,
    /// The engine said once that a picture is there. Until then it hands out a black one.
    begun: bool,
    /// Where it was told to go before it was ready.
    seek: Option<f64>,
    moving: bool,
    /// It was stopped behind its end, which Windows does not notice for some MKV files.
    over: bool,
    /// Keeps the file. Fields go in this order, so the engine ends before Media Foundation.
    _source: Source,
    _started: Started,
    _scope: Scope,
}
impl Engine {
    pub fn open(source: &Source) -> Result<Self, String> {
        let no = || "Windows cannot open this file.".to_owned();
        let missing = || {
            "This edition of Windows has no media player. Install the Media Feature Pack."
                .to_owned()
        };
        let scope = Scope::enter();
        // SAFETY: every index and signature is the one of `mfmediaengine.h` and `mfobjects.h`. The
        // engine takes a use of its own of all it is given.
        unsafe {
            let platform = platform().ok_or_else(missing)?;
            if (platform.start)(MF_VERSION, 0) < 0 {
                return Err(missing());
            }
            let started = Started(platform);
            let factory_of_engines =
                create(&CLASS_FACTORY, &IID_CLASS_FACTORY).map_err(|_| missing())?;
            let about = Com::new(|out| (platform.attributes)(out, 2)).map_err(|_| no())?;
            let deaf = Com::new(|out| {
                *out = Deaf::raw();
                0
            })
            .map_err(|_| no())?;
            let set_number: unsafe extern "system" fn(This, *const Guid, u32) -> Hresult =
                about.method(21);
            let set_object: unsafe extern "system" fn(This, *const Guid, This) -> Hresult =
                about.method(27);
            set_number(about.0, &OUTPUT_FORMAT, B8G8R8A8);
            set_object(about.0, &CALLBACK, deaf.0);
            let make: unsafe extern "system" fn(This, u32, This, *mut This) -> Hresult =
                factory_of_engines.method(3);
            let engine = Com::new(|out| make(factory_of_engines.0, 0, about.0, out))
                .map_err(|_| missing())?;
            let pictures = factory().map_err(|_| no())?;
            let mut address: Vec<u16> = match source {
                Source::Address(address) => address.encode_utf16().collect(),
                Source::File(file) => {
                    let path = std::path::absolute(file.path().ok_or_else(no)?);
                    path.map_err(|_| no())?.as_os_str().encode_wide().collect()
                }
            };
            address.push(0);
            let new = Self {
                engine,
                pictures,
                place: None,
                size: None,
                shown: (1920, 1920),
                picture: None,
                begun: false,
                seek: None,
                moving: false,
                over: false,
                _source: source.clone(),
                _started: started,
                _scope: scope,
            };
            let text = SysAllocString(address.as_ptr());
            let set_source: unsafe extern "system" fn(This, *mut u16) -> Hresult =
                new.engine.method(6);
            let set = set_source(new.engine.0, text);
            SysFreeString(text);
            if set < 0 { Err(no()) } else { Ok(new) }
        }
    }
    /// # Safety
    /// Method `index` of the engine takes nothing and answers a whole number.
    unsafe fn ask(&self, index: usize) -> u32 {
        unsafe {
            let ask: unsafe extern "system" fn(This) -> u32 = self.engine.method(index);
            ask(self.engine.0)
        }
    }
    fn at(&self) -> f64 {
        // SAFETY: `GetCurrentTime`.
        unsafe { self.engine.method::<AskNumber>(16)(self.engine.0) }
    }
    fn go_to(&mut self, to: f64) {
        // SAFETY: `SetCurrentTime`.
        unsafe { self.engine.method::<SetNumber>(17)(self.engine.0, to) };
        self.moving = true;
        self.over = false;
    }
    /// Takes the picture that is due.
    fn look(&mut self) {
        let Some(size) = self.size else { return };
        let mut time = 0i64;
        // SAFETY: `OnVideoStreamTick` with a place for its answer, which is 0 when there is a new
        // picture and 1 when there is none.
        let new = unsafe {
            let tick: unsafe extern "system" fn(This, *mut i64) -> Hresult = self.engine.method(44);
            tick(self.engine.0, &raw mut time)
        } == 0;
        self.begun |= new;
        if !self.begun {
            return;
        }
        let need = fit(size, self.shown);
        // Not another one for every pixel while somebody pulls at a window.
        let near = self.place.as_ref().is_some_and(|(_, (have, _))| {
            have.abs_diff(need.0) < 64 && (*have >= need.0 || need != size)
        });
        if !new && near && self.picture.is_some() {
            return;
        }
        if !near {
            // SAFETY: `IWICImagingFactory::CreateBitmap` with a known format.
            let place = unsafe {
                type Create = unsafe extern "system" fn(
                    This,
                    u32,
                    u32,
                    *const Guid,
                    u32,
                    *mut This,
                ) -> Hresult;
                let create: Create = self.pictures.method(17);
                Com::new(|out| create(self.pictures.0, need.0, need.1, &BGR, CACHE_ON_DEMAND, out))
            };
            self.place = place.ok().map(|place| (place, need));
        }
        let Some((place, (w, h))) = &self.place else {
            return;
        };
        let to = Area {
            left: 0,
            top: 0,
            right: *w as i32,
            bottom: *h as i32,
        };
        let mut bytes = vec![0u8; (*w * *h * 4) as usize];
        // SAFETY: `TransferVideoFrame` into a place of that size, then
        // `IWICBitmapSource::CopyPixels` of all of it into as many bytes as it has.
        let done = unsafe {
            type Transfer = unsafe extern "system" fn(
                This,
                This,
                *const c_void,
                *const Area,
                *const c_void,
            ) -> Hresult;
            type Copy =
                unsafe extern "system" fn(This, *const c_void, u32, u32, *mut u8) -> Hresult;
            let transfer: Transfer = self.engine.method(43);
            let copy: Copy = place.method(7);
            transfer(self.engine.0, place.0, null(), &raw const to, null()) >= 0
                && copy(
                    place.0,
                    null(),
                    w * 4,
                    bytes.len() as u32,
                    bytes.as_mut_ptr(),
                ) >= 0
        };
        if done {
            self.picture = picture_of(&bytes, *w as usize * 4, (*w, *h));
        }
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: `Shutdown`, after which nothing is asked any more.
        unsafe { self.engine.method::<Do>(42)(self.engine.0) };
    }
}
impl Playback for Engine {
    fn command(&mut self, command: PlayerCommand) {
        // SAFETY: the methods of this name, with arguments of their types.
        unsafe {
            match command {
                // `Play` starts from the beginning after the end.
                PlayerCommand::Play => {
                    if self.over {
                        self.go_to(0.);
                    }
                    self.engine.method::<Do>(32)(self.engine.0);
                }
                PlayerCommand::Pause => drop(self.engine.method::<Do>(33)(self.engine.0)),
                PlayerCommand::Seek(to) if self.ask(14) & 0xffff > 0 => {
                    self.go_to(to.as_secs_f64());
                }
                PlayerCommand::Seek(to) => self.seek = Some(to.as_secs_f64()),
                PlayerCommand::Volume(v) => {
                    self.engine.method::<SetNumber>(37)(self.engine.0, f64::from(v));
                }
                PlayerCommand::Rate(v) => {
                    self.engine.method::<SetNumber>(22)(self.engine.0, f64::from(v));
                    self.engine.method::<SetNumber>(24)(self.engine.0, f64::from(v));
                }
                PlayerCommand::Shown(w, h) => self.shown = (w, h),
            }
        }
    }
    fn status(&mut self) -> PlayerStatus {
        // SAFETY: the methods of this name. The error is an object that is released.
        unsafe {
            let get_error: unsafe extern "system" fn(This, *mut This) -> Hresult =
                self.engine.method(3);
            if let Ok(error) = Com::new(|out| get_error(self.engine.0, out)) {
                let code: unsafe extern "system" fn(This) -> u16 = error.method(3);
                let why = match code(error.0) {
                    2 => "The connection was lost while the file played.",
                    3 => "The file is damaged, or Windows has no decoder for it.",
                    5 => "The file is protected.",
                    _ => "Windows cannot play this kind of file.",
                };
                return PlayerStatus {
                    stage: PlayerStage::Failed(why.into()),
                    ..PlayerStatus::default()
                };
            }
            // `GetReadyState` answers 16 bits: 1 with the size and length, 2 with a picture, 3 when
            // it can go on.
            let ready = self.ask(14) & 0xffff;
            if ready == 0 {
                return PlayerStatus::default();
            }
            if self.size.is_none() && self.ask(38) != 0 {
                let (mut w, mut h) = (0, 0);
                let native: GetPair = self.engine.method(40);
                native(self.engine.0, &raw mut w, &raw mut h);
                self.size = (w > 0 && h > 0).then_some((w, h));
            }
            if let Some(to) = self.seek.take() {
                self.go_to(to);
            }
            let length = self.engine.method::<AskNumber>(19)(self.engine.0);
            let (paused, mut ended) = (self.ask(20) != 0, self.ask(27) != 0);
            let seeking = self.ask(15) != 0;
            // Sound may end a little after the pictures.
            if !paused && !ended && !seeking && length > 0. && self.at() > length + 0.5 {
                self.engine.method::<Do>(33)(self.engine.0);
                self.over = true;
            }
            ended |= self.over;
            self.moving &= seeking;
            if ready >= 2 {
                self.look();
            }
            PlayerStatus {
                stage: match (ended, paused) {
                    (true, _) => PlayerStage::Ended,
                    (_, true) => PlayerStage::Paused,
                    _ => PlayerStage::Playing,
                },
                waiting: seeking
                    || ready < 2
                    || (!paused && !ended && ready < 3)
                    || (self.size.is_some() && self.picture.is_none()),
                at: Duration::try_from_secs_f64(if self.over { length } else { self.at() })
                    .unwrap_or_default(),
                length: Duration::try_from_secs_f64(length)
                    .ok()
                    .filter(|d| !d.is_zero()),
                size: self.size,
                silent: self.size.is_some() && self.ask(39) == 0,
                converted: None,
            }
        }
    }
    fn picture(&mut self) -> Option<Arc<ImageData>> {
        self.picture.clone()
    }
}
