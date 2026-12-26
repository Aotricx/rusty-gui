//! Text by the letter, word and line, with the caret and what is selected.
use super::*;
use crate::accessibility::uia_text::{Span, Unit};
use crate::accessibility::words::{Piece, Words, spelled};
use std::cell::Cell;

const IID_TEXT_RANGE: Guid = guid(
    0x5347ad7b,
    0xc355,
    0x46f8,
    [0xaf, 0xf5, 0x90, 0x90, 0x33, 0x58, 0x2f, 0x63],
);
/// `SupportedTextSelection_Single`.
const ONE_SELECTION: i32 = 1;
/// `UIA_IsReadOnlyAttributeId`.
const IS_READ_ONLY: i32 = 40015;
/// `UIA_AnnotationTypesAttributeId`.
const ANNOTATIONS: i32 = 40031;
/// `AnnotationType_SpellingError`.
const SPELLING_ERROR: i32 = 60001;
const VT_ARRAY: u16 = 0x2000;

#[repr(C)]
struct UiaPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
pub(super) struct TextVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    selection: OutPtrFn,
    visible_ranges: OutPtrFn,
    range_from_child:
        unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> Hresult,
    range_from_point: unsafe extern "system" fn(*mut c_void, UiaPoint, *mut *mut c_void) -> Hresult,
    document_range: OutPtrFn,
    supported_selection: OutI32Fn,
}

pub(super) static TEXT_VTBL: TextVtbl = TextVtbl {
    query_interface: query_interface::<SLOT_TEXT>,
    add_ref: add_ref::<SLOT_TEXT>,
    release: release::<SLOT_TEXT>,
    selection: text_selection,
    visible_ranges: text_document,
    range_from_child: text_range_from_child,
    range_from_point: text_range_from_point,
    document_range: text_whole,
    supported_selection: text_supported_selection,
};

type FindFn =
    unsafe extern "system" fn(*mut c_void, *const u16, i32, i32, *mut *mut c_void) -> Hresult;

#[repr(C)]
struct RangeVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    clone: OutPtrFn,
    compare: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i32) -> Hresult,
    compare_endpoints:
        unsafe extern "system" fn(*mut c_void, i32, *mut c_void, i32, *mut i32) -> Hresult,
    expand: unsafe extern "system" fn(*mut c_void, i32) -> Hresult,
    find_attribute:
        unsafe extern "system" fn(*mut c_void, i32, Variant, i32, *mut *mut c_void) -> Hresult,
    find_text: FindFn,
    attribute: unsafe extern "system" fn(*mut c_void, i32, *mut Variant) -> Hresult,
    rectangles: OutPtrFn,
    enclosing_element: OutPtrFn,
    text: unsafe extern "system" fn(*mut c_void, i32, *mut *mut u16) -> Hresult,
    move_by: unsafe extern "system" fn(*mut c_void, i32, i32, *mut i32) -> Hresult,
    move_endpoint: unsafe extern "system" fn(*mut c_void, i32, i32, i32, *mut i32) -> Hresult,
    move_endpoint_to: unsafe extern "system" fn(*mut c_void, i32, *mut c_void, i32) -> Hresult,
    select: CallFn,
    add_to_selection: CallFn,
    remove_from_selection: CallFn,
    scroll_into_view: unsafe extern "system" fn(*mut c_void, i32) -> Hresult,
    children: OutPtrFn,
}

static RANGE: RangeVtbl = RangeVtbl {
    query_interface: range_query,
    add_ref: range_add_ref,
    release: range_release,
    clone: range_clone,
    compare: range_compare,
    compare_endpoints: range_compare_endpoints,
    expand: range_expand,
    find_attribute: range_find_attribute,
    find_text: range_find_text,
    attribute: range_attribute,
    rectangles: range_rectangles,
    enclosing_element: range_element,
    text: range_text,
    move_by: range_move,
    move_endpoint: range_move_endpoint,
    move_endpoint_to: range_move_endpoint_to,
    select: range_select,
    add_to_selection: range_refuse,
    remove_from_selection: range_refuse,
    scroll_into_view: range_scroll_into_view,
    children: range_children,
};

/// A piece of the text of one element. A client keeps it while the text goes on changing, so it
/// holds only places and takes the words anew for each call.
#[repr(C)]
struct TextRange {
    vtbl: *const RangeVtbl,
    refs: AtomicU32,
    hwnd: Handle,
    id: WidgetId,
    span: Cell<Span>,
}

fn new_range(hwnd: Handle, id: WidgetId, span: Span) -> *mut c_void {
    Box::into_raw(Box::new(TextRange {
        vtbl: &RANGE,
        refs: AtomicU32::new(1),
        hwnd,
        id,
        span: Cell::new(span),
    }))
    .cast()
}

