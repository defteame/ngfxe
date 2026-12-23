// SPDX-License-Identifier: MPL-2.0

//! **The TI915T's guest**: the 7610's and 6600's main processor. Its ARMv4T instructions, their times and what a block
//! leaves to the interpreter are the TI925T's ([`crate::ti925t`]; both are the architecture core's ARM9TDMI), so its
//! front end and register file are too. It differs in its memory: an arena of 64 MiB, where the TI925T's holds 32.
//!
//! The die's regime lag (`ngfxe-cpu-arm`'s `CoreVariant::REGIME_LAG`) concerns no block: a write of the system control
//! coprocessor is the interpreter's, and the node starts no run while the core holds instructions fetched before one.

use alloc::boxed::Box;

use ngfxe_xlat::field::{Field, FieldInfo};
use ngfxe_xlat::frame::{Frame, NCTR};
use ngfxe_xlat::guest::{Guest, Table, Tag};
use ngfxe_xlat::mem::{Mem, TlbEntry};

use crate::front::{Block, FrontOptions, Src};
use crate::guests::ArmGuest;
use crate::ti925t::guest::{Regs, Ti925t};

/// The arena's bytes: 64 MiB.
pub const ARENA: usize = 1 << 26;

/// The TI915T guest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ti915t;

impl Guest for Ti915t {
    const TAG: Tag = Tag {
        id: 0x57,
        name: "ti915t",
    };

    type Regs = Regs;
    type Part = ();
    type Ports<'a> = ();
    type Block = Block;
    /// A making's copies as data, its code little-endian.
    type Copied = crate::copies::Copied<Ti915t>;

    const FIELDS: &'static [FieldInfo] = <Ti925t as Guest>::FIELDS;
    const PC: Field = <Ti925t as Guest>::PC;
    const BUDGET: Field = <Ti925t as Guest>::BUDGET;
    const COUNTERS: [Field; NCTR] = <Ti925t as Guest>::COUNTERS;
    const AGES: &'static [Field] = &[];
    const MEM: Mem = match <Ti925t as Guest>::MEM {
        Mem::Tlb { offset, bits, page, .. } => Mem::Tlb {
            offset,
            bits,
            page,
            bytes: ARENA,
        },
        flat @ Mem::Flat { .. } => flat,
    };
    const ATTR: Table = Table::NONE;
    const MIRROR: Table = Table::NONE;

    fn get(r: &Regs, fr: &Frame<()>, f: Field) -> i64 {
        Ti925t::get(r, fr, f)
    }

    fn set(r: &mut Regs, fr: &mut Frame<()>, f: Field, v: i64) {
        Ti925t::set(r, fr, f, v);
    }

    fn tlb(r: &Regs) -> &[TlbEntry] {
        Ti925t::tlb(r)
    }
}

impl ArmGuest for Ti915t {
    const THUMB: Field = <Ti925t as ArmGuest>::THUMB;
    const UNIT: usize = <Ti925t as ArmGuest>::UNIT;

    fn regs() -> Box<Regs> {
        Regs::boxed()
    }

    #[inline(always)]
    fn exit(r: &Regs) -> (u32, bool) {
        Ti925t::exit(r)
    }

    #[inline(always)]
    fn set_exit(r: &mut Regs, pc: u32, thumb: bool) {
        Ti925t::set_exit(r, pc, thumb);
    }

    #[inline(always)]
    fn make(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str> {
        crate::ti925t::front::make_status(src, pc, thumb, opts)
    }

    #[inline(always)]
    fn word(b: [u8; 4]) -> u32 {
        Ti925t::word(b)
    }

    #[inline(always)]
    fn half(b: [u8; 2]) -> u16 {
        Ti925t::half(b)
    }

    #[inline(always)]
    fn bytes(w: u32) -> [u8; 4] {
        Ti925t::bytes(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Its register file and its fields are the TI925T's; its tag and its memory's span are its own.
    #[test]
    fn it_differs_from_the_ti925t_in_its_tag_and_its_arena() {
        assert_ne!(Ti915t::TAG.id, Ti925t::TAG.id);
        assert_ne!(Ti915t::TAG.id, crate::guest::Arm7::TAG.id);
        assert_eq!(Ti915t::FIELDS.len(), Ti925t::FIELDS.len());
        assert!(Ti915t::MEM.fits(4) && Ti915t::MEM.bytes() == ARENA);
        let shape = |m: Mem| match m {
            Mem::Tlb { offset, bits, page, .. } => Some((offset, bits, page)),
            Mem::Flat { .. } => None,
        };
        assert_eq!(shape(Ti915t::MEM), shape(Ti925t::MEM));
        assert!(shape(Ti915t::MEM).is_some());
    }
}
