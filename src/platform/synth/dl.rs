//! Run-time loading of shared libraries (`dlopen`), shared by the X11 input and clipboard code.

use std::ffi::{CStr, c_char, c_int, c_void};

#[cfg_attr(target_os = "linux", link(name = "dl"))]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// An open shared library. It stays loaded until the program ends: libraries leave functions behind
/// that others call later. `XCloseDisplay` calls into every X extension that was used on the
/// connection, and closing libXrandr first ended the program there.
pub(crate) struct Library(*mut c_void);

// SAFETY: a dlopen handle may be used and closed from any thread.
unsafe impl Send for Library {}
// SAFETY: `dlsym` may be called from several threads at once.
unsafe impl Sync for Library {}

impl Library {
    /// Opens the first of `names` that loads.
    pub(crate) fn open(names: &[&CStr]) -> Option<Self> {
        names.iter().find_map(|name| {
            // RTLD_NOW = 2
            // SAFETY: the name ends with a zero byte. These are libraries of the system.
            let handle = unsafe { dlopen(name.as_ptr(), 2) };
            (!handle.is_null()).then_some(Self(handle))
        })
    }

    /// Looks up a function. `T` must be the `extern "C" fn` pointer type of the symbol.
    pub(crate) fn symbol<T: Copy>(&self, name: &CStr) -> Option<T> {
        if std::mem::size_of::<T>() != std::mem::size_of::<*mut c_void>() {
            return None;
        }
        // SAFETY: the library is open, and the name ends with a zero byte.
        let ptr = unsafe { dlsym(self.0, name.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        // SAFETY: the caller names the symbol's own function pointer type; sizes were checked above.
        Some(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
    }
}

/// Declares a struct of run-time loaded functions with a `load` constructor that returns an
/// error naming the first missing library or symbol.
macro_rules! dynamic_api {
    ($(#[$meta:meta])* $vis:vis struct $name:ident in [$($lib:literal),+] {
        $($(#[$fmeta:meta])* $f:ident: fn($($a:ty),*) $(-> $r:ty)?;)+
    }) => {
        $(#[$meta])*
        #[allow(non_snake_case)]
        $vis struct $name {
            _library: $crate::platform::synth::dl::Library,
            $($(#[$fmeta])* $f: unsafe extern "C" fn($($a),*) $(-> $r)?,)+
        }

        impl $name {
            /// Loads the library and every function.
            $vis fn load() -> Result<Self, String> {
                let names: &[&std::ffi::CStr] = &[$($lib),+];
                let first = names[0].to_string_lossy();
                let library = $crate::platform::synth::dl::Library::open(names)
                    .ok_or_else(|| format!("cannot load {first}"))?;
                Ok(Self {
                    $($f: library
                        .symbol(&std::ffi::CString::new(stringify!($f)).map_err(|e| e.to_string())?)
                        .ok_or_else(|| format!("{first} lacks {}", stringify!($f)))?,)+
                    _library: library,
                })
            }
        }
    };
}
pub(crate) use dynamic_api;
