//! What a short straight stroke may cost. Hatching, chart ticks and waveforms draw thousands
//! of them, so work done once more for each shows. Time is too unsteady to test; memory
//! taken is not.
use rusty_gui::graphics::{LineCap, PathBuilder, Stroke, stroke_path};
use rusty_gui::{Color, Pixmap, Point};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

thread_local! {
    static TAKEN: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call goes on to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        TAKEN.with(|n| n.set(n.get() + 1));
        // SAFETY: the layout is the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: the pointer came from the system allocator with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        TAKEN.with(|n| n.set(n.get() + 1));
        // SAFETY: as for `dealloc`, and the caller's new size.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn a_short_line_takes_no_more_memory_than_its_points_and_its_outline() {
    const LINES: usize = 1_000;
    let mut builder = PathBuilder::new();
    for i in 0..LINES {
        let at = Point::new(2. + (i % 50) as f32 * 4., 2. + (i / 50) as f32 * 6.);
        builder
            .move_to(at)
            .line_to(Point::new(at.x + 2., at.y + 4.));
    }
    let path = builder.build();
    let mut target = Pixmap::new(210, 130, 1.);
    for cap in [LineCap::Butt, LineCap::Square] {
        let mut stroke = Stroke::new(1., Color::WHITE);
        stroke.cap = cap;
        let before = TAKEN.with(Cell::get);
        stroke_path(&mut target, &path, stroke);
        let taken = TAKEN.with(Cell::get) - before;
        // The rest covers what the whole path needs, however many lines it has.
        assert!(
            taken <= 2 * LINES + 100,
            "{cap:?}: {taken} for {LINES} lines"
        );
    }
}
