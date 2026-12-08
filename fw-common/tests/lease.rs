//! The Stem's lease table (FW-050…055, FW-058, PRO-020…022, SAF-006/007).
//!
//! These tests are written from the requirements, not from the code. The
//! property under all of them: every path that is not a fresh, valid,
//! in-lease open ends with the output **off**.

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use fw_common::lease::{Leases, Refused, HOLD_MS, MAX_CONTINUOUS_MS, MAX_LEASE_S};

const S: u64 = 1_000;
/// Four valves on outputs 1–4 and the pump on output 5, as on site 1.
const PUMP: u32 = 5;

fn stem() -> Leases<5> {
    Leases::new(Some(PUMP))
}

/// Opens output `o` at `now` with the next `seq`, asserting it was accepted.
fn open(l: &mut Leases<5>, now: u64, seq: u64, o: u32, lease_s: u32) {
    let r = l.command(now, seq, o, true, lease_s);
    assert_eq!(r.refused, None, "open of {o} at {now} refused");
    assert!(r.is_open);
}

// ---- FW-052 / SAF-006: off before anything else ----------------------------

#[test]
fn every_output_is_off_at_boot() {
    let l = stem();
    for o in 1..=5 {
        assert!(!l.is_open(o), "output {o} on at boot");
        assert!(!l.drive(o), "output {o} driven at boot");
    }
    assert!(l.consistent(0));
}

// ---- FW-050 / PRO-020: leases ----------------------------------------------

#[test]
fn an_open_lasts_exactly_its_lease() {
    let mut l = stem();
    open(&mut l, 0, 1, 1, 90);
    l.tick(90 * S - 1);
    assert!(l.is_open(1), "closed before the lease ran out");
    l.tick(90 * S);
    assert!(!l.is_open(1), "still open when the lease ran out");
}

#[test]
fn a_renewal_extends_the_lease_from_when_it_arrived() {
    let mut l = stem();
    open(&mut l, 0, 1, 1, 90);
    open(&mut l, 30 * S, 2, 1, 90);
    l.tick(119 * S);
    assert!(l.is_open(1));
    l.tick(120 * S);
    assert!(!l.is_open(1));
}

#[test]
fn a_lease_longer_than_120_s_is_refused_not_clamped() {
    let mut l = stem();
    assert_eq!(MAX_LEASE_S, 120);
    let r = l.command(0, 1, 1, true, 121);
    assert_eq!(r.refused, Some(Refused::LeaseTooLong));
    assert!(!r.is_open);
    open(&mut l, 0, 2, 1, 120);
}

#[test]
fn a_zero_lease_opens_nothing() {
    let mut l = stem();
    let r = l.command(0, 1, 1, true, 0);
    assert_eq!(r.refused, Some(Refused::ZeroLease));
    assert!(!l.is_open(1));
}

#[test]
fn a_close_closes_at_once() {
    let mut l = stem();
    open(&mut l, 0, 1, 1, 90);
    let r = l.command(S, 2, 1, false, 0);
    assert_eq!(r.refused, None);
    assert!(!r.is_open);
    assert!(!l.is_open(1));
}

#[test]
fn an_output_that_does_not_exist_is_refused() {
    let mut l = stem();
    for o in [0, 6, 99] {
        let r = l.command(0, u64::from(o) + 1, o, true, 90);
        assert_eq!(r.refused, Some(Refused::NoSuchOutput), "output {o}");
        assert!(!r.is_open);
    }
}

// ---- PRO-021: seq ----------------------------------------------------------

#[test]
fn a_replayed_or_stale_open_is_ignored() {
    let mut l = stem();
    open(&mut l, 0, 5, 1, 90);
    l.command(S, 6, 1, false, 0);
    for seq in [5, 4, 1] {
        let r = l.command(2 * S, seq, 1, true, 90);
        assert_eq!(r.refused, Some(Refused::StaleSeq), "seq {seq}");
        assert!(
            !l.is_open(1),
            "a replayed open (seq {seq}) reopened the valve"
        );
    }
}

