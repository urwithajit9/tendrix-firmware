//! The Wi-Fi devices' wire format: Genome protobuf, by hand (site 1).
//!
//! Every case is checked against `tendrix-genome`, the prost types the hub
//! itself decodes with, so "the hub reads what the Stem wrote" is tested
//! here rather than discovered on the bench.

#![allow(clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use fw_common::wire::{self, Command, Reading};
use prost::Message;
use tendrix_genome::v1;

fn telemetry(reading: Reading) -> v1::Telemetry {
    let mut buf = [0u8; wire::MAX_LEN];
    let n = wire::telemetry(&mut buf, 1_765_000_000, "stem-a", None, -61, reading).expect("fits");
    v1::Telemetry::decode(&buf[..n]).expect("the hub cannot decode it")
}

#[test]
fn a_leak_reading_is_read_by_the_hub_as_written() {
    for wet in [true, false] {
        let t = telemetry(Reading::Leak { sensor: 51, wet });
        assert_eq!(
            (t.at, t.device_id.as_str(), t.rssi_dbm),
            (1_765_000_000, "stem-a", -61)
        );
        let Some(v1::telemetry::Reading::Leak(l)) = t.reading else {
            panic!("not a leak reading: {:?}", t.reading)
        };
        assert_eq!(
            l.sensor.map(|s| s.value),
            Some(51),
            "no sensor id: SAF-026 cannot count it"
        );
        assert_eq!(l.wet, wet);
    }
}

#[test]
fn a_tank_reading_is_read_by_the_hub_as_written() {
    for pct in [0.0, 100.0] {
        let t = telemetry(Reading::Tank { level_pct: pct });
        let Some(v1::telemetry::Reading::Tank(r)) = t.reading else {
            // An empty tank must still arrive as a reading, not as nothing.
            panic!("not a tank reading at {pct}: {:?}", t.reading)
        };
        assert_eq!(r.level_pct, pct);
    }
}

#[test]
fn a_flow_reading_is_read_by_the_hub_as_written() {
    let t = telemetry(Reading::Flow {
        lpm: 0.0,
        total_l: 1234.5,
    });
    let Some(v1::telemetry::Reading::Flow(f)) = t.reading else {
        // No flow must arrive as a reading: SAF-022 needs a fresh one.
        panic!("not a flow reading: {:?}", t.reading)
    };
    assert_eq!((f.lpm, f.total_l), (0.0, 1234.5));
}

#[test]
fn a_battery_is_reported_and_mains_power_is_not_a_flat_one() {
    let mut buf = [0u8; wire::MAX_LEN];
    // The longest message there is: every field, and an id of 32 bytes.
    let reading = Reading::Climate {
        sensor: u32::MAX,
        air_temp_c: -3.25,
        humidity_pct: 99.5,
        light_lux: Some(812.5),
    };
    let id = "leaf-0123456789abcdef0123456789a";
    let n = wire::telemetry(&mut buf, u64::MAX, id, Some(65_535), -61, reading).expect("fits");
    let t = v1::Telemetry::decode(&buf[..n]).expect("decodes");
    assert_eq!((t.battery_mv, t.device_id.as_str()), (65_535, id));
    // Zero is how the hub spells "no battery" (Rings, canopy-ingest).
    assert_eq!(telemetry(Reading::Tank { level_pct: 5.0 }).battery_mv, 0);
}

#[test]
fn a_climate_reading_is_read_by_the_hub_as_written() {
    for lux in [Some(0.0), Some(812.5), None] {
        let t = telemetry(Reading::Climate {
            sensor: 7,
            air_temp_c: -3.25,
            humidity_pct: 0.0,
            light_lux: lux,
        });
        let Some(v1::telemetry::Reading::Climate(c)) = t.reading else {
            panic!("not a climate reading: {:?}", t.reading)
        };
        assert_eq!(c.sensor.map(|s| s.value), Some(7));
        assert_eq!((c.air_temp_c, c.humidity_pct), (-3.25, 0.0));
        // Dark is a reading; no light sensor is not one (proto3 optional).
        assert_eq!(c.light_lux, lux);
        assert_eq!(c.co2_ppm, None, "a Leaf has no CO2 sensor");
    }
}

