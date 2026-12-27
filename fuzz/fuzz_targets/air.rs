//! SEC-010: any bytes that reach a device, from the air as an ESP-NOW frame
//! or from the hub's broker as a valve command. Nothing may panic, a frame
//! that is accepted is exactly what its sender wrote, and no command opens a
//! valve for longer than a lease (FW-050).
#![no_main]

use fw_common::frame::{Frame, MAX_FRAME};
use fw_common::lease::{Leases, MAX_LEASE_S};
use fw_common::wire;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(frame) = Frame::decode(data) {
        let mut buf = [0u8; MAX_FRAME];
        match frame.encode(&mut buf) {
            Ok(n) => assert_eq!(buf.get(..n), Some(data)),
            Err(_) => assert!(data.len() > MAX_FRAME),
        }
    }
    if let Some(c) = wire::command(data) {
        let mut stem = Leases::<5>::new(Some(5));
        let reply = stem.command(0, c.seq, c.output, c.open, c.lease_s);
        assert!(!reply.is_open || (c.open && reply.refused.is_none()));
        stem.tick(u64::from(MAX_LEASE_S) * 1_000);
        assert!((1..=5).all(|o| !stem.is_open(o)));
    }
});