// A close can only stop water, so it is carried out whatever its seq: the
// hub resends an unacked close with the same seq, and startup closes may
// arrive out of order (DEC-029).
#[test]
fn a_stale_close_still_closes() {
    let mut l = stem();
    open(&mut l, 0, 5, 1, 90);
    let r = l.command(S, 3, 1, false, 0);
    assert_eq!(r.refused, None);
    assert!(
        !r.is_open && !l.is_open(1),
        "a late close left the valve open"
    );
}

#[test]
fn a_repeated_close_is_not_refused() {
    let mut l = stem();
    open(&mut l, 0, 5, 1, 90);
    l.command(S, 6, 1, false, 0);
    let r = l.command(S, 6, 1, false, 0);
    assert_eq!(r.refused, None, "the hub's retry of a close was refused");
    assert!(!r.is_open);
}

#[test]
fn a_stale_close_does_not_let_old_opens_back_in() {
    // If a stale close moved last_seq back, a replayed open would pass.
    let mut l = stem();
    open(&mut l, 0, 10, 1, 90);
    l.command(S, 3, 1, false, 0);
    let r = l.command(2 * S, 4, 1, true, 90);
    assert_eq!(r.refused, Some(Refused::StaleSeq));
    assert!(!l.is_open(1));
    open(&mut l, 2 * S, 11, 1, 90);
}

#[test]
fn seq_is_per_stem_not_per_output() {
    let mut l = stem();
    open(&mut l, 0, 10, 1, 90);
    let r = l.command(0, 10, 2, true, 90);
    assert_eq!(r.refused, Some(Refused::StaleSeq));
    open(&mut l, 0, 11, 2, 90);
}

#[test]
fn a_refused_command_does_not_advance_seq() {
    // Otherwise one bad command with a huge seq would lock out the real hub.
    let mut l = stem();
    open(&mut l, 0, 1, 1, 90);
    let r = l.command(0, 1_000, 1, true, 500);
    assert_eq!(r.refused, Some(Refused::LeaseTooLong));
    open(&mut l, S, 2, 1, 90);
}

// ---- PRO-022: the reply carries the actual state ---------------------------

#[test]
fn the_reply_echoes_seq_and_output_and_tells_the_truth() {
    let mut l = stem();
    l.set_tank_low(true);
    let r = l.command(0, 7, 3, true, 90);
    assert_eq!((r.seq, r.output), (7, 3));
    assert!(!r.is_open, "the reply claimed an output open that is not");
}

// ---- FW-051 / SAF-007: the absolute cap ------------------------------------

#[test]
fn renewals_cannot_keep_a_valve_open_past_twenty_minutes() {
    assert_eq!(MAX_CONTINUOUS_MS, 20 * 60 * S);
    let mut l = stem();
    let mut seq = 0;
    let mut now = 0;
    while now < MAX_CONTINUOUS_MS {
        seq += 1;
        let r = l.command(now, seq, 1, true, 90);
        assert!(r.is_open, "closed early at {now}");
        now += 30 * S;
        l.tick(now);
    }
    assert!(!l.is_open(1), "open after twenty continuous minutes");
    seq += 1;
    let r = l.command(now, seq, 1, true, 90);
    assert!(!r.is_open, "a renewal reopened a capped valve");
}

#[test]
fn a_close_resets_the_continuous_clock() {
    let mut l = stem();
    open(&mut l, 0, 1, 1, 120);
    l.command(19 * 60 * S, 2, 1, false, 0);
    open(&mut l, 19 * 60 * S + S, 3, 1, 120);
    l.tick(19 * 60 * S + 100 * S);
    assert!(l.is_open(1), "the cap counted time the valve was closed");
}

// ---- FW-054: pump interlock ------------------------------------------------

#[test]
fn the_pump_runs_only_while_a_valve_is_open() {
    let mut l = stem();
    open(&mut l, 0, 1, PUMP, 90);
    assert!(l.is_open(PUMP), "the pump's lease was not taken");
    assert!(!l.drive(PUMP), "pump driven with every valve closed");
    open(&mut l, 0, 2, 1, 90);
    assert!(l.drive(PUMP));
    l.command(S, 3, 1, false, 0);
    assert!(
        !l.drive(PUMP),
        "pump still driven after the last valve closed"
    );
}

