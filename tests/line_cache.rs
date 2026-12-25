//! Shaped-line cache: identical results, hit statistics, bounded memory.
use rusty_gui::font::FontWeight;
use rusty_gui::text::{LineLayoutCache, TextLayout, WrapMode};

const TEXTS: [&str; 4] = [
    "Hello, world",
    "A longer paragraph that will need to wrap across several lines of text.",
    "Ünïcödé — mixed 世界",
    "",
];

#[test]
fn cached_layout_equals_uncached_layout() {
    let mut cache = LineLayoutCache::default();
    for text in TEXTS {
        for (wrap, limit) in [
            (WrapMode::None, None),
            (WrapMode::Word, Some(120.)),
            (WrapMode::Glyph, Some(60.)),
        ] {
            for weight in [FontWeight::Regular, FontWeight::SemiBold] {
                let want = TextLayout::layout(text, 14., weight, wrap, limit).aligned();
                let a = cache.layout(text, 14., weight, wrap, limit, 2.);
                let b = cache.layout(text, 14., weight, wrap, limit, 2.);
                assert_eq!(*a, want);
                assert_eq!(*b, want);
            }
        }
    }
}

#[test]
fn unchanged_text_hits_across_frames_and_changes_miss() {
    let mut cache = LineLayoutCache::default();
    let shape = |c: &mut LineLayoutCache, size: f32, scale: f32| {
        for t in TEXTS {
            c.layout(
                t,
                size,
                FontWeight::Regular,
                WrapMode::Word,
                Some(200.),
                scale,
            );
        }
    };
    shape(&mut cache, 14., 1.);
    assert_eq!(cache.stats().misses, TEXTS.len() as u64);
    for _ in 0..10 {
        cache.finish_frame();
        shape(&mut cache, 14., 1.);
    }
    let s = cache.stats();
    assert_eq!(
        s.misses,
        TEXTS.len() as u64,
        "unchanged frames never re-shape"
    );
    assert_eq!(s.promoted, 10 * TEXTS.len() as u64);
    assert!(s.hit_rate() > 0.9);
    // A different size or scale is a different entry.
    shape(&mut cache, 15., 1.);
    shape(&mut cache, 14., 2.);
    assert_eq!(cache.stats().misses, 3 * TEXTS.len() as u64);
}

#[test]
fn unused_entries_are_evicted_and_memory_is_bounded() {
    let mut cache = LineLayoutCache::default();
    cache.layout(
        "gone soon",
        14.,
        FontWeight::Regular,
        WrapMode::None,
        None,
        1.,
    );
    cache.finish_frame();
    assert_eq!(cache.len(), 1);
    cache.finish_frame();
    assert!(
        cache.is_empty(),
        "an entry unused for a full frame is dropped"
    );
    assert_eq!(cache.stats().evicted, 1);

    // Even with no frame boundaries, retention never exceeds two generations.
    let mut small = LineLayoutCache::with_capacity(8);
    for i in 0..1000 {
        small.layout(
            &format!("line {i}"),
            14.,
            FontWeight::Regular,
            WrapMode::None,
            None,
            1.,
        );
        assert!(small.len() <= 16);
    }
}
