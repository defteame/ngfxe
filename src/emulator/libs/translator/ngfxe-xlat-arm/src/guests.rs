// SPDX-License-Identifier: MPL-2.0

//! **What the dispatcher takes of an ARM guest** ([`ArmGuest`]) beside the engine's ABI: its front end, its register
//! file's making and computed exit, and its code's byte order. The dispatcher ([`crate::dispatch`]) and the copies
//! ([`crate::copies`]) are one code over it, the ARM7TDMI's their default.

use alloc::boxed::Box;

use ngfxe_xlat::field::Field;
use ngfxe_xlat::frame::{CYCLES, STEPS};
use ngfxe_xlat::guest::Guest;

use crate::copies::Copied;
use crate::front::{Block, FrontOptions, Src};
use crate::guest::Arm7;

/// An ARM guest: blocks of ARM and Thumb code ([`Block`]), a block's identity its pc and state.
pub trait ArmGuest:
    Guest<Part: Default, Block = Block, Copied = Copied<Self>> + Copy + core::fmt::Debug + Send
{
    /// The field of a computed exit's state ([`Guest::PC`] is its pc's).
    const THUMB: Field;

    /// The counter a run's budget counts (the blocks' `Func::unit`): the instructions (`STEPS`), or the guest's time
    /// (`CYCLES`) where its instructions take different times.
    const UNIT: usize;

    /// A register file as a reset leaves it, on the heap.
    fn regs() -> Box<Self::Regs>;

    /// The computed exit's pc and state.
    fn exit(r: &Self::Regs) -> (u32, bool);

    /// Sets them.
    fn set_exit(r: &mut Self::Regs, pc: u32, thumb: bool);

    /// The block at `pc` in state `thumb`, made as `opts` says.
    ///
    /// # Errors
    ///
    /// Where no instruction of it translates: why the first is the interpreter's.
    fn make(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str>;

    /// The run's ports for a run that begins `before` ([`ArmGuest::UNIT`]) into a block's code: at a resume point, whose
    /// straight-line part the run's counters hold too.
    fn ports<'s>(p: &'s mut Self::Ports<'_>, before: u64) -> &'s mut Self::Ports<'s>;

    /// The word four bytes of its code make, in memory order.
    fn word(b: [u8; 4]) -> u32;

    /// The halfword two bytes make.
    fn half(b: [u8; 2]) -> u16;

    /// The four bytes of word `w`, in memory order.
    fn bytes(w: u32) -> [u8; 4];
}

impl ArmGuest for Arm7 {
    const THUMB: Field = crate::guest::THUMB;
    /// One step an instruction.
    const UNIT: usize = STEPS;

    fn regs() -> Box<crate::guest::Regs> {
        crate::guest::Regs::boxed()
    }

    #[inline(always)]
    fn exit(r: &crate::guest::Regs) -> (u32, bool) {
        (r.pc, r.thumb)
    }

    #[inline(always)]
    fn set_exit(r: &mut crate::guest::Regs, pc: u32, thumb: bool) {
        r.pc = pc;
        r.thumb = thumb;
    }

    #[inline(always)]
    fn make(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str> {
        crate::front::make_with(src, pc, thumb, opts)
    }

    #[inline(always)]
    fn ports(p: &mut (), _: u64) -> &mut () {
        p
    }

    #[inline(always)]
    fn word(b: [u8; 4]) -> u32 {
        u32::from_be_bytes(b)
    }

    #[inline(always)]
    fn half(b: [u8; 2]) -> u16 {
        u16::from_be_bytes(b)
    }

    #[inline(always)]
    fn bytes(w: u32) -> [u8; 4] {
        w.to_be_bytes()
    }
}

impl ArmGuest for crate::ti925t::guest::Ti925t {
    const THUMB: Field = crate::ti925t::guest::THUMB;
    /// Eighths of a cycle, the architecture core's count.
    const UNIT: usize = CYCLES;

    fn regs() -> Box<crate::ti925t::guest::Regs> {
        crate::ti925t::guest::Regs::boxed()
    }

    #[inline(always)]
    fn exit(r: &crate::ti925t::guest::Regs) -> (u32, bool) {
        (r.pc, r.thumb)
    }

    #[inline(always)]
    fn set_exit(r: &mut crate::ti925t::guest::Regs, pc: u32, thumb: bool) {
        r.pc = pc;
        r.thumb = thumb;
    }

    #[inline(always)]
    fn make(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str> {
        crate::ti925t::front::make_with(src, pc, thumb, opts)
    }

    #[inline(always)]
    fn ports(p: &mut (), _: u64) -> &mut () {
        p
    }

    #[inline(always)]
    fn word(b: [u8; 4]) -> u32 {
        u32::from_le_bytes(b)
    }

    #[inline(always)]
    fn half(b: [u8; 2]) -> u16 {
        u16::from_le_bytes(b)
    }

    #[inline(always)]
    fn bytes(w: u32) -> [u8; 4] {
        w.to_le_bytes()
    }
}