fn words_of(hwnd: Handle, id: WidgetId) -> Result<Words, Hresult> {
    with_node(hwnd, id, |node, _| {
        let text = uia::text_content(node)?;
        Some(Words::new(text, node.text_selection.clone(), false))
    })?
    .ok_or(UNAVAILABLE)
}

// ---------------------------------------------------------------------------------------------
// ITextProvider
// ---------------------------------------------------------------------------------------------

unsafe extern "system" fn text_selection(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_TEXT>(this) };
    let array = words_of(p.hwnd, p.id).map(|words| {
        let span = Span {
            start: words.selection.start,
            end: words.selection.end,
        };
        element_array(vec![new_range(p.hwnd, p.id, span)])
    });
    put_result(out, array)
}

fn whole(p: &Provider) -> Result<*mut c_void, Hresult> {
    let words = words_of(p.hwnd, p.id)?;
    let all = Span::default().enclosing(&words, Unit::All);
    Ok(new_range(p.hwnd, p.id, all))
}

unsafe extern "system" fn text_document(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_TEXT>(this) };
    put_result(out, whole(p).map(|range| element_array(vec![range])))
}

unsafe extern "system" fn text_whole(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    put_result(out, whole(unsafe { obj::<SLOT_TEXT>(this) }))
}

unsafe extern "system" fn text_range_from_child(
    _this: *mut c_void,
    _child: *mut c_void,
    out: *mut *mut c_void,
) -> Hresult {
    // Nothing stands inside of a text.
    put(out, null_mut());
    E_INVALIDARG
}

unsafe extern "system" fn text_range_from_point(
    this: *mut c_void,
    at: UiaPoint,
    out: *mut *mut c_void,
) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_TEXT>(this) };
    let scale = super::super::windows_scale::of(p.hwnd);
    let at = uia::screen_to_logical(at.x, at.y, client_origin(p.hwnd), scale);
    let start = words_of(p.hwnd, p.id).and_then(|words| {
        let bounds = with_node(p.hwnd, p.id, |node, _| node.bounds)?;
        let lines = words.line(0).1;
        let part = (at.y - bounds.y) / bounds.height.max(1.);
        let line = ((part.max(0.) * lines as f32) as usize).min(lines - 1);
        let mut start = Span::default();
        for _ in 0..line {
            start = Span::default().with(false, words.around(start.start, Piece::Line).end);
        }
        Ok(start.start)
    });
    let range = start.map(|start| new_range(p.hwnd, p.id, Span { start, end: start }));
    put_result(out, range)
}

unsafe extern "system" fn text_supported_selection(_this: *mut c_void, out: *mut i32) -> Hresult {
    put(out, ONE_SELECTION)
}

// ---------------------------------------------------------------------------------------------
// ITextRangeProvider
// ---------------------------------------------------------------------------------------------

/// Borrows the range behind `this`.
///
/// # Safety
/// `this` must be a live pointer from [`new_range`].
unsafe fn range<'a>(this: *mut c_void) -> &'a TextRange {
    // Safety: forwarded from the caller.
    unsafe { &*this.cast::<TextRange>() }
}

/// The place of the other range of a comparison, if it is one of ours on the same text.
///
/// # Safety
/// `other` must be null or a live interface pointer.
unsafe fn other_span(r: &TextRange, other: *mut c_void) -> Option<Span> {
    // Safety: every COM object begins with the address of its table of functions.
    let ours = !other.is_null() && unsafe { *other.cast::<*const RangeVtbl>() } == &raw const RANGE;
    if !ours {
        return None;
    }
    // Safety: only `new_range` makes objects with this table.
    let other = unsafe { range(other) };
    (other.hwnd == r.hwnd && other.id == r.id).then(|| other.span.get())
}

impl TextRange {
    /// Runs `f` on the words as they are now and the range pulled into them.
    fn with<R>(&self, f: impl FnOnce(&Words, Span) -> R) -> Result<R, Hresult> {
        let words = words_of(self.hwnd, self.id)?;
        let span = self.span.get().within(&words);
        Ok(f(&words, span))
    }

    /// Changes the range by what `f` answers.
    fn change<R>(&self, f: impl FnOnce(&Words, Span) -> (Span, R)) -> Result<R, Hresult> {
        let (span, answer) = self.with(f)?;
        self.span.set(span);
        Ok(answer)
    }
}

fn end_of(span: Span, endpoint: i32) -> usize {
    if endpoint == 0 { span.start } else { span.end }
}

