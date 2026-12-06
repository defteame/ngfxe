// SPDX-License-Identifier: MPL-2.0

//! The instruction semantics, grouped by the unit that executes each row.
//!
//! Each unit's `register` names its rows by their pattern in `ngfxe-isa-c55x`'s table
//! (`t.on("0001011E xxxxxkkk kkkk0001", mov_k7_mdp05)`) and the function that executes them. A pattern the table lacks,
//! or a row two units claim, panics at construction; every core builds the table and `tests/processor.rs` checks the
//! owners. A row nobody registers stops the core when it executes ([`crate::Stop::Unimplemented`]).
//!
//! SPRU374G names the unit that executes each instruction \[C:doc\]; the modules follow it:
//!
//! | Module | Unit | Rows |
//! |---|---|---|
//! | [`d`] | the D unit | every row with an accumulator operand field (`ACx`, `dbl`/`pair`/`HI`/`LO` of an accumulator, the MAC and dual-MAC rows, the GSM operations), and the computations on generic registers and memory that run in the D unit: arithmetic, logic, shifts and rotates, compares, `MAX`/`MIN`/`ABS`/`NEG`/`NOT`, `BFXTR`/`BFXPA`, `EXP`/`MANT`, `SAT`/`ROUND`; both the accumulator and the A-unit destination cases of a generic row |
//! | [`ea`] and [`a`] | the A unit | the address engine ([`ea`]: every addressing mode in both page models, circular and bit-reversed, `Xmem`/`Ymem`/`Cmem`, byte and long-word order), and the A unit's rows ([`a`]): `AADD`/`AMOV`/`ASUB`/`AMAR`, the pointer, page, buffer and repeat-count register loads and stores, the data moves (`MOV K8/K16, Smem`, memory to memory, the generic-register loads, stores and moves, whose accumulator cases call [`d`]'s helpers), the bit manipulations of memory and registers (`BTST`/`BSET`/`BCLR`/`BNOT`…), `PSH`/`POP` |
//! | [`p`] and [`cond`] | the P unit | the flow (`B`, `BCC`, `CALL`, `CALLCC`, `RET`, `RETCC`, `RETI`, `XCC`/`XCCPART`, `INTR`/`TRAP`/`RESET`), the repeats, `IDLE`, the status-bit rows, `NOP`/`NOP_16`, the conditions, the stack configurations' call and return, and the executor's hooks ([`p::boundary`], [`p::gate`], [`p::after`]) |
//!
//! The frame is this crate's word for everything but the units' semantics: the registers, the page models, the bus,
//! the pre-decode cache, the executor and its pair model, the stops, the section.
//!
//! A handler is `fn(&mut Exec<B>, &Op<B>) -> Result<(), Stop>`. It reads its fields from the [`crate::predecode::Op`]
//! and reaches registers and modes only through [`Exec`]'s accessors: reads through `Exec::r` (`Exec::ad` for an
//! address, `Exec::live` for the live registers), one reader per register; writes through a `put_*` writer or a rule's
//! writer (`Exec::set_t`, `Exec::set_mode`, …). A pair's second instruction reads the state the pair's address phase
//! leaves ([`crate::exec`]). Memory goes through [`ea::smem`]/[`ea::lmem`] and [`Exec::read16`]/[`Exec::write16`],
//! the flow through [`Exec::jump`]. A handler charges its cost class ([`Exec::charge`]) unless it is
//! [`crate::cost::CostClass::Plain`], and returns a [`Stop`] for anything it does not know.

use alloc::boxed::Box;
use alloc::vec;

use ngfxe_isa_c55x::decode::RowId;
use ngfxe_isa_c55x::encode::row_of;
use ngfxe_isa_c55x::table::{ROWS, Role};

use crate::bus::C55xBus;
use crate::exec::Exec;
use crate::predecode::Op;
use crate::stop::Stop;

pub mod a;
pub mod cond;
pub mod d;
pub mod ea;
pub mod p;

/// A row's semantics, in a lone bundle's context or (`P`) a parallel pair's. Every row is monomorphised for both; the
/// lone one reads the live registers with no view to choose.
pub type Handler<B, const P: bool = false> = fn(&mut Exec<'_, B, P>, &Op<B>) -> Result<(), Stop>;

/// The semantics of every row, indexed by row, for a lone bundle's context or (`P`) a parallel pair's.
pub struct Table<B: C55xBus, const P: bool = false> {
    handlers: Box<[Option<Handler<B, P>>]>,
    owners: Box<[u8]>,
    /// The unit registering now (for the clash message).
    unit: u8,
}

/// The units, in registration order (their names in [`Table::owner`]).
pub const UNITS: [&str; 3] = ["D unit", "A unit", "P unit"];

impl<B: C55xBus, const P: bool> Table<B, P> {
    /// Every unit's rows.
    ///
    /// # Panics
    /// When a unit names a pattern the table does not hold, a qualifier or stop row, or a row another unit claimed.
    #[must_use]
    pub fn new() -> Table<B, P> {
        let mut t = Table::empty();
        t.unit = 0;
        d::register(&mut t);
        t.unit = 1;
        a::register(&mut t);
        t.unit = 2;
        p::register(&mut t);
        t
    }

    /// A table with no semantics at all (the pre-decode cache's empty slots).
    pub(crate) fn empty() -> Table<B, P> {
        Table {
            handlers: vec![None; ROWS.len()].into_boxed_slice(),
            owners: vec![u8::MAX; ROWS.len()].into_boxed_slice(),
            unit: 0,
        }
    }

    /// Registers `h` for the instruction row whose pattern is `bits`.
    ///
    /// # Panics
    /// When no instruction row has the pattern, or another unit (or this one) registered it already.
    pub fn on(&mut self, bits: &str, h: Handler<B, P>) {
        let Some(i) = row_of(bits) else {
            panic!("{}: no row has the pattern {bits:?}", UNITS[usize::from(self.unit)]);
        };
        assert!(
            ROWS[i].role == Role::Insn,
            "{}: the row {bits:?} is not an instruction",
            UNITS[usize::from(self.unit)]
        );
        let owner = self.owners[i];
        assert!(
            owner == u8::MAX,
            "{}: the row {bits:?} is registered already by the {}",
            UNITS[usize::from(self.unit)],
            UNITS.get(usize::from(owner)).copied().unwrap_or("?")
        );
        self.owners[i] = self.unit;
        self.handlers[i] = Some(h);
    }

    /// The semantics of row `row`.
    #[must_use]
    pub fn get(&self, row: RowId) -> Option<Handler<B, P>> {
        self.handlers.get(usize::from(row)).copied().flatten()
    }

    /// Which unit implements row `row` ([`UNITS`]), if any.
    #[must_use]
    pub fn owner(&self, row: RowId) -> Option<&'static str> {
        let o = *self.owners.get(usize::from(row))?;
        UNITS.get(usize::from(o)).copied()
    }

    /// How many rows have semantics.
    #[must_use]
    pub fn implemented(&self) -> usize {
        self.handlers.iter().filter(|h| h.is_some()).count()
    }
}

impl<B: C55xBus, const P: bool> Default for Table<B, P> {
    fn default() -> Table<B, P> {
        Table::new()
    }
}
