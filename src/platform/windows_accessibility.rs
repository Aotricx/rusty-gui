//! Windows UI Automation (UIA) provider for the Win32 host.
//!
//! The pure mapping (roles, patterns, properties, navigation, events) lives in
//! [`crate::accessibility::uia`] and is unit-tested on every OS. This file contains only the COM
//! plumbing: hand-written vtables for the UIA provider interfaces, `VARIANT` / `BSTR` /
//! `SAFEARRAY` handling through OleAut32, and the UIA client-API calls that raise events.
//!
//! # Design
//!
//! * **Thin providers.** A provider object stores only the window handle and a [`WidgetId`]. Every
//!   call looks the node up in the *current* [`AccessibilityTree`] snapshot, so nothing dangles
//!   when widgets disappear; a missing node yields `UIA_E_ELEMENTNOTAVAILABLE`.
//! * **One object, many interfaces.** The object starts with an array of vtable pointers, one per
//!   COM interface. An interface pointer is the address of its slot, and `this - slot` recovers the
//!   object, so `QueryInterface`, `AddRef` and `Release` share one reference count.
//! * **Threading.** Providers declare `ServerSideProvider | UseComThreading`. The window thread
//!   joins a single-threaded apartment and pumps messages, so UIA calls arrive on that thread
//!   while it waits in `GetMessageW`. Snapshot state is thread-local, which makes any call from a
//!   foreign thread fail safely with `UIA_E_ELEMENTNOTAVAILABLE`.
//! * **Actions are queued.** Pattern methods never touch the widget tree. They validate against the
//!   snapshot, queue an [`AccessAction`] and post `WM_APP + 1` to the window, which performs it
//!   with the same routing as keyboard and pointer input. This keeps UIA re-entrancy away from the
//!   host's `RefCell` borrows.
//! * **Events.** After each layout the host calls [`update`], which diffs the new snapshot against
//!   the previous one ([`events_for`]) and raises UIA events outside any borrow, only when a UIA
//!   client is listening.
//!
//! Coordinates assume the host's 1:1 logical-to-physical pixel mapping (`scale = 1`).
use crate::accessibility::uia::{
    self, NavigateDirection, NotificationProcessing, PROVIDER_OPTIONS, PropValue, StructureChange,
    UIA_ROOT_OBJECT_ID, UiaError, UiaEvent, events_for, pattern,
};
use crate::{
    AccessAction, AccessActionKind, AccessibilityNode, AccessibilityTree, LayoutNode, WidgetId,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};

mod grid;
mod text;

type Handle = *mut c_void;
type Hresult = i32;

/// Private message asking the window to perform queued assistive-technology actions.
pub(in crate::platform) const WM_AX_ACTION: u32 = 0x8003; // WM_APP + 3, following WM_WAKE and WM_DEFER

const S_OK: Hresult = uia::S_OK;
const E_INVALIDARG: Hresult = uia::E_INVALIDARG;
const E_NOINTERFACE: Hresult = 0x8000_4002_u32 as i32;
const UNAVAILABLE: Hresult = uia::UIA_E_ELEMENTNOTAVAILABLE;

const VT_I4: u16 = 3;
const VT_R8: u16 = 5;
const VT_BSTR: u16 = 8;
const VT_BOOL: u16 = 11;
const VT_UNKNOWN: u16 = 13;
const VARIANT_TRUE: i16 = -1;
/// `NotificationKind_Other`.
const NOTIFICATION_KIND_OTHER: i32 = uia::NOTIFICATION_KIND_OTHER;

// ---------------------------------------------------------------------------------------------
// FFI types and declarations
// ---------------------------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    Guid { d1, d2, d3, d4 }
}

const IID_UNKNOWN: Guid = guid(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const IID_SIMPLE: Guid = guid(
    0xd6dd68d1,
    0x86fd,
    0x4332,
    [0x86, 0x66, 0x9a, 0xbe, 0xde, 0xa2, 0xd2, 0x4c],
);
const IID_FRAGMENT: Guid = guid(
    0xf7063da8,
    0x8359,
    0x439c,
    [0x92, 0x97, 0xbb, 0xc5, 0x29, 0x9a, 0x7d, 0x87],
);
const IID_FRAGMENT_ROOT: Guid = guid(
    0x620ce2a5,
    0xab8f,
    0x40a9,
    [0x86, 0xcb, 0xde, 0x3c, 0x75, 0x59, 0x9b, 0x58],
);
const IID_INVOKE: Guid = guid(
    0x54fcb24b,
    0xe18e,
    0x47a2,
    [0xb4, 0xd3, 0xec, 0xcb, 0xe7, 0x75, 0x99, 0xa2],
);
const IID_TOGGLE: Guid = guid(
    0x56d00bd0,
    0xc4f4,
    0x433c,
    [0xa8, 0x36, 0x1a, 0x52, 0xa5, 0x7e, 0x08, 0x92],
);
const IID_RANGE_VALUE: Guid = guid(
    0x36dc7aef,
    0x33e6,
    0x4691,
    [0xaf, 0xe1, 0x2b, 0xe7, 0x27, 0x4b, 0x3d, 0x33],
);
const IID_VALUE: Guid = guid(
    0xc7935180,
    0x6fb3,
    0x4201,
    [0xb1, 0x74, 0x7d, 0xf7, 0x3a, 0xdb, 0xf6, 0x4a],
);
const IID_EXPAND_COLLAPSE: Guid = guid(
    0xd847d3a5,
    0xcab0,
    0x4a98,
    [0x8c, 0x32, 0xec, 0xb4, 0x5c, 0x59, 0xad, 0x24],
);
const IID_SELECTION_ITEM: Guid = guid(
    0x2acad808,
    0xb2d4,
    0x452d,
    [0xa4, 0x07, 0x91, 0xff, 0x1a, 0xd1, 0x67, 0xb2],
);
const IID_SCROLL_ITEM: Guid = guid(
    0x2360c714,
    0x4bf1,
    0x4b26,
    [0xba, 0x65, 0x9b, 0x21, 0x31, 0x61, 0x27, 0xeb],
);
const IID_TEXT: Guid = guid(
    0x3589c92c,
    0x63f3,
    0x4367,
    [0x99, 0xbb, 0xad, 0xa6, 0x53, 0xb7, 0x7c, 0xf2],
);
const IID_GRID: Guid = guid(
    0xb17d6187,
    0x0907,
    0x464b,
    [0xa1, 0x68, 0x0e, 0xf1, 0x7a, 0x15, 0x72, 0xb1],
);
const IID_GRID_ITEM: Guid = guid(
    0xd02541f1,
    0xfb81,
    0x4d64,
    [0xae, 0x32, 0xf5, 0x20, 0xf8, 0xa6, 0xdb, 0xd1],
);
const IID_TABLE: Guid = guid(
    0x9c860395,
    0x97b3,
    0x490a,
    [0xb5, 0x2a, 0x85, 0x8c, 0xc2, 0x2a, 0xf1, 0x66],
);
const IID_TABLE_ITEM: Guid = guid(
    0xb9734fa6,
    0x771f,
    0x4d78,
    [0x9c, 0x90, 0x25, 0x17, 0x99, 0x93, 0x49, 0xcd],
);

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
union VariantData {
    long: i32,
    double: f64,
    boolean: i16,
    bstr: *mut u16,
    unknown: *mut c_void,
    // Sizes the union like the native `VARIANT` (two pointers on x64, one on x86).
    pad: [usize; 2],
}

#[repr(C)]
#[derive(Clone, Copy)]
#[allow(dead_code)]
struct Variant {
    vt: u16,
    reserved: [u16; 3],
    data: VariantData,
}

impl Variant {
    fn empty() -> Self {
        Self {
            vt: 0,
            reserved: [0; 3],
            data: VariantData { pad: [0; 2] },
        }
    }

    fn typed(vt: u16, data: VariantData) -> Self {
        Self {
            vt,
            reserved: [0; 3],
            data,
        }
    }

    fn from_prop(value: &PropValue) -> Self {
        match value {
            PropValue::I4(v) => Self::typed(VT_I4, VariantData { long: *v }),
            PropValue::R8(v) => Self::typed(VT_R8, VariantData { double: *v }),
            PropValue::Bool(v) => Self::typed(
                VT_BOOL,
                VariantData {
                    boolean: if *v { VARIANT_TRUE } else { 0 },
                },
            ),
            PropValue::Str(s) => Self::typed(
                VT_BSTR,
                VariantData {
                    bstr: alloc_bstr(s),
                },
            ),
        }
    }

    /// Frees the `BSTR` this variant owns, if any, and resets it to empty.
    fn clear(&mut self) {
        if self.vt == VT_BSTR {
            // Safety: `vt == VT_BSTR` means `bstr` is the active field and owned by this value.
            unsafe { SysFreeString(self.data.bstr) };
        }
        *self = Self::empty();
    }
}

#[repr(C)]
#[derive(Default)]
#[allow(dead_code)]
struct UiaRect {
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Default)]
struct WinPoint {
    x: i32,
    y: i32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn ClientToScreen(hwnd: Handle, point: *mut WinPoint) -> i32;
    fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn OleInitialize(reserved: *const c_void) -> Hresult;
    fn OleUninitialize();
}

