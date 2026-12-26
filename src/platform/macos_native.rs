//! AppKit desktop integration and CoreText rasterization via the system frameworks.

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call. All of it runs on the main thread.

use super::{dialogs::*, macos::*};
use crate::{DragPhase, DropPayload, Event, Point};
use std::{
    cell::Cell,
    ffi::{CStr, OsStr, c_char, c_void},
    os::unix::ffi::OsStrExt,
    path::PathBuf,
    ptr,
};

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSPasteboardTypeFileURL: Id;
    static NSPasteboardTypeString: Id;
    static NSPasteboardTypePNG: Id;
    static NSPasteboardTypeTIFF: Id;
    static NSPasteboardTypeURL: Id;
}
unsafe extern "C" {
    fn object_getClass(obj: Id) -> Id;
    fn objc_getProtocol(name: *const c_char) -> Id;
    fn class_addProtocol(class: Id, protocol: Id) -> Bool;
}

// All callers pass a live receiver and a selector whose signature matches the cast.
unsafe fn object(receiver: Id, name: &str, arg: Id) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, Id) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(receiver, sel(name), arg) }
}
pub(super) unsafe fn objects(array: Id) -> impl Iterator<Item = Id> {
    let count = unsafe { msg_usize(array, sel("count")) };
    let get: unsafe extern "C" fn(Id, Sel, usize) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    let index = sel("objectAtIndex:");
    (0..count).map(move |i| unsafe { get(array, index, i) })
}
pub(super) unsafe fn string(value: Id) -> Option<String> {
    let bytes = unsafe { msg_id(value, sel("UTF8String")) }.cast::<c_char>();
    if bytes.is_null() {
        return None;
    }
    let length: unsafe extern "C" fn(Id, Sel, usize) -> usize =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    // NSUTF8StringEncoding. Count bytes explicitly to preserve embedded NUL in drops.
    let n = unsafe { length(value, sel("lengthOfBytesUsingEncoding:"), 4) };
    // SAFETY: `NSData` holds `n` bytes there, and its object is alive during the copy.
    Some(
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(bytes.cast(), n) })
            .into_owned(),
    )
}
unsafe fn path(url: Id) -> Option<PathBuf> {
    let p = unsafe { msg_id(url, sel("fileSystemRepresentation")) }.cast::<c_char>();
    if p.is_null() {
        return None;
    }
    // SAFETY: `p` isn't null and points to a text with a zero byte, owned by its living object.
    Some(OsStr::from_bytes(unsafe { CStr::from_ptr(p) }.to_bytes()).into())
}
fn title(text: &str) -> Id {
    unsafe { nsstring(&text.replace('\0', "")) }
}
struct Pool(Id);
impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { msg_void(self.0, sel("drain")) }
    }
}
fn appkit() -> Result<(Pool, Id), String> {
    if unsafe { pthread_main_np() } == 0 {
        return Err("AppKit requires the main thread".into());
    }
    unsafe {
        let pool = Pool(msg_id(cls("NSAutoreleasePool"), sel("new")));
        let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
        if app.is_null() {
            return Err("Cannot initialize AppKit".into());
        }
        register_objc_classes();
        Ok((pool, app))
    }
}

