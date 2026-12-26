//! Enchant, which knows every dictionary of the desktop and shares learned words with its other
//! programs, else Hunspell with the dictionaries in its folders. Both are loaded when they are
//! installed. Without them no word is checked.
use crate::platform::synth::dl::dynamic_api;
use crate::spelling::{
    Checker,
    languages::{Dictionary, Languages},
};
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    fs,
    io::Write,
    path::{Path, PathBuf},
    rc::Rc,
};

pub(super) fn system() -> Option<Box<dyn Checker>> {
    let wanted = wanted(|name| std::env::var(name).ok());
    enchant(&wanted).or_else(|| hunspell(&wanted, &folders()))
}

/// The languages of the environment, the first one first.
fn wanted(variable: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for name in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LC_CTYPE", "LANG"] {
        for tag in variable(name).unwrap_or_default().split(':') {
            let tag = tag.split(['.', '@']).next().unwrap_or_default();
            if !matches!(tag, "" | "C" | "POSIX") && !found.iter().any(|f| f == tag) {
                found.push(tag.to_owned());
            }
        }
    }
    if found.is_empty() {
        found.push("en_US".into());
    }
    found
}

fn text(at: *const c_char) -> Option<String> {
    // SAFETY: the libraries hand out strings that end with a zero byte, or null.
    (!at.is_null()).then(|| unsafe { CStr::from_ptr(at) }.to_string_lossy().into_owned())
}
/// The strings of a list with `count` entries.
fn list(at: *mut *mut c_char, count: usize) -> Vec<String> {
    if at.is_null() {
        return Vec::new();
    }
    // SAFETY: the library says how many strings the list has.
    let all = (0..count).map(|i| unsafe { *at.add(i) });
    all.filter_map(|word| text(word)).collect()
}

// ---- Enchant ----

type Describe =
    extern "C" fn(*const c_char, *const c_char, *const c_char, *const c_char, *mut c_void);

dynamic_api! {
    struct EnchantApi in [c"libenchant-2.so.2", c"libenchant-2.so"] {
        enchant_broker_init: fn() -> *mut c_void;
        enchant_broker_list_dicts: fn(*mut c_void, Describe, *mut c_void);
        enchant_broker_request_dict: fn(*mut c_void, *const c_char) -> *mut c_void;
        enchant_dict_check: fn(*mut c_void, *const c_char, isize) -> c_int;
        enchant_dict_suggest: fn(*mut c_void, *const c_char, isize, *mut usize) -> *mut *mut c_char;
        enchant_dict_free_string_list: fn(*mut c_void, *mut *mut c_char);
        enchant_dict_add: fn(*mut c_void, *const c_char, isize);
        enchant_dict_add_to_session: fn(*mut c_void, *const c_char, isize);
    }
}

extern "C" fn note(
    tag: *const c_char,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    to: *mut c_void,
) {
    // SAFETY: `to` is the list that `enchant` gave with this function, used while that call runs.
    let names = unsafe { &mut *to.cast::<Vec<String>>() };
    names.extend(text(tag).filter(|tag| !names.contains(tag)));
}

struct EnchantDictionary {
    api: Rc<EnchantApi>,
    dict: *mut c_void,
}

fn enchant(wanted: &[String]) -> Option<Box<dyn Checker>> {
    let api = Rc::new(EnchantApi::load().ok()?);
    // SAFETY: has no arguments. The broker lives as long as the program.
    let broker = unsafe { (api.enchant_broker_init)() };
    if broker.is_null() {
        return None;
    }
    let mut installed: Vec<String> = Vec::new();
    let names = (&raw mut installed).cast();
    // SAFETY: `note` takes the list only during this call.
    unsafe { (api.enchant_broker_list_dicts)(broker, note, names) };
    let open = move |tag: &str| {
        let tag = CString::new(tag).ok()?;
        // SAFETY: the broker is open and the name ends with a zero byte.
        let dict = unsafe { (api.enchant_broker_request_dict)(broker, tag.as_ptr()) };
        let api = api.clone();
        (!dict.is_null()).then(|| Box::new(EnchantDictionary { api, dict }) as Box<dyn Dictionary>)
    };
    let checker = Languages::new(wanted, &installed, Box::new(open))?;
    Some(Box::new(checker))
}