unsafe extern "system" fn range_query(
    this: *mut c_void,
    iid: *const Guid,
    out: *mut *mut c_void,
) -> Hresult {
    if iid.is_null() || out.is_null() {
        return E_INVALIDARG;
    }
    // Safety: `iid` was just checked non-null.
    let wanted = unsafe { *iid };
    if wanted != IID_UNKNOWN && wanted != IID_TEXT_RANGE {
        put(out, null_mut());
        return E_NOINTERFACE;
    }
    // Safety: COM contract; `this` is live and gains the reference handed out.
    unsafe { range_add_ref(this) };
    put(out, this)
}

unsafe extern "system" fn range_add_ref(this: *mut c_void) -> u32 {
    // Safety: COM contract; `this` is a live range.
    unsafe { range(this) }.refs.fetch_add(1, Ordering::AcqRel) + 1
}

unsafe extern "system" fn range_release(this: *mut c_void) -> u32 {
    // Safety: COM contract; `this` is a live range.
    let left = unsafe { range(this) }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        // Safety: the last reference is gone and `new_range` made it with `Box::into_raw`.
        drop(unsafe { Box::from_raw(this.cast::<TextRange>()) });
    }
    left
}

unsafe extern "system" fn range_clone(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    if out.is_null() {
        return E_INVALIDARG;
    }
    put(out, new_range(r.hwnd, r.id, r.span.get()))
}

unsafe extern "system" fn range_compare(
    this: *mut c_void,
    other: *mut c_void,
    out: *mut i32,
) -> Hresult {
    // Safety: COM contract; both are live interface pointers.
    let (r, other) = unsafe { (range(this), other_span(range(this), other)) };
    put(out, bool32(other == Some(r.span.get())))
}

unsafe extern "system" fn range_compare_endpoints(
    this: *mut c_void,
    endpoint: i32,
    other: *mut c_void,
    other_endpoint: i32,
    out: *mut i32,
) -> Hresult {
    // Safety: COM contract; both are live interface pointers.
    let (r, other) = unsafe { (range(this), other_span(range(this), other)) };
    let Some(other) = other else {
        return E_INVALIDARG;
    };
    let (here, there) = (
        end_of(r.span.get(), endpoint),
        end_of(other, other_endpoint),
    );
    put(out, here as i32 - there as i32)
}

unsafe extern "system" fn range_expand(this: *mut c_void, unit: i32) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    let Some(unit) = Unit::from_raw(unit) else {
        return E_INVALIDARG;
    };
    match r.change(|words, span| (span.enclosing(words, unit), ())) {
        Ok(()) => S_OK,
        Err(code) => code,
    }
}

unsafe extern "system" fn range_find_attribute(
    _this: *mut c_void,
    _attribute: i32,
    _value: Variant,
    _backward: i32,
    out: *mut *mut c_void,
) -> Hresult {
    put(out, null_mut())
}

unsafe extern "system" fn range_find_text(
    this: *mut c_void,
    text: *const u16,
    backward: i32,
    ignore_case: i32,
    out: *mut *mut c_void,
) -> Hresult {
    // Safety: COM contract; `this` is a live range and `text` a NUL-terminated string or null.
    let (r, text) = unsafe { (range(this), read_wide(text)) };
    let found = r.with(|words, span| span.find(words, &text, backward != 0, ignore_case != 0));
    let found = found.map(|at| at.map_or(null_mut(), |span| new_range(r.hwnd, r.id, span)));
    put_result(out, found)
}

unsafe extern "system" fn range_attribute(
    this: *mut c_void,
    attribute: i32,
    out: *mut Variant,
) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    if attribute == IS_READ_ONLY {
        let fixed = with_node(r.hwnd, r.id, |node, _| uia::value_info(node).1);
        return put_result(
            out,
            fixed.map(|on| Variant::from_prop(&PropValue::Bool(on))),
        );
    }
    if attribute == ANNOTATIONS {
        let part = r.with(|words, span| (span, words.chars.iter().collect::<String>()));
        let wrong = part.and_then(|(span, text)| {
            let (part, wrong) = with_node(r.hwnd, r.id, |n, _| {
                spelled(&text, &n.misspelled, span.start)
            })?;
            Ok(wrong && span.end <= part.end)
        });
        if wrong == Ok(true) {
            let unknown = safe_array(VT_I4, &[SPELLING_ERROR]);
            return put(
                out,
                Variant::typed(VT_ARRAY | VT_I4, VariantData { unknown }),
            );
        }
    }
    let mut unknown = null_mut();
    // Safety: `unknown` is a valid out pointer; the reference passes to the caller below.
    let code = unsafe { UiaGetReservedNotSupportedValue(&mut unknown) };
    if code < 0 {
        return code;
    }
    put(out, Variant::typed(VT_UNKNOWN, VariantData { unknown }))
}

