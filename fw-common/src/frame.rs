//! The ESP-NOW frame (FW-022, PRO-040, PRO-041).
//!
//! A four-byte header in front of an opaque payload:
//!
//! ```text
//! 0      1      2          4                        250
//! +------+------+----------+-------------------------+
//! | ver  | kind |   seq    |         payload         |
//! +------+------+----------+-------------------------+
//! ```
//!
//! Small because ESP-NOW carries 250 bytes and a battery node's whole awake
//! budget is 150 ms (FW-002); every byte is one it has to stay up for.
//!
//! The **version** is the field that earns its place. Without it a future
//! format change would be read as a valid frame of the current one, and a
//! device would act on a misparsed command. With it, the only thing an
//! unknown version can do is be dropped.
//!
//! The payload is bytes. What goes inside is Genome; which encoder produces
//! it is settled when a device first needs to emit one (P2-T06), because
//! `prost` wants an allocator that a deep-sleeping Root would rather not
//! have and `micropb` wants the `.proto` files at build time from a
//! repository this one consumes by tag.

/// Bumped when the layout changes. A device that sees anything else drops
/// the frame rather than guessing.
pub const VERSION: u8 = 1;

/// version + kind + two bytes of sequence.
pub const HEADER_LEN: usize = 4;

/// What ESP-NOW will carry.
pub const MAX_FRAME: usize = 250;

/// What is left for the payload.
pub const MAX_PAYLOAD: usize = MAX_FRAME - HEADER_LEN;

/// What a frame is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A reading on its way to the hub.
    Telemetry = 1,
    /// The coordinator acknowledging a `seq` (PRO-041).
    Ack = 2,
    /// A node asking to be adopted, in the clear (FW-020).
    PairRequest = 3,
    /// The coordinator accepting, carrying the per-peer key (FW-022).
    PairAccept = 4,
    /// The coordinator's periodic beacon, which a scanning node listens for.
    Beacon = 5,
}

impl Kind {
    pub const ALL: &'static [Self] = &[
        Self::Telemetry,
        Self::Ack,
        Self::PairRequest,
        Self::PairAccept,
        Self::Beacon,
    ];

    const fn from_byte(b: u8) -> Option<Self> {
        match b {
            1 => Some(Self::Telemetry),
            2 => Some(Self::Ack),
            3 => Some(Self::PairRequest),
            4 => Some(Self::PairAccept),
            5 => Some(Self::Beacon),
            _ => None,
        }
    }
}

/// Why a frame could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// Shorter than a header: not a frame at all.
    TooShort,
    /// The payload will not fit in what ESP-NOW carries.
    TooLong,
    /// The caller's buffer cannot hold the encoded frame.
    BufferTooSmall,
    /// A format this build does not know.
    Version(u8),
    /// A kind this build does not know.
    UnknownKind(u8),
}

/// One frame, borrowing its payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame<'a> {
    pub kind: Kind,
    /// What an ACK refers to (PRO-041).
    pub seq: u16,
    pub payload: &'a [u8],
}

impl Frame<'_> {
    /// Writes the frame into `buf`, returning how many bytes were used.
    ///
    /// # Errors
    /// If the payload would not fit on the air, or `buf` is too small.
    pub fn encode(&self, buf: &mut [u8]) -> Result<usize, FrameError> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(FrameError::TooLong);
        }
        let total = HEADER_LEN + self.payload.len();
        if buf.len() < total {
            return Err(FrameError::BufferTooSmall);
        }
        // Big-endian for the sequence number: it is read by eye in logs and
        // on the hub side, and one consistent order avoids a byte-swap that
        // only shows up above 255.
        let [hi, lo] = self.seq.to_be_bytes();
        let header = [VERSION, self.kind as u8, hi, lo];
        for (slot, byte) in buf.iter_mut().zip(header.iter().chain(self.payload)) {
            *slot = *byte;
        }
        Ok(total)
    }

    /// Reads a frame out of what arrived.
    ///
    /// # Errors
    /// If it is too short, from another version, or of an unknown kind.
    pub fn decode(bytes: &[u8]) -> Result<Frame<'_>, FrameError> {
        let header = bytes.get(..HEADER_LEN).ok_or(FrameError::TooShort)?;
        let version = header.first().copied().ok_or(FrameError::TooShort)?;
        if version != VERSION {
            return Err(FrameError::Version(version));
        }
        let kind_byte = header.get(1).copied().ok_or(FrameError::TooShort)?;
        let kind = Kind::from_byte(kind_byte).ok_or(FrameError::UnknownKind(kind_byte))?;
        let hi = header.get(2).copied().ok_or(FrameError::TooShort)?;
        let lo = header.get(3).copied().ok_or(FrameError::TooShort)?;
        Ok(Frame {
            kind,
            seq: u16::from_be_bytes([hi, lo]),
            payload: bytes.get(HEADER_LEN..).unwrap_or_default(),
        })
    }
}
