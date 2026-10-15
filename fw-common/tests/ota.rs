//! A/B OTA and the rollback deadline (FW-005).
//!
//! > Signed A/B OTA; roll back if the new image doesn't confirm health
//! > within 60 s of boot.
//!
//! The deadline is the safety property. A device in a garden has nobody to
//! reflash it: if an update boots and then cannot reach its coordinator, the
//! only way back is for the device itself to notice and return to the image
//! that worked. So the rule is inverted from the obvious one — an image is
//! assumed **bad** until it says otherwise, and silence is a rollback.
//!
//! What counts as "healthy" is the device's business (a Root has sent a
//! reading, a Stem has heard from the hub). This is the part that is the
//! same everywhere: the deadline, who may confirm, and what happens when
//! nobody does.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::ota::{Boot, Ota, Outcome, Slot, CONFIRM_WITHIN_MS};

#[test]
fn the_deadline_is_the_one_the_spec_gives() {
    assert_eq!(CONFIRM_WITHIN_MS, 60_000, "FW-005 says 60 s");
}

/// The ordinary case: this image has run before and was confirmed, so there
/// is no deadline and nothing to do.
#[test]
fn a_confirmed_image_is_never_rolled_back() {
    let mut ota = Ota::booted(Boot::Confirmed, Slot::A, 0);
    assert!(!ota.on_trial());
    for t in [1, 1_000, CONFIRM_WITHIN_MS, CONFIRM_WITHIN_MS * 100] {
        assert_eq!(ota.poll(t), Outcome::Nothing, "at {t} ms");
    }
}

/// A freshly flashed image is on trial from the moment it boots.
#[test]
fn a_new_image_boots_on_trial() {
    let ota = Ota::booted(Boot::Trial, Slot::B, 0);
    assert!(ota.on_trial());
    assert_eq!(ota.running(), Slot::B);
}

#[test]
fn confirming_in_time_keeps_the_new_image() {
    let mut ota = Ota::booted(Boot::Trial, Slot::B, 0);
    assert_eq!(ota.poll(30_000), Outcome::Nothing);
    assert_eq!(ota.confirm(30_000), Outcome::Keep(Slot::B));
    assert!(!ota.on_trial(), "still on trial after confirming");

    // And it stays kept, however long it runs.
    assert_eq!(ota.poll(CONFIRM_WITHIN_MS * 10), Outcome::Nothing);
}

/// The property the requirement exists for: an image that goes quiet is
/// replaced by the one that worked.
#[test]
fn an_image_that_never_confirms_is_rolled_back() {
    let mut ota = Ota::booted(Boot::Trial, Slot::B, 0);
    assert_eq!(ota.poll(CONFIRM_WITHIN_MS - 1), Outcome::Nothing);
    assert_eq!(
        ota.poll(CONFIRM_WITHIN_MS),
        Outcome::RollBack(Slot::A),
        "60 s elapsed and the image had not confirmed"
    );
}

/// Confirming at the deadline itself counts. A device that measured 60 s and
/// rolled back an image which reported health in the same millisecond would
/// be unreliable in exactly the way that is hardest to reproduce.
#[test]
fn confirming_exactly_on_the_deadline_counts() {
    let mut ota = Ota::booted(Boot::Trial, Slot::B, 0);
    assert_eq!(ota.confirm(CONFIRM_WITHIN_MS), Outcome::Keep(Slot::B));
    assert_eq!(ota.poll(CONFIRM_WITHIN_MS + 1), Outcome::Nothing);
}

/// Rolling back is reported once. The caller reboots on it, and a second
/// report would mean a device that keeps trying to roll back to an image it
/// is already running.
#[test]
fn a_rollback_is_reported_once() {
    let mut ota = Ota::booted(Boot::Trial, Slot::B, 0);
    assert_eq!(ota.poll(CONFIRM_WITHIN_MS), Outcome::RollBack(Slot::A));
    assert_eq!(ota.poll(CONFIRM_WITHIN_MS + 1), Outcome::Nothing);
    assert_eq!(ota.poll(CONFIRM_WITHIN_MS * 2), Outcome::Nothing);
}

