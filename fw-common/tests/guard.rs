//! The Guard's leak reporting (FW-040, FW-041, FW-042, HW-021…023).
//!
//! A Guard is the reason Heartwood may open a valve at all (SAF-026), so
//! what it sends, and when, is pinned down here without a radio or a pad.

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use fw_common::debounce::LEAK_CLEAR_MS;
use fw_common::guard::{Guard, HEARTBEAT_MS, RETRY_MS, SILENCE_MS, WET_REPEAT_MS};

const T0: u64 = 1_000_000;

#[test]
fn the_intervals_are_the_specs() {
    assert_eq!(RETRY_MS, 10_000, "FW-040: every 10 s until ACKed");
    assert_eq!(WET_REPEAT_MS, 60_000, "FW-040: every 60 s while wet");
    assert_eq!(HEARTBEAT_MS, 60 * 60_000, "HW-023: every 60 min");
    assert_eq!(SILENCE_MS, 60 * 60_000, "FW-041: silenced for 1 h");
}

#[test]
fn a_booted_guard_reports_at_once() {
    // The hub has heard nothing from it yet; a dry pad is still a reading.
    let mut g = Guard::new();
    g.sample(T0, false);
    assert!(g.due(T0));
    assert!(!g.wet());
}

#[test]
fn a_dry_boot_is_not_reported_as_a_leak() {
    // Unlike the Stem's pads, a Guard does not start wet: a battery change
    // would otherwise lock the site out until a person cleared it.
    let mut g = Guard::new();
    assert!(!g.sample(T0, false));
}

#[test]
fn wet_is_reported_immediately() {
    let mut g = Guard::new();
    g.sample(T0, false);
    g.sent(T0);
    g.acked();
    assert!(g.sample(T0 + 5, true), "wet must count on the first sample");
    assert!(g.due(T0 + 5), "HW-021: a leak waited for a schedule");
}

#[test]
fn an_unacked_leak_is_repeated_every_ten_seconds() {
    let mut g = wet_guard();
    g.sent(T0);
    assert!(!g.due(T0 + RETRY_MS - 1));
    assert!(g.due(T0 + RETRY_MS), "FW-040: the retry was skipped");
}

#[test]
fn an_acked_leak_is_repeated_every_minute_while_wet() {
    let mut g = wet_guard();
    g.sent(T0);
    g.acked();
    assert!(!g.due(T0 + RETRY_MS), "an ACKed leak still retried fast");
    assert!(!g.due(T0 + WET_REPEAT_MS - 1));
    assert!(
        g.due(T0 + WET_REPEAT_MS),
        "FW-040: the 60 s repeat was skipped"
    );
}

#[test]
fn dry_is_reported_only_after_five_minutes_continuously_dry() {
    let mut g = wet_guard();
    g.sent(T0);
    g.acked();
    assert!(g.sample(T0 + 1, false));
    assert!(g.sample(T0 + LEAK_CLEAR_MS, false), "cleared before 5 min");
    assert!(
        !g.sample(T0 + 1 + LEAK_CLEAR_MS, false),
        "FW-042: never cleared"
    );
    assert!(
        g.due(T0 + 1 + LEAK_CLEAR_MS),
        "the change to dry was not sent"
    );
}

#[test]
fn a_wet_flicker_restarts_the_five_minutes() {
    let mut g = wet_guard();
    g.sample(T0 + 1, false);
    g.sample(T0 + LEAK_CLEAR_MS - 1, true);
    assert!(
        g.sample(T0 + LEAK_CLEAR_MS + 2, false),
        "dry time before the flicker was counted"
    );
}

#[test]
fn a_clock_stepping_back_is_not_time_spent_dry() {
    let mut g = wet_guard();
    g.sample(T0 + LEAK_CLEAR_MS, false);
    assert!(g.sample(T0, false), "a backwards clock cleared the leak");
}

#[test]
fn a_dry_guard_sends_a_heartbeat_every_hour() {
    let mut g = Guard::new();
    g.sample(T0, false);
    g.sent(T0);
    g.acked();
    assert!(!g.due(T0 + HEARTBEAT_MS - 1));
    assert!(
        g.due(T0 + HEARTBEAT_MS),
        "HW-023: the heartbeat was skipped"
    );
}

