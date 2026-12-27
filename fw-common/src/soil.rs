//! Soil moisture (FW-030, FW-031, HW-008).
//!
//! Raw ADC samples in, the wire's `SoilReading.moisture_pct` (0–100) out.
//! Powering the probe and taking the samples (FW-030, HW-003) is the
//! board's job; this is the arithmetic, which goes wrong quietly.
//!
//! A probe that cannot be trusted gives **no reading** rather than a
//! plausible one. A wrong "dry" waters a pot that is already wet, and
//! overwatering is what kills the dry group at site 1; a missing reading
//! only means Heartwood does not water on it.

/// The ESP32-C6 ADC is 12-bit.
pub const ADC_MAX: u16 = 4095;

/// Within this many counts of either rail, the signal wire is open (pulled
/// or floating to a rail) or shorted, not measuring soil. About 1 % of
/// full scale; a capacitive probe's working range sits well inside it.
pub const RAIL_MARGIN: u16 = 40;

/// The least difference between air and water a calibration may have. A
/// narrower span means the probe was not really in water when calibrated,
/// or is dead, and dividing by it turns ADC noise into 0–100 %.
pub const MIN_SPAN: u16 = 200;

/// HW-008: one probe's raw counts in air and in water.
///
/// A capacitive probe reads *higher* when dry, so `dry_raw > wet_raw`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calibration {
    pub dry_raw: u16,
    pub wet_raw: u16,
}

impl Calibration {
    /// FW-031: raw counts to percent, linear between the two points and
    /// clamped to 0–100. `None` for a reading at a rail, or a calibration
    /// that is inverted or too narrow to mean anything.
    #[must_use]
    pub fn moisture_pct(&self, raw: u16) -> Option<f32> {
        if at_a_rail(raw) {
            return None;
        }
        let span = self.span()?;
        let dryness = self.dry_raw - raw.clamp(self.wet_raw, self.dry_raw);
        Some(f32::from(dryness) * 100.0 / f32::from(span))
    }

    /// Whether these two points can be stored: far enough apart, the right
    /// way round, and both really measured.
    #[must_use]
    pub fn usable(&self) -> bool {
        !at_a_rail(self.dry_raw) && !at_a_rail(self.wet_raw) && self.span().is_some()
    }

    /// `None` when inverted (wet above dry) or too narrow.
    fn span(&self) -> Option<u16> {
        self.dry_raw
            .checked_sub(self.wet_raw)
            .filter(|&span| span >= MIN_SPAN)
    }
}

const fn at_a_rail(raw: u16) -> bool {
    raw <= RAIL_MARGIN || raw >= ADC_MAX - RAIL_MARGIN
}

/// FW-031: what a calibrated reading means in one growing medium. VWC % at 0,
/// 25, 50, 75 and 100 % of the way from air to water, straight lines between.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Medium(pub [f32; 5]);

impl Medium {
    /// The default.
    // shortcut: a straight line, because nobody has measured the curve yet.
    // Replace the three middle numbers with those of the weighing test that
    // P2-T06's ±3 points need (docs/plan/phase-2-firmware.md).
    pub const POTTING_MIX: Self = Self([0.0, 25.0, 50.0, 75.0, 100.0]);

    /// VWC % for a [`Calibration::moisture_pct`] of 0–100.
    #[must_use]
    pub fn vwc(&self, pct: f32) -> f32 {
        let [a, b, c, d, e] = self.0;
        let (from, lo, hi) = if pct < 25.0 {
            (0.0, a, b)
        } else if pct < 50.0 {
            (25.0, b, c)
        } else if pct < 75.0 {
            (50.0, c, d)
        } else {
            (75.0, d, e)
        };
        lo + (hi - lo) * (pct - from) / 25.0
    }
}

/// FW-030: the median of the samples, so a minority of spikes (Wi-Fi
/// transmit, the pump switching) does not move the reading at all. Sorts
/// in place; an even count gives the mean of the middle two, rounded down.
pub fn median(samples: &mut [u16]) -> Option<u16> {
    samples.sort_unstable();
    let mid = samples.len() / 2;
    let hi = *samples.get(mid)?;
    if samples.len() % 2 == 1 {
        return Some(hi);
    }
    let lo = *samples.get(mid - 1)?;
    // u32 so two full-scale samples do not overflow; the mean of two u16s fits a u16.
    u16::try_from((u32::from(lo) + u32::from(hi)) / 2).ok()
}

/// Median, then calibrate: one probe's samples to one `moisture_pct`.
pub fn read(cal: &Calibration, samples: &mut [u16]) -> Option<f32> {
    cal.moisture_pct(median(samples)?)
}

/// ADC1 on the ESP32-C6 is GPIO0–6, so at most seven probes per board.
pub const MAX_PROBES: usize = 7;

/// One probe on a sensor board: which Genome sensor id it reports as, which
/// ADC1 pin it is wired to, and its two-point calibration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Probe {
    pub sensor: u32,
    pub adc_pin: u8,
    pub cal: Calibration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeError {
    Malformed,
    NotAnAdcPin,
    Duplicate,
    TooMany,
}

/// Parses a board's probe list, `sensor@pin:dry:wet` separated by commas,
/// e.g. `1@0:3100:1400,2@1:3050:1380`. All or nothing: one bad entry refuses
/// the list, so no probe ever reports under an id that was guessed.
///
/// # Errors
/// On any malformed entry, a pin outside ADC1, a pin or sensor id used twice,
/// or more than [`MAX_PROBES`] entries.
pub fn parse_probes(list: &str) -> Result<[Option<Probe>; MAX_PROBES], ProbeError> {
    let mut out = [None; MAX_PROBES];
    if list.trim().is_empty() {
        return Ok(out);
    }
    for (i, entry) in list.split(',').enumerate() {
        let (sensor, rest) = entry.trim().split_once('@').ok_or(ProbeError::Malformed)?;
        let mut parts = rest.split(':');
        let mut next = || parts.next().ok_or(ProbeError::Malformed);
        let (pin, dry, wet) = (next()?, next()?, next()?);
        if parts.next().is_some() {
            return Err(ProbeError::Malformed);
        }
        let num = |s: &str| s.parse::<u16>().map_err(|_| ProbeError::Malformed);
        let probe = Probe {
            sensor: sensor.parse().map_err(|_| ProbeError::Malformed)?,
            adc_pin: u8::try_from(num(pin)?).map_err(|_| ProbeError::NotAnAdcPin)?,
            cal: Calibration {
                dry_raw: num(dry)?,
                wet_raw: num(wet)?,
            },
        };
        if usize::from(probe.adc_pin) >= MAX_PROBES {
            return Err(ProbeError::NotAnAdcPin);
        }
        if out
            .iter()
            .flatten()
            .any(|p| p.sensor == probe.sensor || p.adc_pin == probe.adc_pin)
        {
            return Err(ProbeError::Duplicate);
        }
        *out.get_mut(i).ok_or(ProbeError::TooMany)? = Some(probe);
    }
    Ok(out)
}