/// Too late is too late, *after* the rollback has been reported.
#[test]
fn confirming_after_a_rollback_has_been_reported_does_nothing() {
    let mut ota = Ota::booted(Boot::Trial, Slot::B, 0);
    assert_eq!(ota.poll(CONFIRM_WITHIN_MS), Outcome::RollBack(Slot::A));
    assert_eq!(
        ota.confirm(CONFIRM_WITHIN_MS + 1),
        Outcome::Nothing,
        "an expired trial was confirmed after the fact"
    );
}

/// And too late is still too late when nothing polled in between.
///
/// This is the path that matters and the one the test above does not reach:
/// `poll` clears the deadline when it reports a rollback, so confirming
/// after it never exercises the deadline check at all. A device that is busy
/// — the very situation a slow, unhealthy image produces — may not poll for
/// a while and then report health at ninety seconds. Without the check in
/// `confirm` itself that keeps the image, which is exactly the outcome
/// FW-005 exists to prevent.
#[test]
fn confirming_late_without_polling_first_does_not_keep_the_image() {
    let mut ota = Ota::booted(Boot::Trial, Slot::B, 0);
    assert_eq!(
        ota.confirm(CONFIRM_WITHIN_MS + 1),
        Outcome::Nothing,
        "an image that reported health after the deadline was kept"
    );
    // And it is still rolled back when something does poll.
    assert_eq!(
        ota.poll(CONFIRM_WITHIN_MS + 2),
        Outcome::RollBack(Slot::A),
        "a late confirm swallowed the rollback"
    );
}

/// The rollback target is the *other* slot, whichever is running.
#[test]
fn rolling_back_returns_to_the_other_slot() {
    let mut from_b = Ota::booted(Boot::Trial, Slot::B, 0);
    assert_eq!(from_b.poll(CONFIRM_WITHIN_MS), Outcome::RollBack(Slot::A));

    let mut from_a = Ota::booted(Boot::Trial, Slot::A, 0);
    assert_eq!(from_a.poll(CONFIRM_WITHIN_MS), Outcome::RollBack(Slot::B));
}

/// Boot time is not always zero — a device that updates after running for a
/// while starts its trial at whatever the clock then says.
#[test]
fn the_deadline_is_measured_from_boot_not_from_zero() {
    let booted_at = 4_000_000;
    let mut ota = Ota::booted(Boot::Trial, Slot::B, booted_at);
    assert_eq!(
        ota.poll(booted_at + CONFIRM_WITHIN_MS - 1),
        Outcome::Nothing
    );
    assert_eq!(
        ota.poll(booted_at + CONFIRM_WITHIN_MS),
        Outcome::RollBack(Slot::A)
    );
}

/// Confirming an image that was not on trial is a caller mistake, not a
/// state change — it must not, for instance, make a confirmed image look
/// freshly confirmed and restart anything.
#[test]
fn confirming_an_image_that_was_not_on_trial_does_nothing() {
    let mut ota = Ota::booted(Boot::Confirmed, Slot::A, 0);
    assert_eq!(ota.confirm(1_000), Outcome::Nothing);
    assert_eq!(ota.poll(CONFIRM_WITHIN_MS * 2), Outcome::Nothing);
}

/// FW-006: a node accepts an update only above 2.9 V. Half-written flash on
/// a cell that dies mid-write is how a device becomes a brick in a plant
/// pot, and there is nobody to reflash it.
#[test]
fn an_update_is_refused_on_a_low_battery() {
    use fw_common::ota::may_accept_update;
    assert!(!may_accept_update(2_800));
    assert!(
        !may_accept_update(2_900),
        "2.9 V is the floor, not the limit"
    );
    assert!(may_accept_update(2_901));
    assert!(may_accept_update(3_300));
}
