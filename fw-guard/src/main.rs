//! Tendrix Guard (FW-060): leak detection; its heartbeats gate watering (SAF-026).
//!
//! ESP32-C6, `no_std`, `esp-hal` + `embassy` (spec 04 §4.1).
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
const ROLE: Role = Role::Guard;

#[esp_hal::main]
fn main() -> ! {
    let _peripherals = esp_hal::init(esp_hal::Config::default());
    defmt::info!("tendrix {} starting", ROLE.prefix());

    loop {
        // The device loop lands with this device's own task.
        core::hint::spin_loop();
    }
}
