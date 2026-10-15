//! The pairing window (FW-020, PRO-040).
//!
//! > the coordinator opens a 120 s pairing window (from the app); the node
//! > in pairing mode scans channels 1–13 for the coordinator's beacon and
//! > exchanges keys
//!
//! Pairing is the one moment a device will talk to a stranger: keys are
//! exchanged in the clear, so an unencrypted frame is accepted (PRO-040).
//! Everything here is about keeping that moment short and closing it
//! properly — a window that failed to shut would leave a device permanently
//! willing to be adopted by anyone within radio range.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::pairing::{Pairing, Window, CHANNELS, WINDOW_MS};

#[test]
fn the_window_is_the_length_the_spec_gives() {
    assert_eq!(WINDOW_MS, 120_000, "FW-020 says 120 s");
}

#[test]
fn the_scan_covers_the_channels_the_spec_gives() {
    assert_eq!(CHANNELS, 1..=13, "FW-020 says channels 1–13");
}

#[test]
fn a_device_is_not_pairing_until_it_is_asked() {
    let p = Pairing::default();
    assert_eq!(p.window(0), Window::Closed);
    assert!(!p.is_open(0));
}

#[test]
fn opening_the_window_opens_it_for_two_minutes() {
    let mut p = Pairing::default();
    p.open(1_000);
    assert!(p.is_open(1_000));
    assert!(p.is_open(1_000 + WINDOW_MS - 1));
}

/// The important half. A window that does not shut leaves the device
/// accepting unencrypted frames from anyone in range, for as long as it is
/// powered.
#[test]
fn the_window_shuts_on_its_own() {
    let mut p = Pairing::default();
    p.open(1_000);
    assert!(
        !p.is_open(1_000 + WINDOW_MS),
        "the window was still open at exactly 120 s"
    );
    assert!(!p.is_open(1_000 + WINDOW_MS + 60_000));
    assert_eq!(p.window(1_000 + WINDOW_MS), Window::Closed);
}

/// Succeeding closes it early. There is no reason to stay open once a key
/// has been exchanged, and staying open is the risk.
#[test]
fn pairing_successfully_shuts_the_window_immediately() {
    let mut p = Pairing::default();
    p.open(1_000);
    p.paired(5_000);
    assert!(
        !p.is_open(5_001),
        "the window stayed open after a key was exchanged"
    );
}

/// Re-opening restarts the clock — somebody pressed the button again
/// because the first attempt did not work.
#[test]
fn reopening_restarts_the_two_minutes() {
    let mut p = Pairing::default();
    p.open(1_000);
    p.open(100_000);
    assert!(p.is_open(100_000 + WINDOW_MS - 1));
    assert!(!p.is_open(100_000 + WINDOW_MS));
}

/// A node scans every channel rather than assuming the one it last used:
/// the coordinator follows the access point's channel, which a person can
/// change on their router without knowing it matters (DEC-013, FW-059).
#[test]
fn the_scan_walks_every_channel_and_wraps() {
    let mut p = Pairing::default();
    p.open(0);
    let mut seen = [false; 14];
    for _ in CHANNELS {
        let ch = p.next_channel();
        assert!(CHANNELS.contains(&ch), "channel {ch} is outside 1–13");
        if let Some(slot) = seen.get_mut(usize::from(ch)) {
            assert!(!*slot, "channel {ch} was scanned twice in one pass");
            *slot = true;
        }
    }
    assert!(
        seen.iter().skip(1).all(|s| *s),
        "the scan missed a channel: {seen:?}"
    );
    // And it keeps going round for as long as the window is open.
    assert!(CHANNELS.contains(&p.next_channel()));
}

/// A closed window means an unencrypted frame is refused (PRO-040); an open
/// one means it is allowed. The two have to agree, or a device could be in
/// "pairing" for the LED and "paired" for the radio.
#[test]
fn the_window_and_the_acceptance_rule_agree() {
    use fw_common::link::Mode;

    let mut p = Pairing::default();
    p.open(0);
    assert!(Mode::from(p.window(1_000)).accepts(false));
    assert!(!Mode::from(p.window(WINDOW_MS + 1)).accepts(false));
}
