// SPDX-License-Identifier: MPL-2.0

//! A board's clocks: the master time base, the reference crystal whose period is one public step, and the bus clocks
//! the board supplies. A board can also give a fixed MCU rate where the PLL is modelled at its programmed rate
//! throughout.
//!
//! The clock tree is board data, never SoC constants: the same UPP8M die runs CBUS at 1 MHz on a GSM board and at
//! 1.2 MHz on a CDMA one. Rates a device programs at run time (the PLLs) belong to the models.

use crate::digest::{DigestRecord, DigestWriter, Key, digest_fields, digest_keys, digest_record};
use crate::fact::Fact;
use crate::node::Node;

/// A bus a board clock drives. A bus comes with the first board that clocks it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BusKind {
    /// The MCU ↔ PMIC control bus.
    Cbus,
}

/// What a clock is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClockRole {
    /// The reference: the ungated system clock whose one period is one public step.
    Reference,
    /// A bus clock.
    Bus(BusKind),
    /// The sleep clock.
    Sleep,
    /// A fixed MCU rate supplied by the board when the node does not follow PLL changes.
    Mcu,
}

/// Where a clock comes from.
#[derive(Clone, Copy, Debug)]
pub enum ClockSource {
    /// A crystal or an oscillator module on the board.
    Crystal,
    /// Derived from another clock of the board by a multiplier or divider.
    Derived(&'static Clock),
    /// An output of a node (a clock that crosses chips).
    Node(&'static Node),
}

/// One clock of a board.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Its name on the board (`"vctcxo"`, `"cbus"`).
    pub id: &'static str,
    /// What it is for.
    pub role: ClockRole,
    /// Its rate, in Hz.
    pub hz: Fact<u64>,
    /// Where it comes from.
    pub source: ClockSource,
}

/// A board's clock graph.
#[derive(Clone, Copy, Debug)]
pub struct ClockGraph {
    /// The master frequency. One `Time` tick is one period of it. Board clocks may be rational domains of it.
    pub master_hz: Fact<u64>,
    /// The clocks.
    pub clocks: &'static [&'static Clock],
}

impl ClockGraph {
    /// The first clock with `role`.
    pub fn clock(&self, role: ClockRole) -> Option<&'static Clock> {
        self.clocks.iter().copied().find(|c| c.role == role)
    }

    /// The reference clock: one period is one public step.
    pub fn reference(&self) -> Option<&'static Clock> {
        self.clock(ClockRole::Reference)
    }

    /// The clock driving `bus`.
    pub fn bus(&self, bus: BusKind) -> Option<&'static Clock> {
        self.clock(ClockRole::Bus(bus))
    }
}

// The machine digest's entries (`crate::digest`).

digest_keys!(BusKind {
    Cbus => "cbus",
});

impl DigestRecord for ClockRole {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            ClockRole::Reference => w.variant("reference"),
            ClockRole::Bus(bus) => {
                w.variant("bus");
                bus.entries(w);
            }
            ClockRole::Sleep => w.variant("sleep"),
            ClockRole::Mcu => w.variant("mcu"),
        }
    }
}

/// A crystal, or the source clock or node by id.
impl DigestRecord for ClockSource {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            ClockSource::Crystal => w.variant("crystal"),
            ClockSource::Derived(clock) => {
                w.variant("derived");
                w.text(Key::Name("from"), clock.id);
            }
            ClockSource::Node(node) => {
                w.variant("node");
                w.text(Key::Name("node"), node.id);
            }
        }
    }
}

digest_fields!(Clock { id => "id", role => "role", hz => "hz", source => "source" });

digest_fields!(ClockGraph { master_hz => "master-hz", clocks => "clocks" });

digest_record!(ClockRole, ClockSource);