unsafe extern "system" fn range_rectangles(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    let lines = r.with(|words, span| {
        // The line break at the end of a line does not reach into the next one.
        let last = span.end.saturating_sub(1).max(span.start);
        (
            words.line(span.start).0,
            words.line(last).0,
            words.line(0).1,
        )
    });
    let area = lines.and_then(|(first, last, count)| {
        let mut area = with_node(r.hwnd, r.id, |node, _| node.bounds)?;
        let each = area.height / count as f32;
        area.y += each * first as f32;
        area.height = each * (last - first + 1) as f32;
        let scale = super::super::windows_scale::of(r.hwnd);
        let shown = uia::bounds_to_screen(area, client_origin(r.hwnd), scale);
        let sides = [shown.left, shown.top, shown.width, shown.height];
        Ok(safe_array(VT_R8, &sides))
    });
    put_result(out, area)
}

unsafe extern "system" fn range_element(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    put(out, provider_if_present(r.hwnd, Some(r.id)))
}

unsafe extern "system" fn range_text(this: *mut c_void, most: i32, out: *mut *mut u16) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    let text = r.with(|words, span| {
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let part = words.chars[span.start..span.end].iter().take(most);
        part.collect::<String>()
    });
    put_result(out, text.map(|text| alloc_bstr(&text)))
}

unsafe extern "system" fn range_move(
    this: *mut c_void,
    unit: i32,
    count: i32,
    out: *mut i32,
) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    let Some(unit) = Unit::from_raw(unit) else {
        return E_INVALIDARG;
    };
    put_result(out, r.change(|words, span| span.moved(words, unit, count)))
}

unsafe extern "system" fn range_move_endpoint(
    this: *mut c_void,
    endpoint: i32,
    unit: i32,
    count: i32,
    out: *mut i32,
) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    let Some(unit) = Unit::from_raw(unit) else {
        return E_INVALIDARG;
    };
    let went = r.change(|words, span| span.stretched(words, endpoint != 0, unit, count));
    put_result(out, went)
}

unsafe extern "system" fn range_move_endpoint_to(
    this: *mut c_void,
    endpoint: i32,
    other: *mut c_void,
    other_endpoint: i32,
) -> Hresult {
    // Safety: COM contract; both are live interface pointers.
    let (r, other) = unsafe { (range(this), other_span(range(this), other)) };
    let Some(other) = other else {
        return E_INVALIDARG;
    };
    let to = end_of(other, other_endpoint);
    r.span.set(r.span.get().with(endpoint != 0, to));
    S_OK
}

unsafe extern "system" fn range_select(this: *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live range.
    let r = unsafe { range(this) };
    let bytes = r.with(|words, span| words.byte(span.start)..words.byte(span.end));
    match bytes {
        Ok(bytes) => submit(r.hwnd, r.id, |node| {
            if node.supports(AccessActionKind::SetTextSelection) && !node.states.disabled {
                Ok(Some(AccessAction::SetTextSelection(bytes)))
            } else {
                Err(UiaError::NotSupported)
            }
        }),
        Err(code) => code,
    }
}

unsafe extern "system" fn range_refuse(_this: *mut c_void) -> Hresult {
    UiaError::NotSupported.hresult()
}

unsafe extern "system" fn range_scroll_into_view(_this: *mut c_void, _top: i32) -> Hresult {
    // A field follows its caret by itself.
    S_OK
}

unsafe extern "system" fn range_children(_this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    put(out, element_array(Vec::new()))
}

/// The letter, word and line at the caret, asked for as a client does.
///
/// # Safety
/// `text` must be a live text provider. Its reference is given back.
#[cfg(test)]
pub(super) unsafe fn said_at_caret(text: *mut c_void) -> [String; 3] {
    // Safety: every pointer used comes from the call before it.
    unsafe {
        let table = &**text.cast::<*const TextVtbl>();
        let (mut array, mut data) = (null_mut(), null_mut());
        assert_eq!((table.selection)(text, &mut array), S_OK);
        assert_eq!(SafeArrayAccessData(array, &mut data), S_OK);
        let caret = *data.cast::<*mut c_void>();
        let said = [0, 2, 3].map(|unit| {
            let mut copy = null_mut();
            assert_eq!((RANGE.clone)(caret, &mut copy), S_OK);
            assert_eq!((RANGE.expand)(copy, unit), S_OK);
            let mut words = null_mut();
            assert_eq!((RANGE.text)(copy, -1, &mut words), S_OK);
            let said = read_wide(words);
            SysFreeString(words);
            assert_eq!((RANGE.release)(copy), 0);
            said
        });
        SafeArrayUnaccessData(array);
        // Destroying the array gives back the reference of the range in it.
        assert_eq!(SafeArrayDestroy(array), S_OK);
        (table.release)(text);
        said
    }
}

#[cfg(test)]
#[link(name = "oleaut32")]
unsafe extern "system" {
    fn SafeArrayDestroy(array: *mut c_void) -> Hresult;
}
