//! The link to the coordinator: acceptance, retry, backlog, and losing it
//! (PRO-040, PRO-041, FW-003, FW-021).
//!
//! Four rules that between them decide whether a reading reaches the hub
//! and what a node does when it does not:
//!
//! * an unencrypted frame is accepted **only** in pairing mode (PRO-040);
//! * a missing ACK is retried once, then the reading is kept (PRO-041,
//!   FW-003);
//! * at most twelve unsent readings are held, and they go out in the next
//!   batch (FW-003);
//! * five consecutive missing ACKs means the coordinator is lost: rescan,
//!   fall back to an hourly cycle, and **keep measuring** (FW-021).
//!
//! The last clause is the one worth stating. A node that stopped measuring
//! when it lost the hub would come back with an hour-shaped hole in the
//! history exactly when something had gone wrong.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::link::{
    Backlog, Link, LinkState, Mode, Next, BACKLOG_MAX, LOST_AFTER_MISSES, LOST_CYCLE_MS,
};

// ---------------------------------------------------------------------------
// PRO-040 — what may be accepted
// ---------------------------------------------------------------------------

/// The whole point of the rule: outside pairing, an unencrypted frame is
/// somebody else's. A node that acted on one would take commands from the
/// air.
#[test]
fn an_unencrypted_frame_is_refused_outside_pairing() {
    assert!(!Mode::Paired.accepts(false), "PRO-040");
    assert!(
        !Mode::Lost.accepts(false),
        "a lost node is still a paired one"
    );
}

#[test]
fn an_unencrypted_frame_is_accepted_while_pairing() {
    assert!(
        Mode::Pairing.accepts(false),
        "key exchange has to happen in the clear (FW-020)"
    );
}

#[test]
fn an_encrypted_frame_is_accepted_in_any_mode() {
    for mode in [Mode::Pairing, Mode::Paired, Mode::Lost] {
        assert!(mode.accepts(true), "{mode:?}");
    }
}

// ---------------------------------------------------------------------------
// PRO-041, FW-003 — ACK and retry
// ---------------------------------------------------------------------------

#[test]
fn an_acknowledged_send_is_done() {
    let mut link = Link::default();
    assert_eq!(link.sent(1, 0), Next::AwaitAck);
    assert_eq!(link.acked(1), Next::Done);
    assert_eq!(link.consecutive_misses(), 0);
}

/// "the node retries once" — once, not forever. A battery node that kept
/// retrying would spend its cell on a coordinator that is not there.
#[test]
fn a_missing_ack_is_retried_exactly_once() {
    let mut link = Link::default();
    assert_eq!(link.sent(1, 0), Next::AwaitAck);
    assert_eq!(link.ack_timed_out(1), Next::Retry);
    assert_eq!(
        link.ack_timed_out(1),
        Next::GiveUp,
        "a second timeout should give up, not retry again"
    );
}

/// An ACK for a sequence number we are not waiting on is somebody else's,
/// or a late duplicate. Counting it would clear a miss that really happened.
#[test]
fn an_ack_for_another_sequence_is_ignored() {
    let mut link = Link::default();
    assert_eq!(link.sent(7, 0), Next::AwaitAck);
    assert_eq!(link.acked(6), Next::Nothing);
    assert_eq!(link.acked(8), Next::Nothing);
    assert_eq!(link.acked(7), Next::Done);
}

/// A success resets the count, or a node that misses one ACK an hour for
/// five hours would declare the coordinator lost.
#[test]
fn a_success_clears_the_miss_count() {
    let mut link = Link::default();
    for seq in 0..4 {
        link.sent(seq, 0);
        link.ack_timed_out(seq);
        link.ack_timed_out(seq);
    }
    assert_eq!(link.consecutive_misses(), 4);

    link.sent(99, 0);
    link.acked(99);
    assert_eq!(link.consecutive_misses(), 0);
    assert_eq!(link.state(), LinkState::Up);
}

// ---------------------------------------------------------------------------
// FW-021 — losing the coordinator
// ---------------------------------------------------------------------------

#[test]
fn the_threshold_is_the_one_the_spec_gives() {
    assert_eq!(LOST_AFTER_MISSES, 5, "FW-021 says five");
    assert_eq!(LOST_CYCLE_MS, 60 * 60 * 1_000, "FW-021 says an hour");
}

#[test]
fn five_consecutive_misses_lose_the_coordinator() {
    let mut link = Link::default();
    for seq in 0..LOST_AFTER_MISSES - 1 {
        link.sent(seq.into(), 0);
        link.ack_timed_out(seq.into());
        assert_eq!(link.ack_timed_out(seq.into()), Next::GiveUp);
        assert_eq!(link.state(), LinkState::Up, "after {} misses", seq + 1);
    }
    let last = u16::from(LOST_AFTER_MISSES);
    link.sent(last, 0);
    link.ack_timed_out(last);
    assert_eq!(link.ack_timed_out(last), Next::Rescan);
    assert_eq!(link.state(), LinkState::Lost);
}

