//! Shaped-line cache with two-generation (current / previous frame) eviction.
//!
//! Shaping and wrapping text is the expensive part of laying out a label or
//! paragraph, yet most text is identical from one frame to the next.
//! [`LineLayoutCache`] memoizes finished [`TextLayout`]s keyed by the text's
//! hash and length, font size, weight, wrap mode and width, and display scale.
//!
//! Eviction follows the GPUI line-layout design: lookups hit the *current*
//! generation first, then the *previous* one (promoting the entry), and
//! [`LineLayoutCache::finish_frame`] drops the previous generation and makes the
//! current one previous. Anything not used for a whole frame is therefore
//! freed, so memory is bounded by two frames of distinct text. A generation also
//! swaps early once it holds [`LineLayoutCache::capacity`] entries, which keeps
//! the bound even for callers that never mark frame boundaries.
//!
//! Hits are verified against the stored text, so a hash collision can never
//! return a layout for different text; results are identical to uncached layout.

use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::font::FontWeight;
use crate::text::layout::{StyleRun, TextLayout, WrapMode};

/// Default number of entries a generation may hold before it swaps early.
pub const DEFAULT_LINE_CACHE_CAPACITY: usize = 1024;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    text_hash: u64,
    text_len: usize,
    style_hash: u64,
    font_size: u32,
    weight: FontWeight,
    wrap: WrapMode,
    limit: Option<u32>,
    scale: u32,
}

impl Hash for WrapMode {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (*self as u8).hash(state);
    }
}

/// Cumulative cache counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineCacheStats {
    /// Lookups answered from the current generation.
    pub hits: u64,
    /// Lookups answered from the previous generation (and promoted).
    pub promoted: u64,
    /// Lookups that had to shape the text.
    pub misses: u64,
    /// Entries dropped by generation swaps.
    pub evicted: u64,
}

impl LineCacheStats {
    /// Fraction of lookups served without shaping (`0.0` with no lookups).
    #[must_use]
    pub fn hit_rate(&self) -> f64 {
        let total = self.hits + self.promoted + self.misses;
        if total == 0 {
            0.
        } else {
            (self.hits + self.promoted) as f64 / total as f64
        }
    }
}

/// Memoizes [`TextLayout`]s across frames. See the [module docs](self).
#[derive(Debug)]
pub struct LineLayoutCache {
    current: HashMap<Key, Arc<TextLayout>>,
    previous: HashMap<Key, Arc<TextLayout>>,
    capacity: usize,
    stats: LineCacheStats,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key").field("len", &self.text_len).finish()
    }
}

impl Default for LineLayoutCache {
    fn default() -> Self {
        Self::with_capacity(DEFAULT_LINE_CACHE_CAPACITY)
    }
}

fn hash_of(value: &impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

impl LineLayoutCache {
    /// A cache whose generations swap early at `capacity` entries (minimum 1).
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            current: HashMap::new(),
            previous: HashMap::new(),
            capacity: capacity.max(1),
            stats: LineCacheStats::default(),
        }
    }

    /// Entries a generation may hold before it swaps early.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Cumulative hit / miss counters.
    #[must_use]
    pub fn stats(&self) -> LineCacheStats {
        self.stats
    }

    /// Entries currently retained (current plus previous generation).
    #[must_use]
    pub fn len(&self) -> usize {
        self.current.len() + self.previous.len()
    }

    /// `true` when nothing is cached.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Ends a frame: entries untouched during it are dropped on the next call.
    pub fn finish_frame(&mut self) {
        self.stats.evicted += self.previous.len() as u64;
        self.previous = std::mem::take(&mut self.current);
    }

    /// Empties the cache (counters are kept).
    pub fn clear(&mut self) {
        self.stats.evicted += self.len() as u64;
        self.current.clear();
        self.previous.clear();
    }

    /// Returns the layout of `text`, shaping it only if it is not cached.
    /// Identical to [`TextLayout::layout`], [`TextLayout::aligned`] to `limit`. `scale` is the display scale
    /// factor; it is part of the key so per-scale caches never mix.
    pub fn layout(
        &mut self,
        text: &str,
        font_size: f32,
        weight: FontWeight,
        wrap: WrapMode,
        limit: Option<f32>,
        scale: f32,
    ) -> Arc<TextLayout> {
        self.styled(text, font_size, weight, wrap, limit, scale, &[])
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn styled(
        &mut self,
        text: &str,
        font_size: f32,
        weight: FontWeight,
        wrap: WrapMode,
        limit: Option<f32>,
        scale: f32,
        styles: &[StyleRun],
    ) -> Arc<TextLayout> {
        let style_hash = {
            let mut h = DefaultHasher::new();
            for s in styles {
                (
                    s.range.start,
                    s.range.end,
                    s.weight,
                    s.padding.to_bits(),
                    s.font,
                )
                    .hash(&mut h);
            }
            h.finish()
        };
        let key = Key {
            text_hash: hash_of(&text),
            text_len: text.len(),
            style_hash,
            font_size: font_size.to_bits(),
            weight,
            wrap,
            limit: limit.map(f32::to_bits),
            scale: scale.to_bits(),
        };
        if let Some(found) = self.current.get(&key) {
            if found.text() == text {
                self.stats.hits += 1;
                return Arc::clone(found);
            }
        }
        if let Some(found) = self.previous.remove(&key) {
            if found.text() == text {
                self.stats.promoted += 1;
                self.current.insert(key, Arc::clone(&found));
                return found;
            }
        }
        self.stats.misses += 1;
        let layout = TextLayout::styled(text, font_size, weight, wrap, limit, styles);
        let layout = Arc::new(layout.aligned());
        if self.current.len() >= self.capacity {
            self.finish_frame();
        }
        self.current.insert(key, Arc::clone(&layout));
        layout
    }
}

thread_local! {
    static SHARED: RefCell<LineLayoutCache> = RefCell::new(LineLayoutCache::default());
}

/// Runs `f` with this thread's shared [`LineLayoutCache`], which widgets use so
/// unchanged paragraphs are not re-shaped each frame.
pub fn with_shared_line_cache<R>(f: impl FnOnce(&mut LineLayoutCache) -> R) -> R {
    SHARED.with(|c| f(&mut c.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::{FontRole, FontStyle};

    #[test]
    fn the_same_text_in_another_font_is_not_a_hit() {
        let mut cache = LineLayoutCache::default();
        let plain = StyleRun::new(0..6, FontWeight::Regular);
        let mono = plain.clone().with_font(FontRole::Mono, FontStyle::Normal);
        let mut width = |run: &StyleRun| {
            let run = std::slice::from_ref(run);
            cache
                .styled(
                    "legacy",
                    14.,
                    FontWeight::Regular,
                    WrapMode::None,
                    None,
                    1.,
                    run,
                )
                .size
                .width
        };
        assert!((width(&plain) - width(&mono)).abs() > 0.5);
    }
}
