//! Tables: how many rows and columns there are, and where a cell is.
use super::*;
use crate::accessibility::shape::{TableShape, table_of};

/// `RowOrColumnMajor_RowMajor`.
const BY_ROWS: i32 = 0;

#[repr(C)]
pub(super) struct GridVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    item: unsafe extern "system" fn(*mut c_void, i32, i32, *mut *mut c_void) -> Hresult,
    row_count: OutI32Fn,
    column_count: OutI32Fn,
}

#[repr(C)]
pub(super) struct GridItemVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    row: OutI32Fn,
    column: OutI32Fn,
    row_span: OutI32Fn,
    column_span: OutI32Fn,
    containing_grid: OutPtrFn,
}

#[repr(C)]
pub(super) struct TableVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    row_headers: OutPtrFn,
    column_headers: OutPtrFn,
    major: OutI32Fn,
}

#[repr(C)]
pub(super) struct TableItemVtbl {
    query_interface: QueryFn,
    add_ref: RefFn,
    release: RefFn,
    row_headers: OutPtrFn,
    column_headers: OutPtrFn,
}

pub(super) static GRID_VTBL: GridVtbl = GridVtbl {
    query_interface: query_interface::<SLOT_GRID>,
    add_ref: add_ref::<SLOT_GRID>,
    release: release::<SLOT_GRID>,
    item: grid_item,
    row_count: grid_rows,
    column_count: grid_columns,
};

pub(super) static GRID_ITEM_VTBL: GridItemVtbl = GridItemVtbl {
    query_interface: query_interface::<SLOT_GRID_ITEM>,
    add_ref: add_ref::<SLOT_GRID_ITEM>,
    release: release::<SLOT_GRID_ITEM>,
    row: cell_row,
    column: cell_column,
    row_span: cell_span,
    column_span: cell_span,
    containing_grid: cell_grid,
};

pub(super) static TABLE_VTBL: TableVtbl = TableVtbl {
    query_interface: query_interface::<SLOT_TABLE>,
    add_ref: add_ref::<SLOT_TABLE>,
    release: release::<SLOT_TABLE>,
    row_headers: no_elements,
    column_headers: table_headers,
    major: table_major,
};

pub(super) static TABLE_ITEM_VTBL: TableItemVtbl = TableItemVtbl {
    query_interface: query_interface::<SLOT_TABLE_ITEM>,
    add_ref: add_ref::<SLOT_TABLE_ITEM>,
    release: release::<SLOT_TABLE_ITEM>,
    row_headers: no_elements,
    column_headers: cell_headers,
};

unsafe extern "system" fn grid_item(
    this: *mut c_void,
    row: i32,
    column: i32,
    out: *mut *mut c_void,
) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_GRID>(this) };
    let found = with_node(p.hwnd, p.id, |table, _| {
        let shape = TableShape::of(table);
        let cells = &shape.rows.get(usize::try_from(row).ok()?)?.1;
        Some(cells.get(usize::try_from(column).ok()?)?.id)
    });
    match found {
        Ok(Some(id)) => put(out, provider_if_present(p.hwnd, Some(id))),
        Ok(None) => E_INVALIDARG,
        Err(code) => code,
    }
}

unsafe extern "system" fn grid_rows(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_GRID>(this) };
    let rows = with_node(p.hwnd, p.id, |n, _| TableShape::of(n).rows.len() as i32);
    put_result(out, rows)
}

unsafe extern "system" fn grid_columns(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_GRID>(this) };
    let columns = with_node(p.hwnd, p.id, |n, _| TableShape::of(n).columns() as i32);
    put_result(out, columns)
}

/// The table around a cell, with the cell's row and column in it and the name of the column.
fn place(p: &Provider) -> Result<(WidgetId, i32, i32, Option<WidgetId>), Hresult> {
    with_node(p.hwnd, p.id, |cell, tree| {
        let table = table_of(&tree.root, cell.id)?;
        let shape = TableShape::of(table);
        let (row, column) = shape.place(cell.id)?;
        let row = row.checked_sub(usize::from(!shape.headers.is_empty()))?;
        let name = shape.headers.get(column).map(|h| h.id);
        Some((table.id, row as i32, column as i32, name))
    })?
    .ok_or(UNAVAILABLE)
}

unsafe extern "system" fn cell_row(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_GRID_ITEM>(this) };
    put_result(out, place(p).map(|(_, row, ..)| row))
}

unsafe extern "system" fn cell_column(this: *mut c_void, out: *mut i32) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_GRID_ITEM>(this) };
    put_result(out, place(p).map(|(_, _, column, _)| column))
}

unsafe extern "system" fn cell_span(_this: *mut c_void, out: *mut i32) -> Hresult {
    put(out, 1)
}

unsafe extern "system" fn cell_grid(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_GRID_ITEM>(this) };
    let table = place(p).map(|(table, ..)| provider_if_present(p.hwnd, Some(table)));
    put_result(out, table)
}

unsafe extern "system" fn no_elements(_this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    put(out, element_array(Vec::new()))
}

unsafe extern "system" fn table_major(_this: *mut c_void, out: *mut i32) -> Hresult {
    put(out, BY_ROWS)
}

unsafe extern "system" fn table_headers(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_TABLE>(this) };
    let names = with_node(p.hwnd, p.id, |table, _| {
        let names = TableShape::of(table).headers;
        names.iter().map(|h| h.id).collect::<Vec<_>>()
    });
    let names = names.map(|ids| ids.into_iter().map(|id| new_provider(p.hwnd, id)).collect());
    put_result(out, names.map(element_array))
}

unsafe extern "system" fn cell_headers(this: *mut c_void, out: *mut *mut c_void) -> Hresult {
    // Safety: COM contract; `this` is a live interface pointer of this slot.
    let p = unsafe { obj::<SLOT_TABLE_ITEM>(this) };
    let name = place(p).map(|(.., name)| name);
    let name = name.map(|id| id.map(|id| new_provider(p.hwnd, id)).into_iter().collect());
    put_result(out, name.map(element_array))
}

/// Row and column of a cell, asked for as a client does.
///
/// # Safety
/// `cell` must be a live grid item provider. Its reference is given back.
#[cfg(test)]
pub(super) unsafe fn place_of(cell: *mut c_void) -> (i32, i32) {
    let (mut row, mut column, mut names) = (-1, -1, null_mut());
    // Safety: `cell` is live and the out pointers are valid.
    unsafe {
        let table = &**cell.cast::<*const GridItemVtbl>();
        assert_eq!((table.row)(cell, &mut row), S_OK);
        assert_eq!((table.column)(cell, &mut column), S_OK);
        let owner = base::<SLOT_GRID_ITEM>(cell);
        assert_eq!(
            cell_headers(slot_ptr(owner, SLOT_TABLE_ITEM), &mut names),
            S_OK
        );
        assert!(!names.is_null());
        (table.release)(cell);
    }
    (row, column)
}
