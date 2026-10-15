//! Tendrix Stem (FW-050): valves and pump, mains powered; holds the valve leases (FW-050).
//!
//! ESP32-C6, `no_std`, `esp-hal` + `embassy` (spec 04 §4.1).
//!
//! This is also the Sprout Solo device (DEC-012): with no hub, the Stem runs
//! `tendrix-cambium` and `tendrix-heartwood` itself, which is why those crates
//! are `no_std + alloc` and why they are consumed by tag rather than copied.
//! The same decision logic that waters a Garden waters two pots on a balcony.
//!
//! P2-T01 is the workspace and the CI build; this is the smallest image that
//! proves the toolchain, the target and the shared crates fit together. The
//! device's actual behaviour arrives with its own task.

#![no_std]
#![no_main]

// Panics reboot and leave a backtrace over defmt. For a device in a garden
// that is the right default: a wedged image is worse than a restarted one,
// and every device's outputs are off after a reset (SAF-006).
use esp_backtrace as _;
use esp_println as _;

use fw_common::Role;

/// What this image is. Compiled in rather than configured, so what a device
/// may do is decided by which binary was flashed.
const ROLE: Role = Role::Stem;

#[esp_hal::main]
fn main() -> ! {
    let _peripherals = esp_hal::init(esp_hal::Config::default());
    defmt::info!("tendrix {} starting", ROLE.prefix());

    loop {
        // The device loop lands with this device's own task.
        core::hint::spin_loop();
    }
}
