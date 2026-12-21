//! Zero-dependency macOS clipboard backend using AppKit `NSPasteboard` Objective-C FFI.

#![cfg(target_os = "macos")]

use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;

use crate::clipboard::Clipboard;
use crate::error::ClipboardError;

type Id = *mut c_void;
type Sel = *mut c_void;
type Class = *mut c_void;
type ObjcBool = i8;

const NS_UTF8_STRING_ENCODING: usize = 4;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Class;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSPasteboardTypeString: Id;
    static NSPasteboardTypePNG: Id;
    static NSPasteboardTypeTIFF: Id;
}

struct AutoreleasePool(*mut c_void);

impl AutoreleasePool {
    fn new() -> Self {
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}

impl Drop for AutoreleasePool {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { objc_autoreleasePoolPop(self.0) };
        }
    }
}

fn sel(name: &str) -> Sel {
    let Ok(cstr) = CString::new(name) else {
        return ptr::null_mut();
    };
    unsafe { sel_registerName(cstr.as_ptr()) }
}

fn cls(name: &str) -> Class {
    let Ok(cstr) = CString::new(name) else {
        return ptr::null_mut();
    };
    unsafe { objc_getClass(cstr.as_ptr()) }
}

unsafe fn msg_id(obj: Id, s: Sel) -> Id {
    let f: unsafe extern "C" fn(Id, Sel) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

unsafe fn msg_id_id(obj: Id, s: Sel, a: Id) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, Id) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s, a) }
}

unsafe fn msg_void(obj: Id, s: Sel) {
    let f: unsafe extern "C" fn(Id, Sel) =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

unsafe fn msg_isize(obj: Id, s: Sel) -> isize {
    let f: unsafe extern "C" fn(Id, Sel) -> isize =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

unsafe fn msg_cstr(obj: Id, s: Sel) -> *const c_char {
    let f: unsafe extern "C" fn(Id, Sel) -> *const c_char =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

unsafe fn msg_bool_id_id(obj: Id, s: Sel, a: Id, b: Id) -> ObjcBool {
    let f: unsafe extern "C" fn(Id, Sel, Id, Id) -> ObjcBool =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s, a, b) }
}

unsafe fn msg_id_isize_id(obj: Id, s: Sel, a: isize, b: Id) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, isize, Id) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s, a, b) }
}

unsafe fn msg_ptr(obj: Id, s: Sel) -> *const u8 {
    let f: unsafe extern "C" fn(Id, Sel) -> *const u8 =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

unsafe fn ns_data_from_bytes(bytes: &[u8]) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, *const u8, usize) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe {
        f(
            cls("NSData"),
            sel("dataWithBytes:length:"),
            bytes.as_ptr(),
            bytes.len(),
        )
    }
}

unsafe fn ns_data_to_vec(data: Id) -> Option<Vec<u8>> {
    if data.is_null() {
        return None;
    }
    let len = unsafe { msg_isize(data, sel("length")) };
    let bytes = unsafe { msg_ptr(data, sel("bytes")) };
    if len <= 0 || bytes.is_null() {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts(bytes, len as usize) }.to_vec())
}

unsafe fn alloc_nsstring_from_str(text: &str) -> Id {
    let ns_string_cls = cls("NSString");
    if ns_string_cls.is_null() {
        return ptr::null_mut();
    }
    let allocated = unsafe { msg_id(ns_string_cls, sel("alloc")) };
    if allocated.is_null() {
        return ptr::null_mut();
    }
    let init_fn: unsafe extern "C" fn(Id, Sel, *const c_void, usize, usize) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe {
        init_fn(
            allocated,
            sel("initWithBytes:length:encoding:"),
            text.as_ptr().cast::<c_void>(),
            text.len(),
            NS_UTF8_STRING_ENCODING,
        )
    }
}

unsafe fn general_pasteboard() -> Result<Id, ClipboardError> {
    let pb_cls = cls("NSPasteboard");
    if pb_cls.is_null() {
        return Err(ClipboardError::Unavailable(
            "AppKit NSPasteboard class not available".to_string(),
        ));
    }
    let pb = unsafe { msg_id(pb_cls, sel("generalPasteboard")) };
    if pb.is_null() {
        return Err(ClipboardError::Unavailable(
            "NSPasteboard.generalPasteboard returned null".to_string(),
        ));
    }
    Ok(pb)
}

