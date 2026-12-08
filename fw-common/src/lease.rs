//! The Stem's lease table (FW-050…055, FW-058, PRO-020…022, SAF-006/007).
//!
//! Heartwood decides; the Stem only holds what it was told, for as long as it
//! was told, and lets go of it on its own. Every path that is not a fresh,
//! valid, in-lease open ends with the output **off** — that is what makes a
//! crashed hub, a dropped network or a confused clock safe without anyone
//! present.
//!
//! Pure: time is a parameter (milliseconds since boot) and nothing here
//! touches a pin. The device loop calls [`Leases::tick`] often, drives each
//! pin from [`Leases::drive`], and kicks the external watchdog only while
//! [`Leases::consistent`] holds (FW-053).
//!
//! Outputs are numbered from 1, as on the wire (`ValveCommand.output`).

/// FW-050: the longest lease a Stem accepts. Longer is refused, not clamped:
/// a sender asking for more is wrong about something.
pub const MAX_LEASE_S: u32 = 120;
/// FW-051: no output stays on longer than this continuously, whatever the
/// commands say.
pub const MAX_CONTINUOUS_MS: u64 = 20 * 60 * 1_000;
/// FW-058: how long a local Hold refuses opens.
pub const HOLD_MS: u64 = 60 * 60 * 1_000;

/// Why an open was not carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    NoSuchOutput,
    /// PRO-021: not newer than the last command accepted.
    StaleSeq,
    ZeroLease,
    LeaseTooLong,
    /// FW-055: open coil or short, until cleared.
    Faulted,
    /// FW-058: the local button.
    Hold,
    /// A leak sensor on this Stem is wet.
    Leak,
    /// The tank's low-level switch is tripped; the pump would run dry.
    TankLow,
    /// FW-051: this output reached the continuous cap and has not been
    /// closed since.
    Capped,
}

/// PRO-022: the answer to every command, carrying the output's *actual*
/// state after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reply {
    pub seq: u64,
    pub output: u32,
    pub is_open: bool,
    pub refused: Option<Refused>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Slot {
    open: bool,
    /// When the lease runs out.
    until_ms: u64,
    /// When this continuous run began (FW-051).
    since_ms: u64,
    faulted: bool,
    capped: bool,
}

/// `N` outputs, one of which may be the pump.
#[derive(Debug, Clone)]
pub struct Leases<const N: usize> {
    slots: [Slot; N],
    pump: Option<u32>,
    last_seq: u64,
    last_ms: u64,
    hold_until_ms: u64,
    leak: bool,
    tank_low: bool,
}

impl<const N: usize> Leases<N> {
    /// All outputs off (FW-052). `pump` is the output that FW-054 interlocks.
    #[must_use]
    pub const fn new(pump: Option<u32>) -> Self {
        Self {
            slots: [Slot {
                open: false,
                until_ms: 0,
                since_ms: 0,
                faulted: false,
                capped: false,
            }; N],
            pump,
            last_seq: 0,
            last_ms: 0,
            hold_until_ms: 0,
            leak: false,
            tank_low: false,
        }
    }

    fn slot(&self, output: u32) -> Option<&Slot> {
        self.slots
            .get(usize::try_from(output).ok()?.checked_sub(1)?)
    }

    fn slot_mut(&mut self, output: u32) -> Option<&mut Slot> {
        self.slots
            .get_mut(usize::try_from(output).ok()?.checked_sub(1)?)
    }

    fn close_all(&mut self) {
        for s in &mut self.slots {
            s.open = false;
        }
    }

    /// Carries out one `ValveCommand`.
    pub fn command(
        &mut self,
        now_ms: u64,
        seq: u64,
        output: u32,
        open: bool,
        lease_s: u32,
    ) -> Reply {
        self.tick(now_ms);
        let refused = self.apply(now_ms, seq, output, open, lease_s).err();
        Reply {
            seq,
            output,
            is_open: self.is_open(output),
            refused,
        }
    }

