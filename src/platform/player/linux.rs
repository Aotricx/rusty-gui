//! Plays with GStreamer 1, which is loaded when the first film is opened.
use super::fit;
use crate::{
    image::ImageData,
    media::{Playback, PlayerCommand, PlayerSource as Source, PlayerStage, PlayerStatus},
    platform::synth::dl::{Library, dynamic_api},
};
use std::{
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    os::unix::ffi::OsStrExt,
    ptr::null_mut,
    sync::{Arc, OnceLock},
    time::Duration,
};

type Ptr = *mut c_void;
type Text = *const c_char;

dynamic_api! {
    struct Gst in [c"libgstreamer-1.0.so.0"] {
        gst_init_check: fn(Ptr, Ptr, *mut *mut GError) -> c_int;
        gst_element_factory_make: fn(Text, Text) -> Ptr;
        gst_parse_bin_from_description: fn(Text, c_int, *mut *mut GError) -> Ptr;
        gst_bin_get_by_name: fn(Ptr, Text) -> Ptr;
        gst_object_ref_sink: fn(Ptr) -> Ptr;
        gst_object_unref: fn(Ptr);
        gst_mini_object_unref: fn(Ptr);
        gst_filename_to_uri: fn(Text, *mut *mut GError) -> *mut c_char;
        gst_element_set_state: fn(Ptr, c_int) -> c_int;
        gst_element_get_state: fn(Ptr, *mut c_int, *mut c_int, u64) -> c_int;
        gst_element_query_position: fn(Ptr, c_int, *mut i64) -> c_int;
        gst_element_query_duration: fn(Ptr, c_int, *mut i64) -> c_int;
        gst_element_seek: fn(Ptr, f64, c_int, c_uint, c_uint, i64, c_uint, i64) -> c_int;
        gst_element_get_bus: fn(Ptr) -> Ptr;
        gst_bus_pop: fn(Ptr) -> *mut Message;
        gst_message_parse_error: fn(*mut Message, *mut *mut GError, *mut *mut c_char);
        gst_message_parse_buffering: fn(*mut Message, *mut c_int);
        gst_caps_from_string: fn(Text) -> Ptr;
        gst_caps_get_structure: fn(Ptr, c_uint) -> Ptr;
        gst_structure_get_int: fn(Ptr, Text, *mut c_int) -> c_int;
        gst_sample_get_buffer: fn(Ptr) -> Ptr;
        gst_sample_get_caps: fn(Ptr) -> Ptr;
        gst_buffer_extract: fn(Ptr, usize, *mut u8, usize) -> usize;
    }
}
dynamic_api! {
    struct App in [c"libgstapp-1.0.so.0"] {
        gst_app_sink_try_pull_sample: fn(Ptr, u64) -> Ptr;
        gst_app_sink_try_pull_preroll: fn(Ptr, u64) -> Ptr;
        gst_app_sink_set_caps: fn(Ptr, Ptr);
    }
}
dynamic_api! {
    struct Glib in [c"libglib-2.0.so.0"] {
        g_free: fn(*mut c_char);
        g_error_free: fn(*mut GError);
    }
}
#[repr(C)]
struct GError {
    domain: u32,
    code: c_int,
    message: *const c_char,
}
/// The beginning of a `GstMessage`: a `GstMiniObject`, then what it is about.
#[repr(C)]
struct Message {
    kind: usize,
    counts: [c_int; 3],
    calls: [usize; 3],
    uses: c_uint,
    data: usize,
    about: c_uint,
}
const EOS: c_uint = 1;
const ERROR: c_uint = 1 << 1;
const BUFFERING: c_uint = 1 << 5;
const CLOCK_LOST: c_uint = 1 << 11;

const NULL: c_int = 1;
const PAUSED: c_int = 3;
const PLAYING: c_int = 4;
const TIME: c_int = 3;
const FLUSH_ACCURATE: c_uint = 1 | 2;

