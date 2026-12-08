//! Debounce for the Stem's safety inputs: the tank's low-level float switch
//! and the leak pads (site-1 plan §3, layer 5).
//!
//! **Deliberately asymmetric.** The unsafe state (wet, tank low) is asserted
//! on the first sample that shows it; it clears only after the input has
//! read safe *continuously* for a clear time. A symmetric debounce delays
//! both edges, so a real leak would keep the pump running for the debounce
//! time, and a pad that flickers while drying would restart the pump on
//! every flicker. Asymmetric, a glitch can only ever stop the pump early,
//! never keep it running or start it — the same direction every other
//! fault on this site must fail in.
//!
//! It also starts unsafe: boot is not evidence that the floor is dry, and a
//! Stem that resets while a pad is wet must not start the pump before it has
//! watched the input for the clear time.
//!
//! This reports what the input says. Latching a leak until a person clears
//! it is the Stem's decision above this, not the debounce's.
//!
//! Pure: given timestamps rather than reading a clock, like `button`.

/// FW-042 gives a Guard five minutes continuously dry before `wet:false`;
/// the Stem's own leak pads use the same.
pub const LEAK_CLEAR_MS: u64 = 5 * 60_000;

/// Long enough that the float has settled after a refill, or that the
/// ripple of a running pump cannot rearm it; short enough that a helper who
/// refills the tank sees watering resume within the minute.
pub const TANK_CLEAR_MS: u64 = 60_000;

/// One safety input.
#[derive(Debug, Clone, Copy)]
pub struct SafetyInput {
    clear_ms: u64,
    asserted: bool,
    safe_since: Option<u64>,
}

impl SafetyInput {
    /// A new input, unsafe until it has read safe for `clear_ms`.
    #[must_use]
    pub const fn new(clear_ms: u64) -> Self {
        Self {
            clear_ms,
            asserted: true,
            safe_since: None,
        }
    }

    /// Feed one sample (`reads_unsafe`: the pad is wet, or the float is
    /// low). Returns whether the input now counts as unsafe.
    pub fn sample(&mut self, now_ms: u64, reads_unsafe: bool) -> bool {
        if reads_unsafe {
            self.asserted = true;
            self.safe_since = None;
            return true;
        }
        let since = *self.safe_since.get_or_insert(now_ms);
        // checked_sub: a clock stepping back is not time spent safe.
        if now_ms
            .checked_sub(since)
            .is_some_and(|held| held >= self.clear_ms)
        {
            self.asserted = false;
        }
        self.asserted
    }

    /// Whether the input counts as unsafe, as of the last sample.
    #[must_use]
    pub const fn is_unsafe(&self) -> bool {
        self.asserted
    }
}
