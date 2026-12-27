// SPDX-License-Identifier: MPL-2.0

//! The fabric's watch of the MCU's accesses ([`Watch`]), for what runs the MCU and must know what it touched. Off as built:
//! one test on each plain access then. On ([`WatchMode`]):
//!
//! - [`WatchMode::Pass`]: a waiting loop's pass is recorded (`crate::mcu_wait`). Each plain read and write is logged with
//!   its bytes ([`Access`]); a full access (a device, a window onto a DSP's memory, the API RAM) fouls the recording and
//!   acts as ever, but a read of the NOR die or of an interrupt controller, which is logged apart (`mcu-wait.polls`).
//! - [`WatchMode::Lead`]: the MCU runs ahead of a DSP (`crate::mcu_lead`). A plain write the DSPs can read and every full
//!   access but the quiet ones `crate::lead_device` keeps foul the lead and are refused before they act; the bytes each
//!   plain write replaces are journaled, to be put back if the lead is set back past it. A fetch that faults fouls it
//!   too, and the MMU's walk may not leave the plain path.
//!
//! The MMU's table walk is not watched (`Fab::table_read`): the TLB is not state and the walk is not counted. A full
//! access the watch refuses acts on nothing and reads 0, with no abort. Not state.

use alloc::vec::Vec;

use ngfxe_emu_core::Width;
use ngfxe_emu_instruments::polldet::PollRead;

/// What the watch does with the MCU's accesses.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum WatchMode {
    /// Nothing.
    #[default]
    Off,
    /// A waiting loop's pass recorded: the plain accesses logged, a full one fouls.
    Pass,
    /// The MCU's lead: what a DSP could see refused, the plain writes journaled.
    Lead,
}

/// One plain access: `n` bytes read or written at the aligned physical address `pa`, in memory order in `bytes[..n]`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Access {
    /// A write (else a read).
    pub write: bool,
    /// 1, 2 or 4.
    pub n: u8,
    /// The first byte's physical address.
    pub pa: u32,
    /// The bytes, lowest address first.
    pub bytes: [u8; 4],
}

impl Access {
    /// The access of `w` at `pa`, `v` the value read or written (the view is little-endian).
    #[must_use]
    pub fn new(write: bool, pa: u32, w: Width, v: u32) -> Access {
        let n = w.bytes();
        Access {
            write,
            n,
            pa: pa & !(u32::from(n) - 1),
            bytes: (v & w.value_mask()).to_le_bytes(),
        }
    }
}

/// The watch. Not state.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    /// What it does.
    pub mode: WatchMode,
    /// An access fouled what it watches.
    pub foul: bool,
    /// [`WatchMode::Pass`]: the plain accesses in order.
    pub log: Vec<Access>,
    /// [`WatchMode::Pass`]: the reads the NOR die and the interrupt controllers answered, in order.
    pub polls: Vec<PollRead>,
    /// [`WatchMode::Lead`]: the bytes the plain writes replaced, oldest first.
    pub(crate) journal: Vec<crate::mcu_lead::Undo>,
}

impl Watch {
    /// Watching in `mode` from here, nothing fouled or logged.
    pub fn start(&mut self, mode: WatchMode) {
        self.mode = mode;
        self.foul = false;
        self.log.clear();
        self.polls.clear();
    }

    /// Off.
    pub fn stop(&mut self) {
        self.mode = WatchMode::Off;
    }
}