unsafe fn pasteboard_type_string() -> Result<Id, ClipboardError> {
    let ptype = unsafe { NSPasteboardTypeString };
    if !ptype.is_null() {
        return Ok(ptype);
    }
    Err(ClipboardError::Unavailable(
        "NSPasteboardTypeString symbol was null".to_string(),
    ))
}

/// The type clipboard managers check before keeping a copy (<http://nspasteboard.org>).
const CONCEALED: &str = "org.nspasteboard.ConcealedType";

/// Replaces the contents of `pb`. A secret is marked before its text is written, so a clipboard
/// manager never sees the text without the mark.
unsafe fn replace_text(pb: Id, text: &str, secret: bool) -> Result<(), ClipboardError> {
    unsafe {
        let plain = pasteboard_type_string()?;
        let _ = msg_isize(pb, sel("clearContents"));
        if secret {
            let kind = alloc_nsstring_from_str(CONCEALED);
            let empty = alloc_nsstring_from_str("");
            let marked = !kind.is_null()
                && !empty.is_null()
                && msg_bool_id_id(pb, sel("setString:forType:"), empty, kind) != 0;
            for object in [kind, empty] {
                if !object.is_null() {
                    msg_void(object, sel("release"));
                }
            }
            if !marked {
                return Err(ClipboardError::Failed(
                    "could not mark the clipboard content as concealed".to_string(),
                ));
            }
        }
        let value = alloc_nsstring_from_str(text);
        if value.is_null() {
            return Err(ClipboardError::Failed(
                "failed to allocate NSString for clipboard write".to_string(),
            ));
        }
        let ok = msg_bool_id_id(pb, sel("setString:forType:"), value, plain);
        msg_void(value, sel("release"));
        if ok == 0 {
            return Err(ClipboardError::Failed(
                "NSPasteboard setString:forType: failed".to_string(),
            ));
        }
    }
    Ok(())
}

/// Native macOS clipboard backend powered by `NSPasteboard.generalPasteboard`.
#[derive(Debug, Default)]
pub struct MacOsClipboard;

impl MacOsClipboard {
    /// Creates a new macOS pasteboard handle.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Clipboard for MacOsClipboard {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        let _pool = AutoreleasePool::new();
        let pb = unsafe { general_pasteboard() }?;
        let ptype = unsafe { pasteboard_type_string() }?;
        let ns_str = unsafe { msg_id_id(pb, sel("stringForType:"), ptype) };
        if ns_str.is_null() {
            return Ok(None);
        }
        let c_ptr = unsafe { msg_cstr(ns_str, sel("UTF8String")) };
        if c_ptr.is_null() {
            return Ok(None);
        }
        let text = unsafe { CStr::from_ptr(c_ptr) }
            .to_string_lossy()
            .into_owned();
        Ok(Some(text))
    }

    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        let _pool = AutoreleasePool::new();
        unsafe { replace_text(general_pasteboard()?, text, false) }
    }

    fn write_secret(&mut self, text: &str) -> Result<(), ClipboardError> {
        let _pool = AutoreleasePool::new();
        unsafe { replace_text(general_pasteboard()?, text, true) }
    }

    fn read_html(&mut self) -> Result<Option<String>, ClipboardError> {
        let _pool = AutoreleasePool::new();
        let pb = unsafe { general_pasteboard() }?;
        let ptype = unsafe { alloc_nsstring_from_str("public.html") };
        if ptype.is_null() {
            return Ok(None);
        }
        let ns_str = unsafe { msg_id_id(pb, sel("stringForType:"), ptype) };
        unsafe { msg_void(ptype, sel("release")) };
        if ns_str.is_null() {
            return Ok(None);
        }
        let c_ptr = unsafe { msg_cstr(ns_str, sel("UTF8String")) };
        if c_ptr.is_null() {
            return Ok(None);
        }
        Ok(Some(
            unsafe { CStr::from_ptr(c_ptr) }
                .to_string_lossy()
                .into_owned(),
        ))
    }

    fn write_rich(&mut self, text: &str, html: &str) -> Result<(), ClipboardError> {
        self.write_text(text)?;
        let _pool = AutoreleasePool::new();
        let pb = unsafe { general_pasteboard() }?;
        unsafe {
            let ptype = alloc_nsstring_from_str("public.html");
            let value = alloc_nsstring_from_str(html);
            let ok = !ptype.is_null()
                && !value.is_null()
                && msg_bool_id_id(pb, sel("setString:forType:"), value, ptype) != 0;
            for object in [ptype, value] {
                if !object.is_null() {
                    msg_void(object, sel("release"));
                }
            }
            if !ok {
                return Err(ClipboardError::Failed(
                    "NSPasteboard HTML write failed".to_string(),
                ));
            }
        }
        Ok(())
    }

    fn read_image(&mut self) -> Result<Option<Vec<u8>>, ClipboardError> {
        let _pool = AutoreleasePool::new();
        let pb = unsafe { general_pasteboard() }?;
        Ok(unsafe { pasteboard_png(pb) })
    }

    fn write_image(&mut self, png: &[u8]) -> Result<(), ClipboardError> {
        if !png.starts_with(&crate::clipboard::PNG_SIGNATURE) {
            return Err(ClipboardError::Failed(
                "clipboard image is not PNG data".to_string(),
            ));
        }
        let _pool = AutoreleasePool::new();
        let pb = unsafe { general_pasteboard() }?;
        unsafe {
            let data = ns_data_from_bytes(png);
            if data.is_null() {
                return Err(ClipboardError::Failed(
                    "failed to allocate NSData for clipboard image".to_string(),
                ));
            }
            let _ = msg_isize(pb, sel("clearContents"));
            let ok = msg_bool_id_id(pb, sel("setData:forType:"), data, NSPasteboardTypePNG);
            if ok == 0 {
                return Err(ClipboardError::Failed(
                    "NSPasteboard setData:forType: failed".to_string(),
                ));
            }
        }
        Ok(())
    }
}

