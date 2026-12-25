//! Shared cluster metrics and bounded raster storage.
use rusty_gui::{
    FontWeight, Pixmap, Point, Theme, font,
    text::{TextLayout, TextPosition, next_grapheme},
};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The glyph cache belongs to the whole process, and measuring an emoji fills it too: a test
/// that counts what the small cache still holds must not run beside one that adds to it.
fn alone() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn shaped_clusters_match_carets_and_hit_testing() {
    let _turn = alone();
    let text = "AV e\u{301} 日 Жд 👩🏽‍💻";
    let weight = FontWeight::SemiBold;
    let run = font::shape_run(text, 15., weight);
    let layout = TextLayout::single_line(text, 15., weight);
    let mut byte = 0;
    let mut x = 0.;
    while byte < text.len() {
        let end = next_grapheme(text, byte);
        let cluster = run
            .glyphs
            .iter()
            .filter(|g| g.cluster == (byte..end))
            .collect::<Vec<_>>();
        assert!(!cluster.is_empty());
        assert_eq!(layout.hit_test(Point::new(x, 0.)).byte, byte);
        for g in cluster {
            assert!(g.offset.x.is_finite());
            x += g.advance;
        }
        assert!((layout.caret_rect(TextPosition::at(end), 1.).x - x).abs() < 0.001);
        assert_eq!(
            font::hit_test_x(text, x, 15., weight),
            text[..end].chars().count()
        );
        byte = end;
    }
    assert_eq!(x, run.width);
    assert_eq!(font::measure_text(text, 15., weight).width, x);
}

#[test]
fn raster_budget_evicts_and_warm_draws_are_stable() {
    let _turn = alone();
    if !font::has_system_truetype() {
        return;
    }
    let initial = font::glyph_cache_stats();
    font::set_glyph_cache_budget(4096);
    let paint = |text: &str, size: f32| {
        let mut p = Pixmap::new(100, 36, 1.);
        p.canvas().draw_text(
            text,
            Point::ZERO,
            size,
            FontWeight::Regular,
            Theme::default_dark().palette.text,
        );
        p
    };
    let first = paint("AV", 15.);
    for n in 0..40 {
        paint(
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            11. + n as f32 * 0.5,
        );
        assert!(font::glyph_cache_stats().bytes <= 4096);
    }
    let stats = font::glyph_cache_stats();
    assert!(stats.evictions > initial.evictions);
    paint("AV", 15.);
    let warm = paint("AV", 15.);
    assert!(font::glyph_cache_stats().hits >= stats.hits + 2);
    for y in 0..36 {
        for x in 0..100 {
            assert_eq!(first.pixel(x, y), warm.pixel(x, y));
        }
    }
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                for size in 12..30 {
                    paint("Sample Ω Ж", size as f32);
                    let s = font::glyph_cache_stats();
                    assert!(s.bytes <= s.budget);
                }
            });
        }
        for budget in [128, 4096, 0, 2048, 4096] {
            font::set_glyph_cache_budget(budget);
        }
    });
    font::set_glyph_cache_budget(0);
    assert_eq!(font::glyph_cache_stats().entries, 0);
    font::set_glyph_cache_budget(initial.budget);
}
