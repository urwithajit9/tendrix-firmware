//! The button (FW-009).
//!
//! One button, three meanings, told apart by how long it is held: short is
//! "send now and identify", five seconds is pairing, fifteen is a factory
//! reset.
//!
//! The long threshold is long on purpose. A factory reset discards the
//! per-device key (FW-008) and the pairing, and a device that lost those
//! stops being the device the hub knows — so it has to be hard to do by
//! accident in a pocket or against a shelf.
//!
//! Pure: it is given timestamps rather than reading a clock, so every
//! boundary is testable without a board.

/// Shorter than this is contact bounce, not a press. Without it a device
/// would wake its radio every time something knocked the enclosure.
pub const DEBOUNCE_MS: u64 = 50;

/// FW-009: hold this long for pairing.
pub const PAIRING_MS: u64 = 5_000;

/// FW-009: hold this long to discard the device's identity.
pub const FACTORY_RESET_MS: u64 = 15_000;

/// What a release meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Take a reading and send it now, and blink so a person can tell which
    /// device in a bed they are holding.
    SendNow,
    /// Open the pairing window (PRO-040).
    Pairing,
    /// Discard the key and the pairing, and start again as a new device.
    FactoryReset,
}

impl Press {
    /// What a hold of this long would mean on release.
    #[must_use]
    const fn for_held(ms: u64) -> Option<Self> {
        if ms < DEBOUNCE_MS {
            None
        } else if ms < PAIRING_MS {
            Some(Self::SendNow)
        } else if ms < FACTORY_RESET_MS {
            Some(Self::Pairing)
        } else {
            Some(Self::FactoryReset)
        }
    }
}

/// Tracks one button across press and release.
#[derive(Debug, Default, Clone, Copy)]
pub struct Button {
    down_at: Option<u64>,
}

impl Button {
    /// The button went down.
    ///
    /// A second edge while already held is ignored rather than restarting
    /// the clock: a glitch part-way through a fifteen-second hold should not
    /// mean the person has to start again.
    pub fn down(&mut self, now_ms: u64) {
        if self.down_at.is_none() {
            self.down_at = Some(now_ms);
        }
    }

    /// The button came up. Returns what the press meant, if it was one.
    pub fn up(&mut self, now_ms: u64) -> Option<Press> {
        let down_at = self.down_at.take()?;
        // `checked_sub` rather than a subtraction: an RTC correction during
        // a press would otherwise wrap and read as a very long hold, and the
        // action at the far end of "very long" is a factory reset.
        Press::for_held(now_ms.checked_sub(down_at)?)
    }

    /// What a release right now would mean, while the button is still held.
    ///
    /// The LED shows this, so somebody holding the button sees pairing
    /// arrive at five seconds and can let go before fifteen. Without it the
    /// only feedback is the reset they did not want.
    #[must_use]
    pub fn would_be(&self, now_ms: u64) -> Option<Press> {
        Press::for_held(now_ms.checked_sub(self.down_at?)?)
    }

    /// Whether the button is down.
    #[must_use]
    pub const fn is_held(&self) -> bool {
        self.down_at.is_some()
    }
}
