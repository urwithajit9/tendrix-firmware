//! Device identity (FW-008).
//!
//! > unique device ID and a per-device key generated at first boot; public
//! > key registered at provisioning
//!
//! The id is not cosmetic. It appears in `dev/<id>/telemetry` (spec 06), in
//! the broker's per-device ACL where `%u` is matched against it (PRO-031),
//! and in the common name of the certificate the device enrols with
//! (P3-T04). So it has to be **stable for the life of the device** and
//! topic-safe, which is why it is derived from the chip's own MAC rather
//! than generated: a device that came back with a new id after a reflash
//! would be a new device to the hub, with no history and no permissions.

#![allow(clippy::expect_used, clippy::panic)]

use fw_common::identity::device_id;
use fw_common::Role;

/// An ESP32-C6 base MAC.
const MAC: [u8; 6] = [0x60, 0x55, 0xf9, 0x12, 0x3f, 0x9a];

#[test]
fn the_id_is_the_role_and_the_end_of_the_mac() {
    // `root-3f9a` is the form the spec uses throughout.
    assert_eq!(device_id(Role::Root, MAC).as_str(), "root-3f9a");
    assert_eq!(device_id(Role::Stem, MAC).as_str(), "stem-3f9a");
}

/// The same chip must be the same device after every reboot, reflash and
/// factory reset — otherwise its history, its ACL entry and its certificate
/// all stop matching.
#[test]
fn the_same_chip_always_gets_the_same_id() {
    let once = device_id(Role::Root, MAC);
    let again = device_id(Role::Root, MAC);
    assert_eq!(once.as_str(), again.as_str());
}

#[test]
fn different_chips_get_different_ids() {
    let a = device_id(Role::Root, [0x60, 0x55, 0xf9, 0x12, 0x3f, 0x9a]);
    let b = device_id(Role::Root, [0x60, 0x55, 0xf9, 0x12, 0x3f, 0x9b]);
    assert_ne!(a.as_str(), b.as_str());
}

/// Two roles on one chip are two devices — the Grove radio and a Stem could
/// in principle be the same board.
#[test]
fn the_role_is_part_of_the_id() {
    assert_ne!(
        device_id(Role::Root, MAC).as_str(),
        device_id(Role::Leaf, MAC).as_str()
    );
}

/// It travels through MQTT topics, an ACL file and a certificate subject.
/// Anything outside lower-case hex and one dash would need escaping in at
/// least one of them.
#[test]
fn the_id_is_safe_everywhere_it_is_used() {
    for role in Role::ALL {
        for tail in [0x00u8, 0x0f, 0xa5, 0xff] {
            let id = device_id(*role, [0, 0, 0, 0, tail, tail]);
            let s = id.as_str();
            assert!(
                s.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{s:?} is not safe in a topic, an ACL or a certificate name"
            );
            assert_eq!(s.matches('-').count(), 1, "{s:?}");
            assert!(s.starts_with(role.prefix()), "{s:?}");
        }
    }
}

/// The low bytes are the ones that differ between chips from the same batch;
/// the high bytes are the manufacturer's prefix and are shared. Taking the
/// wrong end would give every device on a site the same id.
#[test]
fn the_id_uses_the_bytes_that_actually_differ() {
    let shared_prefix_a = [0x60, 0x55, 0xf9, 0x00, 0x00, 0x01];
    let shared_prefix_b = [0x60, 0x55, 0xf9, 0x00, 0x00, 0x02];
    assert_ne!(
        device_id(Role::Root, shared_prefix_a).as_str(),
        device_id(Role::Root, shared_prefix_b).as_str(),
        "two chips from one batch share an id"
    );
}

/// Leading zeroes have to survive, or `00:0f` and `0f` collide.
#[test]
fn the_hex_is_zero_padded() {
    assert_eq!(
        device_id(Role::Root, [0, 0, 0, 0, 0x00, 0x0f]).as_str(),
        "root-000f"
    );
    assert_eq!(
        device_id(Role::Root, [0, 0, 0, 0, 0x0f, 0x00]).as_str(),
        "root-0f00"
    );
}
