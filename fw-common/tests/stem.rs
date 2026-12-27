//! What a Stem measures (FW-055…057).
#![allow(clippy::expect_used, clippy::float_cmp)]

use fw_common::stem::{coil_fault, tank_due, tank_level_pct, CoilFault, Flow, FlowMeter};

fn meter() -> FlowMeter {
    FlowMeter::new(450.0, 0).expect("a real meter")
}

/// Samples each second with `pulses`, and returns the reports.
fn run(m: &mut FlowMeter, seconds: core::ops::Range<u64>, pulses: u32, on: bool) -> Vec<Flow> {
    seconds
        .filter_map(|s| m.sample(s * 1_000, pulses, on))
        .collect()
}

#[test]
fn a_known_flow_is_reported_every_five_seconds_while_watering() {
    let mut m = meter();
    // 15 pulses a second at 450 a litre is 2 L/min.
    let reports = run(&mut m, 1..32, 15, true);
    assert_eq!(reports.len(), 6);
    assert!(reports.iter().all(|f| (f.lpm - 2.0).abs() < 0.01));
}

#[test]
fn no_flow_is_reported_every_minute_while_everything_is_closed() {
    let mut m = meter();
    let reports = run(&mut m, 1..181, 0, false);
    assert_eq!(reports.len(), 3);
    assert!(reports.iter().all(|f| f.lpm == 0.0));
}

#[test]
fn water_from_before_a_close_is_never_reported_as_flow_after_it() {
    let mut m = meter();
    run(&mut m, 1..5, 15, true);
    // Closed four seconds into a five-second report.
    let reports = run(&mut m, 5..70, 0, false);
    assert_eq!(reports.len(), 1);
    assert!(reports.iter().all(|f| f.lpm == 0.0), "{reports:?}");
}

#[test]
fn the_total_keeps_the_water_of_an_unfinished_report() {
    let mut m = meter();
    run(&mut m, 1..5, 45, true);
    let last = run(&mut m, 5..70, 0, false).pop().expect("a report");
    assert!((last.total_l - 0.4).abs() < 1e-6, "{last:?}");
}

#[test]
fn a_drip_through_a_closed_valve_is_seen() {
    let mut m = meter();
    let reports = run(&mut m, 1..62, 3, false);
    assert!(reports.iter().all(|f| (f.lpm - 0.4).abs() < 0.01));
    assert_eq!(reports.len(), 1);
}

#[test]
fn a_clock_that_goes_back_gives_no_report_rather_than_a_wrong_one() {
    let mut m = meter();
    run(&mut m, 1..4, 15, true);
    assert_eq!(m.sample(500, 15, true), None);
}

#[test]
fn a_meter_without_a_calibration_is_refused() {
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(FlowMeter::new(bad, 0).is_none(), "{bad}");
    }
}

#[test]
fn the_tank_is_read_more_often_while_the_pump_runs() {
    assert!(!tank_due(59_999, 0, false));
    assert!(tank_due(60_000, 0, false));
    assert!(!tank_due(4_999, 0, true));
    assert!(tank_due(5_000, 0, true));
    assert!(tank_due(0, 9_000, false));
}

#[test]
fn a_cut_wire_is_not_an_empty_tank() {
    assert_eq!(tank_level_pct(500), Some(0.0));
    assert_eq!(tank_level_pct(2_500), Some(50.0));
    assert_eq!(tank_level_pct(4_500), Some(100.0));
    // The sensor's own tolerance, not a fault.
    assert_eq!(tank_level_pct(480), Some(0.0));
    assert_eq!(tank_level_pct(4_530), Some(100.0));
    assert_eq!(tank_level_pct(0), None);
    assert_eq!(tank_level_pct(5_000), None);
}

#[test]
fn a_broken_coil_and_a_short_are_told_from_a_working_valve() {
    assert_eq!(coil_fault(300, 1_000, false), None);
    assert_eq!(coil_fault(0, 1_000, false), Some(CoilFault::Open));
    // The current is still building up.
    assert_eq!(coil_fault(0, 10, false), None);
    // A short is not waited for.
    assert_eq!(coil_fault(2_000, 0, false), Some(CoilFault::Short));
}

#[test]
fn a_starting_pump_is_not_a_short() {
    assert_eq!(coil_fault(4_000, 100, true), None);
    assert_eq!(coil_fault(4_000, 600, true), Some(CoilFault::Short));
    assert_eq!(coil_fault(1_500, 600, true), None);
}
