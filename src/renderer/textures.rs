//! Texture storage still held by a renderer, excluding drawables and driver padding.
#[cfg(any(test, target_os = "macos"))]
use super::PixelRect;

#[derive(Debug, Default, PartialEq, Eq, Clone, Copy)]
pub(crate) struct TextureBytes {
    pub(crate) backing: u64,
    pub(crate) uploads: u64,
    pub(crate) scene: u64,
    pub(crate) art: u64,
    pub(crate) frost: u64,
    pub(crate) images: u64,
    pub(crate) layers: u64,
    pub(crate) glyphs: u64,
}

impl TextureBytes {
    pub(crate) fn rgba((w, h): (u32, u32)) -> u64 {
        u64::from(w) * u64::from(h) * 4
    }

    pub(crate) fn report(self, backend: &str) {
        thread_local! {
            static LAST: std::cell::Cell<Option<TextureBytes>> = const { std::cell::Cell::new(None) };
        }
        if LAST.with(|last| last.replace(Some(self))) != Some(self) {
            eprintln!("{backend} {self:?}");
        }
    }
}

#[cfg(any(test, target_os = "macos"))]
mod rotating {
    use super::*;
    use std::time::Instant;
    pub(crate) const COUNT: usize = 3;
    // The layer may return a texture in any order. Accumulate missed changes
    // per resource, never retaining a drawable. Unknown or evicted keys start
    // with a full copy. A full update also invalidates all other keys.
    #[derive(Default)]
    pub(crate) struct DamageHistory(Vec<(u32, Option<u32>, Vec<PixelRect>)>);

    impl DamageHistory {
        pub(crate) fn repair(
            &mut self,
            key: u32,
            seed: Option<u32>,
            full: PixelRect,
            changed: &[PixelRect],
        ) -> Vec<PixelRect> {
            if changed == [full] {
                self.0.clear();
            }
            let mut repair = self
                .0
                .iter()
                .position(|(id, _, _)| *id == key)
                .map(|i| self.0.remove(i))
                .filter(|(_, expected, _)| *expected == seed)
                .map_or_else(|| vec![full], |(_, _, missed)| missed);
            for (_, _, missed) in &mut self.0 {
                for &r in changed {
                    r.merge_into(missed);
                }
                // Bound history even for a drawable absent for a long time.
                if missed.len() > 64 {
                    *missed = vec![full];
                }
            }
            // The compositor can hold an additional surface beyond the
            // in-flight limit. Keep a bounded LRU independent of slot count.
            if self.0.len() == COUNT + 1 {
                self.0.remove(0);
            }
            self.0
                .push((key, seed.map(|n| n.wrapping_add(1)), Vec::new()));
            for &r in changed {
                r.merge_into(&mut repair);
            }
            repair
        }
    }

    pub(crate) fn keep_backdrop<T, F>(
        pictures: &mut Vec<(u64, T)>,
        inputs: &mut Vec<(u64, T)>,
        frame: &mut Option<F>,
        has_scene: bool,
        shown: impl Fn(u64) -> bool,
    ) {
        // The command buffer keeps anything the GPU still needs. A scene
        // can have a full-size result even when it has no image inputs.
        pictures.retain(|(id, _)| shown(*id));
        if !has_scene {
            inputs.clear();
            *frame = None;
        }
    }

    pub(crate) struct Uploads<T> {
        slots: [Option<(T, Instant)>; COUNT],
        history: DamageHistory,
    }

    impl<T> Default for Uploads<T> {
        fn default() -> Self {
            Self {
                slots: Default::default(),
                history: Default::default(),
            }
        }
    }

    impl<T> Uploads<T> {
        pub(crate) fn bytes(&self, size: [u32; 2]) -> u64 {
            self.slots.iter().flatten().count() as u64 * TextureBytes::rgba(size.into())
        }

        pub(crate) fn prepare(
            &mut self,
            slot: usize,
            now: Instant,
            full: PixelRect,
            changed: &[PixelRect],
            make: impl FnOnce() -> Option<T>,
        ) -> Option<(&T, Vec<PixelRect>)> {
            // When only the backdrop moves, one upload usually suffices. A command
            // buffer retains the textures it is still reading. A new texture at the
            // same slot must get every pixel, including those outside today's edit.
            for (i, item) in self.slots.iter_mut().enumerate() {
                if i != slot
                    && item.as_ref().is_some_and(|(_, used)| {
                        now.saturating_duration_since(*used).as_secs() >= 60
                    })
                {
                    *item = None;
                    self.history.0.retain(|(key, _, _)| *key != i as u32);
                }
            }
            let entry = &mut self.slots[slot];
            if entry.is_none() {
                *entry = Some((make()?, now));
            }
            let (texture, last) = entry.as_mut()?;
            *last = now;
            Some((
                texture,
                self.history.repair(slot as u32, None, full, changed),
            ))
        }
    }

    pub(crate) struct Backing<T> {
        pub(crate) target: Option<T>,
        pub(crate) size: [u32; 2],
        pub(crate) rgba: Option<Uploads<T>>,
        pub(crate) drawables: DamageHistory,
    }