#[link(name = "oleaut32")]
unsafe extern "system" {
    fn SysAllocStringLen(chars: *const u16, len: u32) -> *mut u16;
    fn SysFreeString(bstr: *mut u16);
    fn SafeArrayCreateVector(vt: u16, lower: i32, count: u32) -> *mut c_void;
    fn SafeArrayAccessData(array: *mut c_void, data: *mut *mut c_void) -> Hresult;
    fn SafeArrayUnaccessData(array: *mut c_void) -> Hresult;
}

#[link(name = "uiautomationcore")]
unsafe extern "system" {
    fn UiaReturnRawElementProvider(
        hwnd: Handle,
        wparam: usize,
        lparam: isize,
        provider: *mut c_void,
    ) -> isize;
    fn UiaHostProviderFromHwnd(hwnd: Handle, provider: *mut *mut c_void) -> Hresult;
    fn UiaRaiseAutomationEvent(provider: *mut c_void, event: i32) -> Hresult;
    fn UiaRaiseAutomationPropertyChangedEvent(
        provider: *mut c_void,
        property: i32,
        old: Variant,
        new: Variant,
    ) -> Hresult;
    fn UiaRaiseStructureChangedEvent(
        provider: *mut c_void,
        kind: i32,
        runtime_id: *mut i32,
        len: i32,
    ) -> Hresult;
    fn UiaRaiseNotificationEvent(
        provider: *mut c_void,
        kind: i32,
        processing: i32,
        display: *mut u16,
        activity: *mut u16,
    ) -> Hresult;
    fn UiaGetReservedNotSupportedValue(unknown: *mut *mut c_void) -> Hresult;
    fn UiaDisconnectAllProviders() -> Hresult;
    fn UiaClientsAreListening() -> i32;
}

fn alloc_bstr(s: &str) -> *mut u16 {
    let units: Vec<u16> = s.encode_utf16().collect();
    // Safety: `units` is valid for `len` UTF-16 units; SysAllocStringLen copies them.
    unsafe { SysAllocStringLen(units.as_ptr(), units.len() as u32) }
}

/// Reads a NUL-terminated UTF-16 string.
///
/// # Safety
/// `ptr` must be null or point to a NUL-terminated UTF-16 buffer.
unsafe fn read_wide(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0;
    // Safety: the caller guarantees NUL termination, so every read before it is in bounds.
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    // Safety: `len` units were just read successfully.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
}

// ---------------------------------------------------------------------------------------------
// Snapshot state (window thread only)
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct AxState {
    tree: Option<AccessibilityTree>,
    active: bool,
    queue: Vec<(WidgetId, AccessAction)>,
}

thread_local! {
    /// One state per window: every window of the thread has its own tree, client and queue.
    static AX: RefCell<BTreeMap<isize, AxState>> = const { RefCell::new(BTreeMap::new()) };
}

/// Runs `f` against the node `id` in the current snapshot of `hwnd`.
fn with_node<R>(
    hwnd: Handle,
    id: WidgetId,
    f: impl FnOnce(&AccessibilityNode, &AccessibilityTree) -> R,
) -> Result<R, Hresult> {
    AX.with(|state| {
        let state = state.try_borrow().map_err(|_| UNAVAILABLE)?;
        let tree = state
            .get(&(hwnd as isize))
            .and_then(|s| s.tree.as_ref())
            .ok_or(UNAVAILABLE)?;
        let node = tree.find(id).ok_or(UNAVAILABLE)?;
        Ok(f(node, tree))
    })
}

/// Validates through `decide`, queues the resulting action, and wakes the window.
fn submit(
    hwnd: Handle,
    id: WidgetId,
    decide: impl FnOnce(&AccessibilityNode) -> Result<Option<AccessAction>, UiaError>,
) -> Hresult {
    let queued = AX.with(|state| {
        let mut states = state.try_borrow_mut().map_err(|_| UNAVAILABLE)?;
        let state = states.get_mut(&(hwnd as isize)).ok_or(UNAVAILABLE)?;
        let node = {
            let tree = state.tree.as_ref().ok_or(UNAVAILABLE)?;
            let node = tree.find(id).ok_or(UNAVAILABLE)?;
            decide(node)
                .map(|action| action.map(|a| (id, a)))
                .map_err(UiaError::hresult)?
        };
        let queued = node.is_some();
        if let Some(entry) = node {
            state.queue.push(entry);
        }
        Ok::<bool, Hresult>(queued)
    });
    match queued {
        Ok(true) => {
            // Safety: posting a message to a window handle is always sound; failure is benign.
            unsafe { PostMessageW(hwnd as isize, WM_AX_ACTION, 0, 0) };
            S_OK
        }
        Ok(false) => S_OK,
        Err(code) => code,
    }
}

