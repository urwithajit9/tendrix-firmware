//! The Root (P2-T06): FW-030 measuring, FW-031 conversion, FW-032 adaptive
//! reporting, HW-003 probe power and HW-008 calibration.

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use fw_common::link::{Link, LinkState, LOST_CYCLE_MS};
use fw_common::root::{
    measure, read_vwc, Calibrator, Probe, Schedule, Step, CALIBRATE_TIMEOUT_MS, ENTER_MS,
    MEASURE_MS, REPORT_MS,
};
use fw_common::soil::{Calibration, Medium, ADC_MAX, MIN_SPAN};

const CAL: Calibration = Calibration {
    dry_raw: 3_000,
    wet_raw: 1_000,
};

// --- FW-030, HW-003: the measuring sequence -------------------------------

#[derive(Debug, PartialEq, Clone, Copy)]
enum Did {
    Power(bool),
    Wait(u32),
    Sample,
}

struct Bench {
    did: Vec<Did>,
    samples: Vec<Option<u16>>,
}

impl Bench {
    fn new(samples: Vec<Option<u16>>) -> Self {
        let did = Vec::new();
        Self { did, samples }
    }
}

impl Probe for Bench {
    fn power(&mut self, on: bool) {
        self.did.push(Did::Power(on));
    }
    fn wait_ms(&mut self, ms: u32) {
        self.did.push(Did::Wait(ms));
    }
    fn sample(&mut self) -> Option<u16> {
        let n = self.did.iter().filter(|d| **d == Did::Sample).count();
        self.did.push(Did::Sample);
        self.samples[n]
    }
}

#[test]
fn a_reading_is_power_20_ms_16_samples_power_off() {
    let mut b = Bench::new(vec![Some(2_000); 16]);
    assert_eq!(measure(&mut b), Some(2_000));
    let mut want = vec![Did::Power(true), Did::Wait(20)];
    want.extend([Did::Sample; 16]);
    want.push(Did::Power(false));
    assert_eq!(b.did, want);
}

#[test]
fn a_few_spikes_do_not_move_the_reading() {
    let mut samples = vec![Some(2_000); 16];
    samples[..7].fill(Some(ADC_MAX));
    assert_eq!(measure(&mut Bench::new(samples)), Some(2_000));
}

/// HW-003: a probe left on corrodes in the soil and empties the cells.
#[test]
fn the_probe_is_off_afterwards_even_when_the_adc_fails() {
    for bad in [0, 9, 15] {
        let mut samples = vec![Some(2_000); 16];
        samples[bad] = None;
        let mut b = Bench::new(samples);
        assert_eq!(measure(&mut b), None, "a median of fewer samples");
        assert_eq!(b.did.last(), Some(&Did::Power(false)), "sample {bad}");
    }
}

// --- FW-031: calibration, then the medium ---------------------------------

#[test]
fn a_probe_is_read_all_the_way_to_vwc() {
    let mix = Medium([0.0, 10.0, 30.0, 60.0, 90.0]);
    let read = |raw| read_vwc(&mut Bench::new(vec![Some(raw); 16]), &CAL, &mix);
    assert_eq!(read(2_000), Some(30.0));
    assert_eq!(read(0), None, "an unplugged probe gave a reading");
}

#[test]
fn the_medium_goes_through_its_points_and_straight_between_them() {
    let mix = Medium([2.0, 10.0, 30.0, 60.0, 90.0]);
    for (pct, vwc) in [
        (0.0, 2.0),
        (12.5, 6.0),
        (25.0, 10.0),
        (37.5, 20.0),
        (50.0, 30.0),
        (62.5, 45.0),
        (75.0, 60.0),
        (87.5, 75.0),
        (100.0, 90.0),
    ] {
        assert_eq!(mix.vwc(pct), vwc, "at {pct}");
    }
}

/// Until it is measured, the default must not change what site 1 reports.
#[test]
fn the_default_medium_is_a_straight_line() {
    for pct in [0.0, 13.0, 50.0, 99.0, 100.0] {
        assert!(
            (Medium::POTTING_MIX.vwc(pct) - pct).abs() < 1e-4,
            "at {pct}"
        );
    }
}

// --- FW-032: adaptive reporting -------------------------------------------

fn due(s: &Schedule, now: u64, vwc: f32) -> bool {
    s.due(now, vwc, LinkState::Up, REPORT_MS)
}

#[test]
fn the_first_reading_is_reported_and_then_every_ten_minutes() {
    let mut s = Schedule::new();
    assert!(due(&s, 0, 30.0));
    s.reported(0, 30.0);
    assert_eq!(REPORT_MS, 600_000);
    assert!(!due(&s, REPORT_MS - 1, 30.0));
    assert!(due(&s, REPORT_MS, 30.0));
}