#[test]
fn a_missed_heartbeat_ack_does_not_retry_fast() {
    // The link falls back to hourly when the coordinator is gone (FW-021);
    // retrying a heartbeat every 10 s would drain the cell for nothing.
    let mut g = Guard::new();
    g.sample(T0, false);
    g.sent(T0);
    g.acked();
    g.sent(T0 + HEARTBEAT_MS);
    assert!(!g.due(T0 + HEARTBEAT_MS + RETRY_MS));
}

#[test]
fn it_beeps_while_wet_with_or_without_a_coordinator() {
    // HW-022: the beeper does not wait for anyone to hear the radio.
    let mut g = wet_guard();
    assert!(g.beeping(T0), "a leak with no ACK was silent");
    g.sent(T0);
    g.acked();
    assert!(g.beeping(T0 + 1));
}

#[test]
fn it_is_quiet_while_dry() {
    let mut g = Guard::new();
    g.sample(T0, false);
    assert!(!g.beeping(T0));
}

#[test]
fn silence_lasts_one_hour_and_then_it_beeps_again() {
    let mut g = wet_guard();
    g.silence(T0);
    assert!(!g.beeping(T0 + SILENCE_MS - 1));
    assert!(g.beeping(T0 + SILENCE_MS), "FW-041: silence never ended");
}

#[test]
fn silencing_does_not_stop_the_reports() {
    let mut g = wet_guard();
    g.sent(T0);
    g.silence(T0);
    assert!(g.due(T0 + RETRY_MS), "silencing the beeper muted the radio");
}

#[test]
fn a_new_leak_beeps_even_inside_an_old_silence() {
    let mut g = wet_guard();
    g.silence(T0);
    g.sample(T0 + 1, false);
    g.sample(T0 + 1 + LEAK_CLEAR_MS, false);
    g.sample(T0 + 2 + LEAK_CLEAR_MS, true);
    assert!(
        g.beeping(T0 + 3 + LEAK_CLEAR_MS),
        "a second leak inherited the first one's silence"
    );
}

#[test]
fn silencing_a_dry_guard_does_nothing() {
    let mut g = Guard::new();
    g.sample(T0, false);
    g.silence(T0);
    g.sample(T0 + 1, true);
    assert!(g.beeping(T0 + 2), "a silence pressed while dry hid a leak");
}

#[test]
fn it_wakes_for_the_next_report_or_the_dry_deadline() {
    let mut g = wet_guard();
    g.sent(T0);
    g.acked();
    assert_eq!(g.next_wake(T0), T0 + WET_REPEAT_MS);
    g.sample(T0 + 10, false);
    g.sent(T0 + 10);
    // Still wet until dry for 5 min, which comes after the 60 s repeat.
    assert_eq!(g.next_wake(T0 + 10), T0 + 10 + WET_REPEAT_MS);
}

#[test]
fn a_drying_guard_wakes_when_the_five_minutes_are_up() {
    let mut g = wet_guard();
    g.sent(T0);
    g.acked();
    g.silence(T0);
    g.sample(T0 + 1, false);
    // Last report long ago, so the repeat is due now; after it, the next
    // thing to happen is the pad counting as dry.
    g.sent(T0 + 1);
    let clear_at = T0 + 1 + LEAK_CLEAR_MS;
    assert!(g.next_wake(T0 + 1) <= clear_at);
    g.sent(clear_at - WET_REPEAT_MS + 1);
    assert_eq!(g.next_wake(clear_at - WET_REPEAT_MS + 1), clear_at);
}

#[test]
fn a_dry_guard_sleeps_until_its_heartbeat() {
    let mut g = Guard::new();
    g.sample(T0, false);
    g.sent(T0);
    g.acked();
    assert_eq!(g.next_wake(T0), T0 + HEARTBEAT_MS);
}

fn wet_guard() -> Guard {
    let mut g = Guard::new();
    g.sample(T0, true);
    g
}