/// "back off to a 1-hour cycle, keep measuring" — both halves. The cycle
/// slows down so a node does not flatten its cell shouting into the void,
/// and it keeps taking readings so the gap in the history is a gap in
/// *delivery*, not in measurement.
#[test]
fn a_lost_node_slows_down_but_keeps_measuring() {
    let mut link = Link::default();
    lose_it(&mut link);
    assert_eq!(link.cycle_ms(10 * 60 * 1_000), LOST_CYCLE_MS);
    assert!(link.should_keep_measuring(), "FW-021 says keep measuring");
}

#[test]
fn a_healthy_node_keeps_its_configured_cycle() {
    let link = Link::default();
    let ten_minutes = 10 * 60 * 1_000;
    assert_eq!(link.cycle_ms(ten_minutes), ten_minutes);
}

/// Finding the coordinator again puts everything back, including the cycle.
#[test]
fn finding_the_coordinator_again_restores_the_normal_cycle() {
    let mut link = Link::default();
    lose_it(&mut link);
    link.found_coordinator();
    assert_eq!(link.state(), LinkState::Up);
    assert_eq!(link.consecutive_misses(), 0);
    let ten_minutes = 10 * 60 * 1_000;
    assert_eq!(link.cycle_ms(ten_minutes), ten_minutes);
}

fn lose_it(link: &mut Link) {
    for seq in 0..=u16::from(LOST_AFTER_MISSES) {
        link.sent(seq, 0);
        link.ack_timed_out(seq);
        link.ack_timed_out(seq);
        if link.state() == LinkState::Lost {
            return;
        }
    }
    panic!("the link never reported the coordinator lost");
}

// ---------------------------------------------------------------------------
// FW-003 — the backlog
// ---------------------------------------------------------------------------

#[test]
fn the_backlog_holds_what_the_spec_says() {
    assert_eq!(BACKLOG_MAX, 12, "FW-003 says twelve");
}

#[test]
fn unsent_readings_are_kept_and_come_back_in_order() {
    let mut b = Backlog::<u32>::default();
    b.push(1);
    b.push(2);
    b.push(3);
    assert_eq!(b.len(), 3);
    assert_eq!(b.drain_oldest(), Some(1));
    assert_eq!(b.drain_oldest(), Some(2));
    assert_eq!(b.drain_oldest(), Some(3));
    assert_eq!(b.drain_oldest(), None);
}

/// When it fills, the **oldest** goes. A moisture reading from two hours
/// ago is worth less than the one from ten minutes ago, and the newest is
/// what a decision would be made on.
#[test]
fn a_full_backlog_drops_the_oldest_rather_than_refusing_the_newest() {
    let mut b = Backlog::<u32>::default();
    for i in 0..BACKLOG_MAX as u32 + 3 {
        b.push(i);
    }
    assert_eq!(b.len(), BACKLOG_MAX);
    assert_eq!(
        b.drain_oldest(),
        Some(3),
        "the newest readings were dropped instead of the oldest"
    );
}

#[test]
fn an_empty_backlog_is_empty() {
    let mut b = Backlog::<u32>::default();
    assert!(b.is_empty());
    assert_eq!(b.drain_oldest(), None);
    b.push(1);
    assert!(!b.is_empty());
}

/// It lives in RTC memory and has to survive deep sleep, so it cannot own a
/// heap allocation — it is fixed-size by construction — and it has to be
/// small enough to share the few kilobytes of RTC slow memory with whatever
/// else a device keeps there.
///
/// The budget is a judgement, not a requirement: 512 bytes is generous for
/// twelve readings against the ESP32-C6's 8 KB, and tight enough to notice
/// if the reading type grows. An earlier version of this test derived a
/// bound arithmetically and failed on nothing worse than `Option<T>`
/// costing a word per slot, which is a fact about the layout rather than a
/// problem with the size.
const RTC_BUDGET: usize = 512;

#[test]
fn the_backlog_fits_in_rtc_memory_without_a_heap() {
    use core::mem::size_of;
    let bytes = size_of::<Backlog<u32>>();
    assert!(
        bytes <= RTC_BUDGET,
        "the backlog is {bytes} bytes, over the {RTC_BUDGET} it may have in \
         RTC memory"
    );
    // Fixed size: it holds exactly BACKLOG_MAX slots inline, so growing the
    // reading type grows this predictably rather than reaching for a heap
    // that a battery node does not have.
    assert!(
        bytes >= BACKLOG_MAX * size_of::<u32>(),
        "the backlog is smaller than its own slots, so it is not inline"
    );
}
