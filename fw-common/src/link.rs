//! The link to the coordinator (PRO-040, PRO-041, FW-003, FW-021).
//!
//! Four rules that decide whether a reading reaches the hub, and what a
//! node does when it does not. All of them are state and arithmetic, kept
//! away from the radio so they can be tested without one.

use crate::pairing::Window;

/// FW-021: this many consecutive missing ACKs means the coordinator is gone.
pub const LOST_AFTER_MISSES: u8 = 5;

/// FW-021: what the report cycle falls back to once it is.
pub const LOST_CYCLE_MS: u64 = 60 * 60 * 1_000;

/// FW-003: how many unsent readings are held in RTC memory.
pub const BACKLOG_MAX: usize = 12;

/// What this node will accept from the air.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The pairing window is open; keys are exchanged in the clear.
    Pairing,
    /// Paired and talking.
    Paired,
    /// Paired, but the coordinator has gone quiet. Still paired: the key is
    /// still the key, so an unencrypted frame is still a stranger's.
    Lost,
}

impl Mode {
    /// PRO-040: unencrypted frames only while pairing.
    ///
    /// Outside that window an unencrypted frame is somebody else's, and a
    /// node that acted on one would take commands from the air.
    #[must_use]
    pub const fn accepts(self, encrypted: bool) -> bool {
        encrypted || matches!(self, Self::Pairing)
    }
}

impl From<Window> for Mode {
    fn from(w: Window) -> Self {
        match w {
            Window::Open => Self::Pairing,
            Window::Closed => Self::Paired,
        }
    }
}

/// Whether the coordinator is answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Up,
    Lost,
}

/// What the caller should do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// Sent; wait for the ACK (FW-002 allows 50 ms).
    AwaitAck,
    /// Acknowledged.
    Done,
    /// PRO-041: send it once more.
    Retry,
    /// Retried already. Keep the reading and sleep.
    GiveUp,
    /// FW-021: the coordinator is lost; scan the channels again.
    Rescan,
}

/// Tracks one in-flight send and the health of the link.
#[derive(Debug, Default, Clone, Copy)]
pub struct Link {
    awaiting: Option<u16>,
    tried_again: bool,
    misses: u8,
    lost: bool,
}

impl Link {
    /// A frame went out.
    pub fn sent(&mut self, seq: u16, _now_ms: u64) -> Next {
        self.awaiting = Some(seq);
        self.tried_again = false;
        Next::AwaitAck
    }

    /// An ACK arrived. One for a sequence we are not waiting on is a late
    /// duplicate or somebody else's, and must not clear a real miss.
    pub fn acked(&mut self, seq: u16) -> Next {
        if self.awaiting != Some(seq) {
            return Next::Nothing;
        }
        self.awaiting = None;
        self.tried_again = false;
        self.misses = 0;
        Next::Done
    }

    /// No ACK came in time.
    ///
    /// Retries once (PRO-041) and then stops: a battery node that kept
    /// retrying would spend its cell on a coordinator that is not there.
    pub fn ack_timed_out(&mut self, seq: u16) -> Next {
        if self.awaiting != Some(seq) {
            return Next::Nothing;
        }
        if !self.tried_again {
            self.tried_again = true;
            return Next::Retry;
        }
        self.awaiting = None;
        self.tried_again = false;
        self.misses = self.misses.saturating_add(1);
        if self.misses >= LOST_AFTER_MISSES && !self.lost {
            self.lost = true;
            return Next::Rescan;
        }
        Next::GiveUp
    }

    /// The scan found it again.
    pub fn found_coordinator(&mut self) {
        self.lost = false;
        self.misses = 0;
        self.awaiting = None;
        self.tried_again = false;
    }

    #[must_use]
    pub const fn state(&self) -> LinkState {
        if self.lost {
            LinkState::Lost
        } else {
            LinkState::Up
        }
    }

    #[must_use]
    pub const fn consecutive_misses(&self) -> u8 {
        self.misses
    }

    /// How long to sleep between reports.
    ///
    /// FW-021 backs a lost node off to an hour so it does not flatten its
    /// cell shouting into the void.
    #[must_use]
    pub const fn cycle_ms(&self, configured: u64) -> u64 {
        if self.lost {
            LOST_CYCLE_MS
        } else {
            configured
        }
    }

    /// FW-021: "keep measuring". Always true, and stated as a function
    /// because the obvious optimisation — stop reading the sensor when
    /// nobody is listening — would leave an hour-shaped hole in the history
    /// exactly when something had gone wrong.
    #[must_use]
    pub const fn should_keep_measuring(&self) -> bool {
        true
    }
}

/// Unsent readings, held across deep sleep in RTC memory (FW-003).
///
/// Fixed size by construction: RTC memory is a few kilobytes and there is
/// no allocator on a battery node.
#[derive(Debug)]
pub struct Backlog<T> {
    items: [Option<T>; BACKLOG_MAX],
    head: usize,
    len: usize,
}

impl<T> Default for Backlog<T> {
    fn default() -> Self {
        Self {
            items: [const { None }; BACKLOG_MAX],
            head: 0,
            len: 0,
        }
    }
}

impl<T> Backlog<T> {
    /// Keeps a reading that could not be sent.
    ///
    /// When full the **oldest** goes: a moisture reading from two hours ago
    /// is worth less than the one from ten minutes ago, and the newest is
    /// what a decision would be made on.
    pub fn push(&mut self, item: T) {
        let slot = (self.head + self.len) % BACKLOG_MAX;
        if self.len == BACKLOG_MAX {
            self.head = (self.head + 1) % BACKLOG_MAX;
        } else {
            self.len += 1;
        }
        if let Some(cell) = self.items.get_mut(slot) {
            *cell = Some(item);
        }
    }

    /// Takes the oldest, for the next batch.
    pub fn drain_oldest(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let item = self.items.get_mut(self.head).and_then(Option::take);
        self.head = (self.head + 1) % BACKLOG_MAX;
        self.len -= 1;
        item
    }

    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}
