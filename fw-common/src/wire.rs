//! Genome protobuf for the Wi-Fi devices (site 1), written by hand.
//!
//! Four messages: `Telemetry` (leak, tank, flow, soil, climate), `ValveAck` out and
//! `ValveCommand` in. That is little enough that a small encoder tested
//! against the hub's own prost types (`tests/wire.rs`) is cheaper and easier
//! to trust than a code generator on this target.
//!
//! Field numbers are Genome's (`genome/tendrix/v1/hub.proto`); they are never
//! renumbered (PRO-003), so they are safe to state here.

/// Big enough for any message below with a device id of up to 32 bytes.
pub const MAX_LEN: usize = 96;

/// One reading per `Telemetry`, as in Genome's `oneof reading`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reading {
    Soil {
        sensor: u32,
        moisture_pct: f32,
    },
    Leak {
        sensor: u32,
        wet: bool,
    },
    /// `total_l` counts from the device's start.
    Flow {
        lpm: f32,
        total_l: f64,
    },
    Tank {
        level_pct: f32,
    },
    /// A Leaf's air (HW-010). `light_lux` is proto3 `optional`: dark is
    /// `Some(0.0)`, no light sensor is `None`.
    Climate {
        sensor: u32,
        air_temp_c: f32,
        humidity_pct: f32,
        light_lux: Option<f32>,
    },
}

/// A decoded `ValveCommand`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    pub at: u64,
    pub seq: u64,
    pub output: u32,
    pub open: bool,
    pub lease_s: u32,
}

const VARINT: u8 = 0;
const FIXED64: u8 = 1;
const LEN: u8 = 2;
const FIXED32: u8 = 5;

struct Writer<'a> {
    buf: &'a mut [u8],
    n: usize,
}

impl Writer<'_> {
    fn byte(&mut self, b: u8) -> Option<()> {
        *self.buf.get_mut(self.n)? = b;
        self.n += 1;
        Some(())
    }

    fn varint(&mut self, mut v: u64) -> Option<()> {
        while v >= 0x80 {
            // Truncation is the point: the low seven bits, then a continuation.
            #[allow(clippy::cast_possible_truncation)]
            self.byte((v as u8 & 0x7f) | 0x80)?;
            v >>= 7;
        }
        #[allow(clippy::cast_possible_truncation)]
        self.byte(v as u8)
    }

    fn key(&mut self, field: u8, wire_type: u8) -> Option<()> {
        self.varint(u64::from(field << 3 | wire_type))
    }

    fn u64(&mut self, field: u8, v: u64) -> Option<()> {
        self.key(field, VARINT)?;
        self.varint(v)
    }

    fn f32(&mut self, field: u8, v: f32) -> Option<()> {
        self.key(field, FIXED32)?;
        v.to_le_bytes().into_iter().try_for_each(|b| self.byte(b))
    }

    fn f64(&mut self, field: u8, v: f64) -> Option<()> {
        self.key(field, FIXED64)?;
        v.to_le_bytes().into_iter().try_for_each(|b| self.byte(b))
    }

    fn bytes(&mut self, field: u8, v: &[u8]) -> Option<()> {
        self.key(field, LEN)?;
        self.varint(v.len() as u64)?;
        v.iter().try_for_each(|&b| self.byte(b))
    }

    /// A nested message, written into a scratch buffer first for its length.
    fn message(
        &mut self,
        field: u8,
        body: impl FnOnce(&mut Writer<'_>) -> Option<()>,
    ) -> Option<()> {
        let mut scratch = [0u8; 32];
        let mut inner = Writer {
            buf: &mut scratch,
            n: 0,
        };
        body(&mut inner)?;
        let n = inner.n;
        self.bytes(field, scratch.get(..n)?)
    }
}