/// What an open panel lets the person do. A folder can be made on the spot, as in a save panel:
/// AppKit leaves the New Folder button out of an open panel unless it is asked for.
fn open_options(kind: DialogKind) -> [(&'static str, bool); 4] {
    let folder = kind == DialogKind::OpenFolder;
    [
        ("setCanChooseFiles:", !folder),
        ("setCanChooseDirectories:", folder),
        ("setCanCreateDirectories:", folder),
        ("setAllowsMultipleSelection:", kind == DialogKind::OpenFiles),
    ]
}

unsafe fn configure_panel(config: &FileDialog, kind: DialogKind) -> Result<Id, String> {
    unsafe {
        let save = kind == DialogKind::SaveFile;
        let p = if save {
            msg_id(cls("NSSavePanel"), sel("savePanel"))
        } else {
            msg_id(cls("NSOpenPanel"), sel("openPanel"))
        };
        if p.is_null() {
            return Err("Cannot create file panel".into());
        }
        if !save {
            for (setter, on) in open_options(kind) {
                msg_void_bool(p, sel(setter), on as Bool);
            }
        } else if let Some(name) = config.safe_default_name() {
            msg_void_id(p, sel("setNameFieldStringValue:"), title(&name));
        }
        if let Some(label) = &config.title {
            msg_void_id(p, sel("setTitle:"), title(label));
        }
        if let Some(dir) = &config.directory {
            let dir = std::path::absolute(dir).map_err(|e| e.to_string())?;
            let url = object(
                cls("NSURL"),
                "fileURLWithPath:",
                title(dir.to_str().ok_or("Invalid directory")?),
            );
            msg_void_id(p, sel("setDirectoryURL:"), url);
        }
        if kind != DialogKind::OpenFolder {
            let types = msg_id(cls("NSMutableArray"), sel("array"));
            for ext in config.filters.iter().flat_map(|f| &f.extensions) {
                let ext = ext.trim_start_matches('.');
                if !ext.is_empty() {
                    msg_void_id(types, sel("addObject:"), title(ext));
                }
            }
            if msg_usize(types, sel("count")) > 0 {
                msg_void_id(p, sel("setAllowedFileTypes:"), types);
            }
        }
        Ok(p)
    }
}

unsafe fn read_panel(p: Id, kind: DialogKind) -> Result<Vec<PathBuf>, String> {
    unsafe {
        if kind == DialogKind::SaveFile {
            Ok(vec![path(msg_id(p, sel("URL"))).ok_or("Missing save URL")?])
        } else {
            objects(msg_id(p, sel("URLs")))
                .map(|url| path(url).ok_or("Invalid file URL".to_string()))
                .collect()
        }
    }
}

pub(super) fn panel(config: &FileDialog, kind: DialogKind) -> Result<Option<Vec<PathBuf>>, String> {
    let (_pool, _) = appkit()?;
    unsafe {
        let p = configure_panel(config, kind)?;
        if msg_usize(p, sel("runModal")) != 1 {
            return Ok(None);
        }
        read_panel(p, kind).map(Some)
    }
}

type PanelDone = Box<dyn FnOnce(Result<Option<Vec<PathBuf>>, String>) + Send>;

struct PanelContext {
    panel: Id,
    kind: DialogKind,
    done: PanelDone,
}

#[repr(C)]
struct BlockDescriptor {
    reserved: usize,
    size: usize,
}

/// Objective-C block literal for `void (^)(NSModalResponse)` carrying one context pointer.
#[repr(C)]
struct PanelBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*mut PanelBlock, isize),
    descriptor: *const BlockDescriptor,
    context: *mut PanelContext,
}

static PANEL_BLOCK_DESCRIPTOR: BlockDescriptor = BlockDescriptor {
    reserved: 0,
    size: size_of::<PanelBlock>(),
};

unsafe extern "C" {
    static _NSConcreteStackBlock: [*const c_void; 0];
}

unsafe extern "C" fn panel_finished(block: *mut PanelBlock, response: isize) {
    // `context` was produced by Box::into_raw in `begin_panel` and AppKit invokes the
    // completion handler exactly once.
    // SAFETY: AppKit runs the handler of a panel once, so the box is taken back once.
    let context = unsafe { Box::from_raw((*block).context) };
    let PanelContext { panel, kind, done } = *context;
    let result = if response == 1 {
        unsafe { read_panel(panel, kind) }.map(Some)
    } else {
        Ok(None)
    };
    unsafe { msg_void(panel, sel("release")) };
    done(result);
}

/// Shows the panel non-modally on the main thread; `done` runs from AppKit's completion
/// handler. Must be called on the main thread.
fn begin_panel(config: &FileDialog, kind: DialogKind, done: PanelDone) {
    let (pool, _) = match appkit() {
        Ok(v) => v,
        Err(e) => return done(Err(e)),
    };
    unsafe {
        let p = match configure_panel(config, kind) {
            Ok(p) => p,
            Err(e) => return done(Err(e)),
        };
        msg_id(p, sel("retain"));
        let context = Box::into_raw(Box::new(PanelContext {
            panel: p,
            kind,
            done,
        }));
        let block = PanelBlock {
            isa: ptr::addr_of!(_NSConcreteStackBlock).cast(),
            flags: 0,
            reserved: 0,
            invoke: panel_finished,
            descriptor: &PANEL_BLOCK_DESCRIPTOR,
            context,
        };
        let begin: unsafe extern "C" fn(Id, Sel, *const PanelBlock) =
            std::mem::transmute(objc_msgSend as *const c_void);
        // AppKit copies the stack block (plain memcpy: no copy/dispose helpers are needed).
        begin(p, sel("beginWithCompletionHandler:"), &block);
    }
    drop(pool);
}

/// Starts a non-blocking panel from any thread, hopping to the main queue when needed.
pub(super) fn begin(config: FileDialog, kind: DialogKind, done: PanelDone) {
    if unsafe { pthread_main_np() } != 0 {
        begin_panel(&config, kind, done);
    } else {
        MacWindowExecutor::defer(move |_| begin_panel(&config, kind, done));
    }
}