// ---------------------------------------------------------------------------------------------
// COM object
// ---------------------------------------------------------------------------------------------

const SLOT_SIMPLE: usize = 0;
const SLOT_FRAGMENT: usize = 1;
const SLOT_ROOT: usize = 2;
const SLOT_INVOKE: usize = 3;
const SLOT_TOGGLE: usize = 4;
const SLOT_RANGE: usize = 5;
const SLOT_VALUE: usize = 6;
const SLOT_EXPAND: usize = 7;
const SLOT_SELECTION: usize = 8;
const SLOT_SCROLL: usize = 9;
const SLOT_TEXT: usize = 10;
const SLOT_GRID: usize = 11;
const SLOT_GRID_ITEM: usize = 12;
const SLOT_TABLE: usize = 13;
const SLOT_TABLE_ITEM: usize = 14;
const SLOTS: usize = 15;

/// Pattern id exposed by each pattern slot, indexed from [`SLOT_INVOKE`].
const SLOT_PATTERNS: [i32; 12] = [
    pattern::INVOKE,
    pattern::TOGGLE,
    pattern::RANGE_VALUE,
    pattern::VALUE,
    pattern::EXPAND_COLLAPSE,
    pattern::SELECTION_ITEM,
    pattern::SCROLL_ITEM,
    pattern::TEXT,
    pattern::GRID,
    pattern::GRID_ITEM,
    pattern::TABLE,
    pattern::TABLE_ITEM,
];

#[repr(C)]
#[allow(dead_code)]
struct Provider {
    /// Vtable pointers; MUST stay the first field (an interface pointer is the address of a slot).
    slots: [*const c_void; SLOTS],
    refs: AtomicU32,
    hwnd: Handle,
    id: WidgetId,
}

fn slot_for_iid(iid: &Guid) -> Option<usize> {
    let table = [
        (IID_UNKNOWN, SLOT_SIMPLE),
        (IID_SIMPLE, SLOT_SIMPLE),
        (IID_FRAGMENT, SLOT_FRAGMENT),
        (IID_FRAGMENT_ROOT, SLOT_ROOT),
        (IID_INVOKE, SLOT_INVOKE),
        (IID_TOGGLE, SLOT_TOGGLE),
        (IID_RANGE_VALUE, SLOT_RANGE),
        (IID_VALUE, SLOT_VALUE),
        (IID_EXPAND_COLLAPSE, SLOT_EXPAND),
        (IID_SELECTION_ITEM, SLOT_SELECTION),
        (IID_SCROLL_ITEM, SLOT_SCROLL),
        (IID_TEXT, SLOT_TEXT),
        (IID_GRID, SLOT_GRID),
        (IID_GRID_ITEM, SLOT_GRID_ITEM),
        (IID_TABLE, SLOT_TABLE),
        (IID_TABLE_ITEM, SLOT_TABLE_ITEM),
    ];
    table.iter().find(|(g, _)| g == iid).map(|(_, s)| *s)
}

/// Whether the provider for `id` may be queried for the interface in `slot`.
fn slot_available(hwnd: Handle, id: WidgetId, slot: usize) -> bool {
    match slot {
        SLOT_SIMPLE | SLOT_FRAGMENT => true,
        SLOT_ROOT => with_node(hwnd, id, |_, tree| tree.root.id == id).unwrap_or(false),
        s => with_node(hwnd, id, |node, _| {
            SLOT_PATTERNS
                .get(s - SLOT_INVOKE)
                .is_some_and(|p| uia::patterns_for(node).contains(*p))
        })
        .unwrap_or(false),
    }
}

/// Recovers the object that owns interface slot `I`.
///
/// # Safety
/// `this` must be an interface pointer previously handed out for slot `I` of a live [`Provider`].
unsafe fn base<const I: usize>(this: *mut c_void) -> *mut Provider {
    // Safety: slot `I` is `I` pointer-sized steps after the start of the object.
    unsafe { (this as *mut *const c_void).sub(I) as *mut Provider }
}

/// Borrows the object that owns interface slot `I`.
///
/// # Safety
/// As for [`base`]; the object must outlive the returned reference (guaranteed by COM's contract
/// that the caller holds a reference during the call).
unsafe fn obj<'a, const I: usize>(this: *mut c_void) -> &'a Provider {
    // Safety: forwarded from the caller.
    unsafe { &*base::<I>(this) }
}

/// Address of interface slot `slot` inside the object at `base`.
fn slot_ptr(base: *mut Provider, slot: usize) -> *mut c_void {
    // Safety: `slots` is the first field of a `repr(C)` struct and `slot < SLOTS`, so the result
    // stays inside the allocation (pointer arithmetic only; no dereference).
    unsafe { (base as *mut *const c_void).add(slot) as *mut c_void }
}

unsafe extern "system" fn add_ref<const I: usize>(this: *mut c_void) -> u32 {
    // Safety: COM contract; `this` is a live slot-`I` interface pointer.
    unsafe { obj::<I>(this) }
        .refs
        .fetch_add(1, Ordering::AcqRel)
        + 1
}

unsafe extern "system" fn release<const I: usize>(this: *mut c_void) -> u32 {
    // Safety: COM contract; `this` is a live slot-`I` interface pointer.
    let provider = unsafe { base::<I>(this) };
    // Safety: the object is alive until its count reaches zero.
    let remaining = unsafe { &*provider }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if remaining == 0 {
        // Safety: the last reference is gone and the object was created by `Box::into_raw`.
        drop(unsafe { Box::from_raw(provider) });
    }
    remaining
}

