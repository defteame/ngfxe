// SPDX-License-Identifier: MPL-2.0

//! Stop and report: what the core does where the ISS does not know the answer, never a no-op or a guess. A stop ends
//! the run ([`ngfxe_emu_core::RunExit::Stop`]) with the core at the instruction that stopped it;
//! [`crate::Lead3::take_stop`] hands the report over.
//!
//! A stop inside an instruction leaves what the instruction did before the failing access (a pointer post-modified, a
//! register written); nothing continues from that state.
//!
//! A bus error the core raises and goes on from, as the chip does, is no stop but is told all the same ([`BusError`]).
//!
//! A node whose phone is to go on past the limit of this model may have the core leave such a bundle out
//! ([`crate::Lead3::leave_out`]), where the stop allows it ([`Stop::leaves_out`]). Nothing does so unasked.

use core::fmt;

use ngfxe_emu_core::AddrSpace;
use ngfxe_isa_c55x::decode::{Insn, RowId, Unknown};
use ngfxe_isa_c55x::{Disasm, Modes, ROWS};

use crate::bus::BusFault;

/// Why the core stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stop {
    /// Bytes no row decodes: an unassigned head or sub-code, a stray qualifier, a truncated instruction, or a listed
    /// Lead3 form whose decode is unknown (`ngfxe-isa-c55x`'s [`Unknown`]).
    Unknown(Unknown),
    /// A row that has no semantics (no unit registers a handler for it, `unit::Table`): its index in [`ROWS`].
    Unimplemented(RowId),
    /// An operand form the address engine has no semantics for: what it is.
    Operand(&'static str),
    /// A Lead3 delta row under the revision-2 page model, whose manuals do not define it.
    NotInModel(RowId),
    /// An MMR address the page model's map does not declare ([`crate::mmr`]).
    UnknownMmr {
        /// The address.
        addr: u8,
        /// A write.
        write: bool,
    },
    /// An access nothing decodes, or that its target refuses. A [`BusFault::Stall`] inside a bundle is undone and never
    /// reported ([`crate::Lead3::bundle`]); at a boundary (an interrupt's context save) there is no bundle to run
    /// again, so it stops.
    Unmapped {
        /// Its space.
        space: AddrSpace,
        /// Its address: a program byte, a data word or a port.
        addr: u32,
        /// A write.
        write: bool,
        /// What the bus said.
        fault: BusFault,
    },
    /// The reset vector's bits 29–28 select the reserved stack configuration `11` (SPRU371F Table 4-2) \[C:doc\].
    StackConfig,
    /// A reserved condition code (SPRU374G Table 6-2's unassigned `cond` values).
    Condition(u8),
    /// A parallel pair the rules forbid, or the core cannot execute as one (what is wrong).
    Pair(&'static str),
    /// An instruction whose operands the semantics refuse (what is wrong).
    Invalid(&'static str),
    /// One of TI's hardware extensions' instructions (`copr()`, [`crate::copr`]) the core cannot run: no coprocessor on
    /// its bus (what is wrong).
    Copr(&'static str),
    /// An instruction of this row with a reserved bit set that a later manual gives a meaning
    /// ([`ngfxe_isa_c55x::later`], the delta register's `R2-LATER-FORMS`): which of the two instructions this core has
    /// there is not known. A bus may have the core go on with the older one ([`crate::C55xBus::reads_on`]).
    Later(RowId),
}

impl Stop {
    /// A program fetch nothing decodes at program byte `addr`: a vector's record, a bundle's first byte.
    #[must_use]
    pub const fn program_fetch(addr: u32) -> Stop {
        Stop::Unmapped {
            space: AddrSpace::Program,
            addr,
            write: false,
            fault: BusFault::Unmapped,
        }
    }

    /// Whether the stop is at an instruction that decodes, so its length is known, and only what it does is not: the
    /// stops [`crate::Lead3::leave_out`] may go past. Not bytes that are no instruction, and no access, stack or vector
    /// that failed.
    #[must_use]
    pub const fn leaves_out(&self) -> bool {
        match self {
            Stop::Unimplemented(_)
            | Stop::Operand(_)
            | Stop::NotInModel(_)
            | Stop::UnknownMmr { .. }
            | Stop::Condition(_)
            | Stop::Pair(_)
            | Stop::Invalid(_)
            | Stop::Copr(_)
            | Stop::Later(_) => true,
            Stop::Unknown(_) | Stop::Unmapped { .. } | Stop::StackConfig => false,
        }
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Stop::Unknown(u) => {
                let why = match u {
                    Unknown::Head(_) => "an unassigned first byte",
                    Unknown::Code(_) => "an unassigned sub-code",
                    Unknown::StrayQualifier(_) => "a qualifier byte where an instruction starts",
                    Unknown::Truncated(_) => "an instruction that runs past the mapped bytes",
                    Unknown::Listed(_, _) => "a listed Lead3 form whose decode is unknown",
                };
                write!(f, "unknown opcode, head {:02X}h: {why}", u.head())
            }
            Stop::Unimplemented(r) => write!(f, "row {r} ({}) is not implemented by any unit", syntax(r)),
            Stop::Operand(what) => write!(f, "operand form not implemented: {what}"),
            Stop::NotInModel(r) => write!(
                f,
                "row {r} ({}) is a Lead3 delta, not in the revision-2 model",
                syntax(r)
            ),
            Stop::UnknownMmr { addr, write } => write!(
                f,
                "{} of MMR {addr:02X}h, which this page model does not declare",
                if write { "write" } else { "read" }
            ),
            Stop::Unmapped {
                space,
                addr,
                write,
                fault,
            } => {
                let sp = match space {
                    AddrSpace::Program => "program byte",
                    AddrSpace::Data => "data word",
                    AddrSpace::Io => "port",
                };
                let what = match fault {
                    BusFault::Unmapped => "nothing decodes it",
                    BusFault::Refused => "its target refuses it",
                    // reported only where the core cannot undo the bundle (a stall is not a stop)
                    BusFault::Stall => "its target holds it (a stall)",
                };
                write!(
                    f,
                    "{} of {sp} {addr:06X}h: {what}",
                    if write { "write" } else { "read" }
                )
            }
            Stop::StackConfig => f.write_str("the reset vector selects the reserved stack configuration 11"),
            Stop::Condition(c) => write!(f, "reserved condition code {c:02X}h"),
            Stop::Pair(what) => write!(f, "parallel pair: {what}"),
            Stop::Invalid(what) => write!(f, "invalid operands: {what}"),
            Stop::Copr(what) => write!(f, "copr(): {what}"),
            Stop::Later(r) => write!(
                f,
                "row {r} ({}) with a reserved bit set, in which a later core's manual has another instruction \
                 (R2-LATER-FORMS)",
                syntax(r)
            ),
        }
    }
}

/// A bus error the core raised and went on from: a word read of an MMR through a soft-dual packet's `Ymem`, whose bus
/// reaches none (the delta register's `L3-SD-YMEM-MMR`). The core tells its bus of each
/// ([`crate::C55xBus::bus_error`]), whose node writes it to the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BusError {
    /// The packet's address.
    pub pc: u32,
    /// The MMR.
    pub mmr: u8,
    /// Instructions retired before it.
    pub instret: u64,
}

impl fmt::Display for BusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "bus error at {:06X}h after {} instructions: read of MMR {:02X}h through a soft-dual packet's Ymem, which \
             reaches no MMR; the read gives 0 (L3-SD-YMEM-MMR)",
            self.pc, self.instret, self.mmr
        )
    }
}

