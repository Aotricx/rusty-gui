//! Stable identifiers for windows, overlay layers, clips, transforms, and keyed elements.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_WINDOW_ID: AtomicU64 = AtomicU64::new(1);

/// Unique identifier for a native or headless window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowId(pub u64);

impl WindowId {
    /// Allocates a fresh unique window ID.
    #[must_use]
    pub fn next() -> Self {
        Self(NEXT_WINDOW_ID.fetch_add(1, Ordering::Relaxed))
    }

    /// Creates a deterministic window ID (useful for headless single-window tests).
    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }
}

/// Z-ordering layer identifier inside a recorded `Scene` or `Hitbox` index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct LayerId(pub u32);

impl LayerId {
    /// Base document / page layer (`0`).
    pub const BASE: Self = Self(0);
    /// Sticky chrome layer (`10`).
    pub const STICKY: Self = Self(10);
    /// Floating popover / menu layer (`100`).
    pub const POPOVER: Self = Self(100);
    /// Blocking modal dialog / sheet layer (`200`).
    pub const MODAL: Self = Self(200);
    /// Passive tooltip layer (`300`).
    pub const TOOLTIP: Self = Self(300);
}

/// Index referencing a clip region inside a recorded `Scene`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ClipId(pub u32);

/// Index referencing an affine transform inside a recorded `Scene`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct TransformId(pub u32);

/// Explicit reconciliation key allowing dynamic sibling elements to preserve state across reorders.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ElementKey {
    /// Numeric key (zero heap allocation).
    Integer(u64),
    /// Shared string key.
    Text(Arc<str>),
}

impl fmt::Display for ElementKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integer(v) => write!(f, "{v}"),
            Self::Text(s) => write!(f, "{s}"),
        }
    }
}

impl From<u64> for ElementKey {
    fn from(value: u64) -> Self {
        Self::Integer(value)
    }
}

impl From<usize> for ElementKey {
    fn from(value: usize) -> Self {
        Self::Integer(value as u64)
    }
}

impl From<&str> for ElementKey {
    fn from(value: &str) -> Self {
        Self::Text(Arc::from(value))
    }
}

impl From<String> for ElementKey {
    fn from(value: String) -> Self {
        Self::Text(Arc::from(value))
    }
}
