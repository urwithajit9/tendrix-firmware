//! What a Stem measures (FW-055…057, HW-032, HW-035): flow, tank level and
//! the current through each output. Pure, like [`crate::lease`]: the device
//! loop reads the pulse counter and the ADC, and passes the numbers in.

/// FW-056: how often flow is reported while an output is on, and otherwise.
pub const FLOW_ON_MS: u64 = 5_000;
pub const FLOW_OFF_MS: u64 = 60_000;
/// FW-057: the same for the tank, by whether the pump runs.
pub const TANK_PUMP_MS: u64 = 5_000;
pub const TANK_IDLE_MS: u64 = 60_000;

/// Turns the pulse counter into a flow (FW-056).
#[derive(Debug, Clone)]
pub struct FlowMeter {
    pulses_per_l: f32,
    from_ms: u64,
    pulses: u32,
    was_on: bool,
    total_l: f64,
}

/// One flow report.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flow {
    pub lpm: f32,
    pub total_l: f64,
}

impl FlowMeter {
    /// `pulses_per_l` is the meter's calibration, from its data sheet or a
    /// measured bucket. `None` if it is not a usable number.
    #[must_use]
    pub fn new(pulses_per_l: f32, now_ms: u64) -> Option<Self> {
        (pulses_per_l.is_finite() && pulses_per_l > 0.0).then_some(Self {
            pulses_per_l,
            from_ms: now_ms,
            pulses: 0,
            was_on: false,
            total_l: 0.0,
        })
    }

    /// Call often, with the pulses since the last call. Returns a report when
    /// one is due.
    ///
    /// Switching an output starts a new measurement and drops the unfinished
    /// one. An average across a closing valve would read as flow with every
    /// valve closed, which is a lockout (SAF-022).
    pub fn sample(&mut self, now_ms: u64, pulses: u32, any_output_on: bool) -> Option<Flow> {
        self.total_l += f64::from(pulses) / f64::from(self.pulses_per_l);
        if any_output_on != self.was_on || now_ms < self.from_ms {
            self.was_on = any_output_on;
            self.from_ms = now_ms;
            self.pulses = 0;
            return None;
        }
        self.pulses = self.pulses.saturating_add(pulses);
        let ms = now_ms - self.from_ms;
        let every = if any_output_on {
            FLOW_ON_MS
        } else {
            FLOW_OFF_MS
        };
        if ms < every {
            return None;
        }
        #[allow(clippy::cast_precision_loss)]
        let lpm = self.pulses as f32 / self.pulses_per_l * 60_000.0 / ms as f32;
        self.from_ms = now_ms;
        self.pulses = 0;
        Some(Flow {
            lpm,
            total_l: self.total_l,
        })
    }
}

/// FW-057: whether the tank should be read again.
#[must_use]
pub const fn tank_due(now_ms: u64, last_ms: u64, pump_on: bool) -> bool {
    let every = if pump_on { TANK_PUMP_MS } else { TANK_IDLE_MS };
    // A clock that went backwards is no reason to wait.
    now_ms < last_ms || now_ms - last_ms >= every
}

/// HW-035: the tank's pressure sensor gives 0.5 V empty to 4.5 V full.
/// `None` outside that range, give or take: 0 V is a cut wire, and must not
/// arrive as an empty tank, nor 5 V as a full one.
#[must_use]
pub fn tank_level_pct(sensor_mv: u16) -> Option<f32> {
    (400..=4_600)
        .contains(&sensor_mv)
        .then(|| ((f32::from(sensor_mv) - 500.0) / 40.0).clamp(0.0, 100.0))
}

/// What the current sense says about an output (FW-055).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoilFault {
    /// Driven, and no current: a broken coil or a loose wire.
    Open,
    /// More than any allowed load draws.
    Short,
}

/// Below this a driven output has no load.
///
/// shortcut: a guess until the shunt and amplifier are on a board; measure a
/// real valve at P2-T09's bench test and set it to a third of that.
pub const OPEN_BELOW_MA: u16 = 20;
/// Twice what HW-036 allows: 500 mA for a valve, 1.5 A for a pump.
pub const VALVE_SHORT_MA: u16 = 1_000;
pub const PUMP_SHORT_MA: u16 = 3_000;
/// A coil's current takes some milliseconds to build up, and a pump draws
/// several times its rating as it starts.
pub const OPEN_SETTLE_MS: u64 = 100;
pub const PUMP_START_MS: u64 = 500;

/// Judges one output from its current, `on_for_ms` after it was switched on.
/// Pass every fault to [`crate::lease::Leases::fault`].
#[must_use]
pub const fn coil_fault(current_ma: u16, on_for_ms: u64, pump: bool) -> Option<CoilFault> {
    let limit = if pump { PUMP_SHORT_MA } else { VALVE_SHORT_MA };
    if current_ma > limit && !(pump && on_for_ms < PUMP_START_MS) {
        return Some(CoilFault::Short);
    }
    if current_ma < OPEN_BELOW_MA && on_for_ms >= OPEN_SETTLE_MS {
        return Some(CoilFault::Open);
    }
    None
}
