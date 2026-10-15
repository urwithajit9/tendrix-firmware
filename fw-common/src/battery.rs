//! Battery measurement (FW-004).
//!
//! > Report battery voltage and RSSI in every message.
//!
//! Every message, because it is the only warning anyone gets. A Root reports
//! every ten minutes and is otherwise asleep, so the first visible sign of a
//! dying cell would be silence — and silence also means a broken radio, a
//! lost coordinator, or a device somebody moved indoors. The voltage tells
//! those apart.
//!
//! The arithmetic is here because arithmetic goes wrong quietly: a divider
//! ratio out by a factor of two reads a healthy cell as flat and puts the
//! device to sleep for good.

/// The board halves the cell voltage to fit the ADC's range (spec 03), so
/// the reading is multiplied back up.
pub const DIVIDER_NUMERATOR: u32 = 2;
pub const DIVIDER_DENOMINATOR: u32 = 1;

/// Undo the divider: ADC millivolts to cell millivolts.
#[must_use]
pub const fn millivolts(adc_mv: u16) -> u32 {
    (adc_mv as u32 * DIVIDER_NUMERATOR) / DIVIDER_DENOMINATOR
}

/// Weeks of life left rather than months: time to order a replacement.
pub const LOW_MV: u32 = 3_500;

/// The knee of a lithium discharge curve. Past here the voltage goes
/// quickly, and the device is close to its last report.
pub const CRITICAL_MV: u32 = 3_000;

/// What to tell someone about the cell.
///
/// Ordered worst last so "at least this bad" is expressible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Good,
    /// Worth mentioning in the app; weeks left, not days.
    Low,
    /// Below the floor an update needs (FW-006), and near the point where a
    /// lithium cell falls off a cliff.
    Critical,
}

impl Level {
    /// A lithium cell sits near 3.7 V for most of its life and then falls
    /// off a cliff, so the thresholds are set by where the warning is still
    /// *useful* rather than by where the cell is nearly flat.
    ///
    /// Below 3.5 V there are weeks left, not months — time to order a cell.
    /// Below 3.0 V is the knee of the discharge curve, where the remaining
    /// voltage disappears quickly.
    ///
    /// Deriving these from the OTA floor instead, as a first attempt did,
    /// put "low" at 3.1 V — by which point a lithium cell is essentially
    /// empty and the warning arrives with the silence it was meant to
    /// prevent.
    #[must_use]
    pub const fn of(millivolts: u32) -> Self {
        if millivolts > LOW_MV {
            Self::Good
        } else if millivolts > CRITICAL_MV {
            Self::Low
        } else {
            Self::Critical
        }
    }
}
