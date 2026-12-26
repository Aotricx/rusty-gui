//! `ISpellChecker` of Windows 8 and later. Words a person teaches it count in every program.
use crate::platform::pictures::com::{Com, Guid, Hresult, Scope, create};
use crate::platform::win32::wide;
use crate::spelling::{
    Checker,
    languages::{Dictionary, Languages},
};
use std::{ffi::c_void, ptr::null_mut, rc::Rc};

const CLSID_FACTORY: Guid = Guid(
    0x7ab3_6653,
    0x1796,
    0x484b,
    [0xbd, 0xfa, 0xe7, 0x4f, 0x1d, 0xb7, 0xc1, 0xdc],
);
const IID_FACTORY: Guid = Guid(
    0x8e01_8a9d,
    0x2415,
    0x4677,
    [0xbf, 0x08, 0x79, 0x4e, 0xa6, 0x1f, 0x94, 0xbb],
);
const S_OK: Hresult = 0;
/// `CORRECTIVE_ACTION_NONE` and `CORRECTIVE_ACTION_DELETE`, a word that is there twice.
const NO_ACTION: u32 = 0;
const DELETE: u32 = 3;
/// `MUI_LANGUAGE_NAME`.
const BY_NAME: u32 = 8;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserPreferredUILanguages(
        flags: u32,
        count: *mut u32,
        names: *mut u16,
        length: *mut u32,
    ) -> i32;
    fn GetUserDefaultLocaleName(name: *mut u16, length: i32) -> i32;
    fn LCIDToLocaleName(id: u32, name: *mut u16, length: i32, flags: u32) -> i32;
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetKeyboardLayoutList(count: i32, layouts: *mut *mut c_void) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
}

/// A name of at most `length` letters, zero included.
fn name(buffer: &[u16], length: i32) -> Option<String> {
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    Some(String::from_utf16_lossy(buffer.get(..length)?)).filter(|n| !n.is_empty())
}

/// The languages Windows speaks to the person in, then those of the region and the keyboards.
fn wanted() -> Vec<String> {
    let mut found = Vec::new();
    let (mut count, mut length) = (0, 0);
    // SAFETY: asked for the length first, and then for as many letters. The names end with a zero
    // each.
    unsafe {
        GetUserPreferredUILanguages(BY_NAME, &mut count, null_mut(), &mut length);
        let mut names = vec![0_u16; length as usize];
        if GetUserPreferredUILanguages(BY_NAME, &mut count, names.as_mut_ptr(), &mut length) != 0 {
            let names = names.split(|c| *c == 0).filter(|n| !n.is_empty());
            found.extend(names.map(String::from_utf16_lossy));
        }
    }
    let mut buffer = [0_u16; 85];
    let room = buffer.len() as i32;
    // SAFETY: the buffer has as many letters as the calls are told.
    unsafe {
        let length = GetUserDefaultLocaleName(buffer.as_mut_ptr(), room);
        found.extend(name(&buffer, length));
        let mut layouts = [null_mut(); 32];
        let count = GetKeyboardLayoutList(layouts.len() as i32, layouts.as_mut_ptr());
        for layout in &layouts[..count.clamp(0, 32) as usize] {
            // The lower half is the language that is typed with it.
            let id = *layout as usize as u32 & 0xffff;
            let length = LCIDToLocaleName(id, buffer.as_mut_ptr(), room, 0);
            found.extend(name(&buffer, length));
        }
    }
    found
}

/// The strings of an `IEnumString`.
fn strings(list: &Com) -> Vec<String> {
    type Next = unsafe extern "system" fn(*mut c_void, u32, *mut *mut u16, *mut u32) -> Hresult;
    let mut found = Vec::new();
    // SAFETY: `Next` is the first method of the interface. Each string is freed once.
    unsafe {
        let next: Next = list.method(3);
        let mut text = null_mut();
        while next(list.0, 1, &mut text, null_mut()) == S_OK && !text.is_null() {
            let length = (0..).take_while(|at| *text.add(*at) != 0).count();
            found.push(String::from_utf16_lossy(std::slice::from_raw_parts(
                text, length,
            )));
            CoTaskMemFree(text.cast());
            text = null_mut();
        }
    }
    found
}

