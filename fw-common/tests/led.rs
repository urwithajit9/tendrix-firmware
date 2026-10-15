//! The status LED (FW-010).
//!
//! > green blink = sent OK; amber = no coordinator; red = fault; blue = pairing
//!
//! Four meanings, one LED, and a device can be in more than one of those
//! states at once — so the spec's list has to become an order of precedence,
//! which it does not give. The choice is made here and tested, because the
//! LED is the only thing a person standing in a garden can read.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::led::{Colour, Pattern, Status};

#[test]
fn each_state_shows_the_colour_the_spec_gives() {
    assert_eq!(Status::SentOk.pattern().colour, Colour::Green);
    assert_eq!(Status::NoCoordinator.pattern().colour, Colour::Amber);
    assert_eq!(Status::Fault.pattern().colour, Colour::Red);
    assert_eq!(Status::Pairing.pattern().colour, Colour::Blue);
}

/// "green **blink**" — a steady green would be indistinguishable from a
/// device that sent once an hour ago and has been asleep since.
#[test]
fn a_successful_send_blinks_rather_than_staying_on() {
    assert!(matches!(
        Status::SentOk.pattern(),
        Pattern { blink: true, .. }
    ));
}

/// Precedence, which the spec leaves open.
///
/// A fault outranks pairing because a faulty device cannot finish pairing:
/// showing blue would leave someone waiting for something that is not going
/// to happen, while red sends them to look at the device. Pairing outranks
/// "no coordinator" because during pairing there is deliberately no
/// coordinator yet, so amber would be noise. And anything outranks the
/// momentary green of a successful send.
#[test]
fn a_fault_is_shown_even_while_pairing() {
    let shown = Status::worst(&[Status::Pairing, Status::Fault]);
    assert_eq!(
        shown,
        Status::Fault,
        "a device that cannot work showed 'pairing' to someone waiting for it"
    );
}

#[test]
fn pairing_outranks_having_no_coordinator() {
    assert_eq!(
        Status::worst(&[Status::NoCoordinator, Status::Pairing]),
        Status::Pairing,
        "during pairing there is no coordinator yet; amber is noise"
    );
}

#[test]
fn a_problem_outranks_a_successful_send() {
    assert_eq!(
        Status::worst(&[Status::SentOk, Status::NoCoordinator]),
        Status::NoCoordinator
    );
    assert_eq!(
        Status::worst(&[Status::SentOk, Status::Fault]),
        Status::Fault
    );
}

#[test]
fn nothing_to_say_shows_nothing() {
    assert_eq!(Status::worst(&[]), Status::Idle);
    assert_eq!(Status::Idle.pattern().colour, Colour::Off);
}

/// The order is total, so the same set of states always produces the same
/// colour whatever order they are collected in.
#[test]
fn the_order_does_not_depend_on_how_the_states_arrive() {
    let forwards = Status::worst(&[Status::SentOk, Status::NoCoordinator, Status::Fault]);
    let backwards = Status::worst(&[Status::Fault, Status::NoCoordinator, Status::SentOk]);
    assert_eq!(forwards, backwards);
}

/// A battery device cannot hold an LED on between reports — it is asleep,
/// and the LED is most of the current budget (FW-001 allows 20 µA average).
/// So every pattern has to be a brief one.
#[test]
fn no_pattern_asks_a_sleeping_device_to_stay_lit() {
    for status in [
        Status::SentOk,
        Status::NoCoordinator,
        Status::Fault,
        Status::Pairing,
    ] {
        let p = status.pattern();
        assert!(
            p.on_ms <= 500,
            "{status:?} holds the LED on for {} ms, which a battery node \
             cannot afford (FW-001)",
            p.on_ms
        );
    }
}
