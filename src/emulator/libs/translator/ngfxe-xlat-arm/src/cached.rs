// SPDX-License-Identifier: MPL-2.0

//! **The TI925T's guest with its caches' time**: the application processor of an OMAP1510, whose memory is slow enough
//! that the time an instruction takes is mostly what its caches, its TLBs and its write buffer leave to wait for. Its
//! instructions, front end and register file are the TI925T's ([`crate::ti925t`]) with the TI915T's status forms; its
//! arena holds 128 MiB.
//!
//! **The time.** Each access goes through the core's model (`ngfxe-cpu-arm`'s `Caches`), which is one thing for the
//! interpreter and the blocks: a run changes it in the program's order, access by access. Most accesses ask nothing of
//! it: their line is held and the last one its set used, their page's entry is in the TLB, and neither the time nor the
//! model moves. The model names these lines, one a set for each kind of access ([`Use`]), and the frame holds a copy of
//! the names ([`Ready`]). A block compares an access's line with the name in the copy and asks the model only where they
//! differ (`Inst::Ask`, [`Ports::waits`]), which answers the wait and brings the copy up to date.
//!
//! **What a block asks for**: the line of its first instruction, of each that lies in another line than the one before
//! it, and of each it goes on at after a branch it follows; then the instruction's data, a line at a time. An instruction
//! that leaves the block at its side exit has asked for nothing. An operation on the caches is a question of its own
//! ([`order`], [`Ports::orders`]): what it sends outside waits, and the lines it takes are ready no more. Every other
//! write of the coprocessor is the interpreter's.
//!
//! **A device's register.** A single transfer at a place the source names ([`Src::far`]) is asked of the run's devices
//! whole ([`Transfer`], [`Ports::reach`]): the line's wait, the access, its own wait. They may refuse it with nothing
//! done, and the run leaves before it; and where it moved what the machine looks at between two runs, the run ends
//! behind it.

use alloc::boxed::Box;
use core::mem::offset_of;

use ngfxe_xlat::field::{Field, FieldInfo};
use ngfxe_xlat::frame::{Frame, NCTR};
use ngfxe_xlat::guest::{Guest, Table, Tag};
use ngfxe_xlat::mem::{Mem, TlbEntry};

use crate::front::{Block, FrontOptions, Src};
use crate::guests::ArmGuest;
use crate::ti925t::guest::{NF, PAGE, RegsOf, Ti925t, fields};

/// The arena's bytes: 128 MiB.
pub const ARENA: usize = 1 << 27;
/// The soft TLB's entries, as a power of two (direct-mapped): twice the other guests'. The phones' software lays a
/// process's memory, the kernel's and the pictures' at multiples of 4 MiB, so a copy from one to another often meets the
/// same place of a table for 4 MiB with both its pages, and leaves its run at each access.
pub const TLB_BITS: u8 = 11;
/// Its entries.
pub const TLB_N: usize = 1 << TLB_BITS;
/// The TI925T's register file with that TLB.
pub type Regs = RegsOf<TLB_N>;
/// Its field table.
const FIELDS: [FieldInfo; NF] = fields::<TLB_N>();
/// A cache line's bytes.
pub const LINE: u32 = 16;
/// The sets of the instruction cache.
const CODE_SETS: u32 = 512;
/// The sets of the data cache.
const DATA_SETS: u32 = 256;
/// The names a frame holds: a word a set and kind of access.
pub const WORDS: usize = (CODE_SETS + 2 * DATA_SETS) as usize;
/// The name of no line.
pub const NONE: u32 = u32::MAX;

/// What an access is to the caches, as `ngfxe-cpu-arm`'s `Use`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// An instruction's fetch.
    Fetch,
    /// A data read.
    Load,
    /// A data write.
    Store,
}

impl Use {
    /// The first word of this kind of access.
    #[must_use]
    pub const fn first(self) -> u32 {
        match self {
            Use::Fetch => 0,
            Use::Load => CODE_SETS,
            Use::Store => CODE_SETS + DATA_SETS,
        }
    }

    /// Its words, one a set.
    #[must_use]
    pub const fn sets(self) -> u32 {
        match self {
            Use::Fetch => CODE_SETS,
            Use::Load | Use::Store => DATA_SETS,
        }
    }

    /// The question of `n` accesses of this kind, a word apart, as a block asks it ([`Use::asked`]).
    #[must_use]
    pub const fn ask(self, n: u32) -> u32 {
        self as u32 | n << 2
    }

    /// The kind and the number of the accesses question `what` is for.
    #[must_use]
    pub const fn asked(what: u32) -> (Use, u32) {
        let kind = match what & 3 {
            0 => Use::Fetch,
            1 => Use::Load,
            _ => Use::Store,
        };
        (kind, what >> 2)
    }
}

/// The questions that are no access's of [`Use`]'s kinds: a cache operation's, and a transfer's ([`REACH`]).
const ORDER: u32 = 3;
/// The bit of a transfer's.
const REACH: u32 = 4;

