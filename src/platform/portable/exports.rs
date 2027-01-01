//! The exported surface is installed by the embedding application, never by a dependency.

/// Export the v1 browser/mobile ABI for a root widget type and factory.
/// The factory receives (dark, reduced motion, initial route) and returns a
/// [PortableHost](crate::platform::portable::PortableHost). The caller supplies
/// synchronous UTF-8 font measurement via the C function `rg_measure`.
#[macro_export]
macro_rules! export_portable {
    ($widget:ty, $create:expr) => {
        mod portable_exports {
            use super::*;
            use std::cell::RefCell;
            use $crate::platform::portable::{PortableHost, set_measure};
            type Host = PortableHost<$widget>;
            thread_local! {
                static APP:RefCell<Option<Host>>=const{RefCell::new(None)};
                static ROUTE:RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};
            }
            fn with<R: Default>(f: impl FnOnce(&mut Host) -> R) -> R {
                with_or(R::default(), f)
            }
            // Raw pointers have no `Default` on Rust 1.85, so their exports pass a null pointer.
            fn with_or<R>(none: R, f: impl FnOnce(&mut Host) -> R) -> R {
                APP.with_borrow_mut(|slot| slot.as_mut().map_or(none, f))
            }
            fn measure(text: &str, size: f32, weight: i32) -> f32 {
                #[cfg_attr(target_arch = "wasm32", link(wasm_import_module = "env"))]
                unsafe extern "C" {
                    fn rg_measure(ptr: *const u8, len: i32, size: f32, weight: i32) -> f32;
                }
                // SAFETY: the caller's synchronous host reads exactly len UTF-8 bytes;
                // the string remains alive and immutable for the entire callback.
                unsafe { rg_measure(text.as_ptr(), text.len() as i32, size, weight) }
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_route(len: u32) -> *mut u8 {
                let len = len as usize;
                ROUTE.with_borrow_mut(|buf| {
                    buf.resize(len.min(1024), 0);
                    if len > 1024 {
                        std::ptr::null_mut()
                    } else {
                        buf.as_mut_ptr()
                    }
                })
            }
            #[cfg(not(target_arch = "wasm32"))]
            #[unsafe(no_mangle)]
            extern "C" fn rg_connect(
                request: Option<$crate::platform::portable::HostRequest>,
                media: Option<$crate::platform::portable::HostMedia>,
                wake: Option<$crate::platform::portable::HostWake>,
            ) {
                $crate::platform::portable::connect(request, media, wake);
            }
            #[cfg(target_arch = "wasm32")]
            #[unsafe(no_mangle)]
            extern "C" fn rg_canvas_drawings() {
                $crate::platform::portable::enable_canvas_drawings();
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_init(dark: i32, reduced: i32) {
                set_measure(Some(measure));
                let route = ROUTE.take();
                let mut host: Host = ($create)(
                    dark != 0,
                    reduced != 0,
                    std::str::from_utf8(&route).unwrap_or_default(),
                );
                host.event(20, 0., 0., reduced as f32, 0., 0);
                APP.set(Some(host));
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_resize(w: f32, h: f32, s: f32, c: i32) -> i32 {
                with(|app| app.resize(w, h, s, c != 0))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_fit(w: f32) -> f32 {
                with(|app| app.fit_height(w))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_buffer(n: u32) -> *mut u8 {
                with_or(std::ptr::null_mut(), |app| {
                    let buf = app.buffer(n as usize);
                    if buf.is_empty() {
                        std::ptr::null_mut()
                    } else {
                        buf.as_mut_ptr()
                    }
                })
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_event(k: i32, x: f32, y: f32, a: f32, b: f32, m: i32) -> i32 {
                with(|app| app.event(k, x, y, a, b, m))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_insets(
                top: f32,
                right: f32,
                bottom: f32,
                left: f32,
                keys: f32,
            ) -> i32 {
                let safe = $crate::Insets {
                    top,
                    right,
                    bottom,
                    left,
                };
                with(|app| app.insets(safe, keys))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_touch(id: u32, phase: i32, x: f32, y: f32, time_ms: f64) -> i32 {
                with(|app| app.touch(id, phase, x, y, time_ms))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_pen(pressure: f32) {
                $crate::platform::portable::pen(pressure);
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_touch_info(what: i32) -> f32 {
                with(|app| app.touch_info(what))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_view_at(x: f32, y: f32) -> i32 {
                with(|app| app.view_at(x, y).into())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_touch_feel(android: i32) {
                use $crate::platform::portable::TouchFeel;
                with(|app| {
                    app.set_touch_feel(if android != 0 {
                        TouchFeel::Android
                    } else {
                        TouchFeel::Ios
                    });
                });
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_frame() -> i32 {
                with(Host::frame)
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_size() -> i32 {
                with(|app| app.data().len() as i32)
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_data() -> *const u8 {
                with_or(std::ptr::null(), |app| app.data().as_ptr())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_rest_ms() -> i32 {
                with_or(80, |app| app.rest_ms())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_patches(on: i32) {
                with(|app| app.paint_changes(on != 0));
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_areas() -> *const f32 {
                let none = std::ptr::null();
                with_or(none, |app| app.areas().map_or(none, <[f32]>::as_ptr))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_areas_size() -> i32 {
                with_or(-1, |app| app.areas().map_or(-1, |a| a.len() as i32 / 4))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_texture(id: u32) -> *const u8 {
                with_or(std::ptr::null(), |app| {
                    app.texture(id)
                        .map_or(std::ptr::null(), |bytes| bytes.as_ptr())
                })
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_texture_size(id: u32) -> i32 {
                with(|app| app.texture(id).map_or(0, |bytes| bytes.len() as i32))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_access_beyond(on: i32) {
                with(|app| app.access_beyond(on != 0));
            }
            /// The browser's preference for solid surfaces, including before the first frame.
            #[unsafe(no_mangle)]
            extern "C" fn rg_reduced_transparency(on: i32) {
                $crate::platform::page_asks_for_reduced_transparency(on != 0);
            }
            /// The person asked the system for more contrast. Before `rg_init` for the first frame.
            #[unsafe(no_mangle)]
            extern "C" fn rg_contrast(on: i32) {
                $crate::platform::page_asks_for_contrast(on != 0);
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_access_revision() -> u32 {
                with(|app| app.access_revision())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_access_size() -> i32 {
                with(|app| app.access().len() as i32)
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_access() -> *const u8 {
                with_or(std::ptr::null(), |app| app.access().as_ptr())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_editor_id() -> u32 {
                with(|app| app.editor_id())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_editor_kind() -> i32 {
                with_or(-1, |app| app.text_kind().map_or(-1, |kind| kind as i32))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_document_revision() -> u32 {
                with(|app| app.document_revision())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_document_size() -> i32 {
                with(|app| app.document().map_or(0, |(s, _)| s.len() as i32))
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_document() -> *const u8 {
                with_or(std::ptr::null(), |app| {
                    app.document().map_or(std::ptr::null(), |(s, _)| s.as_ptr())
                })
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_selection(edge: i32) -> i32 {
                with(|app| {
                    app.document().map_or(-1, |(_, range)| {
                        if edge == 0 {
                            range.start as i32
                        } else {
                            range.end as i32
                        }
                    })
                })
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_clip_size() -> i32 {
                with(|app| app.copied().len() as i32)
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_clip() -> *const u8 {
                with_or(std::ptr::null(), |app| app.copied().as_ptr())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_caret(axis: i32) -> f32 {
                with(|app| {
                    app.caret().map_or(-1., |r| match axis {
                        0 => r.x,
                        1 => r.y,
                        _ => r.height,
                    })
                })
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_cursor() -> i32 {
                with(|app| app.host.cursor() as i32)
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_save() -> i32 {
                with(|app| app.save().len() as i32)
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_saved() -> *const u8 {
                with_or(std::ptr::null(), |app| app.saved().as_ptr())
            }
            #[unsafe(no_mangle)]
            extern "C" fn rg_destroy() {
                APP.set(None);
                ROUTE.set(Vec::new());
                set_measure(None);
            }
        }
    };
}
