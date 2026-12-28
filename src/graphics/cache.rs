use super::{Frame, Geometry};
use crate::Size;
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
};

/// Dependencies of one retained layer. Include image and font changes in the content revision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CacheKey {
    /// Logical size.
    pub size: Size,
    /// Device scale in tenths (20 for 2x).
    pub scale_factor_tenths: u32,
    /// Theme generation.
    pub theme_revision: u64,
    /// Application drawing generation.
    pub content_revision: u64,
}
impl CacheKey {
    /// Collects all dependencies for a drawing.
    pub fn new(
        size: Size,
        scale_factor_tenths: u32,
        theme_revision: u64,
        content_revision: u64,
    ) -> Self {
        Self {
            size,
            scale_factor_tenths,
            theme_revision,
            content_revision,
        }
    }
}
impl From<(Size, u32, u64, u64)> for CacheKey {
    fn from((size, scale, theme, content): (Size, u32, u64, u64)) -> Self {
        Self::new(size, scale, theme, content)
    }
}

/// Single-entry UI-thread cache. Returned geometry can be shared across threads.
#[derive(Default, Debug)]
pub struct GeometryCache {
    entry: RefCell<Option<(CacheKey, Arc<Geometry>)>>,
    paths: RefCell<Option<(CacheKey, Arc<crate::scene::ImageData>)>>,
    hits: Cell<u64>,
    misses: Cell<u64>,
}
impl GeometryCache {
    /// Creates an empty cache with zero hits and misses.
    pub fn new() -> Self {
        Self::default()
    }
    /// Returns the same allocation on a hit, running the closure only on a miss.
    pub fn draw(&self, key: impl Into<CacheKey>, build: impl FnOnce(&mut Frame)) -> Arc<Geometry> {
        let key = key.into();
        self.draw_at(key, key.scale_factor_tenths as f32 / 10., build)
    }
    pub(crate) fn draw_at(
        &self,
        key: CacheKey,
        scale: f32,
        build: impl FnOnce(&mut Frame),
    ) -> Arc<Geometry> {
        let scale = crate::paint::fine::scale(scale);
        if let Some((prev, g)) = &*self.entry.borrow() {
            if *prev == key && g.scale_factor == scale.clamp(1., 4.) {
                self.hits.set(self.hits.get() + 1);
                return g.clone();
            }
        }
        self.misses.set(self.misses.get() + 1);
        let mut frame = Frame::new(key.size, scale);
        build(&mut frame);
        let geometry = Arc::new(frame.into_geometry());
        self.entry.replace(Some((key, geometry.clone())));
        geometry
    }
    /// Keep the compact drawing, just as a raster host keeps the pixels.
    pub(crate) fn paths(
        &self,
        key: CacheKey,
        scale: f32,
        build: impl FnOnce(&mut Frame),
    ) -> Arc<crate::scene::ImageData> {
        if let Some((known, image)) = &*self.paths.borrow() {
            if *known == key {
                return image.clone();
            }
        }
        let mut frame = Frame::new(key.size, scale);
        build(&mut frame);
        let image = if let Some(paths) = frame.browser_paths() {
            Arc::new(crate::scene::ImageData::drawing(
                crate::platform::portable::drawing::Drawing::Paths(paths),
            ))
        } else {
            frame.into_geometry().image()
        };
        self.paths.replace(Some((key, image.clone())));
        image
    }
    /// Drops the retained entry without resetting lifetime counters.
    pub fn clear(&self) {
        self.entry.replace(None);
        self.paths.replace(None);
    }
    /// Number of builds avoided.
    pub fn hits(&self) -> u64 {
        self.hits.get()
    }
    /// Number of build attempts.
    pub fn misses(&self) -> u64 {
        self.misses.get()
    }
}