/// The question of the cache operation `MCR p15, 0, Rd, c7, c<crm>, <opc2>`, as a block asks it ([`ordered`]).
#[must_use]
pub const fn order(crm: u32, opc2: u32) -> u32 {
    ORDER | (opc2 & 7) << 3 | (crm & 0xF) << 6
}

/// The `crm` and `opc2` of the cache operation question `what` is for, `None` for another.
#[must_use]
pub const fn ordered(what: u32) -> Option<(u8, u8)> {
    if what & (REACH | 3) == ORDER {
        Some(((what >> 6 & 0xF) as u8, (what >> 3 & 7) as u8))
    } else {
        None
    }
}

/// A single transfer asked of the run's devices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    /// A store.
    pub write: bool,
    /// Its bytes: 1, 2 or 4.
    pub bytes: u8,
    /// The instruction comes from another line than the one before it, and waits for that too.
    pub line: bool,
}

impl Transfer {
    /// The transfer's question, as a block asks it.
    #[must_use]
    pub const fn ask(self) -> u32 {
        ORDER | REACH | (self.write as u32) << 3 | (self.line as u32) << 4 | (self.bytes as u32) << 5
    }

    /// The transfer question `what` is for, `None` for another.
    #[must_use]
    pub const fn asked(what: u32) -> Option<Transfer> {
        if what & (REACH | 3) == ORDER | REACH {
            Some(Transfer {
                write: what >> 3 & 1 != 0,
                line: what >> 4 & 1 != 0,
                bytes: (what >> 5) as u8,
            })
        } else {
            None
        }
    }
}

/// What a transfer the devices took came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Reached {
    /// The value read, the bytes above its width 0.
    pub value: u32,
    /// The eighths the instruction waited, its line's among them: less than 2^28.
    pub wait: u32,
    /// The run ends behind the instruction.
    pub ends: bool,
}

impl Reached {
    /// The answer as a block takes it: the value, the wait from bit 32 on, then 1, or 2 where the run ends; 0 refused.
    const fn answer(self) -> i64 {
        self.value as i64 | (self.wait as i64) << 32 | (1 + self.ends as i64) << 60
    }
}

/// The frame's copy of what is ready: the number of the one line a set whose access asks for nothing ([`NONE`]: none).
#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Ready {
    /// The names, at [`Use::first`] and the set.
    pub words: [u32; WORDS],
}

impl Default for Ready {
    fn default() -> Ready {
        Ready { words: [NONE; WORDS] }
    }
}

/// The run's memory, as its blocks wait for it.
pub trait Ports {
    /// A run begins `before` eighths of a cycle into its first block's code: the times it gives count them too.
    fn starts(&mut self, before: u64) {
        let _ = before;
    }

    /// The `n` accesses `what`, a word apart from virtual address `va` on, are made in the caches' model by an instruction
    /// that has come `now` eighths of a cycle into the run: the eighths they wait. `ready` is brought up to date.
    fn waits(&mut self, what: Use, va: u32, n: u32, now: u64, ready: &mut Ready) -> u32;

    /// The cache operation `MCR p15, 0, Rd, c7, c<crm>, <opc2>` of `value` is made in the caches' model, as
    /// [`Ports::waits`] makes an access: the eighths it waits.
    fn orders(&mut self, op: (u8, u8), value: u32, now: u64, ready: &mut Ready) -> u32;

    /// The transfer `t` at virtual address `va` of `value` by the instruction at `pc`, which begins `now` eighths of a
    /// cycle into the run, made as the interpreter makes it, with its waits. `None`: nothing was done.
    fn reach(&mut self, t: Transfer, va: u32, value: u32, pc: u32, now: u64, ready: &mut Ready) -> Option<Reached> {
        let _ = (t, va, value, pc, now, ready);
        None
    }
}

/// The TI925T guest with its caches' time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cached;

impl Guest for Cached {
    const TAG: Tag = Tag {
        id: 0x43,
        name: "ti925t-cached",
    };

    type Regs = Regs;
    type Part = Ready;
    type Ports<'a> = dyn Ports + 'a;
    type Block = Block;
    /// A making's copies as data, its code little-endian.
    type Copied = crate::copies::Copied<Cached>;

    const FIELDS: &'static [FieldInfo] = &FIELDS;
    const PC: Field = <Ti925t as Guest>::PC;
    const BUDGET: Field = <Ti925t as Guest>::BUDGET;
    const COUNTERS: [Field; NCTR] = <Ti925t as Guest>::COUNTERS;
    const AGES: &'static [Field] = &[];
    const MEM: Mem = Mem::Tlb {
        offset: offset_of!(Regs, tlb) as u32,
        bits: TLB_BITS,
        page: PAGE,
        bytes: ARENA,
    };
    const ATTR: Table = Table::NONE;
    const MIRROR: Table = Table { offset: 0, len: WORDS };

    fn get(r: &Regs, fr: &Frame<Ready>, f: Field) -> i64 {
        r.field(&fr.head, f)
    }

