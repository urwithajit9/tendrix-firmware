//! The button (FW-009).
//!
//! One button, three meanings, told apart by how long it is held: a short
//! press sends now and identifies the device, five seconds starts pairing,
//! fifteen seconds is a factory reset.
//!
//! The thresholds are the whole feature, and the long one is long on purpose.
//! A factory reset discards the per-device key (FW-008) and the pairing, so a
//! device that mistook a pocket-press for fifteen seconds would quietly stop
//! being the device the hub knows. The tests below press *just* under and
//! *just* over each boundary, because an off-by-one there is the difference
//! between a reset and a reading.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::button::{Button, Press, DEBOUNCE_MS, FACTORY_RESET_MS, PAIRING_MS};

/// Press at `down_ms`, release at `down_ms + held`.
fn press_for(held: u64) -> Option<Press> {
    let mut b = Button::default();
    b.down(1_000);
    b.up(1_000 + held)
}

#[test]
fn the_thresholds_are_the_ones_the_spec_gives() {
    assert_eq!(PAIRING_MS, 5_000, "FW-009 says five seconds");
    assert_eq!(FACTORY_RESET_MS, 15_000, "FW-009 says fifteen seconds");
}

#[test]
fn a_short_press_sends_now() {
    assert_eq!(press_for(120), Some(Press::SendNow));
    assert_eq!(press_for(1_000), Some(Press::SendNow));
    assert_eq!(press_for(PAIRING_MS - 1), Some(Press::SendNow));
}

#[test]
fn five_seconds_starts_pairing() {
    assert_eq!(press_for(PAIRING_MS), Some(Press::Pairing));
    assert_eq!(press_for(PAIRING_MS + 1), Some(Press::Pairing));
    assert_eq!(press_for(FACTORY_RESET_MS - 1), Some(Press::Pairing));
}

/// The one that destroys something. Fifteen seconds exactly is a reset;
/// 14.999 is not, and must leave the device paired.
#[test]
fn fifteen_seconds_is_a_factory_reset_and_a_moment_less_is_not() {
    assert_eq!(press_for(FACTORY_RESET_MS), Some(Press::FactoryReset));
    assert_eq!(
        press_for(FACTORY_RESET_MS + 5_000),
        Some(Press::FactoryReset)
    );
    assert_eq!(
        press_for(FACTORY_RESET_MS - 1),
        Some(Press::Pairing),
        "a fraction under fifteen seconds discarded the device's identity"
    );
}

/// Contact bounce is a press of a millisecond or two, and a device that
/// treated every bounce as "send now" would wake its radio on vibration.
#[test]
fn a_bounce_is_not_a_press() {
    for ms in 0..DEBOUNCE_MS {
        assert_eq!(press_for(ms), None, "{ms} ms was taken as a press");
    }
    assert_eq!(press_for(DEBOUNCE_MS), Some(Press::SendNow));
}

/// A release with no press before it is noise — a spurious edge, or a reset
/// while the button happened to be down.
#[test]
fn a_release_without_a_press_is_ignored() {
    let mut b = Button::default();
    assert_eq!(b.up(5_000), None);
}

/// Two presses in a row are two presses. The state has to be cleared on
/// release, or the second one is measured from the first one's start and a
/// pair of short taps becomes a factory reset.
#[test]
fn a_second_press_is_measured_from_its_own_start() {
    let mut b = Button::default();
    b.down(1_000);
    assert_eq!(b.up(1_500), Some(Press::SendNow));

    b.down(20_000);
    assert_eq!(
        b.up(20_400),
        Some(Press::SendNow),
        "the second press was measured from the first one's start"
    );
}

/// Pressing twice without releasing — a spurious extra edge — must not
/// restart the clock, or holding through a glitch would never reach fifteen
/// seconds.
#[test]
fn a_repeated_press_edge_does_not_restart_the_clock() {
    let mut b = Button::default();
    b.down(1_000);
    b.down(9_000);
    assert_eq!(b.up(1_000 + FACTORY_RESET_MS), Some(Press::FactoryReset));
}

/// While the button is held, the device shows what *would* happen on
/// release, so a person holding it can see pairing arrive at five seconds
/// and let go before fifteen. Without that the only feedback is the reset
/// they did not want.
#[test]
fn what_a_release_would_do_is_visible_while_holding() {
    let mut b = Button::default();
    assert_eq!(b.would_be(1_000), None, "nothing is held");

    b.down(1_000);
    assert_eq!(b.would_be(1_000), None, "not yet past the bounce");
    assert_eq!(b.would_be(2_000), Some(Press::SendNow));
    assert_eq!(b.would_be(1_000 + PAIRING_MS), Some(Press::Pairing));
    assert_eq!(
        b.would_be(1_000 + FACTORY_RESET_MS),
        Some(Press::FactoryReset)
    );
}

/// A clock that goes backwards — an RTC correction mid-press — must not
/// produce a huge held time and a reset nobody asked for.
#[test]
fn time_going_backwards_does_not_cause_a_reset() {
    let mut b = Button::default();
    b.down(10_000);
    assert_eq!(
        b.up(9_000),
        None,
        "a backwards clock was read as a long press"
    );
}