/// An instruction about to run with a reserved bit set that a later manual gives a meaning ([`Stop::Later`]): what the
/// core asks its bus before it stops ([`crate::C55xBus::reads_on`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaterForm {
    /// The address of its bundle; of the instruction itself in a vector's slot.
    pub pc: u32,
    /// Its row, as SPRU374G has it.
    pub row: RowId,
    /// Instructions retired before it.
    pub instret: u64,
    /// It lies in an interrupt vector's slot, which runs at the boundary with the interrupt's entry: there is no bundle
    /// to run again, so a bus that would stall one answers.
    pub at_entry: bool,
}

impl fmt::Display for LaterForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "goes on at {:06X}h after {} instructions with an instruction whose reserved bits a later core's manual \
             gives another meaning, read as the older manual has it: {} (R2-LATER-FORMS)",
            self.pc,
            self.instret,
            syntax(self.row)
        )
    }
}

fn syntax(r: RowId) -> &'static str {
    ROWS.get(usize::from(r)).map_or("?", |row| row.syntax)
}

/// A stop and where it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopReport {
    /// The address of the instruction (or pair) that stopped.
    pub pc: u32,
    /// Why.
    pub stop: Stop,
    /// The instruction, when its bytes decoded (for the report's text).
    pub insn: Option<Insn>,
    /// Instructions retired before the stop.
    pub instret: u64,
}

impl fmt::Display for StopReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "stop at {:06X}h after {} instructions: {}",
            self.pc, self.instret, self.stop
        )?;
        if let Some(i) = &self.insn {
            write!(f, " [{}]", Disasm::new(i, self.pc, Modes::default()))?;
        }
        Ok(())
    }
}