extern "C" fn activate(_: Id, _: Sel, sender: Id) {
    unsafe {
        let Some(id) = string(msg_id(sender, sel("representedObject"))) else {
            return;
        };
        let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
        let mut win = msg_id(app, sel("keyWindow"));
        if win.is_null() {
            win = msg_id(app, sel("mainWindow"));
        }
        let mut view = msg_id(win, sel("contentView"));
        // The Dock menu works while no window is key or main.
        if live(view).is_none() {
            view = any_view().unwrap_or(view);
        }
        let Some(state) = live(view) else { return };
        if state.try_borrow().is_ok() {
            dispatch_live_event(view, &Event::MenuAction(id));
        } else {
            // A synchronous context menu can run inside a widget event callback.
            let address = view as usize;
            MacWindowExecutor::defer(move |_| {
                dispatch_live_event(address as Id, &Event::MenuAction(id));
            });
        }
    }
}
/// The AppKit key equivalent and modifier mask for a hint such as `Shift+Cmd+Z`, `Cmd++`
/// or `F5`. A hint without a modifier has none.
fn shortcut(value: &str) -> (String, usize) {
    // The key itself can be `+`: `Cmd++`.
    let (modifiers, key) = match value.strip_suffix('+') {
        Some(rest) if rest.is_empty() || rest.ends_with('+') => {
            (rest.strip_suffix('+').unwrap_or(rest), "+")
        }
        _ => value.rsplit_once('+').unwrap_or(("", value)),
    };
    let mut mask = 0;
    for part in modifiers.split('+') {
        mask |= match part.to_ascii_lowercase().as_str() {
            "shift" => 1 << 17,
            "ctrl" | "control" => 1 << 18,
            "alt" | "option" => 1 << 19,
            "cmd" | "command" | "meta" => 1 << 20,
            _ => 0,
        }
    }
    (key_equivalent(key), mask)
}
/// Named keys become the characters AppKit matches them by.
fn key_equivalent(key: &str) -> String {
    let name = key.to_ascii_lowercase();
    let function = |code: u32| char::from_u32(code).map(String::from).unwrap_or_default();
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        if (1..=35).contains(&n) {
            // NSF1FunctionKey is U+F704 and the rest follow.
            return function(0xF703 + n);
        }
    }
    match name.as_str() {
        "enter" | "return" => "\r".into(),
        "tab" => "\t".into(),
        "space" => " ".into(),
        "esc" | "escape" => "\u{1b}".into(),
        "backspace" => "\u{8}".into(),
        "plus" => "+".into(),
        "minus" => "-".into(),
        "up" | "arrowup" => function(0xF700),
        "down" | "arrowdown" => function(0xF701),
        "left" | "arrowleft" => function(0xF702),
        "right" | "arrowright" => function(0xF703),
        "insert" => function(0xF727),
        "delete" => function(0xF728),
        "home" => function(0xF729),
        "end" => function(0xF72B),
        "pageup" => function(0xF72C),
        "pagedown" => function(0xF72D),
        _ => key.to_lowercase(),
    }
}
unsafe fn menu_item(label: &str, key: &str, action: Sel) -> Id {
    unsafe {
        let init: unsafe extern "C" fn(Id, Sel, Id, Sel, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let item = init(
            msg_id(cls("NSMenuItem"), sel("alloc")),
            sel("initWithTitle:action:keyEquivalent:"),
            title(label),
            action,
            title(key),
        );
        msg_id(item, sel("autorelease"))
    }
}
unsafe fn submenu(label: &str, items: &[NativeMenuItem]) -> Id {
    unsafe { submenu_for(label, items, cls("RustyGuiView"), sel("rustyMenuAction:")) }
}
unsafe fn submenu_for(label: &str, items: &[NativeMenuItem], target: Id, action: Sel) -> Id {
    unsafe {
        let item = menu_item(label, "", ptr::null_mut());
        msg_void_id(
            item,
            sel("setSubmenu:"),
            build_menu_for(label, items, target, action),
        );
        item
    }
}
unsafe fn build_menu(label: &str, items: &[NativeMenuItem]) -> Id {
    unsafe { build_menu_for(label, items, cls("RustyGuiView"), sel("rustyMenuAction:")) }
}
/// Builds an autoreleased `NSMenu` whose actions are sent to `target` with `action`; the
/// chosen item's `representedObject` is its action id as an `NSString`.
///
/// # Safety
/// Main thread only; `target` must outlive the menu (use a class object).
pub(super) unsafe fn build_menu_for(
    label: &str,
    items: &[NativeMenuItem],
    target: Id,
    action_sel: Sel,
) -> Id {
    unsafe {
        let menu = object(
            msg_id(cls("NSMenu"), sel("alloc")),
            "initWithTitle:",
            title(label),
        );
        msg_void_bool(menu, sel("setAutoenablesItems:"), NO);
        let set: unsafe extern "C" fn(Id, Sel, usize) =
            std::mem::transmute(objc_msgSend as *const c_void);
        for item in items {
            let role = match item {
                NativeMenuItem::Action { id, .. } => MenuRole::from_id(id),
                _ => None,
            };
            let row = match (item, role) {
                (
                    NativeMenuItem::Action {
                        label,
                        shortcut: hint,
                        enabled,
                        checked,
                        ..
                    },
                    Some(role),
                ) => {
                    let (key, mask) = shortcut(hint.as_deref().unwrap_or_default());
                    let row = menu_item(label, &key, sel(role_selector(role)));
                    // Application roles go to NSApp; the others travel the responder chain to
                    // the key window and its focused view.
                    let app_target = matches!(
                        role,
                        MenuRole::About
                            | MenuRole::Hide
                            | MenuRole::HideOthers
                            | MenuRole::ShowAll
                            | MenuRole::BringAllToFront
                    );
                    if app_target {
                        let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
                        msg_void_id(row, sel("setTarget:"), app);
                    }
                    msg_void_bool(row, sel("setEnabled:"), *enabled as Bool);
                    set(row, sel("setKeyEquivalentModifierMask:"), mask);
                    set(row, sel("setState:"), usize::from(*checked));
                    row
                }
                (
                    NativeMenuItem::Action {
                        id,
                        label,
                        shortcut: hint,
                        enabled,
                        checked,
                    },
                    None,
                ) => {
                    let (key, mask) = shortcut(hint.as_deref().unwrap_or_default());
                    let row = menu_item(label, &key, action_sel);
                    msg_void_id(row, sel("setTarget:"), target);
                    msg_void_id(row, sel("setRepresentedObject:"), title(id));
                    msg_void_bool(row, sel("setEnabled:"), *enabled as Bool);
                    set(row, sel("setKeyEquivalentModifierMask:"), mask);
                    set(row, sel("setState:"), usize::from(*checked));
                    row
                }
                (NativeMenuItem::Separator, _) => msg_id(cls("NSMenuItem"), sel("separatorItem")),
                (NativeMenuItem::Submenu { label, items }, _) => {
                    submenu_for(label, items, target, action_sel)
                }
            };
            msg_void_id(menu, sel("addItem:"), row);
        }
        msg_id(menu, sel("autorelease"))
    }
}
/// The AppKit action a standard role sends.
fn role_selector(role: MenuRole) -> &'static str {
    match role {
        MenuRole::About => "orderFrontStandardAboutPanel:",
        MenuRole::Hide => "hide:",
        MenuRole::HideOthers => "hideOtherApplications:",
        MenuRole::ShowAll => "unhideAllApplications:",
        MenuRole::Undo => "undo:",
        MenuRole::Redo => "redo:",
        MenuRole::Cut => "cut:",
        MenuRole::Copy => "copy:",
        MenuRole::Paste => "paste:",
        MenuRole::PasteAndMatchStyle => "pasteAsPlainText:",
        MenuRole::Delete => "delete:",
        MenuRole::SelectAll => "selectAll:",
        MenuRole::Minimize => "performMiniaturize:",
        MenuRole::Zoom => "performZoom:",
        MenuRole::BringAllToFront => "arrangeInFront:",
    }
}

