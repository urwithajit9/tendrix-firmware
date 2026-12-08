//! Soil moisture (FW-030, FW-031, HW-002/003/008).
//!
//! The probe is read as N raw ADC samples, reduced to one by median, and
//! turned into the wire's `SoilReading.moisture_pct` (0–100) with the
//! probe's two-point calibration (raw in air = dry, raw in water = wet).
//!
//! A wrong moisture number waters a pot that is already wet, which is what
//! kills the dry group at site 1. So a probe that cannot be trusted gives
//! *no* reading rather than a plausible one.

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use fw_common::soil::{median, read, Calibration, ADC_MAX, MIN_SPAN, RAIL_MARGIN};

/// A capacitive probe reads *higher* in air than in water.
const CAL: Calibration = Calibration {
    dry_raw: 3_000,
    wet_raw: 1_200,
};

fn pct(raw: u16) -> Option<f32> {
    CAL.moisture_pct(raw)
}

// --- FW-030: median -------------------------------------------------------

#[test]
fn median_of_an_odd_count_is_the_middle_value() {
    assert_eq!(median(&mut [5, 1, 3]), Some(3));
}

#[test]
fn median_of_an_even_count_is_the_mean_of_the_middle_two() {
    assert_eq!(median(&mut [10, 20]), Some(15));
    assert_eq!(median(&mut [4, 1, 3, 2]), Some(2)); // 2.5, rounded down
}

#[test]
fn median_does_not_overflow_at_full_scale() {
    assert_eq!(median(&mut [u16::MAX, u16::MAX]), Some(u16::MAX));
}

#[test]
fn no_samples_is_no_median() {
    assert_eq!(median(&mut []), None);
}

/// The reason for a median rather than a mean: a few spikes (Wi-Fi TX,
/// pump switching) must not move the reading at all.
#[test]
fn spikes_in_a_minority_of_samples_are_ignored() {
    let mut s = [2_000u16; 16];
    for x in s.iter_mut().take(7) {
        *x = 0;
    }
    assert_eq!(median(&mut s), Some(2_000));
    let mut s = [2_000u16; 16];
    for x in s.iter_mut().take(7) {
        *x = ADC_MAX;
    }
    assert_eq!(median(&mut s), Some(2_000));
}

// --- FW-031 / HW-008: two-point calibration -------------------------------

#[test]
fn raw_in_air_is_zero_and_raw_in_water_is_a_hundred() {
    assert_eq!(pct(3_000), Some(0.0));
    assert_eq!(pct(1_200), Some(100.0));
}

#[test]
fn between_the_points_is_linear() {
    assert_eq!(pct(2_100), Some(50.0));
    assert_eq!(pct(2_550), Some(25.0));
}

/// Drier than air or wetter than water happens (temperature, a probe pushed
/// against a pot wall); the wire's unit is a percentage, so it is clamped.
#[test]
fn readings_past_the_calibration_points_are_clamped() {
    assert_eq!(pct(3_400), Some(0.0));
    assert_eq!(pct(900), Some(100.0));
}

// --- Probe faults: no reading rather than a wrong one ---------------------

/// A disconnected signal wire floats or is pulled to a rail; a shorted one
/// sits on a rail. Clamping would report those as bone dry or soaked.
#[test]
fn a_reading_at_or_near_either_rail_is_no_reading() {
    for raw in [
        0,
        1,
        RAIL_MARGIN,
        ADC_MAX - RAIL_MARGIN,
        ADC_MAX - 1,
        ADC_MAX,
        u16::MAX,
    ] {
        assert_eq!(pct(raw), None, "raw {raw}");
    }
}

#[test]
fn just_inside_the_rail_margin_is_a_reading() {
    assert!(pct(RAIL_MARGIN + 1).is_some());
    assert!(pct(ADC_MAX - RAIL_MARGIN - 1).is_some());
}

/// Calibrated the wrong way round (wet stored as dry), every reading would
/// be inverted: the dry group would read soaked and the wet one dry.
#[test]
fn an_inverted_calibration_gives_no_reading() {
    let cal = Calibration {
        dry_raw: 1_200,
        wet_raw: 3_000,
    };
    for raw in [1_200, 2_100, 3_000] {
        assert_eq!(cal.moisture_pct(raw), None, "raw {raw}");
    }
}