    fn apply(
        &mut self,
        now_ms: u64,
        seq: u64,
        output: u32,
        open: bool,
        lease_s: u32,
    ) -> Result<(), Refused> {
        if self.slot(output).is_none() {
            return Err(Refused::NoSuchOutput);
        }
        // A close only stops water, so its seq is not checked (DEC-029): the
        // hub retries an unacked close with the same seq. last_seq never moves
        // back, or a stale close would let replayed opens through.
        if !open {
            self.last_seq = self.last_seq.max(seq);
            if let Some(s) = self.slot_mut(output) {
                s.open = false;
                s.capped = false;
            }
            return Ok(());
        }
        if seq <= self.last_seq {
            return Err(Refused::StaleSeq);
        }
        if lease_s == 0 {
            return Err(Refused::ZeroLease);
        }
        if lease_s > MAX_LEASE_S {
            return Err(Refused::LeaseTooLong);
        }
        if self.leak {
            return Err(Refused::Leak);
        }
        if self.tank_low {
            return Err(Refused::TankLow);
        }
        if now_ms < self.hold_until_ms {
            return Err(Refused::Hold);
        }
        let slot = self.slot_mut(output).ok_or(Refused::NoSuchOutput)?;
        if slot.faulted {
            return Err(Refused::Faulted);
        }
        if slot.capped {
            return Err(Refused::Capped);
        }
        if !slot.open {
            slot.since_ms = now_ms;
        }
        slot.open = true;
        slot.until_ms = now_ms.saturating_add(u64::from(lease_s) * 1_000);
        self.last_seq = seq;
        Ok(())
    }

    /// Expires leases and enforces the continuous cap. A clock that went
    /// backwards closes everything: no deadline can be trusted any more.
    pub fn tick(&mut self, now_ms: u64) {
        if now_ms < self.last_ms {
            self.close_all();
        }
        self.last_ms = now_ms;
        for s in &mut self.slots {
            if !s.open {
                continue;
            }
            if now_ms >= s.until_ms {
                s.open = false;
            } else if now_ms.saturating_sub(s.since_ms) >= MAX_CONTINUOUS_MS {
                s.open = false;
                s.capped = true;
            }
        }
    }

    /// Whether the output holds a live lease.
    #[must_use]
    pub fn is_open(&self, output: u32) -> bool {
        self.slot(output).is_some_and(|s| s.open)
    }

    /// Whether the pin should be energised now. The pump only while some
    /// other output is open too (FW-054).
    #[must_use]
    pub fn drive(&self, output: u32) -> bool {
        if !self.is_open(output) {
            return false;
        }
        if self.pump != Some(output) {
            return true;
        }
        (1..)
            .zip(&self.slots)
            .any(|(o, s)| s.open && Some(o) != self.pump)
    }

    /// FW-053: true only if `tick` has kept up — no output open past its
    /// lease or the cap, and nothing open while a cut-off is active.
    #[must_use]
    pub fn consistent(&self, now_ms: u64) -> bool {
        let cut = self.leak || self.tank_low || now_ms < self.hold_until_ms;
        self.slots.iter().all(|s| {
            !s.open
                || (!cut
                    && now_ms < s.until_ms
                    && now_ms.saturating_sub(s.since_ms) < MAX_CONTINUOUS_MS)
        })
    }

    /// The tank's low-level switch. Low closes everything and refuses opens.
    pub fn set_tank_low(&mut self, low: bool) {
        self.tank_low = low;
        if low {
            self.close_all();
        }
    }

    /// A leak sensor on this Stem. Wet closes everything and refuses opens;
    /// dry reopens nothing — the lockout is Heartwood's to latch (SAF-020).
    pub fn set_leak(&mut self, wet: bool) {
        self.leak = wet;
        if wet {
            self.close_all();
        }
    }

    /// FW-055: current sense saw an open coil or a short.
    pub fn fault(&mut self, output: u32) {
        if let Some(s) = self.slot_mut(output) {
            s.open = false;
            s.faulted = true;
        }
    }

    pub fn clear_fault(&mut self, output: u32) {
        if let Some(s) = self.slot_mut(output) {
            s.faulted = false;
        }
    }

    /// FW-058: the long-press. Closes everything for [`HOLD_MS`].
    pub fn hold(&mut self, now_ms: u64) {
        self.close_all();
        self.hold_until_ms = now_ms.saturating_add(HOLD_MS);
    }
}