struct Api {
    gst: Gst,
    app: App,
    glib: Glib,
    /// `g_object_set` and `g_object_get` with one property. They take any number of values.
    set: unsafe extern "C" fn(Ptr, Text, ...),
    get: unsafe extern "C" fn(Ptr, Text, ...),
    _object: Library,
}
/// The libraries, or for the person what is missing. They stay loaded: GStreamer cannot be started
/// twice.
fn api() -> Result<&'static Api, String> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(|| {
        let object = Library::open(&[c"libgobject-2.0.so.0"])?;
        let api = Api {
            gst: Gst::load().ok()?,
            app: App::load().ok()?,
            glib: Glib::load().ok()?,
            set: object.symbol(c"g_object_set")?,
            get: object.symbol(c"g_object_get")?,
            _object: object,
        };
        // SAFETY: no arguments, and no error wanted.
        let started = unsafe { (api.gst.gst_init_check)(null_mut(), null_mut(), null_mut()) };
        (started != 0).then_some(api)
    })
    .as_ref()
    .ok_or_else(|| "Install GStreamer 1 with its base and good plug-ins to play this file.".into())
}
impl Api {
    /// The text of an error, which is freed.
    unsafe fn said(&self, error: *mut GError) -> Option<String> {
        if error.is_null() {
            return None;
        }
        // SAFETY: the caller got a live error with a text that ends in zero.
        unsafe {
            let text = CStr::from_ptr((*error).message);
            let text = text.to_string_lossy().into_owned();
            (self.glib.g_error_free)(error);
            Some(text)
        }
    }
    /// The part that hands the pictures over. The first that this installation can make: upright
    /// films of a phone need a plug-in which may be missing, the rest is in the base set.
    unsafe fn pictures(&self) -> Option<Ptr> {
        let start = [
            "videoflip video-direction=auto ! videoconvert ! videoscale",
            "videoconvert ! videoscale",
        ];
        start.iter().find_map(|start| {
            let end = "appsink name=pictures max-buffers=1 drop=true";
            let text = CString::new(format!("{start} ! {end}")).ok()?;
            let mut error = null_mut();
            // SAFETY: a text that ends in zero, and a place for the error, which is freed. The
            // parser may return an element with an error; then it is not used.
            unsafe {
                let bin =
                    (self.gst.gst_parse_bin_from_description)(text.as_ptr(), 1, &raw mut error);
                let failed = self.said(error).is_some();
                if failed && !bin.is_null() {
                    (self.gst.gst_object_unref)((self.gst.gst_object_ref_sink)(bin));
                }
                (!failed && !bin.is_null()).then_some(bin)
            }
        })
    }
}