/// An editing role chosen from the menu reaches the focused widget as its shortcut.
extern "C" fn edit_role(view: Id, cmd: Sel, _sender: Id) {
    let Some(role) = [
        MenuRole::Undo,
        MenuRole::Redo,
        MenuRole::Cut,
        MenuRole::Copy,
        MenuRole::Paste,
        MenuRole::PasteAndMatchStyle,
        MenuRole::Delete,
        MenuRole::SelectAll,
    ]
    .into_iter()
    .find(|role| sel(role_selector(*role)) == cmd) else {
        return;
    };
    if let Some(event) = role.key_event() {
        dispatch_live_event(view, &event);
    }
}

thread_local! {static DOCK:Cell<Id>=const{Cell::new(ptr::null_mut())};}

/// `applicationDockMenu:` answers the menu set by [`install_dock_menu`].
pub(super) extern "C" fn dock_menu(_delegate: Id, _cmd: Sel, _app: Id) -> Id {
    DOCK.get()
}

/// Replaces the extra items AppKit shows above the standard ones in the Dock icon's menu.
/// Actions arrive as [`Event::MenuAction`] at the key, main or first live window.
pub fn install_dock_menu(menu: &NativeMenu) -> Result<(), String> {
    let (_pool, _) = appkit()?;
    unsafe {
        let built = msg_id(build_menu(&menu.label, &menu.items), sel("retain"));
        let old = DOCK.replace(built);
        if !old.is_null() {
            msg_void(old, sel("release"));
        }
    }
    Ok(())
}