// SAFETY, for every call below: the dictionary stays open as long as the broker, and a word is
// given with its length in bytes.
impl Dictionary for EnchantDictionary {
    fn knows(&mut self, word: &str) -> bool {
        let at = word.as_ptr().cast();
        // More than zero is a wrong word, less is a fault of the dictionary.
        unsafe { (self.api.enchant_dict_check)(self.dict, at, word.len() as isize) <= 0 }
    }
    fn suggest(&mut self, word: &str) -> Vec<String> {
        let mut count = 0;
        let (at, length) = (word.as_ptr().cast(), word.len() as isize);
        unsafe {
            let words = (self.api.enchant_dict_suggest)(self.dict, at, length, &mut count);
            let found = list(words, count);
            if !words.is_null() {
                (self.api.enchant_dict_free_string_list)(self.dict, words);
            }
            found
        }
    }
    fn learn(&mut self, word: &str) {
        let at = word.as_ptr().cast();
        unsafe { (self.api.enchant_dict_add)(self.dict, at, word.len() as isize) };
    }
    fn ignore(&mut self, word: &str) {
        let at = word.as_ptr().cast();
        unsafe { (self.api.enchant_dict_add_to_session)(self.dict, at, word.len() as isize) };
    }
}

// ---- Hunspell ----

dynamic_api! {
    struct HunspellApi in [
        c"libhunspell-1.7.so.0", c"libhunspell-1.7.so", c"libhunspell-1.6.so.0", c"libhunspell.so"
    ] {
        Hunspell_create: fn(*const c_char, *const c_char) -> *mut c_void;
        Hunspell_spell: fn(*mut c_void, *const c_char) -> c_int;
        Hunspell_get_dic_encoding: fn(*mut c_void) -> *mut c_char;
        Hunspell_suggest: fn(*mut c_void, *mut *mut *mut c_char, *const c_char) -> c_int;
        Hunspell_free_list: fn(*mut c_void, *mut *mut *mut c_char, c_int);
        Hunspell_add: fn(*mut c_void, *const c_char) -> c_int;
    }
}

unsafe extern "C" {
    fn iconv_open(to: *const c_char, from: *const c_char) -> *mut c_void;
    fn iconv(
        with: *mut c_void,
        from: *mut *mut c_char,
        left: *mut usize,
        to: *mut *mut c_char,
        room: *mut usize,
    ) -> usize;
    fn iconv_close(with: *mut c_void) -> c_int;
}

/// `text` in another encoding, or `None` when it has a letter that is not in there.
fn recode(text: &[u8], from: &CStr, to: &CStr) -> Option<Vec<u8>> {
    // SAFETY: both names end with a zero byte.
    let with = unsafe { iconv_open(to.as_ptr(), from.as_ptr()) };
    if with as isize == -1 {
        return None;
    }
    let mut out = vec![0_u8; text.len() * 4 + 4];
    let (mut input, mut left) = (text.as_ptr().cast_mut().cast(), text.len());
    let (mut output, mut room) = (out.as_mut_ptr().cast(), out.len());
    // SAFETY: the pointers and lengths are those of the two buffers. The input is only read.
    let bad = unsafe { iconv(with, &mut input, &mut left, &mut output, &mut room) };
    // SAFETY: opened above.
    unsafe { iconv_close(with) };
    out.truncate(out.len() - room);
    (bad == 0).then_some(out)
}

struct HunspellDictionary {
    api: Rc<HunspellApi>,
    dict: *mut c_void,
    encoding: CString,
    /// Where the `hunspell` program keeps the words a person taught it.
    learned: Option<PathBuf>,
}

fn folders() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let own = std::env::var_os("DICPATH").unwrap_or_default();
    let own = std::env::split_paths(&own).filter(|p| p.is_absolute());
    own.chain(home.map(|h| h.join(".local/share/hunspell")))
        .chain(["/usr/share/hunspell", "/usr/share/myspell"].map(PathBuf::from))
        .chain(["/usr/share/myspell/dicts", "/usr/local/share/hunspell"].map(PathBuf::from))
        .collect()
}

fn hunspell(wanted: &[String], folders: &[PathBuf]) -> Option<Box<dyn Checker>> {
    let api = Rc::new(HunspellApi::load().ok()?);
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for entry in folders
        .iter()
        .filter_map(|f| fs::read_dir(f).ok())
        .flatten()
    {
        let Some(path) = entry.ok().map(|e| e.path()) else {
            continue;
        };
        // Hyphenation has its own files there: `hyph_en_US.dic`, which have no `.aff`.
        let is_dictionary = path.extension().is_some_and(|e| e == "dic");
        let name = path.file_stem().and_then(|n| n.to_str());
        if let Some(name) = name.filter(|_| is_dictionary && path.with_extension("aff").exists()) {
            if !files.iter().any(|(have, _)| have == name) {
                files.push((name.to_owned(), path.clone()));
            }
        }
    }
    files.sort();
    let names: Vec<_> = files.iter().map(|(name, _)| name.clone()).collect();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let open = move |tag: &str| {
        let path = &files.iter().find(|(name, _)| name == tag)?.1;
        let learned = home.as_ref().map(|h| h.join(format!(".hunspell_{tag}")));
        let own = HunspellDictionary::open(api.clone(), path, learned)?;
        Some(Box::new(own) as Box<dyn Dictionary>)
    };
    let checker = Languages::new(wanted, &names, Box::new(open))?;
    Some(Box::new(checker))
}