/// Encodes a `Telemetry` into `buf`, returning its length, or `None` if it
/// does not fit. Every field is written, zeros included, so an empty tank or
/// a dry pad is a reading on the wire and never an absent one. The battery is
/// the exception (FW-004): `None`, for a device on mains power, is left out.
pub fn telemetry(
    buf: &mut [u8],
    at: u64,
    device_id: &str,
    battery_mv: Option<u32>,
    rssi_dbm: i32,
    reading: Reading,
) -> Option<usize> {
    let mut w = Writer { buf, n: 0 };
    w.u64(1, at)?;
    w.bytes(2, device_id.as_bytes())?;
    if let Some(mv) = battery_mv {
        w.u64(3, u64::from(mv))?;
    }
    // int32 is sign-extended to ten bytes on the wire, as protobuf requires.
    #[allow(clippy::cast_sign_loss)]
    w.u64(4, i64::from(rssi_dbm) as u64)?;
    match reading {
        Reading::Soil {
            sensor,
            moisture_pct,
        } => w.message(10, |m| {
            m.message(1, |s| s.u64(1, u64::from(sensor)))?;
            m.f32(2, moisture_pct)
        })?,
        Reading::Leak { sensor, wet } => w.message(12, |m| {
            m.message(1, |s| s.u64(1, u64::from(sensor)))?;
            m.u64(2, u64::from(wet))
        })?,
        Reading::Flow { lpm, total_l } => w.message(13, |m| {
            m.f32(1, lpm)?;
            m.f64(2, total_l)
        })?,
        Reading::Tank { level_pct } => w.message(14, |m| m.f32(1, level_pct))?,
        Reading::Climate {
            sensor,
            air_temp_c,
            humidity_pct,
            light_lux,
        } => w.message(11, |m| {
            m.message(1, |s| s.u64(1, u64::from(sensor)))?;
            m.f32(2, air_temp_c)?;
            m.f32(3, humidity_pct)?;
            light_lux.map_or(Some(()), |lux| m.f32(4, lux))
        })?,
    }
    Some(w.n)
}

/// Encodes a `ValveAck` (PRO-022): the output's actual state after a command.
pub fn ack(buf: &mut [u8], at: u64, seq: u64, output: u32, is_open: bool) -> Option<usize> {
    let mut w = Writer { buf, n: 0 };
    w.u64(1, at)?;
    w.u64(2, seq)?;
    w.u64(3, u64::from(output))?;
    w.u64(4, u64::from(is_open))?;
    Some(w.n)
}

struct Reader<'a> {
    bytes: &'a [u8],
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (&b, rest) = self.bytes.split_first()?;
        self.bytes = rest;
        Some(b)
    }

    fn varint(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None // more than ten bytes: not a varint
    }

    fn skip(&mut self, n: u64) -> Option<()> {
        self.bytes = self.bytes.get(usize::try_from(n).ok()?..)?;
        Some(())
    }
}

/// Decodes a `ValveCommand`. Unknown fields are skipped (PRO-003); anything
/// malformed is `None`, never a best guess — a guessed command could open.
#[must_use]
pub fn command(bytes: &[u8]) -> Option<Command> {
    let mut r = Reader { bytes };
    let mut c = Command {
        at: 0,
        seq: 0,
        output: 0,
        open: false,
        lease_s: 0,
    };
    while !r.bytes.is_empty() {
        let key = r.varint()?;
        let wire_type = u8::try_from(key & 7).ok()?;
        match (key >> 3, wire_type) {
            (1, VARINT) => c.at = r.varint()?,
            (2, VARINT) => c.seq = r.varint()?,
            (3, VARINT) => c.output = u32::try_from(r.varint()?).ok()?,
            (4, VARINT) => c.open = r.varint()? != 0,
            (5, VARINT) => c.lease_s = u32::try_from(r.varint()?).ok()?,
            (_, VARINT) => {
                r.varint()?;
            }
            (_, FIXED64) => r.skip(8)?,
            (_, LEN) => {
                let n = r.varint()?;
                r.skip(n)?;
            }
            (_, FIXED32) => r.skip(4)?,
            _ => return None,
        }
    }
    Some(c)
}
