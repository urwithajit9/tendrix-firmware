//! The Root's behaviour (FW-030…032, HW-003, HW-008): how it reads a probe,
//! when it reports, and how a person calibrates it.
//!
//! The arithmetic on the samples is [`crate::soil`]. Pure: timestamps in, no
//! clock and no radio. The board's part is the four lines of [`Probe`].

use crate::link::LinkState;
use crate::soil::{median, Calibration, Medium};

/// FW-030: how long the probe settles after power-on.
pub const SETTLE_MS: u32 = 20;

/// FW-030: ADC samples per reading.
pub const SAMPLES: usize = 16;

/// FW-032: how often an unchanged reading is reported.
pub const REPORT_MS: u64 = 10 * 60_000;

/// FW-032: a change larger than this many VWC points is reported at once.
pub const CHANGE_PCT: f32 = 3.0;

/// How often the Root wakes to measure. "At once" needs measuring more often
/// than reporting; the radio stays off when nothing is due.
// shortcut: 2 min is a guess at what 20 µA (FW-001) allows, set it from the
// current measured in P2-T02.
pub const MEASURE_MS: u64 = 2 * 60_000;

/// What a board gives this module for one probe.
pub trait Probe {
    /// Switches the probe's supply.
    fn power(&mut self, on: bool);
    fn wait_ms(&mut self, ms: u32);
    /// One raw ADC sample, or `None` if the ADC failed.
    fn sample(&mut self) -> Option<u16>;
}

/// FW-030: power, settle, sample, median, power off.
///
/// The probe is off when this returns, whatever the ADC did: a probe left
/// powered corrodes in the soil (HW-003) and empties the cells. A failed
/// sample fails the reading, because a median of fewer is a guess.
pub fn measure(probe: &mut impl Probe) -> Option<u16> {
    let mut samples = [0u16; SAMPLES];
    probe.power(true);
    probe.wait_ms(SETTLE_MS);
    let complete = samples.iter_mut().all(|s| match probe.sample() {
        Some(raw) => {
            *s = raw;
            true
        }
        None => false,
    });
    probe.power(false);
    if complete {
        median(&mut samples)
    } else {
        None
    }
}

/// FW-031: one probe, all the way to VWC %. `None` if it cannot be trusted.
pub fn read_vwc(probe: &mut impl Probe, cal: &Calibration, medium: &Medium) -> Option<f32> {
    Some(medium.vwc(cal.moisture_pct(measure(probe)?)?))
}

/// FW-032: the report schedule of one probe (HW-005 allows two per Root).
///
/// A probe without a reading has nothing to report; the hub sees it go stale.
#[derive(Debug, Clone, Copy, Default)]
pub struct Schedule {
    last: Option<(u64, f32)>,
}

impl Schedule {
    #[must_use]
    pub const fn new() -> Self {
        Self { last: None }
    }

    /// Whether `vwc` should be reported at `now_ms`.
    ///
    /// With the coordinator lost only `cycle_ms` counts, so that a pot being
    /// watered does not undo FW-021's back-off. Take it from
    /// [`crate::link::Link::cycle_ms`] of [`REPORT_MS`].
    #[must_use]
    pub fn due(&self, now_ms: u64, vwc: f32, link: LinkState, cycle_ms: u64) -> bool {
        let Some((at, reported)) = self.last else {
            return true;
        };
        let changed = (vwc - reported).abs() > CHANGE_PCT;
        // A clock that stepped back reports: better twice than never.
        now_ms < at || now_ms - at >= cycle_ms || (changed && link == LinkState::Up)
    }

    /// Records that `vwc` was sent, or put in the backlog (FW-003): either way
    /// it is on its way to the hub.
    pub fn reported(&mut self, now_ms: u64, vwc: f32) {
        self.last = Some((now_ms, vwc));
    }
}

/// Three short presses within this time start a calibration.
pub const ENTER_MS: u64 = 3_000;

/// A calibration nobody finishes is dropped, and the old one stays.
pub const CALIBRATE_TIMEOUT_MS: u64 = 5 * 60_000;

const ENTER_PRESSES: u8 = 3;

/// What a short press led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Not calibrating: FW-009's "send now".
    SendNow,
    /// Calibration started: hold the probe in air and press.
    HoldInAir,
    /// Air is stored: put the probe in water and press.
    PutInWater,
    /// Store this in flash and use it.
    Done(Calibration),
    /// The probe could not be read, or air and water were too close. Nothing
    /// has changed; start again.
    Failed,
}

#[derive(Debug, Clone, Copy, Default)]
enum Stage {
    #[default]
    Idle,
    Presses {
        first: u64,
        count: u8,
    },
    Air {
        since: u64,
    },
    Water {
        since: u64,
        dry_raw: u16,
    },
}

/// HW-008: the two-point calibration with nothing but the button.
///
/// Three quick presses start it, so none of FW-009's gestures changes: the
/// first two send a reading, as any short press does.
#[derive(Debug, Clone, Copy, Default)]
pub struct Calibrator {
    stage: Stage,
}

impl Calibrator {
    #[must_use]
    pub const fn new() -> Self {
        Self { stage: Stage::Idle }
    }

    /// Whether a calibration is running, for the LED and to stay awake.
    #[must_use]
    pub const fn active(&self, now_ms: u64) -> bool {
        match self.stage {
            Stage::Air { since } | Stage::Water { since, .. } => {
                within(since, now_ms, CALIBRATE_TIMEOUT_MS)
            }
            Stage::Idle | Stage::Presses { .. } => false,
        }
    }

    /// A short press at `now_ms`. `raw` measures the probe (see [`measure`])
    /// and is only called when the press asks for a measurement.
    pub fn short_press(&mut self, now_ms: u64, raw: impl FnOnce() -> Option<u16>) -> Step {
        if !self.active(now_ms) && !matches!(self.stage, Stage::Presses { .. }) {
            self.stage = Stage::Idle;
        }
        let (stage, step) = match self.stage {
            Stage::Presses { first, count } if within(first, now_ms, ENTER_MS) => {
                if count + 1 >= ENTER_PRESSES {
                    (Stage::Air { since: now_ms }, Step::HoldInAir)
                } else {
                    let count = count + 1;
                    (Stage::Presses { first, count }, Step::SendNow)
                }
            }
            Stage::Idle | Stage::Presses { .. } => {
                let (first, count) = (now_ms, 1);
                (Stage::Presses { first, count }, Step::SendNow)
            }
            Stage::Air { .. } => match raw() {
                Some(dry_raw) => {
                    let since = now_ms;
                    (Stage::Water { since, dry_raw }, Step::PutInWater)
                }
                None => (Stage::Idle, Step::Failed),
            },
            Stage::Water { dry_raw, .. } => {
                let cal = raw().map(|wet_raw| Calibration { dry_raw, wet_raw });
                let step = match cal {
                    Some(cal) if cal.usable() => Step::Done(cal),
                    _ => Step::Failed,
                };
                (Stage::Idle, step)
            }
        };
        self.stage = stage;
        step
    }
}

/// A clock that stepped back is not "within": the press starts afresh.
const fn within(since: u64, now_ms: u64, limit: u64) -> bool {
    now_ms >= since && now_ms - since <= limit
}
