//! When a Wi-Fi device sends a value: at once when it changes, and again
//! every [`HEARTBEAT_MS`] while it does not.
//!
//! The repeat carries meaning on site 1: Heartwood counts a leak pad's dry
//! frames as the Guard heartbeat (SAF-026, 3 h 10 min) and refuses to run the
//! pump without a tank reading from the last hour. A value is only "sent" when
//! the caller says the broker took it, so a change seen while offline stays
//! due until it actually leaves.

/// How often an unchanged value is repeated.
pub const HEARTBEAT_MS: u64 = 15 * 60_000;

/// The send schedule for one value.
#[derive(Debug, Default, Clone, Copy)]
pub struct Report<T = bool> {
    last: Option<(u64, T)>,
}

impl<T: PartialEq + Copy> Report<T> {
    #[must_use]
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// Whether `value` should be sent at `now_ms`.
    #[must_use]
    pub fn due(&self, now_ms: u64, value: T) -> bool {
        match self.last {
            None => true,
            Some((at, v)) => v != value || now_ms < at || now_ms - at >= HEARTBEAT_MS,
        }
    }

    /// Records that `value` reached the broker at `now_ms`.
    pub fn sent(&mut self, now_ms: u64, value: T) {
        self.last = Some((now_ms, value));
    }

    /// After a reconnect: the hub may have missed everything.
    pub fn resend(&mut self) {
        self.last = None;
    }
}
