//! Shared firmware pieces (spec 04 §4.1).
//!
//! `no_std` throughout: these run on an ESP32-C6 with no allocator unless one
//! is set up deliberately.
//!
//! Everything here is *logic* rather than hardware, so it compiles and tests
//! on the host: the button's thresholds (FW-009), the LED's precedence
//! (FW-010), the OTA rollback deadline (FW-005), the device id (FW-008) and
//! the battery conversion (FW-004). That is deliberate — these are the parts
//! that can be wrong in ways a board would not show you, and a test that
//! runs in CI is worth more than one that needs somebody holding hardware.
//!
//! The bindings that *do* need the chip — flash through `sequential-storage`,
//! the ADC, the GPIO, writing an OTA partition — sit behind the `device`
//! feature, which every binary turns on and the host tests leave off.

#![no_std]

pub mod battery;
pub mod button;
pub mod climate;
pub mod debounce;
pub mod frame;
pub mod guard;
pub mod identity;
pub mod lease;
pub mod led;
pub mod link;
pub mod ota;
pub mod pairing;
pub mod report;
pub mod root;
pub mod soil;
pub mod stem;
pub mod wire;

use core::fmt;

/// Which device this image is.
///
/// A role per binary rather than one image that decides at runtime. The
/// difference matters for more than tidiness: a Root in a plant pot and a
/// Stem driving mains valves have different safety stories, and making the
/// role a configuration value would turn "what is this device allowed to do?"
/// into a question about what is in its flash rather than which image was
/// put there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Role {
    /// Soil moisture and temperature, battery powered (FW-030).
    Root,
    /// Air temperature, humidity and light, battery powered.
    Leaf,
    /// Leak detection. Its heartbeats are load-bearing: if every Guard on a
    /// site goes quiet, Heartwood refuses to open a valve (SAF-026).
    Guard,
    /// Valves and pump, mains powered. Holds the valve leases that make a hub
    /// crash survivable (FW-050), and runs Sprout Solo on its own.
    Stem,
    /// The hub's own radio: ESP-NOW on one side, USB-serial on the other
    /// (FW-071, HW-041).
    Radio,
}

impl Role {
    /// The name used in device ids and MQTT topics, e.g. `root-3f9a`.
    ///
    /// Lower case and stable: it appears in `dev/<id>/telemetry` (spec 06),
    /// in the broker's per-device ACL (PRO-031) and in the certificate common
    /// name a device enrols with (P3-T04). Renaming one orphans every device
    /// already deployed.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Leaf => "leaf",
            Self::Guard => "guard",
            Self::Stem => "stem",
            Self::Radio => "radio",
        }
    }

    /// Whether this device runs from a battery and must sleep between
    /// readings (FW-001, NFR-007).
    ///
    /// Not cosmetic: it decides whether the main loop may block, whether the
    /// radio may stay associated, and whether a missed wake-up is a fault or
    /// a flat cell.
    #[must_use]
    pub const fn battery_powered(self) -> bool {
        match self {
            Self::Root | Self::Leaf | Self::Guard => true,
            Self::Stem | Self::Radio => false,
        }
    }

    /// Every role, so a test can enumerate them rather than list them.
    pub const ALL: &'static [Self] =
        &[Self::Root, Self::Leaf, Self::Guard, Self::Stem, Self::Radio];
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.prefix())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The prefix reaches MQTT topics, the broker's ACL and a device
    /// certificate's common name. Changing one orphans deployed hardware, so
    /// they are pinned here rather than left to whatever the enum is called.
    #[test]
    fn the_prefixes_are_the_ones_the_wire_uses() {
        assert_eq!(Role::Root.prefix(), "root");
        assert_eq!(Role::Leaf.prefix(), "leaf");
        assert_eq!(Role::Guard.prefix(), "guard");
        assert_eq!(Role::Stem.prefix(), "stem");
        assert_eq!(Role::Radio.prefix(), "radio");
    }

    /// Two roles sharing a prefix would make `dev/<id>/...` ambiguous and the
    /// per-device ACL unenforceable (PRO-031).
    #[test]
    fn no_two_roles_share_a_prefix() {
        for (i, a) in Role::ALL.iter().enumerate() {
            for b in Role::ALL.iter().skip(i + 1) {
                assert_ne!(a.prefix(), b.prefix(), "{a:?} and {b:?}");
            }
        }
    }

    /// A topic-safe prefix: the site id is validated for this already
    /// (`Topics::new`), and a device id has to survive the same journey.
    #[test]
    fn every_prefix_is_safe_in_a_topic() {
        for role in Role::ALL {
            let p = role.prefix();
            assert!(!p.is_empty());
            assert!(
                p.chars().all(|c| c.is_ascii_lowercase()),
                "{p:?} is not plain lower-case ASCII"
            );
        }
    }

    /// Mains or battery decides whether the main loop may block and whether a
    /// missed wake-up is a fault or a flat cell, so it is stated per role
    /// rather than inferred.
    #[test]
    fn the_mains_powered_roles_are_the_ones_that_actuate() {
        assert!(!Role::Stem.battery_powered(), "a Stem drives valves");
        assert!(!Role::Radio.battery_powered(), "the radio sits on the hub");
        for role in [Role::Root, Role::Leaf, Role::Guard] {
            assert!(role.battery_powered(), "{role:?} runs from a cell");
        }
    }

    #[test]
    fn the_list_is_complete() {
        // Exhaustive, so a new role stops this compiling until it is added.
        for role in Role::ALL {
            let named = match role {
                Role::Root | Role::Leaf | Role::Guard | Role::Stem | Role::Radio => true,
            };
            assert!(named);
        }
        assert_eq!(Role::ALL.len(), 5);
    }
}
