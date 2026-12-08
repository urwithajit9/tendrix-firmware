//! Safety-input debounce for the Stem's float switch and leak pads
//! (site-1 plan §3 layer 5; FW-042 for the clear time).
//!
//! Asymmetric on purpose: the unsafe state is asserted on the *first* sample
//! that shows it, and cleared only after the input has read safe
//! continuously for the clear time. A bounce can therefore only ever stop
//! the pump early, never keep it running.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::debounce::{SafetyInput, LEAK_CLEAR_MS, TANK_CLEAR_MS};

const CLEAR: u64 = 1_000;

/// Boot is not evidence that the floor is dry: a Stem that resets while a
/// pad is wet must not start the pump before it has looked for a while.
#[test]
fn starts_unsafe() {
    let i = SafetyInput::new(CLEAR);
    assert!(i.is_unsafe());
}

#[test]
fn clears_only_after_reading_safe_for_the_whole_clear_time() {
    let mut i = SafetyInput::new(CLEAR);
    assert!(i.sample(0, false));
    assert!(i.sample(CLEAR - 1, false));
    assert!(!i.sample(CLEAR, false));
    assert!(!i.sample(CLEAR + 10, false));
    assert!(!i.is_unsafe());
}

/// The point of the asymmetry: one wet sample is enough.
#[test]
fn a_single_unsafe_sample_asserts_immediately() {
    let mut i = SafetyInput::new(CLEAR);
    i.sample(0, false);
    i.sample(CLEAR, false);
    assert!(!i.is_unsafe());
    assert!(i.sample(CLEAR + 1, true));
    assert!(i.is_unsafe());
}

/// A pad drying out, or a float bobbing on the ripple the pump makes,
/// flickers. Every flicker back to unsafe restarts the clear time.
#[test]
fn a_bounce_while_clearing_restarts_the_clear_time() {
    let mut i = SafetyInput::new(CLEAR);
    i.sample(0, false);
    i.sample(900, true);
    assert!(i.sample(1_000, false));
    assert!(i.sample(1_999, false));
    assert!(!i.sample(2_000, false));
}

#[test]
fn staying_unsafe_stays_unsafe() {
    let mut i = SafetyInput::new(CLEAR);
    for t in (0..10 * CLEAR).step_by(100) {
        assert!(i.sample(t, true));
    }
}

/// A clock that steps backwards (RTC correction) must not count as time
/// spent safe.
#[test]
fn a_clock_stepping_back_does_not_clear() {
    let mut i = SafetyInput::new(CLEAR);
    i.sample(5_000, false);
    assert!(i.sample(10, false));
    assert!(i.sample(5_000 + CLEAR - 1, false));
}

/// FW-042 gives a Guard five minutes continuously dry before `wet:false`;
/// the Stem's own leak pads use the same.
#[test]
fn the_clear_times_are_pinned() {
    assert_eq!(LEAK_CLEAR_MS, 5 * 60_000);
    assert_eq!(TANK_CLEAR_MS, 60_000);
}