#[test]
fn a_valve_open_without_the_pump_does_not_start_it() {
    let mut l = stem();
    open(&mut l, 0, 1, 1, 90);
    assert!(l.drive(1));
    assert!(!l.drive(PUMP));
}

#[test]
fn the_pump_lease_expires_like_any_other() {
    let mut l = stem();
    open(&mut l, 0, 1, PUMP, 90);
    open(&mut l, 0, 2, 1, 120);
    l.tick(90 * S);
    assert!(!l.drive(PUMP));
}

// ---- site-1 local cut-offs: tank and leak ----------------------------------

#[test]
fn a_low_tank_stops_the_pump_and_refuses_opens() {
    let mut l = stem();
    open(&mut l, 0, 1, PUMP, 90);
    open(&mut l, 0, 2, 1, 90);
    l.set_tank_low(true);
    assert!(!l.drive(PUMP), "pump running dry");
    assert!(!l.is_open(1));
    let r = l.command(S, 3, 1, true, 90);
    assert_eq!(r.refused, Some(Refused::TankLow));
    l.set_tank_low(false);
    open(&mut l, 2 * S, 4, 1, 90);
}

#[test]
fn a_wet_leak_sensor_closes_everything_and_refuses_opens() {
    let mut l = stem();
    open(&mut l, 0, 1, PUMP, 90);
    open(&mut l, 0, 2, 1, 90);
    open(&mut l, 0, 3, 2, 90);
    l.set_leak(true);
    for o in 1..=5 {
        assert!(!l.drive(o), "output {o} driven during a leak");
    }
    assert_eq!(l.command(S, 4, 3, true, 90).refused, Some(Refused::Leak));
}

#[test]
fn a_dry_leak_sensor_reopens_nothing_by_itself() {
    // The Stem's cut-off is instant and local; latching the lockout is
    // Heartwood's (SAF-020). Drying must not resume a run.
    let mut l = stem();
    open(&mut l, 0, 1, 1, 90);
    l.set_leak(true);
    l.set_leak(false);
    assert!(!l.is_open(1));
}

// ---- FW-055: faults --------------------------------------------------------

#[test]
fn a_faulted_output_is_closed_and_refused_until_cleared() {
    let mut l = stem();
    open(&mut l, 0, 1, 2, 90);
    l.fault(2);
    assert!(!l.is_open(2));
    assert_eq!(l.command(S, 2, 2, true, 90).refused, Some(Refused::Faulted));
    open(&mut l, S, 3, 1, 90); // other outputs unaffected
    l.clear_fault(2);
    open(&mut l, 2 * S, 4, 2, 90);
}

// ---- FW-058: local Hold ----------------------------------------------------

#[test]
fn hold_closes_everything_for_an_hour() {
    assert_eq!(HOLD_MS, 3_600 * S);
    let mut l = stem();
    open(&mut l, 0, 1, 1, 90);
    l.hold(10 * S);
    assert!(!l.is_open(1));
    let r = l.command(10 * S + HOLD_MS - 1, 2, 1, true, 90);
    assert_eq!(r.refused, Some(Refused::Hold));
    open(&mut l, 10 * S + HOLD_MS, 3, 1, 90);
}

// ---- FW-053: the watchdog only sees a consistent table ---------------------

#[test]
fn the_table_is_inconsistent_if_tick_has_not_run_past_a_deadline() {
    // The supervisor kicks the watchdog only when this is true, so a stuck
    // timer task that stopped calling `tick` ends in a reset — outputs off.
    let mut l = stem();
    open(&mut l, 0, 1, 1, 90);
    assert!(l.consistent(89 * S));
    assert!(!l.consistent(90 * S), "an expired lease passed the check");
    l.tick(90 * S);
    assert!(l.consistent(90 * S));
}

#[test]
fn time_going_backwards_closes_rather_than_extends() {
    let mut l = stem();
    open(&mut l, 100 * S, 1, 1, 90);
    l.tick(50 * S);
    assert!(
        !l.is_open(1),
        "a clock that went backwards kept a valve open"
    );
}