/// Replaces the application's main menu on the main thread.
pub fn install_menu_bar(bar: &NativeMenuBar) -> Result<(), String> {
    let (_pool, app) = appkit()?;
    unsafe {
        let menu = build_menu("", &[]);
        for item in &bar.menus {
            msg_void_id(menu, sel("addItem:"), submenu(&item.label, &item.items));
        }
        msg_void_id(app, sel("setMainMenu:"), menu);
    }
    Ok(())
}
/// Shows a native popup at a top-left logical position in a rusty-gui view.
///
/// # Safety
/// `view` must be a live host NSView on the main thread for the popup's lifetime.
pub unsafe fn show_context_menu(
    view: *mut c_void,
    pos: Point,
    menu: &NativeMenu,
) -> Result<(), String> {
    let (_pool, _) = appkit()?;
    if live(view).is_none() {
        return Err("Unknown content view".into());
    }
    unsafe {
        let zoom = super::macos::zoom_of(view);
        let popup: unsafe extern "C" fn(Id, Sel, Id, NSPoint, Id) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        let p = NSPoint {
            x: f64::from(pos.x) * zoom,
            y: msg_rect(view, sel("bounds")).size.height - f64::from(pos.y) * zoom,
        };
        popup(
            build_menu(&menu.label, &menu.items),
            sel("popUpMenuPositioningItem:atLocation:inView:"),
            ptr::null_mut(),
            p,
            view,
        );
    }
    super::macos::recheck_pointer(view);
    Ok(())
}
thread_local! {static TRAY:Cell<Id>=const{Cell::new(ptr::null_mut())};}
/// Creates or updates the application's retained status item on the main thread.
pub fn install_tray(config: &TrayMenuConfig) -> Result<(), String> {
    let (_pool, _) = appkit()?;
    unsafe {
        let mut item = TRAY.get();
        if item.is_null() {
            let make: unsafe extern "C" fn(Id, Sel, f64) -> Id =
                std::mem::transmute(objc_msgSend as *const c_void);
            item = make(
                msg_id(cls("NSStatusBar"), sel("systemStatusBar")),
                sel("statusItemWithLength:"),
                -1.,
            );
            if item.is_null() {
                return Err("Status bar unavailable".into());
            }
            TRAY.set(msg_id(item, sel("retain")));
        }
        msg_void_id(
            msg_id(item, sel("button")),
            sel("setTitle:"),
            title(&config.title),
        );
        msg_void_id(
            item,
            sel("setMenu:"),
            build_menu(&config.menu.label, &config.menu.items),
        );
    }
    Ok(())
}
/// Removes the installed status item, if present.
pub fn remove_tray() -> Result<(), String> {
    let (_pool, _) = appkit()?;
    let item = TRAY.replace(ptr::null_mut());
    if !item.is_null() {
        unsafe {
            msg_void_id(
                msg_id(cls("NSStatusBar"), sel("systemStatusBar")),
                sel("removeStatusItem:"),
                item,
            );
            msg_void(item, sel("release"));
        }
    }
    Ok(())
}

pub(super) unsafe fn accept_drops(view: Id) {
    unsafe {
        let types = msg_id(cls("NSMutableArray"), sel("array"));
        for ty in [
            NSPasteboardTypeFileURL,
            NSPasteboardTypeString,
            NSPasteboardTypeURL,
            NSPasteboardTypePNG,
            NSPasteboardTypeTIFF,
        ] {
            msg_void_id(types, sel("addObject:"), ty);
        }
        msg_void_id(view, sel("registerForDraggedTypes:"), types);
    }
}
/// Largest dragged image and text taken from another application, in bytes and UTF-16 units.
const MAX_DROP_IMAGE: usize = 64 << 20;
const MAX_DROP_TEXT: usize = 8 << 20;
/// Most files accepted from one drag.
const MAX_DROP_FILES: usize = 4096;

