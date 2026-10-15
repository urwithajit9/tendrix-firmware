//! Device identity (FW-008).
//!
//! > unique device ID and a per-device key generated at first boot; public
//! > key registered at provisioning
//!
//! The id reaches further than it looks: `dev/<id>/telemetry` (spec 06), the
//! broker's per-device ACL where `%u` is matched against it (PRO-031), and
//! the common name of the certificate the device enrols with (P3-T04).
//!
//! So it is **derived from the chip's own MAC, not generated**. A random id
//! stored in flash would change on a factory reset, and the device would
//! come back as a stranger: no history, no ACL entry, no certificate. Derived
//! means the same chip is the same device for its whole life.
//!
//! The key is the opposite — generated once, at first boot, and never
//! derived from anything guessable. That part needs an RNG and flash, so it
//! arrives with the storage binding; what is here is the half that is pure.

use core::fmt;

use crate::Role;

/// Hex characters of MAC taken into the id. Four gives 65,536 values from
/// the two bytes that actually differ between chips, which is ample within
/// one site and short enough to read off a label.
const TAIL_HEX: usize = 4;

/// A device id, e.g. `root-3f9a`.
///
/// Fixed-size and stack-allocated: this is `no_std` with no allocator on
/// most devices, and the id is needed in the radio path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceId {
    bytes: [u8; Self::MAX],
    len: usize,
}

impl DeviceId {
    /// The longest prefix plus a dash plus the hex tail.
    pub const MAX: usize = 16;

    #[must_use]
    pub fn as_str(&self) -> &str {
        // Only ASCII is ever written, so this cannot fail; the fallback
        // keeps the workspace's "no panics" rule rather than unwrapping.
        core::str::from_utf8(self.bytes.get(..self.len).unwrap_or_default()).unwrap_or("invalid")
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// This chip's id for this role.
///
/// The *low* bytes of the MAC: the high three are the manufacturer prefix
/// and are identical across a batch, so taking those would give every
/// device on a site the same id.
#[must_use]
pub fn device_id(role: Role, mac: [u8; 6]) -> DeviceId {
    const HEX: &[u8; 16] = b"0123456789abcdef";

    let mut bytes = [0_u8; DeviceId::MAX];
    let mut len = 0;

    let push = |b: u8, bytes: &mut [u8; DeviceId::MAX], len: &mut usize| {
        if let Some(slot) = bytes.get_mut(*len) {
            *slot = b;
            *len += 1;
        }
    };

    for b in role.prefix().as_bytes() {
        push(*b, &mut bytes, &mut len);
    }
    push(b'-', &mut bytes, &mut len);

    // Two bytes, most significant first, zero padded — so 0x000f and 0x0f00
    // stay distinct.
    for byte in mac.iter().skip(6 - TAIL_HEX / 2) {
        let hi = HEX.get(usize::from(byte >> 4)).copied().unwrap_or(b'0');
        let lo = HEX.get(usize::from(byte & 0x0f)).copied().unwrap_or(b'0');
        push(hi, &mut bytes, &mut len);
        push(lo, &mut bytes, &mut len);
    }

    DeviceId { bytes, len }
}
