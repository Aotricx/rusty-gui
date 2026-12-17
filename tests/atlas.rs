//! Atlas packing, upload bounds and stale handle rejection.
use rusty_gui::FontWeight;
use rusty_gui::renderer::{DirtyRect, GlyphAtlas, GlyphKey};
fn key(glyph: u32) -> GlyphKey {
    GlyphKey {
        face: 0,
        glyph,
        physical_size: 16,
        weight: FontWeight::Regular,
        subpixel_bin: 0,
    }
}

#[test]
fn shelves_keep_transparent_gutters_and_report_exact_uploads() {
    let mut atlas = GlyphAtlas::new(8, 8, 2);
    let a = atlas
        .insert(key(1), 2, 2, &[1, 2, 3, 4])
        .unwrap_or_else(|| panic!("missing entry"));
    assert_eq!((a.page, a.x, a.y), (0, 1, 1));
    assert_eq!(a.uv, [0.125, 0.125, 0.375, 0.375]);
    assert_eq!(
        atlas.take_dirty(0),
        Some(DirtyRect {
            x: 0,
            y: 0,
            width: 4,
            height: 4
        })
    );
    assert_eq!(atlas.take_dirty(0), None);
    let b = atlas
        .insert(key(2), 2, 2, &[255; 4])
        .unwrap_or_else(|| panic!("missing entry"));
    let c = atlas
        .insert(key(3), 2, 2, &[255; 4])
        .unwrap_or_else(|| panic!("missing entry"));
    assert_eq!((b.x, b.y, c.x, c.y), (5, 1, 1, 5));
    assert_eq!(
        &atlas.pages()[0].pixels()[8..16],
        &[0, 1, 2, 0, 0, 255, 255, 0]
    );
    assert_eq!(
        atlas.take_dirty(0),
        Some(DirtyRect {
            x: 0,
            y: 0,
            width: 8,
            height: 8
        })
    );
    assert_eq!(atlas.get(key(1)), Some(a));
    assert_eq!(atlas.take_dirty(0), None);
    assert_eq!((atlas.stats().hits, atlas.stats().misses), (1, 3));
}

#[test]
fn eviction_reclaims_only_the_cold_page_and_clears_old_pixels() {
    let mut atlas = GlyphAtlas::new(6, 6, 2);
    let a = atlas
        .insert(key(1), 4, 4, &[255; 16])
        .unwrap_or_else(|| panic!("missing entry"));
    let b = atlas
        .insert(key(2), 4, 4, &[255; 16])
        .unwrap_or_else(|| panic!("missing entry"));
    assert_ne!(a.page, b.page);
    atlas.take_dirty(b.page);
    assert_eq!(atlas.get(key(1)), Some(a));
    let c = atlas
        .insert(key(3), 1, 1, &[42])
        .unwrap_or_else(|| panic!("missing entry"));
    assert_eq!(c.page, b.page);
    assert!(c.generation > b.generation && !atlas.is_current(b));
    assert!(atlas.is_current(a) && atlas.is_current(c));
    assert_eq!(atlas.get(key(2)), None);
    assert_eq!(
        atlas.take_dirty(c.page),
        Some(DirtyRect {
            x: 0,
            y: 0,
            width: 6,
            height: 6
        })
    );
    assert_eq!(
        atlas.pages()[c.page].pixels().iter().copied().sum::<u8>(),
        42
    );
    assert_eq!(atlas.stats().evictions, 1);
    for i in 4..1000 {
        assert!(atlas.insert(key(i), 4, 4, &[1; 16]).is_some());
    }
    assert_eq!(atlas.pages().len(), 2);
    assert_eq!(atlas.len(), 2);
}

#[test]
fn rejected_masks_do_not_allocate_or_evict() {
    let mut atlas = GlyphAtlas::new(6, 6, 1);
    assert!(atlas.insert(key(1), 0, 2, &[]).is_none());
    assert!(atlas.insert(key(2), 2, 0, &[]).is_none());
    assert!(atlas.insert(key(3), 3, 3, &[0; 8]).is_none());
    assert!(atlas.insert(key(4), u32::MAX, 2, &[]).is_none());
    assert!(atlas.pages().is_empty());
    let a = atlas
        .insert(key(5), 4, 4, &[1; 16])
        .unwrap_or_else(|| panic!("missing entry"));
    assert!(atlas.insert(key(6), 5, 1, &[1; 5]).is_none());
    assert!(atlas.is_current(a));
    assert!(
        GlyphAtlas::new(8, 8, 0)
            .insert(key(1), 1, 1, &[1])
            .is_none()
    );
}
