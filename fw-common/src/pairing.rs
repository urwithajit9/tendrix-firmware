//! The pairing window (FW-020, PRO-040).
//!
//! > the coordinator opens a 120 s pairing window (from the app); the node
//! > in pairing mode scans channels 1–13 for the coordinator's beacon and
//! > exchanges keys
//!
//! This is the one moment a device will talk to a stranger: keys are
//! exchanged in the clear, so unencrypted frames are accepted (PRO-040).
//! Everything here is about keeping that moment short and shutting it
//! properly — a window that failed to close would leave a device
//! permanently willing to be adopted by anyone in radio range.

use core::ops::RangeInclusive;

/// FW-020: how long the window stays open.
pub const WINDOW_MS: u64 = 120_000;

/// FW-020: the channels a scanning node walks.
///
/// All of them, rather than the one it last used: the coordinator follows
/// the access point's channel, and a person can change that on their router
/// without knowing it matters (DEC-013, FW-059).
pub const CHANNELS: RangeInclusive<u8> = 1..=13;

/// Whether the window is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Open,
    Closed,
}

/// The pairing window and the channel scan.
#[derive(Debug, Default, Clone, Copy)]
pub struct Pairing {
    opened_at: Option<u64>,
    scan: u8,
}

impl Pairing {
    /// Somebody asked for pairing — the app, or a five-second button hold
    /// (FW-009). Re-opening restarts the two minutes, because the reason to
    /// press twice is that the first attempt did not work.
    pub fn open(&mut self, now_ms: u64) {
        self.opened_at = Some(now_ms);
        self.scan = 0;
    }

    /// A key was exchanged. Shut immediately: there is no reason to stay
    /// open afterwards, and staying open is the whole risk.
    pub fn paired(&mut self, _now_ms: u64) {
        self.opened_at = None;
    }

    /// Whether the window is open now.
    #[must_use]
    pub fn window(&self, now_ms: u64) -> Window {
        match self.opened_at {
            Some(at) if now_ms.saturating_sub(at) < WINDOW_MS => Window::Open,
            _ => Window::Closed,
        }
    }

    #[must_use]
    pub fn is_open(&self, now_ms: u64) -> bool {
        self.window(now_ms) == Window::Open
    }

    /// The next channel to listen on, cycling through 1–13.
    pub fn next_channel(&mut self) -> u8 {
        let span = *CHANNELS.end() - *CHANNELS.start() + 1;
        let channel = *CHANNELS.start() + (self.scan % span);
        self.scan = self.scan.wrapping_add(1);
        channel
    }
}
