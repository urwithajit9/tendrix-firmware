//! The ESP-NOW frame (FW-022, PRO-040, PRO-041).
//!
//! A tiny header in front of an opaque payload. Everything here is about
//! what happens to a frame that is *wrong* — truncated, from a future
//! version, too big, or unencrypted when it should not be — because a radio
//! accepts whatever is in the air, and these devices open valves.
//!
//! The payload is bytes. What goes in it is Genome, and which encoder
//! produces it is decided when a device first needs to emit one (P2-T06):
//! `prost` needs an allocator, which a deep-sleeping Root on a 20 µA budget
//! would rather not have, and `micropb` needs the `.proto` files at build
//! time from a repository this one consumes by tag.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::frame::{Frame, FrameError, Kind, HEADER_LEN, MAX_FRAME, MAX_PAYLOAD, VERSION};

fn round_trip(frame: &Frame<'_>) -> Frame<'static> {
    let mut buf = [0_u8; MAX_FRAME];
    let n = frame.encode(&mut buf).expect("encode");
    // Leaked so the decoded frame can outlive the buffer in a test.
    let owned: &'static [u8] = Box::leak(buf.get(..n).expect("slice").to_vec().into_boxed_slice());
    Frame::decode(owned).expect("decode")
}

#[test]
fn a_frame_survives_a_round_trip() {
    let payload = [1, 2, 3, 4, 5];
    let frame = Frame {
        kind: Kind::Telemetry,
        seq: 0xbeef,
        payload: &payload,
    };
    let back = round_trip(&frame);
    assert_eq!(back.kind, Kind::Telemetry);
    assert_eq!(back.seq, 0xbeef);
    assert_eq!(back.payload, &payload);
}

#[test]
fn every_kind_survives_a_round_trip() {
    for kind in Kind::ALL {
        let frame = Frame {
            kind: *kind,
            seq: 7,
            payload: &[0xaa],
        };
        assert_eq!(round_trip(&frame).kind, *kind, "{kind:?}");
    }
}

/// ESP-NOW carries at most 250 bytes. A frame that does not fit cannot be
/// sent, and finding that out at transmit time — in a deep-sleep budget
/// measured in milliseconds — is too late.
#[test]
fn a_payload_that_would_not_fit_on_the_air_is_refused() {
    assert_eq!(MAX_FRAME, 250, "ESP-NOW's limit");
    assert_eq!(MAX_PAYLOAD, MAX_FRAME - HEADER_LEN);

    let too_big = [0_u8; MAX_PAYLOAD + 1];
    let frame = Frame {
        kind: Kind::Telemetry,
        seq: 1,
        payload: &too_big,
    };
    let mut buf = [0_u8; MAX_FRAME];
    assert_eq!(frame.encode(&mut buf), Err(FrameError::TooLong));
}

#[test]
fn the_largest_payload_that_fits_is_accepted() {
    let exactly = [0x5a_u8; MAX_PAYLOAD];
    let frame = Frame {
        kind: Kind::Telemetry,
        seq: 1,
        payload: &exactly,
    };
    let mut buf = [0_u8; MAX_FRAME];
    assert_eq!(frame.encode(&mut buf), Ok(MAX_FRAME));
}

/// Anything shorter than a header is not a frame. Decoding it as one would
/// read the sequence number out of whatever follows in the buffer.
#[test]
fn a_truncated_frame_is_refused() {
    let whole = {
        let mut buf = [0_u8; MAX_FRAME];
        let n = Frame {
            kind: Kind::Telemetry,
            seq: 1,
            payload: &[9, 9, 9],
        }
        .encode(&mut buf)
        .expect("encode");
        buf.get(..n).expect("slice").to_vec()
    };

    for cut in 0..HEADER_LEN {
        assert_eq!(
            Frame::decode(whole.get(..cut).expect("prefix")),
            Err(FrameError::TooShort),
            "{cut} bytes decoded as a frame"
        );
    }
    // A header with a shortened payload is still a valid frame — the length
    // is implied by what arrived, and ESP-NOW does not fragment.
    assert!(Frame::decode(whole.get(..HEADER_LEN).expect("header")).is_ok());
}

/// A frame from a version this device does not know must be dropped, not
/// guessed at. The field exists so that a future format change is a refusal
/// rather than a misreading.
#[test]
fn a_frame_from_another_protocol_version_is_refused() {
    let mut buf = [0_u8; MAX_FRAME];
    let n = Frame {
        kind: Kind::Telemetry,
        seq: 1,
        payload: &[1],
    }
    .encode(&mut buf)
    .expect("encode");

    let mut wrong = buf.get(..n).expect("slice").to_vec();
    if let Some(v) = wrong.get_mut(0) {
        *v = VERSION.wrapping_add(1);
    }
    assert_eq!(
        Frame::decode(&wrong),
        Err(FrameError::Version(VERSION.wrapping_add(1)))
    );
}

/// An unknown kind is refused rather than treated as the nearest known one.
/// A device must not act on a frame it does not understand.
#[test]
fn an_unknown_kind_is_refused() {
    let mut buf = [0_u8; MAX_FRAME];
    let n = Frame {
        kind: Kind::Telemetry,
        seq: 1,
        payload: &[1],
    }
    .encode(&mut buf)
    .expect("encode");

    let mut wrong = buf.get(..n).expect("slice").to_vec();
    if let Some(k) = wrong.get_mut(1) {
        *k = 0xfe;
    }
    assert_eq!(Frame::decode(&wrong), Err(FrameError::UnknownKind(0xfe)));
}

/// The sequence number is what an ACK refers to (PRO-041), so it has to
/// survive the wire exactly — including the high byte, which a
/// little/big-endian slip would silently swap.
#[test]
fn the_sequence_number_crosses_the_wire_intact() {
    for seq in [0, 1, 0x00ff, 0xff00, 0x1234, u16::MAX] {
        let frame = Frame {
            kind: Kind::Ack,
            seq,
            payload: &[],
        };
        assert_eq!(round_trip(&frame).seq, seq, "seq {seq:#06x}");
    }
}

#[test]
fn an_empty_payload_is_fine() {
    let frame = Frame {
        kind: Kind::Ack,
        seq: 42,
        payload: &[],
    };
    let back = round_trip(&frame);
    assert!(back.payload.is_empty());
    assert_eq!(back.seq, 42);
}

/// A buffer too small to hold the frame is a caller error, reported rather
/// than truncated — a half-written frame on the air is worse than none.
#[test]
fn encoding_into_too_small_a_buffer_fails_rather_than_truncating() {
    let frame = Frame {
        kind: Kind::Telemetry,
        seq: 1,
        payload: &[1, 2, 3],
    };
    let mut small = [0_u8; HEADER_LEN];
    assert_eq!(frame.encode(&mut small), Err(FrameError::BufferTooSmall));
}