    fn set(r: &mut Regs, fr: &mut Frame<Ready>, f: Field, v: i64) {
        r.set_field(&mut fr.head, f, v);
    }

    fn tlb(r: &Regs) -> &[TlbEntry] {
        &r.tlb
    }

    fn mirror(fr: &Frame<Ready>, i: usize) -> u32 {
        fr.guest.words.get(i).copied().unwrap_or(NONE)
    }

    /// The wait of the accesses `what` ([`Use::ask`]) from the address `a` on, `now` into the run ([`Ports::waits`]), or
    /// of the cache operation `what` ([`order`]) of the value `a` ([`Ports::orders`]). A transfer ([`Transfer::ask`])
    /// has its address and the time in `a`, low and high, and its value and its place in `now` ([`Ports::reach`]).
    fn ask(fr: &mut Frame<Ready>, p: &mut (dyn Ports + '_), a: i64, now: i64, what: u32) -> i64 {
        if let Some(t) = Transfer::asked(what) {
            let (at, value, pc) = (a as u64 >> 32, now as u32, (now as u64 >> 32) as u32);
            let r = p.reach(t, a as u32, value, pc, at, &mut fr.guest);
            return r.map_or(0, Reached::answer);
        }
        if let Some(op) = ordered(what) {
            return i64::from(p.orders(op, a as u32, now as u64, &mut fr.guest));
        }
        let (kind, n) = Use::asked(what);
        i64::from(p.waits(kind, a as u32, n, now as u64, &mut fr.guest))
    }
}

impl ArmGuest for Cached {
    const THUMB: Field = <Ti925t as ArmGuest>::THUMB;
    const UNIT: usize = <Ti925t as ArmGuest>::UNIT;

    fn regs() -> Box<Regs> {
        Regs::boxed()
    }

    #[inline(always)]
    fn exit(r: &Regs) -> (u32, bool) {
        (r.pc, r.thumb)
    }

    #[inline(always)]
    fn set_exit(r: &mut Regs, pc: u32, thumb: bool) {
        r.pc = pc;
        r.thumb = thumb;
    }

    #[inline(always)]
    fn make(src: &dyn Src, pc: u32, thumb: bool, opts: &FrontOptions) -> Result<Block, &'static str> {
        crate::ti925t::front::make_cached(src, pc, thumb, opts)
    }

    #[inline(always)]
    fn ports<'s>(p: &'s mut (dyn Ports + '_), before: u64) -> &'s mut (dyn Ports + 's) {
        p.starts(before);
        p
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
    use ngfxe_cpu_arm::{Caches, NO_LINE_READY, READY_WORDS, Ti925tCaches, Use as Of};

    /// Its fields are the TI925T's, its tag, its soft TLB and its memory's span its own, its words the model's.
    #[test]
    fn it_differs_from_the_ti925t_in_its_tag_its_tlb_its_arena_and_its_words() {
        for id in [
            Ti925t::TAG.id,
            crate::ti915t::Ti915t::TAG.id,
            crate::guest::Arm7::TAG.id,
        ] {
            assert_ne!(Cached::TAG.id, id);
        }
        let same = |(a, b): (&FieldInfo, &FieldInfo)| (a.name, a.w, a.frame) == (b.name, b.w, b.frame);
        assert!(Cached::FIELDS.iter().zip(Ti925t::FIELDS).all(same));
        let end = offset_of!(Regs, tlb) + size_of::<[TlbEntry; TLB_N]>();
        assert!(end <= size_of::<Regs>() && Cached::tlb(&Regs::boxed()).len() == TLB_N);
        let tlb = offset_of!(Regs, tlb)..end;
        assert!(Cached::FIELDS.iter().all(|f| f.frame || !tlb.contains(&f.offset)));
        assert!(Cached::MEM.fits(4) && Cached::MEM.bytes() == ARENA);
        assert_eq!(Cached::MIRROR.len, READY_WORDS);
        assert!(Cached::MIRROR.len.is_power_of_two());
        assert_eq!((LINE, NONE), (<Ti925tCaches as Caches>::LINE, NO_LINE_READY));
        for (ours, theirs) in [(Use::Fetch, Of::Fetch), (Use::Load, Of::Load), (Use::Store, Of::Store)] {
            assert_eq!(
                (ours.first() as usize, ours.sets() as usize),
                (theirs.first(), theirs.sets())
            );
            for n in [1, 4, 16] {
                assert_eq!(Use::asked(ours.ask(n)), (ours, n));
                assert_eq!(ordered(ours.ask(n)), None);
            }
        }
        for op in [(0, 0), (5, 1), (10, 4), (14, 2), (15, 7)] {
            let what = order(u32::from(op.0), u32::from(op.1));
            assert_eq!((ordered(what), Transfer::asked(what)), (Some(op), None));
        }
        for (write, bytes, line) in [(false, 1, true), (true, 2, false), (false, 4, false), (true, 4, true)] {
            let t = Transfer { write, bytes, line };
            assert_eq!((ordered(t.ask()), Transfer::asked(t.ask())), (None, Some(t)));
        }
    }
}