#[test]
fn a_soil_reading_is_read_by_the_hub_as_written() {
    let t = telemetry(Reading::Soil {
        sensor: 3,
        moisture_pct: 42.5,
    });
    let Some(v1::telemetry::Reading::Soil(s)) = t.reading else {
        panic!("not a soil reading: {:?}", t.reading)
    };
    assert_eq!(s.sensor.map(|s| s.value), Some(3));
    assert_eq!(s.moisture_pct, 42.5);
    assert_eq!((s.soil_temp_c, s.ec_ms_cm), (None, None));
}

#[test]
fn an_ack_is_read_by_the_hub_as_written() {
    let mut buf = [0u8; wire::MAX_LEN];
    for is_open in [true, false] {
        let n = wire::ack(&mut buf, 1_765_000_123, 1_765_000_123_000, 3, is_open).expect("fits");
        let a = v1::ValveAck::decode(&buf[..n]).expect("decodes");
        assert_eq!(
            (a.at, a.seq, a.output, a.is_open, a.fault),
            (1_765_000_123, 1_765_000_123_000, 3, is_open, None)
        );
    }
}

#[test]
fn a_command_from_the_hub_is_read_as_sent() {
    for (open, lease_s) in [(true, 90), (false, 90), (true, 0)] {
        let sent = v1::ValveCommand {
            at: 1_765_000_000,
            seq: 1_765_000_000_007,
            output: 2,
            open,
            lease_s,
        };
        let got = wire::command(&sent.encode_to_vec()).expect("decodes");
        assert_eq!(
            got,
            Command {
                at: sent.at,
                seq: sent.seq,
                output: 2,
                open,
                lease_s
            }
        );
    }
}

#[test]
fn a_command_with_fields_this_build_does_not_know_still_decodes() {
    // PRO-003: fields are only ever added. A newer hub must not silence an
    // older Stem, and the known fields must survive the unknown ones.
    let mut bytes = v1::ValveCommand {
        at: 1,
        seq: 9,
        output: 1,
        open: true,
        lease_s: 60,
    }
    .encode_to_vec();
    bytes.extend_from_slice(&[0x30, 0x05]); // field 6, varint
    bytes.extend_from_slice(&[0x3a, 0x02, 0xaa, 0xbb]); // field 7, bytes
    bytes.extend_from_slice(&[0x45, 1, 2, 3, 4]); // field 8, fixed32
    bytes.extend_from_slice(&[0x49, 1, 2, 3, 4, 5, 6, 7, 8]); // field 9, fixed64
    let c = wire::command(&bytes).expect("an unknown field rejected the command");
    assert_eq!((c.seq, c.output, c.open, c.lease_s), (9, 1, true, 60));
}

#[test]
fn a_damaged_command_is_refused_rather_than_guessed() {
    let good = v1::ValveCommand {
        at: 1,
        seq: 9,
        output: 1,
        open: true,
        lease_s: 60,
    }
    .encode_to_vec();
    // Every truncation: none may decode to an open.
    for cut in 1..good.len() {
        if let Some(c) = wire::command(&good[..cut]) {
            assert!(
                !(c.open && c.lease_s == 60 && c.seq == 9),
                "truncated at {cut} still opened"
            );
        }
    }
    assert_eq!(
        wire::command(&[0xff; 12]),
        None,
        "an endless varint decoded"
    );
    assert_eq!(
        wire::command(&[0x3a, 0x7f, 0x00]),
        None,
        "a length past the end decoded"
    );
    assert_eq!(wire::command(&[0x0b]), None, "a group wire type decoded");
}

#[test]
fn a_buffer_too_small_is_an_error_not_a_short_message() {
    let mut buf = [0u8; 8];
    assert_eq!(
        wire::telemetry(
            &mut buf,
            1,
            "stem-a",
            None,
            0,
            Reading::Tank { level_pct: 0.0 }
        ),
        None
    );
    assert_eq!(wire::ack(&mut buf[..3], 1, 1, 1, true), None);
}
