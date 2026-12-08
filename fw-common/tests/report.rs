//! When a Wi-Fi device sends a value: on change, and at least every
//! `HEARTBEAT_MS` while it stays the same. The repeat is not decoration —
//! Heartwood counts a leak pad's dry frames as the Guard's heartbeat
//! (SAF-026) and refuses the pump without a fresh tank reading.

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use fw_common::report::{Report, HEARTBEAT_MS};

#[test]
fn the_heartbeat_is_well_inside_what_the_hub_waits_for() {
    // SAF-026 gives a Guard 3 h 10 min; the tank goes stale after 1 h.
    assert_eq!(HEARTBEAT_MS, 15 * 60_000);
}

#[test]
fn the_first_value_is_sent_at_once() {
    let r = Report::new();
    assert!(r.due(0, false));
}

#[test]
fn an_unchanged_value_is_not_resent_until_the_heartbeat() {
    let mut r = Report::new();
    assert!(r.due(1_000, false));
    r.sent(1_000, false);
    assert!(!r.due(1_000 + HEARTBEAT_MS - 1, false));
    assert!(
        r.due(1_000 + HEARTBEAT_MS, false),
        "the heartbeat was skipped"
    );
}

#[test]
fn a_change_is_sent_at_once() {
    let mut r = Report::new();
    r.sent(0, false);
    assert!(r.due(1, true), "a wet pad waited for the heartbeat");
    r.sent(1, true);
    assert!(r.due(2, false), "the pad drying waited for the heartbeat");
}

#[test]
fn nothing_counts_as_sent_until_it_was() {
    // A value that changed while offline is due when the link returns, not
    // forgotten because the loop saw it once.
    let mut r = Report::new();
    r.sent(0, false);
    assert!(r.due(5, true));
    assert!(
        r.due(6, true),
        "a value that was never sent stopped being due"
    );
}

#[test]
fn a_reconnect_resends_everything() {
    // The broker keeps nothing for a device; the hub may have restarted.
    let mut r = Report::new();
    r.sent(0, false);
    r.resend();
    assert!(r.due(1, false));
}

#[test]
fn a_clock_that_went_backwards_sends_rather_than_waits() {
    let mut r = Report::new();
    r.sent(10_000, false);
    assert!(r.due(5_000, false));
}
