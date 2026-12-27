//! The Leaf's sensors (HW-010): Sensirion SHT45 and Vishay VEML7700.
//!
//! Raw bytes and counts in, the wire's `ClimateReading` fields out. Talking
//! I²C to them is the board's job; this is the arithmetic and the checks,
//! which go wrong quietly. A reading that fails its checksum, or a light
//! sensor at full scale, is **no reading**: Cambium's rules would take a
//! wrong humidity or lux as fact.

/// P2-T08: a Leaf reports every ten minutes.
pub const LEAF_CYCLE_MS: u64 = 10 * 60_000;

/// Sensirion's CRC-8: polynomial 0x31, initial value 0xFF (SHT4x datasheet
/// §4.4), over each 16-bit word.
#[must_use]
pub fn crc8(word: [u8; 2]) -> u8 {
    let mut crc = 0xFF_u8;
    for byte in word {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 == 0 {
                crc << 1
            } else {
                (crc << 1) ^ 0x31
            };
        }
    }
    crc
}

/// One SHT45 measurement (6 bytes: T, CRC, RH, CRC) to air temperature in
/// °C and relative humidity in %, or `None` if either checksum fails.
///
/// Humidity is clamped to 0–100: the datasheet's formula reaches past both
/// ends, and §4.6 says to crop it.
#[must_use]
pub fn sht45(bytes: [u8; 6]) -> Option<(f32, f32)> {
    let [t1, t0, tc, h1, h0, hc] = bytes;
    if crc8([t1, t0]) != tc || crc8([h1, h0]) != hc {
        return None;
    }
    let scale = |raw: u16| f32::from(raw) / 65_535.0;
    let t = -45.0 + 175.0 * scale(u16::from_be_bytes([t1, t0]));
    let rh = (-6.0 + 125.0 * scale(u16::from_be_bytes([h1, h0]))).clamp(0.0, 100.0);
    Some((t, rh))
}

/// VEML7700 `ALS_GAIN`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlsGain {
    X2,
    X1,
    X1_4,
    X1_8,
}

/// VEML7700 `ALS_IT`, the integration time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlsTime {
    Ms25,
    Ms50,
    Ms100,
    Ms200,
    Ms400,
    Ms800,
}

/// Lux per count at gain ×2 and 800 ms, the most sensitive setting
/// (Vishay, "Designing the VEML7700 into an application", rev. 2022).
/// shortcut: datasheet value, not measured; check against a lux meter on the
/// first board, and add the non-linearity correction above ~1,000 lux then.
const BEST_RESOLUTION: f32 = 0.0042;

/// One VEML7700 `ALS` count to lux, or `None` at full scale, which means
/// "at least this bright": the gain or time must come down and the reading
/// be taken again.
#[must_use]
pub fn veml7700_lux(raw: u16, gain: AlsGain, time: AlsTime) -> Option<f32> {
    if raw == u16::MAX {
        return None;
    }
    // How many times coarser than the best resolution each setting is.
    let gain_factor: u16 = match gain {
        AlsGain::X2 => 1,
        AlsGain::X1 => 2,
        AlsGain::X1_4 => 8,
        AlsGain::X1_8 => 16,
    };
    let time_factor: u16 = match time {
        AlsTime::Ms800 => 1,
        AlsTime::Ms400 => 2,
        AlsTime::Ms200 => 4,
        AlsTime::Ms100 => 8,
        AlsTime::Ms50 => 16,
        AlsTime::Ms25 => 32,
    };
    Some(f32::from(raw) * BEST_RESOLUTION * f32::from(gain_factor) * f32::from(time_factor))
}