struct System {
    languages: Languages,
    /// Goes last: COM ends for this thread after its objects.
    _com: Scope,
}

pub(super) fn system() -> Option<Box<dyn Checker>> {
    let com = Scope::enter();
    // SAFETY: the class and interface of `spellcheck.h`.
    let factory = Rc::new(unsafe { create(&CLSID_FACTORY, &IID_FACTORY) }.ok()?);
    type Get = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult;
    // SAFETY: `get_SupportedLanguages` is the first method of the factory.
    let installed = unsafe {
        let get: Get = factory.method(3);
        Com::new(|out| get(factory.0, out)).ok()?
    };
    let installed = strings(&installed);
    let open = move |tag: &str| {
        type Create =
            unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> Hresult;
        let tag = wide(tag);
        // SAFETY: `CreateSpellChecker` is the third method. The name ends with a zero.
        let checker = unsafe {
            let create: Create = factory.method(5);
            Com::new(|out| create(factory.0, tag.as_ptr(), out)).ok()?
        };
        Some(Box::new(Words(checker)) as Box<dyn Dictionary>)
    };
    let languages = Languages::new(&wanted(), &installed, Box::new(open))?;
    Some(Box::new(System {
        languages,
        _com: com,
    }))
}

impl Checker for System {
    fn misspelled(&mut self, text: &str) -> Vec<std::ops::Range<usize>> {
        self.languages.misspelled(text)
    }
    fn suggestions(&mut self, text: &str, word: std::ops::Range<usize>) -> Vec<String> {
        self.languages.suggestions(text, word)
    }
    fn learn(&mut self, word: &str) {
        self.languages.learn(word);
    }
    fn ignore(&mut self, word: &str) {
        self.languages.ignore(word);
    }
}

/// `ISpellChecker` for one language.
struct Words(Com);

type Look = unsafe extern "system" fn(*mut c_void, *const u16, *mut *mut c_void) -> Hresult;
type Tell = unsafe extern "system" fn(*mut c_void, *const u16) -> Hresult;

impl Words {
    fn tell(&self, method: usize, word: &str) {
        let word = wide(word);
        // SAFETY: `Add` and `Ignore` take one word that ends with a zero.
        unsafe {
            let tell: Tell = self.0.method(method);
            tell(self.0.0, word.as_ptr());
        }
    }
    fn look(&self, method: usize, word: &str) -> Option<Com> {
        let word = wide(word);
        // SAFETY: `Check` and `Suggest` take a text that ends with a zero and give a list.
        unsafe {
            let look: Look = self.0.method(method);
            Com::new(|out| look(self.0.0, word.as_ptr(), out)).ok()
        }
    }
}

impl Dictionary for Words {
    fn knows(&mut self, word: &str) -> bool {
        type Next = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult;
        type Action = unsafe extern "system" fn(*mut c_void, *mut u32) -> Hresult;
        let Some(errors) = self.look(4, word) else {
            return true;
        };
        // SAFETY: `Next` of `IEnumSpellingError` gives an `ISpellingError` or nothing, whose third
        // property is what to do.
        unsafe {
            let next: Next = errors.method(3);
            let Ok(error) = Com::new(|out| next(errors.0, out)) else {
                return true;
            };
            let ask: Action = error.method(5);
            let mut action = NO_ACTION;
            ask(error.0, &mut action) != S_OK || matches!(action, NO_ACTION | DELETE)
        }
    }
    fn suggest(&mut self, word: &str) -> Vec<String> {
        let list = self.look(5, word);
        // A right word is given back as the only suggestion.
        let mut found = list.map(|list| strings(&list)).unwrap_or_default();
        found.retain(|f| f != word);
        found
    }
    fn learn(&mut self, word: &str) {
        self.tell(6, word);
    }
    fn ignore(&mut self, word: &str) {
        self.tell(7, word);
    }
}