/// Reading a payload can stall (image data is fetched and converted), so only a drop reads it.
fn drag_payload(
    phase: DragPhase,
    read: impl FnOnce() -> Option<DropPayload>,
) -> Option<DropPayload> {
    if phase == DragPhase::Drop {
        read()
    } else {
        None
    }
}
unsafe fn oversized_image(board: Id) -> bool {
    unsafe {
        [NSPasteboardTypePNG, NSPasteboardTypeTIFF]
            .into_iter()
            .any(|ty| {
                let data = object(board, "dataForType:", ty);
                !data.is_null() && msg_usize(data, sel("length")) > MAX_DROP_IMAGE
            })
    }
}
unsafe fn dragged_text(board: Id, ty: Id) -> Option<String> {
    unsafe {
        let value = object(board, "stringForType:", ty);
        if value.is_null() || msg_usize(value, sel("length")) > MAX_DROP_TEXT {
            return None;
        }
        string(value)
    }
}
unsafe fn payload(board: Id) -> Option<DropPayload> {
    unsafe {
        let files: Vec<_> = objects(msg_id(board, sel("pasteboardItems")))
            .filter_map(|item| {
                let value = object(item, "stringForType:", NSPasteboardTypeFileURL);
                if value.is_null() {
                    return None;
                }
                let url = object(cls("NSURL"), "URLWithString:", value);
                let is_file: unsafe extern "C" fn(Id, Sel) -> Bool =
                    std::mem::transmute(objc_msgSend as *const c_void);
                if is_file(url, sel("isFileURL")) == NO {
                    return None;
                }
                path(url)
            })
            .take(MAX_DROP_FILES)
            .collect();
        if files.is_empty() {
            let png = if oversized_image(board) {
                None
            } else {
                crate::clipboard::macos::pasteboard_png(board)
            };
            png.filter(|png| png.len() <= MAX_DROP_IMAGE)
                .map(DropPayload::Png)
                .or_else(|| {
                    dragged_text(board, NSPasteboardTypeURL)
                        .or_else(|| dragged_text(board, NSPasteboardTypeString))
                        .map(DropPayload::Text)
                })
        } else {
            Some(DropPayload::Files(files))
        }
    }
}
fn drag(view: Id, info: Id, phase: DragPhase) -> bool {
    unsafe {
        let point = msg_point_from_view(
            view,
            sel("convertPoint:fromView:"),
            msg_point(info, sel("draggingLocation")),
            ptr::null_mut(),
        );
        let zoom = super::macos::zoom_of(view);
        let pos = Point::new(
            (point.x / zoom) as f32,
            ((msg_rect(view, sel("bounds")).size.height - point.y) / zoom) as f32,
        );
        let payload = drag_payload(phase, || payload(msg_id(info, sel("draggingPasteboard"))));
        dispatch_live_event(
            view,
            &Event::FileDrop {
                phase,
                pos,
                payload,
            },
        )
    }
}
extern "C" fn dragging(view: Id, cmd: Sel, info: Id) -> usize {
    let phase = if cmd == sel("draggingEntered:") {
        DragPhase::Enter
    } else {
        DragPhase::Hover
    };
    usize::from(drag(view, info, phase))
        & unsafe { msg_usize(info, sel("draggingSourceOperationMask")) }
}
extern "C" fn exited(view: Id, _: Sel, info: Id) {
    drag(view, info, DragPhase::Leave);
}
extern "C" fn perform(view: Id, _: Sel, info: Id) -> Bool {
    drag(view, info, DragPhase::Drop) as Bool
}

pub(super) fn register(view: Id, bool_arg: &CStr) {
    unsafe {
        // Use a class target so NSMenuItem's weak target never dangles.
        class_addMethod(
            object_getClass(view),
            sel("rustyMenuAction:"),
            activate as *const c_void,
            c"v@:@".as_ptr(),
        );
        for role in [
            MenuRole::Undo,
            MenuRole::Redo,
            MenuRole::Cut,
            MenuRole::Copy,
            MenuRole::Paste,
            MenuRole::PasteAndMatchStyle,
            MenuRole::Delete,
            MenuRole::SelectAll,
        ] {
            class_addMethod(
                view,
                sel(role_selector(role)),
                edit_role as *const c_void,
                c"v@:@".as_ptr(),
            );
        }
        let protocol = objc_getProtocol(c"NSDraggingDestination".as_ptr());
        if !protocol.is_null() {
            class_addProtocol(view, protocol);
        }
        for name in ["draggingEntered:", "draggingUpdated:"] {
            class_addMethod(view, sel(name), dragging as *const c_void, c"Q@:@".as_ptr());
        }
        class_addMethod(
            view,
            sel("draggingExited:"),
            exited as *const c_void,
            c"v@:@".as_ptr(),
        );
        class_addMethod(
            view,
            sel("performDragOperation:"),
            perform as *const c_void,
            bool_arg.as_ptr(),
        );
    }
}