unsafe extern "system" fn query_interface<const I: usize>(
    this: *mut c_void,
    iid: *const Guid,
    out: *mut *mut c_void,
) -> Hresult {
    if iid.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` was just checked non-null and is writable per the COM contract.
    unsafe { *out = null_mut() };
    // Safety: `iid` was just checked non-null.
    let wanted = unsafe { *iid };
    // Safety: COM contract; `this` is a live slot-`I` interface pointer.
    let provider = unsafe { base::<I>(this) };
    // Safety: the object is alive during the call.
    let (hwnd, id) = unsafe { ((*provider).hwnd, (*provider).id) };
    match slot_for_iid(&wanted) {
        Some(slot) if slot_available(hwnd, id, slot) => {
            // Safety: `out` is writable; the returned interface carries its own reference.
            unsafe {
                *out = slot_ptr(provider, slot);
                add_ref::<I>(this);
            }
            S_OK
        }
        _ => E_NOINTERFACE,
    }
}

/// Creates a provider for `id`, returning its `IRawElementProviderSimple` pointer with one
/// reference owned by the caller.
fn new_provider(hwnd: Handle, id: WidgetId) -> *mut c_void {
    let slots = [
        (&SIMPLE_VTBL as *const SimpleVtbl).cast::<c_void>(),
        (&FRAGMENT_VTBL as *const FragmentVtbl).cast(),
        (&ROOT_VTBL as *const RootVtbl).cast(),
        (&INVOKE_VTBL as *const InvokeVtbl).cast(),
        (&TOGGLE_VTBL as *const ToggleVtbl).cast(),
        (&RANGE_VTBL as *const RangeVtbl).cast(),
        (&VALUE_VTBL as *const ValueVtbl).cast(),
        (&EXPAND_VTBL as *const ExpandVtbl).cast(),
        (&SELECTION_VTBL as *const SelectionVtbl).cast(),
        (&SCROLL_VTBL as *const ScrollVtbl).cast(),
        (&raw const text::TEXT_VTBL).cast(),
        (&raw const grid::GRID_VTBL).cast(),
        (&raw const grid::GRID_ITEM_VTBL).cast(),
        (&raw const grid::TABLE_VTBL).cast(),
        (&raw const grid::TABLE_ITEM_VTBL).cast(),
    ];
    let raw = Box::into_raw(Box::new(Provider {
        slots,
        refs: AtomicU32::new(1),
        hwnd,
        id,
    }));
    slot_ptr(raw, SLOT_SIMPLE)
}

/// Writes `provider` (or null) to `out`.
///
/// # Safety
/// `out` must be a valid, writable pointer.
unsafe fn write_provider(out: *mut *mut c_void, provider: *mut c_void) {
    // Safety: forwarded from the caller.
    unsafe { *out = provider };
}

// ---------------------------------------------------------------------------------------------
// vtables (IUnknown first, then methods in IDL order)
// ---------------------------------------------------------------------------------------------

type QueryFn = unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> Hresult;
type RefFn = unsafe extern "system" fn(*mut c_void) -> u32;
type CallFn = unsafe extern "system" fn(*mut c_void) -> Hresult;
type OutI32Fn = unsafe extern "system" fn(*mut c_void, *mut i32) -> Hresult;
type OutF64Fn = unsafe extern "system" fn(*mut c_void, *mut f64) -> Hresult;
type OutPtrFn = unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> Hresult;

#[repr(C)]
struct SimpleVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    provider_options: OutI32Fn,
    get_pattern_provider: unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> Hresult,
    get_property_value: unsafe extern "system" fn(*mut c_void, i32, *mut Variant) -> Hresult,
    host_raw_element_provider: OutPtrFn,
}

#[repr(C)]
struct FragmentVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    navigate: unsafe extern "system" fn(*mut c_void, i32, *mut *mut c_void) -> Hresult,
    get_runtime_id: OutPtrFn,
    bounding_rectangle: unsafe extern "system" fn(*mut c_void, *mut UiaRect) -> Hresult,
    embedded_fragment_roots: OutPtrFn,
    set_focus: CallFn,
    fragment_root: OutPtrFn,
}

#[repr(C)]
struct RootVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    element_provider_from_point:
        unsafe extern "system" fn(*mut c_void, f64, f64, *mut *mut c_void) -> Hresult,
    get_focus: OutPtrFn,
}

#[repr(C)]
struct InvokeVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    invoke: CallFn,
}

#[repr(C)]
struct ToggleVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    toggle: CallFn,
    toggle_state: OutI32Fn,
}

#[repr(C)]
struct RangeVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    set_value: unsafe extern "system" fn(*mut c_void, f64) -> Hresult,
    value: OutF64Fn,
    is_read_only: OutI32Fn,
    maximum: OutF64Fn,
    minimum: OutF64Fn,
    large_change: OutF64Fn,
    small_change: OutF64Fn,
}

#[repr(C)]
struct ValueVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    set_value: unsafe extern "system" fn(*mut c_void, *const u16) -> Hresult,
    value: unsafe extern "system" fn(*mut c_void, *mut *mut u16) -> Hresult,
    is_read_only: OutI32Fn,
}

#[repr(C)]
struct ExpandVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    expand: CallFn,
    collapse: CallFn,
    state: OutI32Fn,
}

#[repr(C)]
struct SelectionVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    select: CallFn,
    add_to_selection: CallFn,
    remove_from_selection: CallFn,
    is_selected: OutI32Fn,
    selection_container: OutPtrFn,
}

#[repr(C)]
struct ScrollVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    scroll_into_view: CallFn,
}

static SIMPLE_VTBL: SimpleVtbl = SimpleVtbl {
    query_interface: query_interface::<SLOT_SIMPLE>,
    add_ref: add_ref::<SLOT_SIMPLE>,
    release: release::<SLOT_SIMPLE>,
    provider_options: simple_provider_options,
    get_pattern_provider: simple_get_pattern_provider,
    get_property_value: simple_get_property_value,
    host_raw_element_provider: simple_host_provider,
};

static FRAGMENT_VTBL: FragmentVtbl = FragmentVtbl {
    query_interface: query_interface::<SLOT_FRAGMENT>,
    add_ref: add_ref::<SLOT_FRAGMENT>,
    release: release::<SLOT_FRAGMENT>,
    navigate: fragment_navigate,
    get_runtime_id: fragment_runtime_id,
    bounding_rectangle: fragment_bounds,
    embedded_fragment_roots: fragment_embedded_roots,
    set_focus: fragment_set_focus,
    fragment_root: fragment_get_root,
};

static ROOT_VTBL: RootVtbl = RootVtbl {
    query_interface: query_interface::<SLOT_ROOT>,
    add_ref: add_ref::<SLOT_ROOT>,
    release: release::<SLOT_ROOT>,
    element_provider_from_point: root_from_point,
    get_focus: root_get_focus,
};

static INVOKE_VTBL: InvokeVtbl = InvokeVtbl {
    query_interface: query_interface::<SLOT_INVOKE>,
    add_ref: add_ref::<SLOT_INVOKE>,
    release: release::<SLOT_INVOKE>,
    invoke: invoke_invoke,
};

static TOGGLE_VTBL: ToggleVtbl = ToggleVtbl {
    query_interface: query_interface::<SLOT_TOGGLE>,
    add_ref: add_ref::<SLOT_TOGGLE>,
    release: release::<SLOT_TOGGLE>,
    toggle: toggle_toggle,
    toggle_state: toggle_get_state,
};

static RANGE_VTBL: RangeVtbl = RangeVtbl {
    query_interface: query_interface::<SLOT_RANGE>,
    add_ref: add_ref::<SLOT_RANGE>,
    release: release::<SLOT_RANGE>,
    set_value: range_set_value,
    value: range_value,
    is_read_only: range_is_read_only,
    maximum: range_maximum,
    minimum: range_minimum,
    large_change: range_large_change,
    small_change: range_small_change,
};

static VALUE_VTBL: ValueVtbl = ValueVtbl {
    query_interface: query_interface::<SLOT_VALUE>,
    add_ref: add_ref::<SLOT_VALUE>,
    release: release::<SLOT_VALUE>,
    set_value: value_set_value,
    value: value_value,
    is_read_only: value_is_read_only,
};

static EXPAND_VTBL: ExpandVtbl = ExpandVtbl {
    query_interface: query_interface::<SLOT_EXPAND>,
    add_ref: add_ref::<SLOT_EXPAND>,
    release: release::<SLOT_EXPAND>,
    expand: expand_expand,
    collapse: expand_collapse,
    state: expand_state,
};

static SELECTION_VTBL: SelectionVtbl = SelectionVtbl {
    query_interface: query_interface::<SLOT_SELECTION>,
    add_ref: add_ref::<SLOT_SELECTION>,
    release: release::<SLOT_SELECTION>,
    select: selection_select,
    add_to_selection: selection_add,
    remove_from_selection: selection_remove,
    is_selected: selection_is_selected,
    selection_container: selection_get_container,
};

static SCROLL_VTBL: ScrollVtbl = ScrollVtbl {
    query_interface: query_interface::<SLOT_SCROLL>,
    add_ref: add_ref::<SLOT_SCROLL>,
    release: release::<SLOT_SCROLL>,
    scroll_into_view: scroll_scroll_into_view,
};

// ---------------------------------------------------------------------------------------------
// Small helpers shared by the method implementations
// ---------------------------------------------------------------------------------------------

/// Writes `value` through `out`, or returns `E_INVALIDARG` for a null pointer.
fn put<T>(out: *mut T, value: T) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable per the COM contract of the calling method.
    unsafe { *out = value };
    S_OK
}

/// Converts a lookup result into an `HRESULT`, writing the value on success.
fn put_result<T>(out: *mut T, value: Result<T, Hresult>) -> Hresult {
    match value {
        Ok(v) => put(out, v),
        Err(code) => code,
    }
}

fn bool32(v: bool) -> i32 {
    i32::from(v)
}

/// Screen position of the client-area origin of `hwnd`.
fn client_origin(hwnd: Handle) -> (i32, i32) {
    let mut origin = WinPoint::default();
    let _places = super::windows_scale::Places::of(hwnd);
    // Safety: `origin` is a valid out pointer; a failure leaves the origin at (0, 0).
    unsafe { ClientToScreen(hwnd, &mut origin) };
    (origin.x, origin.y)
}

/// Builds a one-dimensional `SAFEARRAY` of `values`, whose type is `vt`; null on allocation
/// failure.
fn safe_array<T: Copy>(vt: u16, values: &[T]) -> *mut c_void {
    // Safety: creates a fresh vector of `values.len()` elements of type `vt`.
    let array = unsafe { SafeArrayCreateVector(vt, 0, values.len() as u32) };
    if array.is_null() {
        return array;
    }
    let mut data: *mut c_void = null_mut();
    // Safety: `array` is a live SAFEARRAY; `data` receives its element buffer.
    if unsafe { SafeArrayAccessData(array, &mut data) } < 0 || data.is_null() {
        return array;
    }
    // Safety: every caller names the `vt` of its `T`, so the buffer holds exactly `values.len()`
    // of them, and it does not overlap `values`.
    unsafe {
        std::ptr::copy_nonoverlapping(values.as_ptr(), data.cast::<T>(), values.len());
        SafeArrayUnaccessData(array);
    }
    array
}

/// Builds a `SAFEARRAY` of interface pointers. It takes over the reference each of them holds.
fn element_array(elements: Vec<*mut c_void>) -> *mut c_void {
    safe_array(VT_UNKNOWN, &elements)
}

/// Provider pointer for `id`, or null when it is not in the current snapshot.
fn provider_if_present(hwnd: Handle, id: Option<WidgetId>) -> *mut c_void {
    match id {
        Some(id) if with_node(hwnd, id, |_, _| ()).is_ok() => new_provider(hwnd, id),
        _ => null_mut(),
    }
}

// ---------------------------------------------------------------------------------------------
// IRawElementProviderSimple
// ---------------------------------------------------------------------------------------------

unsafe extern "system" fn simple_provider_options(_this: *mut c_void, out: *mut i32) -> Hresult {
    put(out, PROVIDER_OPTIONS)
}

unsafe extern "system" fn simple_get_pattern_provider(
    this: *mut c_void,
    pattern_id: i32,
    out: *mut *mut c_void,
) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable.
    unsafe { write_provider(out, null_mut()) };
    // Safety: COM contract; `this` is a live slot-0 interface pointer.
    let provider = unsafe { obj::<SLOT_SIMPLE>(this) };
    let Some(index) = SLOT_PATTERNS.iter().position(|p| *p == pattern_id) else {
        return S_OK;
    };
    let slot = SLOT_INVOKE + index;
    if !slot_available(provider.hwnd, provider.id, slot) {
        return S_OK;
    }
    // Safety: `this` is live; the pattern interface returned carries its own reference.
    unsafe {
        write_provider(out, slot_ptr(base::<SLOT_SIMPLE>(this), slot));
        add_ref::<SLOT_SIMPLE>(this);
    }
    S_OK
}

unsafe extern "system" fn simple_get_property_value(
    this: *mut c_void,
    property_id: i32,
    out: *mut Variant,
) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable.
    unsafe { *out = Variant::empty() };
    // Safety: COM contract; `this` is a live slot-0 interface pointer.
    let provider = unsafe { obj::<SLOT_SIMPLE>(this) };
    if property_id == uia::property::LABELED_BY {
        return match with_node(provider.hwnd, provider.id, |node, _| node.labelled_by) {
            Ok(label) => {
                let unknown = provider_if_present(provider.hwnd, label);
                if !unknown.is_null() {
                    // Safety: `out` is writable; the reference to the label passes to the caller.
                    unsafe { *out = Variant::typed(VT_UNKNOWN, VariantData { unknown }) };
                }
                S_OK
            }
            Err(code) => code,
        };
    }
    let value = with_node(provider.hwnd, provider.id, |node, _| {
        uia::property_value(node, property_id)
    });
    match value {
        Ok(Some(v)) => {
            // Safety: `out` is writable; ownership of any BSTR passes to the caller.
            unsafe { *out = Variant::from_prop(&v) };
            S_OK
        }
        Ok(None) => S_OK,
        Err(code) => code,
    }
}

unsafe extern "system" fn simple_host_provider(
    this: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable.
    unsafe { write_provider(out, null_mut()) };
    // Safety: COM contract; `this` is a live slot-0 interface pointer.
    let provider = unsafe { obj::<SLOT_SIMPLE>(this) };
    if slot_available(provider.hwnd, provider.id, SLOT_ROOT) {
        // Safety: `out` is writable; UiaHostProviderFromHwnd returns an owned reference.
        return unsafe { UiaHostProviderFromHwnd(provider.hwnd, out) };
    }
    S_OK
}

// ---------------------------------------------------------------------------------------------
// IRawElementProviderFragment / FragmentRoot
// ---------------------------------------------------------------------------------------------

unsafe extern "system" fn fragment_navigate(
    this: *mut c_void,
    direction: i32,
    out: *mut *mut c_void,
) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable.
    unsafe { write_provider(out, null_mut()) };
    // Safety: COM contract; `this` is a live slot-1 interface pointer.
    let provider = unsafe { obj::<SLOT_FRAGMENT>(this) };
    let Some(direction) = NavigateDirection::from_raw(direction) else {
        return E_INVALIDARG;
    };
    match with_node(provider.hwnd, provider.id, |_, tree| {
        uia::navigate(tree, provider.id, direction)
    }) {
        Ok(target) => {
            // Safety: `out` is writable.
            unsafe { write_provider(out, provider_if_present(provider.hwnd, target)) };
            S_OK
        }
        Err(code) => code,
    }
}

unsafe extern "system" fn fragment_runtime_id(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable.
    unsafe { write_provider(out, null_mut()) };
    // Safety: COM contract; `this` is a live slot-1 interface pointer.
    let provider = unsafe { obj::<SLOT_FRAGMENT>(this) };
    if slot_available(provider.hwnd, provider.id, SLOT_ROOT) {
        // The window's fragment root takes its runtime id from the HWND.
        return S_OK;
    }
    if with_node(provider.hwnd, provider.id, |_, _| ()).is_err() {
        return UNAVAILABLE;
    }
    // Safety: `out` is writable; the caller owns (and destroys) the returned SAFEARRAY.
    unsafe { write_provider(out, safe_array(VT_I4, &uia::runtime_id(provider.id))) };
    S_OK
}

unsafe extern "system" fn fragment_bounds(this: *mut c_void, out: *mut UiaRect) -> Hresult {
    // Safety: COM contract; `this` is a live slot-1 interface pointer.
    let provider = unsafe { obj::<SLOT_FRAGMENT>(this) };
    let bounds = with_node(provider.hwnd, provider.id, |node, _| node.bounds);
    match bounds {
        Ok(bounds) => {
            let r = uia::bounds_to_screen(
                bounds,
                client_origin(provider.hwnd),
                super::windows_scale::of(provider.hwnd),
            );
            put(
                out,
                UiaRect {
                    left: r.left,
                    top: r.top,
                    width: r.width,
                    height: r.height,
                },
            )
        }
        Err(code) => code,
    }
}

unsafe extern "system" fn fragment_embedded_roots(
    _this: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    put(out, null_mut())
}

unsafe extern "system" fn fragment_set_focus(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-1 interface pointer.
    let provider = unsafe { obj::<SLOT_FRAGMENT>(this) };
    submit(provider.hwnd, provider.id, |n| {
        uia::focus_action(n).map(Some)
    })
}

unsafe extern "system" fn fragment_get_root(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable.
    unsafe { write_provider(out, null_mut()) };
    // Safety: COM contract; `this` is a live slot-1 interface pointer.
    let provider = unsafe { obj::<SLOT_FRAGMENT>(this) };
    match with_node(provider.hwnd, provider.id, |_, tree| tree.root.id) {
        Ok(root) => {
            // Safety: `out` is writable.
            unsafe { write_provider(out, new_provider(provider.hwnd, root)) };
            S_OK
        }
        Err(code) => code,
    }
}

unsafe extern "system" fn root_from_point(
    this: *mut c_void,
    x: f64,
    y: f64,
    out: *mut *mut c_void,
) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable.
    unsafe { write_provider(out, null_mut()) };
    // Safety: COM contract; `this` is a live slot-2 interface pointer.
    let provider = unsafe { obj::<SLOT_ROOT>(this) };
    let point = uia::screen_to_logical(
        x,
        y,
        client_origin(provider.hwnd),
        super::windows_scale::of(provider.hwnd),
    );
    match with_node(provider.hwnd, provider.id, |_, tree| {
        uia::hit_test(tree, point)
    }) {
        Ok(hit) => {
            // Safety: `out` is writable.
            unsafe { write_provider(out, provider_if_present(provider.hwnd, hit)) };
            S_OK
        }
        Err(code) => code,
    }
}

unsafe extern "system" fn root_get_focus(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `out` is non-null and writable.
    unsafe { write_provider(out, null_mut()) };
    // Safety: COM contract; `this` is a live slot-2 interface pointer.
    let provider = unsafe { obj::<SLOT_ROOT>(this) };
    match with_node(provider.hwnd, provider.id, |_, tree| {
        tree.focused().map(|n| n.id)
    }) {
        Ok(focused) => {
            // Safety: `out` is writable.
            unsafe { write_provider(out, provider_if_present(provider.hwnd, focused)) };
            S_OK
        }
        Err(code) => code,
    }
}

// ---------------------------------------------------------------------------------------------
// Control patterns
// ---------------------------------------------------------------------------------------------

unsafe extern "system" fn invoke_invoke(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-3 interface pointer.
    let p = unsafe { obj::<SLOT_INVOKE>(this) };
    submit(p.hwnd, p.id, |n| uia::invoke_action(n).map(Some))
}

unsafe extern "system" fn toggle_toggle(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-4 interface pointer.
    let p = unsafe { obj::<SLOT_TOGGLE>(this) };
    submit(p.hwnd, p.id, |n| uia::toggle_action(n).map(Some))
}

unsafe extern "system" fn toggle_get_state(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live slot-4 interface pointer.
    let p = unsafe { obj::<SLOT_TOGGLE>(this) };
    put_result(
        out,
        with_node(p.hwnd, p.id, |n, _| uia::node_toggle_state(n)),
    )
}

unsafe extern "system" fn range_set_value(this: *mut c_void, value: f64) -> Hresult {
    // Safety: COM contract; `this` is a live slot-5 interface pointer.
    let p = unsafe { obj::<SLOT_RANGE>(this) };
    submit(p.hwnd, p.id, |n| uia::range_set_action(n, value).map(Some))
}

fn range_field(this: *mut c_void, out: *mut f64, pick: fn(&uia::RangeInfo) -> f64) -> Hresult {
    // Safety: COM contract; `this` is a live slot-5 interface pointer.
    let p = unsafe { obj::<SLOT_RANGE>(this) };
    let value = with_node(p.hwnd, p.id, |n, _| uia::range_info(n).map(|r| pick(&r)))
        .and_then(|v| v.ok_or(uia::UIA_E_NOTSUPPORTED));
    put_result(out, value)
}

unsafe extern "system" fn range_value(this: *mut c_void, out: *mut f64) -> Hresult {
    range_field(this, out, |r| r.value)
}
unsafe extern "system" fn range_maximum(this: *mut c_void, out: *mut f64) -> Hresult {
    range_field(this, out, |r| r.max)
}
unsafe extern "system" fn range_minimum(this: *mut c_void, out: *mut f64) -> Hresult {
    range_field(this, out, |r| r.min)
}
unsafe extern "system" fn range_large_change(this: *mut c_void, out: *mut f64) -> Hresult {
    range_field(this, out, |r| r.large_change)
}
unsafe extern "system" fn range_small_change(this: *mut c_void, out: *mut f64) -> Hresult {
    range_field(this, out, |r| r.small_change)
}

unsafe extern "system" fn range_is_read_only(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live slot-5 interface pointer.
    let p = unsafe { obj::<SLOT_RANGE>(this) };
    let value = with_node(p.hwnd, p.id, |n, _| {
        uia::range_info(n).map(|r| bool32(r.read_only))
    })
    .and_then(|v| v.ok_or(uia::UIA_E_NOTSUPPORTED));
    put_result(out, value)
}

unsafe extern "system" fn value_set_value(this: *mut c_void, text: *const u16) -> Hresult {
    // Safety: COM contract; `this` is a live slot-6 interface pointer.
    let p = unsafe { obj::<SLOT_VALUE>(this) };
    // Safety: UIA passes a NUL-terminated string (or null).
    let text = unsafe { read_wide(text) };
    submit(p.hwnd, p.id, |n| uia::value_set_action(n, &text).map(Some))
}

unsafe extern "system" fn value_value(this: *mut c_void, out: *mut *mut u16) -> Hresult {
    if out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: COM contract; `this` is a live slot-6 interface pointer.
    let p = unsafe { obj::<SLOT_VALUE>(this) };
    match with_node(p.hwnd, p.id, |n, _| uia::value_info(n).0) {
        // The caller owns and frees the returned BSTR.
        Ok(text) => put(out, alloc_bstr(&text)),
        Err(code) => {
            // Safety: `out` is non-null and writable.
            unsafe { *out = null_mut() };
            code
        }
    }
}

unsafe extern "system" fn value_is_read_only(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live slot-6 interface pointer.
    let p = unsafe { obj::<SLOT_VALUE>(this) };
    put_result(
        out,
        with_node(p.hwnd, p.id, |n, _| bool32(uia::value_info(n).1)),
    )
}

unsafe extern "system" fn expand_expand(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-7 interface pointer.
    let p = unsafe { obj::<SLOT_EXPAND>(this) };
    submit(p.hwnd, p.id, uia::expand_action)
}

unsafe extern "system" fn expand_collapse(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-7 interface pointer.
    let p = unsafe { obj::<SLOT_EXPAND>(this) };
    submit(p.hwnd, p.id, uia::collapse_action)
}

unsafe extern "system" fn expand_state(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live slot-7 interface pointer.
    let p = unsafe { obj::<SLOT_EXPAND>(this) };
    put_result(
        out,
        with_node(p.hwnd, p.id, |n, _| {
            uia::expand_collapse_state(n.states.expanded.unwrap_or(false))
        }),
    )
}

unsafe extern "system" fn selection_select(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-8 interface pointer.
    let p = unsafe { obj::<SLOT_SELECTION>(this) };
    submit(p.hwnd, p.id, uia::select_action)
}

unsafe extern "system" fn selection_add(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-8 interface pointer.
    let p = unsafe { obj::<SLOT_SELECTION>(this) };
    submit(p.hwnd, p.id, uia::select_action)
}

unsafe extern "system" fn selection_remove(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-8 interface pointer.
    let p = unsafe { obj::<SLOT_SELECTION>(this) };
    submit(p.hwnd, p.id, |n| {
        // Deselecting has no model action; already-unselected items succeed trivially.
        if uia::node_is_selected(n) {
            Err(UiaError::NotSupported)
        } else {
            Ok(None)
        }
    })
}

unsafe extern "system" fn selection_is_selected(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live slot-8 interface pointer.
    let p = unsafe { obj::<SLOT_SELECTION>(this) };
    put_result(
        out,
        with_node(p.hwnd, p.id, |n, _| bool32(uia::node_is_selected(n))),
    )
}

unsafe extern "system" fn selection_get_container(
    _this: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    put(out, null_mut())
}

unsafe extern "system" fn scroll_scroll_into_view(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live slot-9 interface pointer.
    let p = unsafe { obj::<SLOT_SCROLL>(this) };
    submit(p.hwnd, p.id, |n| uia::scroll_into_view_action(n).map(Some))
}

// ---------------------------------------------------------------------------------------------
// Host integration
// ---------------------------------------------------------------------------------------------

/// Joins a single-threaded COM apartment for the window thread. Returns whether
/// [`uninitialize_thread`] must be called.
pub(in crate::platform) fn initialize_thread() -> bool {
    // Safety: plain initialization for the calling thread, of COM and of dragging.
    unsafe { OleInitialize(std::ptr::null()) >= 0 }
}

/// Leaves the apartment joined by a successful [`initialize_thread`].
pub(in crate::platform) fn uninitialize_thread() {
    // Safety: balances a successful `OleInitialize` on this thread.
    unsafe { OleUninitialize() };
}

/// Whether an assistive technology has asked for this window's UIA tree at least once.
pub(in crate::platform) fn is_active(hwnd: Handle) -> bool {
    AX.with(|s| {
        s.try_borrow()
            .is_ok_and(|s| s.get(&(hwnd as isize)).is_some_and(|s| s.active))
    })
}

/// Whether a `WM_GETOBJECT` `lparam` requests the UIA root provider.
pub(in crate::platform) fn is_root_request(lparam: isize) -> bool {
    lparam as i32 == UIA_ROOT_OBJECT_ID
}

/// Answers a UIA `WM_GETOBJECT` with the root provider. Call [`update`] first so a snapshot exists.
pub(in crate::platform) fn get_object(hwnd: Handle, wparam: usize, lparam: isize) -> isize {
    let root = AX.with(|s| {
        let mut states = s.try_borrow_mut().ok()?;
        let s = states.entry(hwnd as isize).or_default();
        s.active = true;
        s.tree.as_ref().map(|t| t.root.id)
    });
    let Some(root) = root else { return 0 };
    let provider = new_provider(hwnd, root);
    // Safety: `provider` is a live IRawElementProviderSimple; UIA takes its own reference.
    let result = unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, provider) };
    // Safety: releases the creation reference.
    unsafe { release::<SLOT_SIMPLE>(provider) };
    result
}

/// Takes the actions queued by pattern methods, with each target's center for pointer fallback.
pub(in crate::platform) fn take_actions(hwnd: Handle) -> Vec<(WidgetId, AccessAction)> {
    AX.with(|s| {
        s.try_borrow_mut()
            .ok()
            .and_then(|mut s| {
                s.get_mut(&(hwnd as isize))
                    .map(|s| std::mem::take(&mut s.queue))
            })
            .unwrap_or_default()
    })
}

/// Stores `tree` as the snapshot of `hwnd` and returns the events its change owes, or `None`
/// when nothing changed.
fn store(hwnd: Handle, tree: AccessibilityTree) -> Option<Vec<UiaEvent>> {
    AX.with(|state| {
        let mut states = state.try_borrow_mut().ok()?;
        let state = states.entry(hwnd as isize).or_default();
        if state.tree.as_ref() == Some(&tree) {
            return None;
        }
        let events = state
            .tree
            .as_ref()
            .map(|old| events_for(old, &tree))
            .unwrap_or_default();
        state.tree = Some(tree);
        Some(events)
    })
}

/// Replaces the snapshot with one built from `layout` and raises the resulting UIA events.
pub(in crate::platform) fn update(hwnd: Handle, layout: &LayoutNode, focused: Option<WidgetId>) {
    let events = store(hwnd, AccessibilityTree::from_layout(layout, focused));
    // Events are raised after the borrow ends: UIA may call back into the providers.
    let Some(events) = events else { return };
    // Safety: no preconditions.
    if events.is_empty() || unsafe { UiaClientsAreListening() } == 0 {
        return;
    }
    for event in &events {
        raise(hwnd, event);
    }
}

fn raise(hwnd: Handle, event: &UiaEvent) {
    let id = match event {
        UiaEvent::FocusChanged { id }
        | UiaEvent::PropertyChanged { id, .. }
        | UiaEvent::StructureChanged { id, .. }
        | UiaEvent::Notification { id, .. }
        | UiaEvent::TextChanged { id }
        | UiaEvent::TextSelectionChanged { id }
        | UiaEvent::LiveRegionChanged { id } => *id,
    };
    let provider = new_provider(hwnd, id);
    // Safety: `provider` is live for the whole block; every BSTR is freed after its call.
    unsafe {
        match event {
            UiaEvent::FocusChanged { .. } => {
                UiaRaiseAutomationEvent(provider, uia::event::FOCUS_CHANGED);
            }
            UiaEvent::TextChanged { .. } => {
                UiaRaiseAutomationEvent(provider, uia::event::TEXT_CHANGED);
            }
            UiaEvent::TextSelectionChanged { .. } => {
                UiaRaiseAutomationEvent(provider, uia::event::TEXT_SELECTION_CHANGED);
            }
            UiaEvent::LiveRegionChanged { .. } => {
                UiaRaiseAutomationEvent(provider, uia::event::LIVE_REGION_CHANGED);
            }
            UiaEvent::PropertyChanged {
                property, value, ..
            } => {
                let mut new = Variant::from_prop(value);
                UiaRaiseAutomationPropertyChangedEvent(provider, *property, Variant::empty(), new);
                new.clear();
            }
            UiaEvent::StructureChanged { kind, .. } => {
                let kind: StructureChange = *kind;
                UiaRaiseStructureChangedEvent(provider, kind.raw(), null_mut(), 0);
            }
            UiaEvent::Notification {
                text, processing, ..
            } => {
                let processing: NotificationProcessing = *processing;
                let display = alloc_bstr(text);
                let activity = alloc_bstr("rusty-gui.live-region");
                UiaRaiseNotificationEvent(
                    provider,
                    NOTIFICATION_KIND_OTHER,
                    processing.raw(),
                    display,
                    activity,
                );
                SysFreeString(display);
                SysFreeString(activity);
            }
        }
        release::<SLOT_SIMPLE>(provider);
    }
}

/// Disconnects UIA from the window and drops its snapshot. Call from `WM_DESTROY`.
pub(in crate::platform) fn shutdown(hwnd: Handle) {
    let (was_active, others_active) = AX.with(|s| {
        s.try_borrow_mut().map_or((false, false), |mut s| {
            let was = s.remove(&(hwnd as isize)).is_some_and(|s| s.active);
            (was, s.values().any(|s| s.active))
        })
    });
    if was_active {
        // Safety: a null provider with zero parameters tells UIA to forget this window. Its
        // remaining providers find no snapshot and report themselves unavailable.
        unsafe {
            UiaReturnRawElementProvider(hwnd, 0, 0, null_mut());
        }
        // Disconnecting is process-wide, so it waits for the last window with a client.
        if !others_active {
            // Safety: no preconditions.
            unsafe { UiaDisconnectAllProviders() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rect, WidgetRole};

    #[test]
    fn each_window_keeps_its_own_snapshot() {
        let (one, two) = (1 as Handle, 2 as Handle);
        let tree = |id| {
            let id = WidgetId::from_raw(id);
            let root = LayoutNode::new(id, "root", WidgetRole::Container, Rect::ZERO);
            AccessibilityTree::from_layout(&root, None)
        };
        for _ in 0..2 {
            store(one, tree(1));
            store(two, tree(2));
        }
        assert!(with_node(one, WidgetId::from_raw(1), |_, _| ()).is_ok());
        assert!(with_node(two, WidgetId::from_raw(2), |_, _| ()).is_ok());
        assert!(with_node(one, WidgetId::from_raw(2), |_, _| ()).is_err());
        shutdown(one);
        assert!(with_node(one, WidgetId::from_raw(1), |_, _| ()).is_err());
        assert!(with_node(two, WidgetId::from_raw(2), |_, _| ()).is_ok());
    }

    /// What Narrator does when an arrow moved the caret, and in a table.
    #[test]
    fn a_client_reads_the_letter_at_the_caret_and_the_name_of_a_column() {
        use crate::{AccessRole, Semantics};
        let window = 3 as Handle;
        let id = WidgetId::from_raw;
        let node = |at: u64, semantics: Semantics, children| {
            LayoutNode::new(id(at), "", WidgetRole::Control, Rect::new(0., 0., 80., 40.))
                .with_semantics(semantics)
                .with_children(children)
        };
        let cell = |at, role, name: &str| node(at, Semantics::new(role).named(name), vec![]);
        let rows = vec![
            cell(4, AccessRole::ColumnHeader, "City"),
            node(
                5,
                Semantics::new(AccessRole::Row).named("Bergen"),
                vec![cell(6, AccessRole::Cell, "Bergen")],
            ),
        ];
        let note = Semantics::new(AccessRole::MultilineTextBox)
            .with_text_value("Rain ü.\nSun")
            .with_text_selection(5..5);
        let table = Semantics::new(AccessRole::Table).named("Weather");
        let page = vec![node(2, note, vec![]), node(3, table, rows)];
        let root = LayoutNode::new(id(1), "", WidgetRole::Container, Rect::ZERO);
        store(
            window,
            AccessibilityTree::from_layout(&root.with_children(page), None),
        );
        // Safety: each pointer comes from the call before it, which answered `S_OK`, and is given
        // back once.
        unsafe {
            let ask = |at: u64, pattern: i32| {
                let element = new_provider(window, id(at));
                let mut found = null_mut();
                assert_eq!(
                    simple_get_pattern_provider(element, pattern, &mut found),
                    S_OK
                );
                assert!(!found.is_null());
                release::<SLOT_SIMPLE>(element);
                found
            };
            assert_eq!(
                text::said_at_caret(ask(2, pattern::TEXT)),
                ["ü", "ü", "Rain ü.\n"]
            );
            let cell = ask(6, pattern::GRID_ITEM);
            assert_eq!(grid::place_of(cell), (0, 0));
        }
        shutdown(window);
    }
}
