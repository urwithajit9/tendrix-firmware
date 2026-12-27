//! The Leaf's sensors (HW-010): SHT45 air temperature and humidity, VEML7700
//! light. Raw bytes in, the wire's `ClimateReading` fields out.
//!
//! A reading that fails its checksum, or a saturated light sensor, is no
//! reading: a wrong humidity or lux would feed Cambium's rules as fact.

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use fw_common::climate::{crc8, sht45, veml7700_lux, AlsGain, AlsTime, LEAF_CYCLE_MS};

fn sht_frame(t: u16, rh: u16) -> [u8; 6] {
    let [t1, t0] = t.to_be_bytes();
    let [h1, h0] = rh.to_be_bytes();
    [t1, t0, crc8([t1, t0]), h1, h0, crc8([h1, h0])]
}

#[test]
fn the_leaf_reports_every_ten_minutes() {
    assert_eq!(LEAF_CYCLE_MS, 10 * 60_000, "P2-T08: every 10 min");
}

#[test]
fn the_checksum_is_sensirions() {
    // The example in the SHT4x datasheet, §4.4.
    assert_eq!(crc8([0xBE, 0xEF]), 0x92);
}

#[test]
fn the_ends_of_the_scale_convert_as_the_datasheet_says() {
    let (t, rh) = sht45(sht_frame(0, 0)).expect("valid frame");
    assert!((t - -45.0).abs() < 0.01, "{t}");
    assert!(rh.abs() < 0.01, "humidity below 0 % must clamp: {rh}");
    let (t, rh) = sht45(sht_frame(0xFFFF, 0xFFFF)).expect("valid frame");
    assert!((t - 130.0).abs() < 0.01, "{t}");
    assert!(
        (rh - 100.0).abs() < 0.01,
        "humidity above 100 % must clamp: {rh}"
    );
}

#[test]
fn a_room_reading_converts() {
    // 25 °C is raw 0x6666 (26214); 50 %RH is raw 0x72B0 (29360).
    let (t, rh) = sht45(sht_frame(0x6666, 0x72B0)).expect("valid frame");
    assert!((t - 25.0).abs() < 0.01, "{t}");
    assert!((rh - 50.0).abs() < 0.01, "{rh}");
}

#[test]
fn a_bad_checksum_is_no_reading() {
    for i in [2, 5] {
        let mut f = sht_frame(0x6666, 0x72B0);
        f[i] ^= 1;
        assert!(sht45(f).is_none(), "a corrupt byte {i} was believed");
    }
    let mut f = sht_frame(0x6666, 0x72B0);
    f[0] ^= 0x80;
    assert!(sht45(f).is_none(), "a flipped data bit was believed");
}

#[test]
fn lux_scales_with_gain_and_integration_time() {
    let base = veml7700_lux(1000, AlsGain::X2, AlsTime::Ms800).expect("in range");
    let less = veml7700_lux(1000, AlsGain::X1, AlsTime::Ms800).expect("in range");
    let short = veml7700_lux(1000, AlsGain::X2, AlsTime::Ms100).expect("in range");
    let least = veml7700_lux(1000, AlsGain::X1_8, AlsTime::Ms25).expect("in range");
    assert!(
        (less / base - 2.0).abs() < 1e-4,
        "half the gain, twice the lux"
    );
    assert!((short / base - 8.0).abs() < 1e-4, "an eighth of the time");
    assert!((least / base - 16.0 * 32.0).abs() < 1e-2);
}

#[test]
fn dark_is_zero_lux() {
    assert_eq!(veml7700_lux(0, AlsGain::X2, AlsTime::Ms800), Some(0.0));
}

#[test]
fn a_saturated_sensor_is_no_reading() {
    // Full scale means "at least this bright", not this bright: the gain or
    // the time must come down and the reading be taken again.
    assert!(veml7700_lux(u16::MAX, AlsGain::X2, AlsTime::Ms800).is_none());
    assert!(veml7700_lux(u16::MAX, AlsGain::X1_8, AlsTime::Ms25).is_none());
}