// Core Foundation create-rule references are scoped to one rasterization. The
// bitmap owns its pixels independently once the graphics context is released.
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Id);
    fn CFStringCreateWithBytes(
        allocator: Id,
        bytes: *const u8,
        count: isize,
        encoding: u32,
        external: u8,
    ) -> Id;
    fn CFDictionaryCreate(
        allocator: Id,
        keys: *const Id,
        values: *const Id,
        count: isize,
        key_callbacks: Id,
        value_callbacks: Id,
    ) -> Id;
    fn CFAttributedStringCreate(allocator: Id, string: Id, attributes: Id) -> Id;
    fn CFURLCopyFileSystemPath(url: Id, style: isize) -> Id;
    fn CFStringGetCString(string: Id, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
}
#[repr(C)]
struct CFRange {
    location: isize,
    length: isize,
}
#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontAttributeName: Id;
    static kCTForegroundColorAttributeName: Id;
    static kCTFontURLAttribute: Id;
    fn CTFontCreateForString(current: Id, string: Id, range: CFRange) -> Id;
    fn CTFontCopyAttribute(font: Id, attribute: Id) -> Id;
    fn CTFontCreateWithName(name: Id, size: f64, matrix: Id) -> Id;
    fn CTLineCreateWithAttributedString(text: Id) -> Id;
    fn CTLineGetTypographicBounds(
        line: Id,
        ascent: *mut f64,
        descent: *mut f64,
        leading: *mut f64,
    ) -> f64;
    fn CTLineDraw(line: Id, context: Id);
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: Id;
    fn CGColorSpaceCreateWithName(name: Id) -> Id;
    fn CGColorCreate(space: Id, components: *const f64) -> Id;
    fn CGBitmapContextCreate(
        data: Id,
        width: usize,
        height: usize,
        bits: usize,
        stride: usize,
        space: Id,
        info: u32,
    ) -> Id;
    fn CGContextSetTextPosition(context: Id, x: f64, y: f64);
}
struct Owned(Id);
impl Owned {
    unsafe fn new(id: Id) -> Option<Self> {
        (!id.is_null()).then_some(Self(id))
    }
    fn text(value: &str) -> Option<Self> {
        unsafe {
            Self::new(CFStringCreateWithBytes(
                ptr::null_mut(),
                value.as_ptr(),
                value.len() as isize,
                0x08000100,
                0,
            ))
        }
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

/// File path of the font CoreText would cascade to for `ch` (`CTFontCreateForString`),
/// used to seed the system font fallback chain.
pub(crate) fn font_path_for_char(ch: char) -> Option<String> {
    let mut utf8 = [0u8; 4];
    let text = ch.encode_utf8(&mut utf8);
    unsafe {
        let name = Owned::text("HelveticaNeue")?;
        let base = Owned::new(CTFontCreateWithName(name.0, 12., ptr::null_mut()))?;
        let string = Owned::text(text)?;
        let range = CFRange {
            location: 0,
            length: ch.len_utf16() as isize,
        };
        let fallback = Owned::new(CTFontCreateForString(base.0, string.0, range))?;
        let url = Owned::new(CTFontCopyAttribute(fallback.0, kCTFontURLAttribute))?;
        let path = Owned::new(CFURLCopyFileSystemPath(url.0, 0))?;
        let mut buf = [0 as c_char; 1024];
        if CFStringGetCString(path.0, buf.as_mut_ptr(), buf.len() as isize, 0x08000100) == 0 {
            return None;
        }
        CStr::from_ptr(buf.as_ptr())
            .to_str()
            .ok()
            .map(str::to_owned)
    }
}

pub(crate) fn rasterize(
    text: &str,
    px: f32,
    weight: crate::FontWeight,
    ink: [u8; 3],
    face: Option<&str>,
) -> Option<crate::font::GlyphBitmap> {
    use crate::{FontWeight, font::GlyphBitmap, scene::ImageData};
    if !(1.0..=2048.).contains(&px) || text.is_empty() || text.len() > 32768 {
        return None;
    }
    let null = ptr::null_mut();
    unsafe {
        let name = Owned::text(face.unwrap_or(match weight {
            FontWeight::Regular => "HelveticaNeue",
            FontWeight::Medium => "HelveticaNeue-Medium",
            FontWeight::SemiBold | FontWeight::Bold => "HelveticaNeue-Bold",
        }))?;
        let font = Owned::new(CTFontCreateWithName(name.0, px.into(), null))?;
        let space = Owned::new(CGColorSpaceCreateWithName(kCGColorSpaceSRGB))?;
        let [r, g, b] = ink.map(|v| f64::from(v) / 255.);
        let color = Owned::new(CGColorCreate(space.0, [r, g, b, 1.].as_ptr()))?;
        let string = Owned::text(text)?;
        // Borrowed keys and values remain alive through CTLineDraw.
        let attrs = Owned::new(CFDictionaryCreate(
            null,
            [kCTFontAttributeName, kCTForegroundColorAttributeName].as_ptr(),
            [font.0, color.0].as_ptr(),
            2,
            null,
            null,
        ))?;
        let attributed = Owned::new(CFAttributedStringCreate(null, string.0, attrs.0))?;
        let line = Owned::new(CTLineCreateWithAttributedString(attributed.0))?;
        let (mut ascent, mut descent) = (0., 0.);
        let advance =
            CTLineGetTypographicBounds(line.0, &mut ascent, &mut descent, ptr::null_mut());
        if !advance.is_finite() || advance <= 0. {
            return None;
        }
        // Allow overhanging ink and accents on all sides of typographic bounds.
        let pad = (f64::from(px) * 0.25).ceil();
        let width = (advance.ceil() + 2. * pad) as u32;
        let height = (ascent.ceil() + descent.ceil() + 2. * pad) as u32;
        let len = ImageData::byte_len(width, height).filter(|&n| n <= 32 * 1024 * 1024)?;
        let mut rgba = vec![0u8; len];
        // kCGBitmapByteOrder32Big | kCGImageAlphaPremultipliedLast
        let context = Owned::new(CGBitmapContextCreate(
            rgba.as_mut_ptr().cast(),
            width as usize,
            height as usize,
            8,
            width as usize * 4,
            space.0,
            0x4001,
        ))?;
        CGContextSetTextPosition(context.0, pad, descent.ceil() + pad);
        CTLineDraw(line.0, context.0);
        drop(context);
        for pixel in rgba.chunks_exact_mut(4) {
            let alpha = u32::from(pixel[3]);
            if alpha != 0 && alpha != 255 {
                for c in &mut pixel[..3] {
                    *c = ((u32::from(*c) * 255 + alpha / 2) / alpha).min(255) as u8;
                }
            }
        }
        Some(GlyphBitmap::Color {
            width,
            height,
            bearing_x: -(pad as i32),
            bearing_y: (pad + ascent.ceil()) as i32,
            advance: advance as f32,
            rgba: std::sync::Arc::new(ImageData::new(width, height, rgba)?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_hints_parse_plus_named_keys_and_bare_keys() {
        const SHIFT: usize = 1 << 17;
        const CMD: usize = 1 << 20;
        for (hint, key, mask) in [
            ("Cmd+S", "s", CMD),
            ("Shift+Cmd+Z", "z", SHIFT | CMD),
            ("Cmd++", "+", CMD),
            ("+", "+", 0),
            ("F5", "\u{f708}", 0),
            ("Cmd+F12", "\u{f70f}", CMD),
            ("F", "f", 0),
            ("Cmd+Enter", "\r", CMD),
            ("Escape", "\u{1b}", 0),
            ("", "", 0),
        ] {
            assert_eq!(shortcut(hint), (key.to_string(), mask), "{hint}");
        }
    }

    #[test]
    fn a_new_folder_can_be_made_where_a_folder_is_chosen() {
        let on = |kind| {
            open_options(kind)
                .into_iter()
                .filter_map(|(setter, on)| on.then_some(setter))
                .collect::<Vec<_>>()
        };
        let folder = on(DialogKind::OpenFolder);
        assert_eq!(
            folder,
            ["setCanChooseDirectories:", "setCanCreateDirectories:"]
        );
        assert_eq!(on(DialogKind::OpenFile), ["setCanChooseFiles:"]);
    }

    #[test]
    fn only_a_drop_reads_the_dragged_payload() {
        let mut reads = 0;
        for phase in [
            DragPhase::Enter,
            DragPhase::Hover,
            DragPhase::Leave,
            DragPhase::Drop,
        ] {
            drag_payload(phase, || {
                reads += 1;
                None
            });
        }
        assert_eq!(reads, 1);
    }

    #[test]
    fn private_pasteboard_preserves_file_order_spaces_unicode_and_text() {
        // Exercise AppKit conversions without reading or replacing the general clipboard.
        unsafe {
            let _pool = Pool(msg_id(cls("NSAutoreleasePool"), sel("new")));
            let board = msg_id(cls("NSPasteboard"), sel("pasteboardWithUniqueName"));
            assert!(!board.is_null());
            let put: unsafe extern "C" fn(Id, Sel, Id, Id) -> Bool =
                std::mem::transmute(objc_msgSend as *const c_void);
            let write: unsafe extern "C" fn(Id, Sel, Id) -> Bool =
                std::mem::transmute(objc_msgSend as *const c_void);
            let files = msg_id(cls("NSMutableArray"), sel("array"));
            for url in ["file:///tmp/a%20b.txt", "file:///tmp/%E7%95%8C.txt"] {
                let item = msg_id(cls("NSPasteboardItem"), sel("new"));
                assert_eq!(
                    put(
                        item,
                        sel("setString:forType:"),
                        title(url),
                        NSPasteboardTypeFileURL
                    ),
                    YES
                );
                msg_void_id(files, sel("addObject:"), item);
                msg_void(item, sel("release"));
            }
            msg_usize(board, sel("clearContents"));
            assert_eq!(write(board, sel("writeObjects:"), files), YES);
            let paths = payload(board);
            msg_usize(board, sel("clearContents"));
            assert_eq!(
                put(
                    board,
                    sel("setString:forType:"),
                    title("hello 世界"),
                    NSPasteboardTypeString
                ),
                YES
            );
            let text = payload(board);
            msg_usize(board, sel("clearContents"));
            let data: unsafe extern "C" fn(Id, Sel, *const u8, usize) -> Id =
                std::mem::transmute(objc_msgSend as *const c_void);
            let bytes = crate::clipboard::PNG_SIGNATURE;
            let image = data(
                cls("NSData"),
                sel("dataWithBytes:length:"),
                bytes.as_ptr(),
                bytes.len(),
            );
            assert_eq!(
                put(board, sel("setData:forType:"), image, NSPasteboardTypePNG),
                YES
            );
            assert_eq!(payload(board), Some(DropPayload::Png(bytes.to_vec())));
            msg_void(board, sel("releaseGlobally"));
            assert_eq!(
                paths,
                Some(DropPayload::Files(vec![
                    "/tmp/a b.txt".into(),
                    "/tmp/界.txt".into()
                ]))
            );
            assert_eq!(text, Some(DropPayload::Text("hello 世界".into())));
        }
    }
}