    impl<T> Backing<T> {
        pub(crate) fn new(
            size: [u32; 2],
            software: bool,
            make: impl FnOnce() -> Option<T>,
        ) -> Option<Self> {
            Some(Self {
                // A software list always has the complete uploaded image and
                // backdrop. Only native scenes have already culled unchanged
                // commands and need a separate target for missed damage.
                target: if software { None } else { Some(make()?) },
                size,
                rgba: software.then(Uploads::default),
                drawables: DamageHistory::default(),
            })
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn changing_the_theme_releases_the_old_scene_and_overlay() {
            let bytes = TextureBytes::rgba((3024, 1800));
            let mut pictures = vec![(1, bytes), (2, bytes)];
            let mut frame = Some(bytes);
            keep_backdrop(&mut pictures, &mut Vec::new(), &mut frame, false, |id| {
                id == 2
            });
            assert_eq!(
                pictures.iter().map(|p| p.1).sum::<u64>() + frame.unwrap_or(0),
                bytes
            );
            assert_eq!(pictures[0].0, 2);
        }

        #[test]
        fn layered_drawing_needs_no_second_window_between_upload_and_display()
        -> Result<(), &'static str> {
            let mut b = Backing::new([3024, 1800], true, || Some(())).ok_or("layered")?;
            let full = PixelRect {
                x: 0,
                y: 0,
                width: b.size[0],
                height: b.size[1],
            };
            let edit = PixelRect {
                width: 40,
                height: 32,
                ..full
            };
            let mut uploads = b.rgba.take().ok_or("no foreground")?;
            uploads
                .prepare(0, Instant::now(), full, &[full], || Some(()))
                .ok_or("upload")?;
            let bytes = uploads.bytes(b.size) + u64::from(b.target.is_some()) * full.area() * 4;
            assert_eq!(bytes, 21_772_800);
            assert_eq!(b.drawables.repair(0, Some(1), full, &[full]), [full]);
            assert_eq!(b.drawables.repair(1, Some(1), full, &[edit]), [full]);
            assert_eq!(b.drawables.repair(0, Some(2), full, &[edit]), [edit]);
            Ok(())
        }

        #[test]
        fn settled_animation_keeps_one_upload_and_rebuilds_a_returning_slot()
        -> Result<(), &'static str> {
            let mut uploads = Uploads::default();
            let now = Instant::now();
            let full = PixelRect {
                x: 0,
                y: 0,
                width: 3024,
                height: 1800,
            };
            let edit = PixelRect {
                width: 10,
                height: 10,
                ..full
            };
            for slot in 0..COUNT {
                uploads
                    .prepare(slot, now, full, &[edit], || Some(slot))
                    .ok_or("initial")?;
            }
            let later = now + std::time::Duration::from_secs(65);
            uploads
                .prepare(0, later, full, &[], || None)
                .ok_or("reuse")?;
            assert_eq!(uploads.bytes([3024, 1800]), 21_772_800);
            let (_, repair) = uploads
                .prepare(1, later, full, &[edit], || Some(1))
                .ok_or("return")?;
            assert_eq!(repair, [full]);
            Ok(())
        }
        #[test]
        fn rotated_damage_catches_up_after_skips_resize_and_eviction() {
            let mut history = DamageHistory::default();
            for width in [96, 48, 96] {
                let full = PixelRect {
                    x: 0,
                    y: 0,
                    width,
                    height: 4,
                };
                let mut current = vec![0u8; width as usize * 4];
                let mut slots = vec![current.clone(); 5];
                for (n, index) in [0, 1, 2, 0, 2, 1, 3, 4, 2, 1, 0].into_iter().enumerate() {
                    let r = PixelRect {
                        x: n as u32 * 2,
                        y: 1,
                        width: 2,
                        height: 1,
                    };
                    current[width as usize + n * 2..width as usize + n * 2 + 2].fill(n as u8 + 1);
                    let changed = if n == 0 { full } else { r };
                    let repairs = history.repair(index as u32, None, full, &[changed]);
                    if n < 3 {
                        assert_eq!(repairs, [full]);
                    }
                    if (3..6).contains(&n) {
                        assert!(repairs.iter().map(PixelRect::area).sum::<u64>() < full.area());
                    }
                    for r in repairs {
                        for y in r.y..r.y + r.height {
                            let start = (y * width + r.x) as usize;
                            let range = start..start + r.width as usize;
                            slots[index][range.clone()].copy_from_slice(&current[range]);
                        }
                    }
                    assert_eq!(slots[index], current);
                }
            }
        }

        #[test]
        fn recycled_or_purged_surface_needs_a_full_copy() {
            let mut history = DamageHistory::default();
            let full = PixelRect {
                x: 0,
                y: 0,
                width: 50,
                height: 50,
            };
            let edit = PixelRect {
                x: 0,
                y: 0,
                width: 2,
                height: 3,
            };
            for (seed, expected) in [(0, full), (1, edit), (3, full), (0, full), (1, edit)] {
                assert_eq!(history.repair(5, Some(seed), full, &[edit]), [expected]);
            }
        }
    }
}
#[cfg(target_os = "macos")]
pub(crate) use rotating::{Backing, COUNT, DamageHistory, keep_backdrop};
