// SPDX-License-Identifier: MPL-2.0

//! The bus the mGBA core asks more of: its binding's records and hooks over the physical bus every core shares.

use crate::bus::ArmBus;
use crate::mgba::TripHit;

/// What a tap sees of a data access: `'R'` or `'W'` in the LST1 records.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TapKind {
    /// A read.
    Read,
    /// A write (tapped before the bus is asked, so a suppressed SWP write is tapped too).
    Write,
}

impl TapKind {
    /// The LST1 record tag.
    #[must_use]
    pub const fn tag(self) -> u8 {
        match self {
            Self::Read => b'R',
            Self::Write => b'W',
        }
    }
}

/// What the mGBA core asks of its bus beyond [`ArmBus`]. Every method has a default that does nothing, so a bus with
/// none of them is `impl MgbaBus for X {}`.
pub trait MgbaBus: ArmBus {
    /// Whether [`MgbaBus::tap`] is called; `false` compiles the calls out.
    const TAP: bool = false;

    /// Whether the run loop hands its LST1 records (`S` before an instruction; the `A`, `P`, `F`, `I` events with their
    /// state) to [`MgbaBus::lst1`]; `false` compiles the calls out.
    const LST1: bool = false;

    /// The run loop is about to take an interrupt (`fiq`, else IRQ) at the boundary: the runner's work before the
    /// entry.
    fn irq_entry(&mut self, fiq: bool) {
        let _ = fiq;
    }

    /// Whether every write that can change fetch region `id`'s backing reaches the core at an address the code pages
    /// key on ([`code`](crate::mgba::code)): its own stores, and
    /// [`Processor::invalidate_code`](ngfxe_emu_core::Processor::invalidate_code) for the rest. Only then may code read
    /// through it be kept; by default it is read each time.
    fn code_writes_reported(&self, id: u32) -> bool {
        let _ = id;
        false
    }

    /// An LST1 record the run loop made, whole (only when [`MgbaBus::LST1`]); the data records come through
    /// [`MgbaBus::tap`].
    fn lst1(&mut self, record: &[u8]) {
        let _ = record;
    }

    /// Whether a record handed to [`MgbaBus::lst1`] now is kept; while it is `false` (a closed trace window) the run
    /// loop builds no record. Default: [`MgbaBus::LST1`].
    fn lst1_open(&self) -> bool {
        Self::LST1
    }

    /// An observer of every data access, in order (the LST1 trace's `R`/`W` records).
    fn tap(&mut self, kind: TapKind, size: u8, addr: u32, value: u32) {
        let _ = (kind, size, addr, value);
    }

    /// The first execution of a tripwire form, which the run prints on stderr ([`TripHit`] formats the line). Not
    /// called when the tripwire is quiet.
    fn trip_first_hit(&mut self, hit: &TripHit) {
        let _ = hit;
    }
}