/// A `playbin`, whose last picture is taken for each frame of the screen.
pub(super) struct Pipeline {
    api: &'static Api,
    play: Ptr,
    /// The last part of the pictures, and what tells about errors.
    sink: Ptr,
    bus: Ptr,
    /// Keeps the file.
    _source: Source,
    ready: bool,
    playing: bool,
    ended: bool,
    failed: Option<String>,
    /// The network is slower than the film.
    filling: bool,
    /// A picture of another time or size is on its way.
    moving: bool,
    rate: f64,
    /// Where it was told to go before it was ready.
    seek: Option<Duration>,
    shown: Option<(u32, u32)>,
    asked: Option<(u32, u32)>,
    size: Option<(u32, u32)>,
    picture: Option<Arc<ImageData>>,
}
impl Pipeline {
    pub fn open(source: &Source) -> Result<Self, String> {
        let api = api()?;
        let no = || "GStreamer cannot open this file.".to_owned();
        // SAFETY: names end in zero, each object is checked before it is used, and the references
        // are given back in `drop`. `g_object_set` gets one property with a value of its type.
        unsafe {
            let address = match source {
                Source::Address(address) => CString::new(address.as_str()).map_err(|_| no())?,
                Source::File(file) => {
                    let path = std::path::absolute(file.path().ok_or_else(no)?);
                    let path = path.map_err(|_| no())?;
                    let path = CString::new(path.as_os_str().as_bytes()).map_err(|_| no())?;
                    let uri = (api.gst.gst_filename_to_uri)(path.as_ptr(), null_mut());
                    if uri.is_null() {
                        return Err(no());
                    }
                    let own = CStr::from_ptr(uri).to_owned();
                    (api.glib.g_free)(uri);
                    own
                }
            };
            let play = (api.gst.gst_element_factory_make)(c"playbin".as_ptr(), null_mut());
            if play.is_null() {
                return Err("Install the base plug-ins of GStreamer 1 to play this file.".into());
            }
            let play = (api.gst.gst_object_ref_sink)(play);
            let mut sink = null_mut();
            if let Some(bin) = api.pictures() {
                sink = (api.gst.gst_bin_get_by_name)(bin, c"pictures".as_ptr());
                (api.set)(play, c"video-sink".as_ptr(), bin, null_mut::<c_void>());
            }
            // Voices keep their pitch at another speed.
            let pitch = (api.gst.gst_element_factory_make)(c"scaletempo".as_ptr(), null_mut());
            if !pitch.is_null() {
                (api.set)(play, c"audio-filter".as_ptr(), pitch, null_mut::<c_void>());
            }
            (api.set)(
                play,
                c"uri".as_ptr(),
                address.as_ptr(),
                null_mut::<c_void>(),
            );
            let bus = (api.gst.gst_element_get_bus)(play);
            let mut new = Self {
                api,
                play,
                sink,
                bus,
                _source: source.clone(),
                ready: false,
                playing: false,
                ended: false,
                failed: None,
                filling: false,
                moving: true,
                rate: 1.,
                seek: None,
                shown: None,
                asked: None,
                size: None,
                picture: None,
            };
            if sink.is_null() {
                return Err(no());
            }
            new.want_size();
            new.set_state(PAUSED);
            Ok(new)
        }
    }
    fn set_state(&self, state: c_int) {
        // SAFETY: a live pipeline.
        unsafe { (self.api.gst.gst_element_set_state)(self.play, state) };
    }
    fn time(&self, ask: unsafe extern "C" fn(Ptr, c_int, *mut i64) -> c_int) -> Option<Duration> {
        let mut time = -1;
        // SAFETY: a live pipeline and a place for one number.
        let known = unsafe { ask(self.play, TIME, &raw mut time) } != 0;
        let time = u64::try_from(time).ok().filter(|_| known)?;
        Some(Duration::from_nanos(time))
    }
    fn at(&self) -> Duration {
        self.time(self.api.gst.gst_element_query_position)
            .unwrap_or_default()
    }
    fn length(&self) -> Option<Duration> {
        self.time(self.api.gst.gst_element_query_duration)
            .filter(|d| !d.is_zero())
    }
    /// Goes to a time, at the speed that is set.
    fn go_to(&mut self, to: Duration) {
        let to = to.min(self.length().unwrap_or(Duration::MAX));
        let nanos = i64::try_from(to.as_nanos()).unwrap_or(i64::MAX);
        // SAFETY: a live pipeline and plain numbers: from this time (1), to no end (0).
        unsafe {
            (self.api.gst.gst_element_seek)(
                self.play,
                self.rate,
                TIME,
                FLUSH_ACCURATE,
                1,
                nanos,
                0,
                -1,
            );
        }
        self.moving = self.size.is_some();
        self.ended = false;
    }
    /// Asks for colors a canvas has, in square pixels and no more than are shown.
    fn want_size(&mut self) {
        let size = self
            .size
            .zip(self.shown)
            .map(|(size, shown)| fit(size, shown));
        let mut text = "video/x-raw,format=RGBA,pixel-aspect-ratio=1/1".to_owned();
        if let Some((w, h)) = size {
            text += &format!(",width={w},height={h}");
        }
        let Ok(text) = CString::new(text) else { return };
        // SAFETY: the sink takes a reference of its own.
        unsafe {
            let caps = (self.api.gst.gst_caps_from_string)(text.as_ptr());
            if !caps.is_null() {
                (self.api.app.gst_app_sink_set_caps)(self.sink, caps);
                (self.api.gst.gst_mini_object_unref)(caps);
            }
        }
        self.asked = size;
    }
    fn listen(&mut self) {
        loop {
            // SAFETY: a live bus. Each message is given back, and read as what it says it is.
            unsafe {
                let message = (self.api.gst.gst_bus_pop)(self.bus);
                if message.is_null() {
                    return;
                }
                match (*message).about {
                    EOS => {
                        self.ended = true;
                        self.playing = false;
                        self.moving = false;
                    }
                    ERROR => {
                        let mut error = null_mut();
                        (self.api.gst.gst_message_parse_error)(message, &raw mut error, null_mut());
                        let why = self.api.said(error);
                        self.failed.get_or_insert(why.unwrap_or_default());
                    }
                    BUFFERING => {
                        let mut percent = 100;
                        (self.api.gst.gst_message_parse_buffering)(message, &raw mut percent);
                        let filling = percent < 100;
                        if filling != self.filling {
                            self.filling = filling;
                            if self.playing {
                                self.set_state(if filling { PAUSED } else { PLAYING });
                            }
                        }
                    }
                    // Another clock takes over, for example without the headphones.
                    CLOCK_LOST if self.playing => {
                        self.set_state(PAUSED);
                        self.set_state(PLAYING);
                    }
                    _ => {}
                }
                (self.api.gst.gst_mini_object_unref)(message.cast());
            }
        }
    }
    /// Takes the picture that is due, and what it tells about the film.
    fn look(&mut self) {
        // SAFETY: a live sink. The sample is given back, and the numbers in it are checked before
        // anything is copied out of it.
        unsafe {
            let app = &self.api.app;
            // Asking for a running picture throws the one away that stands, so this order matters.
            let mut sample = (app.gst_app_sink_try_pull_preroll)(self.sink, 0);
            if sample.is_null() && self.playing {
                sample = (app.gst_app_sink_try_pull_sample)(self.sink, 0);
            }
            if sample.is_null() {
                return;
            }
            let picture = self.read(sample);
            (self.api.gst.gst_mini_object_unref)(sample);
            let Some(picture) = picture else { return };
            let size = (picture.width(), picture.height());
            // The first one has the size of the film.
            if self.size.is_none() {
                self.size = Some(size);
                if self.shown.is_some() {
                    self.want_size();
                }
            }
            self.moving = false;
            self.picture = Some(picture);
        }
    }
    unsafe fn read(&self, sample: Ptr) -> Option<Arc<ImageData>> {
        let gst = &self.api.gst;
        // SAFETY: the parts belong to the sample, which the caller keeps. The buffer gets no more
        // bytes than it has room for.
        unsafe {
            let caps = (gst.gst_sample_get_caps)(sample);
            let buffer = (gst.gst_sample_get_buffer)(sample);
            if caps.is_null() || buffer.is_null() {
                return None;
            }
            let about = (gst.gst_caps_get_structure)(caps, 0);
            let (mut w, mut h) = (0, 0);
            (gst.gst_structure_get_int)(about, c"width".as_ptr(), &raw mut w);
            (gst.gst_structure_get_int)(about, c"height".as_ptr(), &raw mut h);
            let (w, h) = (u32::try_from(w).ok()?, u32::try_from(h).ok()?);
            let mut rgba = vec![0; ImageData::byte_len(w, h)?];
            let got = (gst.gst_buffer_extract)(buffer, 0, rgba.as_mut_ptr(), rgba.len());
            if got != rgba.len() {
                return None;
            }
            ImageData::new(w, h, rgba).map(Arc::new)
        }
    }
    fn has_pictures(&self) -> bool {
        let mut n: c_int = 0;
        // SAFETY: one number of the type this property has.
        unsafe {
            (self.api.get)(
                self.play,
                c"n-video".as_ptr(),
                &raw mut n,
                null_mut::<c_void>(),
            );
        }
        n > 0
    }
}
impl Drop for Pipeline {
    fn drop(&mut self) {
        self.set_state(NULL);
        // SAFETY: the references this value owns, each once.
        unsafe {
            for one in [self.sink, self.bus, self.play] {
                if !one.is_null() {
                    (self.api.gst.gst_object_unref)(one);
                }
            }
        }
    }
}
impl Playback for Pipeline {
    fn command(&mut self, command: PlayerCommand) {
        match command {
            PlayerCommand::Play => {
                if self.ended {
                    self.go_to(Duration::ZERO);
                }
                self.playing = true;
                if !self.filling {
                    self.set_state(PLAYING);
                }
            }
            PlayerCommand::Pause => {
                self.playing = false;
                self.set_state(PAUSED);
            }
            PlayerCommand::Seek(to) if self.ready => self.go_to(to),
            PlayerCommand::Seek(to) => self.seek = Some(to),
            PlayerCommand::Volume(v) => {
                // SAFETY: a number of the type this property has.
                unsafe {
                    (self.api.set)(
                        self.play,
                        c"volume".as_ptr(),
                        f64::from(v),
                        null_mut::<c_void>(),
                    );
                }
            }
            PlayerCommand::Rate(v) => {
                self.rate = f64::from(v);
                if self.ready && !self.ended {
                    self.go_to(self.at());
                }
            }
            PlayerCommand::Shown(w, h) => {
                self.shown = Some((w, h));
                let Some(size) = self.size else { return };
                let need = fit(size, (w, h));
                // Not again for every pixel while somebody pulls at a window.
                let near = self.asked.is_some_and(|(have, _)| {
                    have.abs_diff(need.0) < 64 && (have >= need.0 || need != size)
                });
                if !near {
                    self.want_size();
                    if !self.playing {
                        self.go_to(self.at());
                    }
                }
            }
        }
    }
    fn status(&mut self) -> PlayerStatus {
        self.listen();
        if self.failed.is_none() {
            self.look();
        }
        if !self.ready && self.failed.is_none() {
            let mut now = 0;
            // SAFETY: a live pipeline and a place for one number. Zero means not to wait.
            unsafe {
                (self.api.gst.gst_element_get_state)(self.play, &raw mut now, null_mut(), 0);
            }
            let pictures = self.has_pictures();
            if now >= PAUSED && (self.size.is_some() || !pictures) {
                self.ready = true;
                self.moving = false;
                let to = self
                    .seek
                    .take()
                    .or((self.rate != 1.).then_some(Duration::ZERO));
                if let Some(to) = to {
                    self.go_to(to);
                }
            }
        }
        let stage = if let Some(why) = &self.failed {
            PlayerStage::Failed(why.clone())
        } else if !self.ready {
            PlayerStage::Opening
        } else if self.ended {
            PlayerStage::Ended
        } else if self.playing {
            PlayerStage::Playing
        } else {
            PlayerStage::Paused
        };
        let length = self.length();
        PlayerStatus {
            at: if self.ended {
                length.unwrap_or_else(|| self.at())
            } else {
                self.at()
            },
            length,
            size: self.size,
            silent: false,
            converted: None,
            waiting: self.ready && (self.moving || self.filling),
            stage,
        }
    }
    fn picture(&mut self) -> Option<Arc<ImageData>> {
        self.picture.clone()
    }
}
