//! Taps the device gives back.

/// What a tap of the device tells the finger. Each system picks its own feeling for it, and the
/// person can turn all of them off in its settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Haptic {
    /// A value moved by one step: a switch, a wheel, a text handle.
    Selection = 0,
    /// Something was picked up, or a menu opened under a held finger.
    Pickup = 1,
    /// A task is done.
    Success = 2,
    /// Something needs a look.
    Warning = 3,
    /// A task failed.
    Error = 4,
}

/// Gives a tap on a phone or tablet. Does nothing on a system without them.
///
/// Give one for what the finger caused, at the moment it shows, and none for what happens by itself.
pub fn haptic(tap: Haptic) {
    use super::portable::calls::{Ask, tell};
    tell(Ask::Haptic, tap as u32);
}