#[test]
fn only_a_change_of_more_than_three_points_is_reported_at_once() {
    let mut s = Schedule::new();
    s.reported(0, 30.0);
    assert!(!due(&s, 1, 33.0), "exactly 3 is not more than 3");
    assert!(!due(&s, 1, 27.0));
    assert!(due(&s, 1, 33.1), "watering was not reported");
    assert!(due(&s, 1, 26.9), "drying was not reported");
}

/// A slow drift adds up: it is compared with the last report, not the last
/// measurement.
#[test]
fn the_change_is_counted_from_the_last_report() {
    let mut s = Schedule::new();
    s.reported(0, 30.0);
    assert!(!due(&s, 1, 32.0));
    assert!(due(&s, 2, 34.0));
    s.reported(2, 34.0);
    assert!(!due(&s, 3, 34.0));
}

/// "At once" is only true if the Root measures between two reports.
#[test]
fn it_measures_more_often_than_it_reports() {
    const { assert!(MEASURE_MS * 2 <= REPORT_MS) };
}

/// FW-021: with nobody listening, watering must not undo the back-off.
#[test]
fn with_the_coordinator_lost_only_the_hourly_cycle_counts() {
    let mut link = Link::default();
    for seq in 0..5 {
        link.sent(seq, 0);
        link.ack_timed_out(seq);
        link.ack_timed_out(seq);
    }
    assert_eq!(link.state(), LinkState::Lost);
    let mut s = Schedule::new();
    s.reported(0, 30.0);
    let due = |now, vwc| s.due(now, vwc, link.state(), link.cycle_ms(REPORT_MS));
    assert!(!due(REPORT_MS, 60.0));
    assert!(due(LOST_CYCLE_MS, 30.0));
}

#[test]
fn a_clock_that_went_backwards_reports_rather_than_waits() {
    let mut s = Schedule::new();
    s.reported(10_000, 30.0);
    assert!(due(&s, 5_000, 30.0));
}

// --- HW-008: calibrating with the button ----------------------------------

fn no_measurement() -> Option<u16> {
    panic!("this press does not measure")
}

/// A calibrator that has just asked for the probe in air, at t = 300.
fn started() -> Calibrator {
    let mut c = Calibrator::new();
    assert_eq!(c.short_press(100, no_measurement), Step::SendNow);
    assert_eq!(c.short_press(200, no_measurement), Step::SendNow);
    assert_eq!(c.short_press(300, no_measurement), Step::HoldInAir);
    assert!(c.active(300));
    c
}

#[test]
fn three_presses_then_air_then_water_calibrate() {
    let mut c = started();
    assert_eq!(c.short_press(5_000, || Some(3_000)), Step::PutInWater);
    assert_eq!(c.short_press(9_000, || Some(1_000)), Step::Done(CAL));
    assert!(!c.active(9_000));
    assert_eq!(c.short_press(9_100, no_measurement), Step::SendNow);
}

/// FW-009 stays as it is for somebody who presses now and then.
#[test]
fn slow_presses_only_send() {
    let mut c = Calibrator::new();
    for n in 0..10 {
        let at = n * (ENTER_MS + 1);
        assert_eq!(c.short_press(at, no_measurement), Step::SendNow);
    }
}

/// Bad points must never replace a calibration that worked.
#[test]
fn a_calibration_that_makes_no_sense_fails() {
    for (air, water) in [
        (Some(1_000), Some(3_000)),                  // the wrong way round
        (Some(2_000), Some(2_000 - (MIN_SPAN - 1))), // never put in water
        (Some(ADC_MAX), Some(1_000)),                // unplugged in air
        (Some(3_000), Some(0)),                      // shorted in water
        (Some(3_000), None),
    ] {
        let mut c = started();
        assert_eq!(c.short_press(5_000, || air), Step::PutInWater);
        assert_eq!(
            c.short_press(6_000, || water),
            Step::Failed,
            "{air:?} {water:?}"
        );
        assert!(!c.active(6_000));
    }
    let mut c = started();
    assert_eq!(c.short_press(5_000, || None), Step::Failed);
}

#[test]
fn a_calibration_left_alone_is_dropped() {
    let mut c = started();
    assert_eq!(c.short_press(1_000, || Some(3_000)), Step::PutInWater);
    let late = 1_000 + CALIBRATE_TIMEOUT_MS + 1;
    assert!(c.active(late - 1));
    assert!(!c.active(late));
    assert_eq!(c.short_press(late, no_measurement), Step::SendNow);
}
