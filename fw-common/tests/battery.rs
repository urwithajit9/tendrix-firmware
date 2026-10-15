//! Battery measurement (FW-004).
//!
//! > Report battery voltage and RSSI in every message.
//!
//! Every message, because it is the only warning anyone gets. A Root in a
//! plant pot reports every ten minutes and is otherwise asleep; the first
//! visible sign of a dying cell would be silence, and silence also means a
//! broken radio, a lost coordinator or a device someone moved indoors. The
//! voltage is what tells those apart.
//!
//! The conversion itself is here because it is arithmetic and arithmetic
//! can be wrong quietly: a divider ratio off by a factor of two reads a
//! healthy cell as flat and puts the device to sleep for good.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::battery::{millivolts, Level, DIVIDER_DENOMINATOR, DIVIDER_NUMERATOR};

/// The board divides the cell down to fit the ADC's range, so the reading
/// has to be multiplied back up. The ratio belongs to the hardware (spec 03)
/// and is pinned here because getting it wrong is silent.
#[test]
fn the_divider_is_undone() {
    // A 2:1 divider: the ADC sees half the cell.
    assert_eq!(DIVIDER_NUMERATOR, 2);
    assert_eq!(DIVIDER_DENOMINATOR, 1);
    assert_eq!(millivolts(1_500), 3_000);
    assert_eq!(millivolts(1_650), 3_300);
}

#[test]
fn zero_reads_as_zero_rather_than_wrapping() {
    assert_eq!(millivolts(0), 0);
}

/// An ADC that reads its maximum must not overflow into a tiny number and
/// have a full cell reported as flat.
#[test]
fn a_full_scale_reading_does_not_overflow() {
    let mv = millivolts(u16::MAX);
    assert!(mv > 100_000, "{mv} looks like an overflow");
}

/// The thresholds a person acts on. A lithium cell spends most of its life
/// near 3.7 V and falls off a cliff at the end, so "low" has to be early
/// enough to be useful.
#[test]
fn the_levels_are_the_ones_worth_telling_someone_about() {
    assert_eq!(Level::of(4_100), Level::Good);
    assert_eq!(Level::of(3_700), Level::Good);
    assert_eq!(Level::of(3_400), Level::Low);
    assert_eq!(Level::of(3_000), Level::Critical);
    assert_eq!(Level::of(2_700), Level::Critical);
}

/// FW-006 refuses an update below 2.9 V. The invariant worth holding is the
/// implication: a cell too weak to take an update must never be reported as
/// anything but critical, or the app would offer one it cannot survive.
///
/// The converse does not hold, deliberately — the spec puts the update floor
/// at 2.9 V, which is inside the critical band, so a cell can be critical
/// and still able to update.
#[test]
fn a_cell_too_weak_to_update_is_always_reported_critical() {
    use fw_common::ota::may_accept_update;
    for mv in (2_000..=4_200).step_by(10) {
        if !may_accept_update(mv) {
            assert_eq!(
                Level::of(mv),
                Level::Critical,
                "{mv} mV cannot take an update but is not reported critical"
            );
        }
    }
}

/// The levels have to be ordered, or "worse than low" is not expressible.
#[test]
fn the_levels_are_ordered_worst_last() {
    assert!(Level::Good < Level::Low);
    assert!(Level::Low < Level::Critical);
}
