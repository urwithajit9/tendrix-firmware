//! A/B OTA and the rollback deadline (FW-005, FW-006).
//!
//! > Signed A/B OTA; roll back if the new image doesn't confirm health
//! > within 60 s of boot.
//!
//! The deadline is the safety property, and the rule is deliberately
//! inverted from the obvious one: an image is assumed **bad** until it says
//! otherwise, and silence is a rollback. A device in a garden has nobody to
//! reflash it, so if an update boots and then cannot reach its coordinator,
//! the only way back is for the device to notice and return to the image
//! that worked.
//!
//! What "healthy" means belongs to each device — a Root has sent a reading
//! and had it acknowledged, a Stem has heard from the hub. What is the same
//! everywhere, and lives here, is the deadline, who may confirm, and what
//! happens when nobody does.

/// FW-005: an image must confirm its own health within this long of boot.
pub const CONFIRM_WITHIN_MS: u64 = 60_000;

/// FW-006: below this, an update is refused. Flash written by a cell that
/// dies mid-write is how a device becomes a brick in a plant pot.
pub const UPDATE_FLOOR_MV: u32 = 2_900;

/// Whether this device may accept an update at the moment.
#[must_use]
pub const fn may_accept_update(battery_mv: u32) -> bool {
    battery_mv > UPDATE_FLOOR_MV
}

/// Which half of the flash is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    A,
    B,
}

impl Slot {
    /// The one to fall back to.
    #[must_use]
    pub const fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }
}

/// How this boot started, which the bootloader records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boot {
    /// A known-good image. No deadline.
    Confirmed,
    /// Freshly written and running for the first time. On trial.
    Trial,
}

/// What the caller should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    /// Mark this slot good; it will boot as `Confirmed` from now on.
    Keep(Slot),
    /// Mark this slot bad and reboot into the other one.
    RollBack(Slot),
}

/// The trial state of the running image.
#[derive(Debug, Clone, Copy)]
pub struct Ota {
    running: Slot,
    /// `Some(deadline)` while on trial; `None` once judged either way.
    deadline_ms: Option<u64>,
}

impl Ota {
    /// Called once, at boot.
    #[must_use]
    pub const fn booted(boot: Boot, running: Slot, now_ms: u64) -> Self {
        Self {
            running,
            deadline_ms: match boot {
                Boot::Confirmed => None,
                Boot::Trial => Some(now_ms + CONFIRM_WITHIN_MS),
            },
        }
    }

    #[must_use]
    pub const fn running(&self) -> Slot {
        self.running
    }

    /// Whether this image still has to prove itself.
    #[must_use]
    pub const fn on_trial(&self) -> bool {
        self.deadline_ms.is_some()
    }

    /// The device reports that it is working.
    ///
    /// Only meaningful while on trial and before the deadline. Confirming
    /// afterwards is too late on purpose: an image that took two minutes to
    /// come up is not one to keep, and by then the rollback has been
    /// reported and the caller is rebooting.
    pub fn confirm(&mut self, now_ms: u64) -> Outcome {
        match self.deadline_ms {
            Some(deadline) if now_ms <= deadline => {
                self.deadline_ms = None;
                Outcome::Keep(self.running)
            }
            _ => Outcome::Nothing,
        }
    }

    /// Called regularly. Rolls back when the deadline passes unconfirmed.
    ///
    /// Reported once: the caller reboots on it, and repeating would mean a
    /// device trying to roll back to the image it is already running.
    pub fn poll(&mut self, now_ms: u64) -> Outcome {
        match self.deadline_ms {
            Some(deadline) if now_ms >= deadline => {
                self.deadline_ms = None;
                Outcome::RollBack(self.running.other())
            }
            _ => Outcome::Nothing,
        }
    }
}