/// Air and water read the same (or nearly): the probe was not in water when
/// calibrated, or is dead. Dividing by a tiny span turns noise into 0–100 %.
#[test]
fn a_degenerate_calibration_gives_no_reading() {
    let flat = Calibration {
        dry_raw: 2_000,
        wet_raw: 2_000,
    };
    assert_eq!(flat.moisture_pct(2_000), None);
    let narrow = Calibration {
        dry_raw: 2_000,
        wet_raw: 2_000 - (MIN_SPAN - 1),
    };
    assert_eq!(narrow.moisture_pct(1_950), None);
    let ok = Calibration {
        dry_raw: 2_000,
        wet_raw: 2_000 - MIN_SPAN,
    };
    assert!(ok.moisture_pct(1_950).is_some());
}

// --- The whole path -------------------------------------------------------

#[test]
fn read_takes_the_median_then_calibrates() {
    let mut s = [2_100u16; 16];
    s[0] = 0;
    s[1] = ADC_MAX;
    assert_eq!(read(&CAL, &mut s), Some(50.0));
}

#[test]
fn read_with_the_probe_unplugged_is_no_reading() {
    let mut s = [0u16; 16];
    assert_eq!(read(&CAL, &mut s), None);
    let mut s = [ADC_MAX; 16];
    assert_eq!(read(&CAL, &mut s), None);
}

#[test]
fn read_with_no_samples_is_no_reading() {
    assert_eq!(read(&CAL, &mut []), None);
}

// ---- the per-board probe list (site 1) ---------------------------------------

mod probes {
    use fw_common::soil::{parse_probes, Calibration, Probe, ProbeError, MAX_PROBES};

    #[test]
    fn a_list_reads_as_written() {
        let p = parse_probes("1@0:3100:1400, 2@5:3050:1380").expect("parses");
        assert_eq!(
            p[..2],
            [
                Some(Probe {
                    sensor: 1,
                    adc_pin: 0,
                    cal: Calibration {
                        dry_raw: 3100,
                        wet_raw: 1400
                    }
                }),
                Some(Probe {
                    sensor: 2,
                    adc_pin: 5,
                    cal: Calibration {
                        dry_raw: 3050,
                        wet_raw: 1380
                    }
                }),
            ]
        );
        assert!(p[2..].iter().all(Option::is_none));
    }

    #[test]
    fn an_empty_list_is_no_probes_not_an_error() {
        // Before the bench: the board only logs raw counts for calibration.
        assert_eq!(parse_probes(""), Ok([None; MAX_PROBES]));
    }

    #[test]
    fn anything_malformed_is_refused_whole() {
        // One bad entry must not leave a probe reporting under a guessed id.
        for bad in [
            "1@0:3100",
            "x@0:3100:1400",
            "1@0:3100:1400:9",
            "1-0:3100:1400",
            "1@0:3100:1400,",
        ] {
            assert_eq!(parse_probes(bad), Err(ProbeError::Malformed), "{bad:?}");
        }
    }

    #[test]
    fn a_pin_that_is_not_adc1_is_refused() {
        assert_eq!(parse_probes("1@7:3100:1400"), Err(ProbeError::NotAnAdcPin));
    }

    #[test]
    fn a_pin_or_sensor_used_twice_is_refused() {
        assert_eq!(
            parse_probes("1@0:3100:1400,2@0:3100:1400"),
            Err(ProbeError::Duplicate)
        );
        assert_eq!(
            parse_probes("1@0:3100:1400,1@1:3100:1400"),
            Err(ProbeError::Duplicate)
        );
    }

    #[test]
    fn more_probes_than_pins_is_refused() {
        let s = "1@0:3000:1000,2@1:3000:1000,3@2:3000:1000,4@3:3000:1000,5@4:3000:1000,6@5:3000:1000,7@6:3000:1000,8@6:3000:1000";
        assert!(parse_probes(s).is_err());
    }
}
