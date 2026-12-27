//! The Guard's leak reporting (FW-040…042, HW-021…023).
//!
//! What a Guard sends, when, and when it beeps. Its frames are load-bearing:
//! Heartwood counts them as the Guard's heartbeat and refuses to open a valve
//! when every Guard on a site has gone quiet (SAF-026).
//!
//! - Wet counts on the first sample (HW-021) and is sent at once, then every
//!   [`RETRY_MS`] until ACKed and every [`WET_REPEAT_MS`] after (FW-040).
//! - Dry counts only after [`LEAK_CLEAR_MS`] continuously dry (FW-042).
//! - A dry Guard repeats itself every [`HEARTBEAT_MS`] (HW-023).
//! - It beeps while wet whether or not anyone hears the radio (HW-022),
//!   unless silenced for [`SILENCE_MS`] (FW-041).
//!
//! **Unlike the Stem's pads, a Guard boots dry.** A Stem that resets on a
//! wet floor must not start the pump, so its `SafetyInput` starts unsafe.
//! A Guard decides nothing: it reports. Booting "wet" would report a leak on
//! every battery change and lock the site out until a person cleared it.
//! A pad that is wet at boot is still reported on the first sample.
//!
//! Pure: timestamps in, no clock, no radio, no GPIO.

pub use crate::debounce::LEAK_CLEAR_MS;

/// FW-040: an unACKed change is repeated this often.
pub const RETRY_MS: u64 = 10_000;

/// FW-040: an ACKed leak is repeated this often while wet.
pub const WET_REPEAT_MS: u64 = 60_000;

/// HW-023: a dry Guard reports at least this often.
pub const HEARTBEAT_MS: u64 = 60 * 60_000;

/// FW-041: how long the app can silence the beeper for.
pub const SILENCE_MS: u64 = 60 * 60_000;

/// One Guard's leak state and send schedule.
#[derive(Debug, Clone, Copy, Default)]
pub struct Guard {
    wet: bool,
    dry_since: Option<u64>,
    last_sent: Option<u64>,
    /// Whether the current state has been ACKed. Only a change clears it:
    /// a heartbeat that goes unheard waits for the next one.
    acked: bool,
    silenced_until: Option<u64>,
}

impl Guard {
    /// A Guard that has reported nothing, so its first report is due.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            wet: false,
            dry_since: None,
            last_sent: None,
            acked: false,
            silenced_until: None,
        }
    }

    /// Feed one sample of the pad. Returns whether the Guard counts as wet.
    pub fn sample(&mut self, now_ms: u64, reads_wet: bool) -> bool {
        if reads_wet {
            self.dry_since = None;
            if !self.wet {
                self.wet = true;
                self.changed();
            }
            return true;
        }
        let since = *self.dry_since.get_or_insert(now_ms);
        // checked_sub: a clock stepping back is not time spent dry.
        if self.wet
            && now_ms
                .checked_sub(since)
                .is_some_and(|held| held >= LEAK_CLEAR_MS)
        {
            self.wet = false;
            self.silenced_until = None;
            self.changed();
        }
        self.wet
    }

    /// Whether the Guard counts as wet, as of the last sample: the value of
    /// `LeakReading.wet` to send.
    #[must_use]
    pub const fn wet(&self) -> bool {
        self.wet
    }

    /// Whether a report is due at `now_ms`.
    #[must_use]
    pub fn due(&self, now_ms: u64) -> bool {
        match self.last_sent {
            None => true,
            // A clock stepping back resends: better twice than never.
            Some(at) => now_ms < at || now_ms - at >= self.interval(),
        }
    }

    /// Records that a report left the radio at `now_ms`.
    pub fn sent(&mut self, now_ms: u64) {
        self.last_sent = Some(now_ms);
    }

    /// Records that the coordinator ACKed the current state.
    pub fn acked(&mut self) {
        self.acked = true;
    }

    /// Whether the beeper should sound at `now_ms`.
    #[must_use]
    pub fn beeping(&self, now_ms: u64) -> bool {
        self.wet && self.silenced_until.map_or(true, |until| now_ms >= until)
    }

    /// FW-041: the app silenced the beeper. Only a current leak can be
    /// silenced; the next one beeps again.
    pub fn silence(&mut self, now_ms: u64) {
        if self.wet {
            self.silenced_until = Some(now_ms.saturating_add(SILENCE_MS));
        }
    }

    /// When the Guard next has something to do, for deep sleep: the next
    /// report, or a drying pad counting as dry. A wet interrupt wakes it
    /// sooner (HW-021).
    #[must_use]
    pub fn next_wake(&self, now_ms: u64) -> u64 {
        let report = match self.last_sent {
            Some(at) if !self.due(now_ms) => at.saturating_add(self.interval()),
            _ => now_ms,
        };
        match self.dry_since {
            Some(since) if self.wet => report.min(since.saturating_add(LEAK_CLEAR_MS)),
            _ => report,
        }
    }

    const fn interval(&self) -> u64 {
        if !self.acked {
            RETRY_MS
        } else if self.wet {
            WET_REPEAT_MS
        } else {
            HEARTBEAT_MS
        }
    }

    fn changed(&mut self) {
        self.acked = false;
        self.last_sent = None;
    }
}