/// Read PNG or TIFF from the supplied live NSPasteboard without ever falling
/// back to the general clipboard when the caller passed a drag pasteboard.
pub(crate) unsafe fn pasteboard_png(pb: Id) -> Option<Vec<u8>> {
    unsafe {
        let png = msg_id_id(pb, sel("dataForType:"), NSPasteboardTypePNG);
        if let Some(bytes) = ns_data_to_vec(png) {
            return Some(bytes);
        }
        // Many apps publish only TIFF; re-encode through NSBitmapImageRep.
        let tiff = msg_id_id(pb, sel("dataForType:"), NSPasteboardTypeTIFF);
        if tiff.is_null() {
            return None;
        }
        let rep = msg_id_id(cls("NSBitmapImageRep"), sel("imageRepWithData:"), tiff);
        if rep.is_null() {
            return None;
        }
        // NSBitmapImageFileTypePNG = 4
        let data = msg_id_isize_id(
            rep,
            sel("representationUsingType:properties:"),
            4,
            ptr::null_mut(),
        );
        ns_data_to_vec(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A private pasteboard. The tests never touch the clipboard of the person running them.
    fn with_pasteboard(run: impl FnOnce(Id)) {
        let _pool = AutoreleasePool::new();
        unsafe {
            let pb = msg_id(cls("NSPasteboard"), sel("pasteboardWithUniqueName"));
            assert!(!pb.is_null());
            run(pb);
            msg_void(pb, sel("releaseGlobally"));
        }
    }

    unsafe fn holds(pb: Id, kind: &str) -> bool {
        unsafe {
            let kind = alloc_nsstring_from_str(kind);
            let found = !msg_id_id(pb, sel("stringForType:"), kind).is_null();
            msg_void(kind, sel("release"));
            found
        }
    }

    #[test]
    fn only_a_secret_is_marked_as_concealed_and_the_mark_leaves_with_it() {
        with_pasteboard(|pb| unsafe {
            assert!(replace_text(pb, "plain", false).is_ok());
            assert!(!holds(pb, CONCEALED));

            assert!(replace_text(pb, "fixture-secret", true).is_ok());
            assert!(holds(pb, CONCEALED));
            let text = msg_id_id(pb, sel("stringForType:"), NSPasteboardTypeString);
            let text = CStr::from_ptr(msg_cstr(text, sel("UTF8String")));
            assert_eq!(text.to_bytes(), b"fixture-secret");

            assert!(replace_text(pb, "plain again", false).is_ok());
            assert!(!holds(pb, CONCEALED));
        });
    }
}
