//! The status LED (FW-010).
//!
//! > green blink = sent OK; amber = no coordinator; red = fault; blue = pairing
//!
//! A device can be in several of those states at once, so the spec's list
//! has to become an order of precedence — which the spec does not give. The
//! order is chosen here, and the reasoning is in [`Status`], because the LED
//! is the only thing a person standing in front of the device can read.

/// What the LED is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Colour {
    Off,
    Green,
    Amber,
    Red,
    Blue,
}

/// A colour and how it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pattern {
    pub colour: Colour,
    /// Whether it repeats. A steady light on a battery node is unaffordable
    /// and, for "sent OK", indistinguishable from one that sent an hour ago.
    pub blink: bool,
    /// How long the LED is actually lit, per blink.
    pub on_ms: u16,
}

/// Something worth showing, ordered worst last.
///
/// The ordering is the part the spec leaves open, and it matters:
///
/// * **Fault outranks pairing.** A faulty device cannot finish pairing, so
///   blue would leave somebody waiting for something that is not going to
///   happen. Red sends them to look at the device instead.
/// * **Pairing outranks "no coordinator".** During pairing there is
///   deliberately no coordinator yet, so amber would be reporting the
///   expected state as a problem.
/// * **Anything outranks a successful send.** Green is a momentary
///   acknowledgement; a standing problem is more worth the LED.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// Asleep or nothing to report.
    Idle,
    /// A reading was acknowledged.
    SentOk,
    /// No coordinator can be heard (FW-022's rescan is running).
    NoCoordinator,
    /// Pairing is open (PRO-040).
    Pairing,
    /// Something is wrong and the device will not work until it is looked at.
    Fault,
}

impl Status {
    /// How to show it.
    #[must_use]
    pub const fn pattern(self) -> Pattern {
        match self {
            Self::Idle => Pattern {
                colour: Colour::Off,
                blink: false,
                on_ms: 0,
            },
            // Short and bright: long enough to catch the eye, brief enough
            // that a battery node can afford it (FW-001).
            Self::SentOk => Pattern {
                colour: Colour::Green,
                blink: true,
                on_ms: 30,
            },
            Self::NoCoordinator => Pattern {
                colour: Colour::Amber,
                blink: true,
                on_ms: 100,
            },
            Self::Fault => Pattern {
                colour: Colour::Red,
                blink: true,
                on_ms: 200,
            },
            // The longest, because somebody is standing there looking at it
            // — and a device in pairing is awake and usually mains-adjacent.
            Self::Pairing => Pattern {
                colour: Colour::Blue,
                blink: true,
                on_ms: 400,
            },
        }
    }

    /// The one to show, given everything that is true at once.
    #[must_use]
    pub fn worst(states: &[Self]) -> Self {
        let mut worst = Self::Idle;
        let mut i = 0;
        // Indexing is lint-forbidden in this workspace and an iterator would
        // be clearer, but `max` over a slice is not const-friendly and this
        // runs in an interrupt on some devices; a plain loop is predictable.
        while let Some(s) = states.get(i) {
            if *s > worst {
                worst = *s;
            }
            i += 1;
        }
        worst
    }
}
