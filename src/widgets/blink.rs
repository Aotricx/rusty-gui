//! The blinking of a text caret, the same in every editor.

/// How long a caret shows and then hides, in milliseconds.
const HALF_MS: f32 = 530.;

/// Where a caret is between two blinks. It starts out shown.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Blink(f32);
impl Blink {
    /// Shows the caret from now on for a whole half, as after every edit and movement.
    pub fn restart(&mut self) {
        self.0 = 0.;
    }
    /// Whether the caret shows. With reduced motion it always does, which the caller decides.
    pub fn shown(self) -> bool {
        self.0 < HALF_MS
    }
    /// Lets `dt_ms` go by. Returns whether the caret appeared or went.
    pub fn advance(&mut self, dt_ms: f32) -> bool {
        let before = self.shown();
        self.0 = (self.0 + dt_ms.max(0.)) % (HALF_MS * 2.);
        before != self.shown()
    }
}