// SAFETY, for every call below: the dictionary is never closed, and every string ends with a zero
// byte.
impl HunspellDictionary {
    fn open(api: Rc<HunspellApi>, dic: &Path, learned: Option<PathBuf>) -> Option<Self> {
        use std::os::unix::ffi::OsStrExt;
        let words = CString::new(dic.as_os_str().as_bytes()).ok()?;
        let rules = CString::new(dic.with_extension("aff").as_os_str().as_bytes()).ok()?;
        let dict = unsafe { (api.Hunspell_create)(rules.as_ptr(), words.as_ptr()) };
        if dict.is_null() {
            return None;
        }
        let encoding = unsafe { (api.Hunspell_get_dic_encoding)(dict) };
        // The oldest dictionaries write it as `ISO8859-1` or `microsoft-cp1251`.
        let encoding = text(encoding)?.replace("microsoft-", "");
        let mut own = Self {
            api,
            dict,
            encoding: CString::new(encoding).ok()?,
            learned,
        };
        let taught = own
            .learned
            .as_ref()
            .and_then(|p| fs::read_to_string(p).ok());
        for word in taught.unwrap_or_default().lines() {
            own.ignore(word.trim());
        }
        Some(own)
    }
    /// `word` as the dictionary writes it.
    fn written(&self, word: &str) -> Option<CString> {
        CString::new(recode(word.as_bytes(), c"UTF-8", &self.encoding)?).ok()
    }
}
impl Dictionary for HunspellDictionary {
    fn knows(&mut self, word: &str) -> bool {
        let written = self.written(word);
        written.is_some_and(|w| unsafe { (self.api.Hunspell_spell)(self.dict, w.as_ptr()) != 0 })
    }
    fn suggest(&mut self, word: &str) -> Vec<String> {
        let Some(word) = self.written(word) else {
            return Vec::new();
        };
        let mut words = std::ptr::null_mut();
        let mut found = Vec::new();
        unsafe {
            let count = (self.api.Hunspell_suggest)(self.dict, &mut words, word.as_ptr());
            for i in 0..count.max(0) as usize {
                let word = CStr::from_ptr(*words.add(i)).to_bytes();
                let word = recode(word, &self.encoding, c"UTF-8");
                found.extend(word.and_then(|w| String::from_utf8(w).ok()));
            }
            (self.api.Hunspell_free_list)(self.dict, &mut words, count);
        }
        found
    }
    fn learn(&mut self, word: &str) {
        self.ignore(word);
        let Some(path) = &self.learned else { return };
        let file = fs::OpenOptions::new().create(true).append(true).open(path);
        let kept = file.and_then(|mut file| writeln!(file, "{word}"));
        if let Err(error) = kept {
            eprintln!("rusty-gui: the learned word was not kept: {error}");
        }
    }
    fn ignore(&mut self, word: &str) {
        if let Some(word) = self.written(word).filter(|w| !w.is_empty()) {
            unsafe { (self.api.Hunspell_add)(self.dict, word.as_ptr()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_languages_of_the_environment_count_in_their_order() {
        let set = |name: &str| match name {
            "LANGUAGE" => Some("de_AT:de:en".to_owned()),
            "LANG" => Some("de_AT.UTF-8".to_owned()),
            _ => None,
        };
        assert_eq!(wanted(set), ["de_AT", "de", "en"]);
        assert_eq!(wanted(|_| Some("C.UTF-8".into())), ["en_US"]);
    }

    /// Hunspell alone, with a small dictionary in an old encoding and a learned word on disk.
    #[test]
    fn hunspell_reads_an_old_dictionary_and_keeps_learned_words() {
        let folder = std::env::temp_dir().join(format!("rusty-gui-words-{}", std::process::id()));
        let dic = folder.join("de_XX.dic");
        let learned = folder.join("learned");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("de_XX.aff"), b"SET ISO8859-1\nTRY enr\xfc\n").unwrap();
        fs::write(&dic, b"2\nB\xfcro\nmorgen\n").unwrap();
        let Ok(api) = HunspellApi::load().map(Rc::new) else {
            eprintln!("not run: Hunspell is not installed here");
            fs::remove_dir_all(&folder).unwrap();
            return;
        };
        let open = || HunspellDictionary::open(api.clone(), &dic, Some(learned.clone()));
        let mut words = open().expect("opens");
        assert!(words.knows("Büro") && !words.knows("Büroo") && !words.knows("会議"));
        assert_eq!(words.suggest("Büroo"), ["Büro"]);
        words.learn("Größe");
        assert!(words.knows("Größe"));
        assert!(open().expect("opens again").knows("Größe"));
        fs::remove_dir_all(&folder).unwrap();
    }
}
