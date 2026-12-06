// SPDX-License-Identifier: MPL-2.0

//! The ARM7TDMI as the engine's guest: the register file ([`Regs`]) and a soft TLB over the MCU's arena
//! (`ngfxe_emu_bus::Stores::make_arena`), every access big-endian.
//!
//! **The CPSR's other bits are a block's assumptions**, checked by the dispatcher at a run's entry and never read by a
//! block: the state (in the block's key), bits 27–8 zero (no translated instruction sets them; mGBA's flag setters
//! clear 27–24), the mode, I, F and the banked registers (every instruction that reads or switches them is the
//! interpreter's). So a block's key is its pc and state alone.

use core::mem::offset_of;

use ngfxe_xlat::field::{Field, FieldInfo, W};
use ngfxe_xlat::frame::{CYCLES, Frame, Head, INSTR, NCTR, STEPS};
use ngfxe_xlat::guest::{Guest, Table, Tag};
use ngfxe_xlat::mem::{Mem, TlbEntry};

/// The soft TLB's entries, as a power of two (direct-mapped).
pub const TLB_BITS: u8 = 10;
/// Its entries.
pub const TLB_N: usize = 1 << TLB_BITS;
/// Its page, as a power of two (also the code pages' granule).
pub const PAGE: u8 = 12;
/// The arena's span, every access's offset masked to it: the UPP's 16 MiB NOR and 3 MiB of RAM. A machine whose arena
/// is another span runs no block.
pub const ARENA: usize = 1 << 25;

/// The lockstep's journal, at this address + 16 × [`Regs::jidx`]: each store's address, old value and width before
/// the store, and a hop's record at a block's top ([`JHOP`]). The dispatcher maps its pages in the TLB; the machine's
/// map never holds them (its decode ends at 256 MiB).
pub const JVA: u32 = 0xFFF0_0000;
/// The journal's pages.
pub const JPAGES: u32 = 8;
/// A journal entry's bytes: address, old value, width, padding (big-endian words).
pub const JENTRY: u32 = 16;
/// The entries the journal holds.
pub const JCAP: u32 = (JPAGES << PAGE) / JENTRY;
/// A hop's record: the journal entries a journaled block writes at its top, so the lockstep checks every hop of a
/// chained run. Its 24 words: the block's key, the run's steps before it, a width of 0 (a write's entry has 1, 2 or
/// 4), 0; then r0–r14, N and Z's word, C and V (C bit 0, V bit 1), `shifterOperand`, `shifterCarryOut`, 0.
pub const JHOP: u32 = 6;

/// The register file. `#[repr(C)]`: the executors reach each field at its offset. Its 24 KiB soft TLB lies inside it,
/// so it lives boxed ([`Regs::boxed`]) and is never copied.
#[derive(Debug)]
#[repr(C)]
pub struct Regs {
    /// r0–r15 of the current mode (no block reads r15).
    pub r: [u32; 16],
    /// N and Z as the result they were set from: N its bit 31, Z its being 0. Never both (only an MSR sets both; the
    /// dispatcher refuses that state, [`Regs::nz_of`]).
    pub nz: u32,
    /// C.
    pub c: bool,
    /// V.
    pub v: bool,
    /// mGBA's `shifterOperand`.
    pub so: u32,
    /// mGBA's `shifterCarryOut` (an `i32` there: 0, 1 or −1).
    pub sco: u32,
    /// A computed exit's next instruction.
    pub pc: u32,
    /// A computed exit's state.
    pub thumb: bool,
    /// The last data access's address (the dispatcher fills the TLB from a miss's).
    pub va: u32,
    /// The journal entries written ([`JVA`]).
    pub jidx: u32,
    /// The soft TLB ([`Mem::Tlb`]).
    pub tlb: [TlbEntry; TLB_N],
}

impl Default for Regs {
    /// Every register 0, N and Z clear, the TLB empty. Build it only boxed: its 24 KiB passes the stack-size lints'
    /// 16 KiB threshold.
    #[allow(clippy::large_stack_frames, clippy::large_stack_arrays)]
    fn default() -> Regs {
        Regs {
            r: [0; 16],
            nz: 1,
            c: false,
            v: false,
            so: 0,
            sco: 0,
            pc: 0,
            thumb: false,
            va: 0,
            jidx: 0,
            tlb: [TlbEntry::EMPTY; TLB_N],
        }
    }
}

impl Regs {
    /// A register file as [`Regs::default`] makes it, on the heap.
    #[must_use]
    #[allow(clippy::large_stack_frames)]
    pub fn boxed() -> alloc::boxed::Box<Regs> {
        alloc::boxed::Box::default()
    }

    /// The result word of a CPSR's N and Z ([`Regs::nz`]); `None` for both set.
    #[must_use]
    pub const fn nz_of(cpsr: u32) -> Option<u32> {
        match (cpsr & (1 << 31) != 0, cpsr & (1 << 30) != 0) {
            (false, true) => Some(0),
            (false, false) => Some(1),
            (true, false) => Some(0x8000_0000),
            (true, true) => None,
        }
    }

    /// The flags as the CPSR's bits 31–28.
    #[must_use]
    pub const fn flags(&self) -> u32 {
        (self.nz & 0x8000_0000) | ((self.nz == 0) as u32) << 30 | (self.c as u32) << 29 | (self.v as u32) << 28
    }

    /// Takes the flags of `cpsr` (`false`, nothing taken, where N and Z are both set).
    pub fn set_flags(&mut self, cpsr: u32) -> bool {
        let Some(nz) = Regs::nz_of(cpsr) else {
            return false;
        };
        self.nz = nz;
        self.c = cpsr & (1 << 29) != 0;
        self.v = cpsr & (1 << 28) != 0;
        true
    }
}

/// r0–r15.
pub const R: [Field; 16] = {
    let mut r = [Field::new(0); 16];
    let mut i = 0;
    while i < 16 {
        r[i] = Field::new(i as u8);
        i += 1;
    }
    r
};
/// N and Z, as their result ([`Regs::nz`]).
pub const FNZ: Field = Field::new(16);
/// C.
pub const FC: Field = Field::new(17);
/// V.
pub const FV: Field = Field::new(18);
/// `shifterOperand`.
pub const SO: Field = Field::new(19);
/// `shifterCarryOut`.
pub const SCO: Field = Field::new(20);
/// A computed exit's pc.
pub const PC: Field = Field::new(21);
/// A computed exit's state.
pub const THUMB: Field = Field::new(22);
/// The last data access's address.
pub const VA: Field = Field::new(23);
/// The lockstep's journal index.
pub const JIDX: Field = Field::new(24);
/// The frame's budget.
pub const BUDGET: Field = Field::new(25);
/// The frame's counters: steps, ARM instructions, cycles, the view's reads, its writes, Thumb instructions.
pub const COUNTERS: [Field; NCTR] = [
    Field::new(26),
    Field::new(27),
    Field::new(28),
    Field::new(29),
    Field::new(30),
    Field::new(31),
];
/// The fields.
pub const NF: usize = 32;

/// Counter: ARM instructions (the tripwire's `n_arm`; Thumb's are [`THUMB_N`]).
pub const ARM_N: usize = INSTR;
/// Counter: the view's reads, as the tripwire counts them.
pub const READS: usize = 3;
/// Counter: the view's writes.
pub const WRITES: usize = 4;
/// Counter: Thumb instructions (the tripwire's `n_thumb`).
pub const THUMB_N: usize = 5;

const R0: usize = offset_of!(Regs, r);

/// The field table.
pub const FIELDS: [FieldInfo; NF] = [
    FieldInfo::reg("r0", R0, W::B32),
    FieldInfo::reg("r1", R0 + 4, W::B32),
    FieldInfo::reg("r2", R0 + 8, W::B32),
    FieldInfo::reg("r3", R0 + 12, W::B32),
    FieldInfo::reg("r4", R0 + 16, W::B32),
    FieldInfo::reg("r5", R0 + 20, W::B32),
    FieldInfo::reg("r6", R0 + 24, W::B32),
    FieldInfo::reg("r7", R0 + 28, W::B32),
    FieldInfo::reg("r8", R0 + 32, W::B32),
    FieldInfo::reg("r9", R0 + 36, W::B32),
    FieldInfo::reg("r10", R0 + 40, W::B32),
    FieldInfo::reg("r11", R0 + 44, W::B32),
    FieldInfo::reg("r12", R0 + 48, W::B32),
    FieldInfo::reg("sp", R0 + 52, W::B32),
    FieldInfo::reg("lr", R0 + 56, W::B32),
    FieldInfo::reg("r15", R0 + 60, W::B32),
    FieldInfo::reg("nz", offset_of!(Regs, nz), W::B32),
    FieldInfo::reg("c", offset_of!(Regs, c), W::B1),
    FieldInfo::reg("v", offset_of!(Regs, v), W::B1),
    FieldInfo::reg("shifterOperand", offset_of!(Regs, so), W::B32),
    FieldInfo::reg("shifterCarryOut", offset_of!(Regs, sco), W::B32),
    FieldInfo::reg("exit pc", offset_of!(Regs, pc), W::B32),
    FieldInfo::reg("exit thumb", offset_of!(Regs, thumb), W::B1),
    FieldInfo::reg("va", offset_of!(Regs, va), W::B32),
    FieldInfo::reg("jidx", offset_of!(Regs, jidx), W::B32),
    FieldInfo::slot("frame budget", offset_of!(Head, budget)),
    FieldInfo::slot("frame steps", Head::counter_offset(STEPS)),
    FieldInfo::slot("frame arm", Head::counter_offset(ARM_N)),
    FieldInfo::slot("frame cycles", Head::counter_offset(CYCLES)),
    FieldInfo::slot("frame reads", Head::counter_offset(READS)),
    FieldInfo::slot("frame writes", Head::counter_offset(WRITES)),
    FieldInfo::slot("frame thumb", Head::counter_offset(THUMB_N)),
];

/// The ARM7TDMI guest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arm7;

impl Guest for Arm7 {
    const TAG: Tag = Tag {
        id: 0x41,
        name: "arm7tdmi",
    };

    type Regs = Regs;
    type Part = ();
    type Ports<'a> = ();
    type Block = crate::front::Block;
    /// A making's copies as data (the browser's second worker makes the MCU's blocks).
    type Copied = crate::copies::Copied;

    const FIELDS: &'static [FieldInfo] = &FIELDS;
    const PC: Field = PC;
    const BUDGET: Field = BUDGET;
    const COUNTERS: [Field; NCTR] = COUNTERS;
    const AGES: &'static [Field] = &[];
    const MEM: Mem = Mem::Tlb {
        offset: offset_of!(Regs, tlb) as u32,
        bits: TLB_BITS,
        page: PAGE,
        bytes: ARENA,
    };
    const ATTR: Table = Table::NONE;
    const MIRROR: Table = Table::NONE;

    fn get(r: &Regs, fr: &Frame<()>, f: Field) -> i64 {
        let h = &fr.head;
        match f.index() {
            i @ 0..=15 => i64::from(r.r[i]),
            16 => i64::from(r.nz),
            17 => i64::from(r.c),
            18 => i64::from(r.v),
            19 => i64::from(r.so),
            20 => i64::from(r.sco),
            21 => i64::from(r.pc),
            22 => i64::from(r.thumb),
            23 => i64::from(r.va),
            24 => i64::from(r.jidx),
            i @ 25..=31 => h.slot(i - 25) as i64,
            _ => 0,
        }
    }

    fn set(r: &mut Regs, fr: &mut Frame<()>, f: Field, v: i64) {
        let h = &mut fr.head;
        match f.index() {
            i @ 0..=15 => r.r[i] = v as u32,
            16 => r.nz = v as u32,
            17 => r.c = v != 0,
            18 => r.v = v != 0,
            19 => r.so = v as u32,
            20 => r.sco = v as u32,
            21 => r.pc = v as u32,
            22 => r.thumb = v != 0,
            23 => r.va = v as u32,
            24 => r.jidx = v as u32,
            i @ 25..=31 => *h.slot_mut(i - 25) = v as u64,
            _ => {}
        }
    }

    fn tlb(r: &Regs) -> &[TlbEntry] {
        &r.tlb
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every field's place is its own: no two overlap, each lies in its base, the table's order is the constants'.
    #[test]
    fn the_field_table_is_the_register_file() {
        let size = |f: &FieldInfo| f.w.bytes() as usize;
        for (i, a) in FIELDS.iter().enumerate() {
            let base = if a.frame {
                size_of::<Head>()
            } else {
                offset_of!(Regs, tlb)
            };
            assert!(a.offset + size(a) <= base, "{} lies in its base", a.name);
            for b in &FIELDS[i + 1..] {
                if a.frame == b.frame {
                    assert!(
                        a.offset + size(a) <= b.offset || b.offset + size(b) <= a.offset,
                        "{} {}",
                        a.name,
                        b.name
                    );
                }
            }
        }
        let names = |f: Field| FIELDS[f.index()].name;
        assert_eq!(
            [
                names(FNZ),
                names(FC),
                names(FV),
                names(SO),
                names(SCO),
                names(PC),
                names(THUMB),
                names(VA),
                names(JIDX)
            ],
            [
                "nz",
                "c",
                "v",
                "shifterOperand",
                "shifterCarryOut",
                "exit pc",
                "exit thumb",
                "va",
                "jidx"
            ]
        );
        assert_eq!(
            (names(BUDGET), names(COUNTERS[0]), names(COUNTERS[5])),
            ("frame budget", "frame steps", "frame thumb")
        );
        assert!(Arm7::MEM.fits(4) && Arm7::MEM.bytes() == ARENA);
        assert_eq!(JCAP, 2048);
    }

    /// The safe executor's loads and stores: each field to its own place and back.
    #[test]
    fn get_and_set_reach_every_field() {
        let mut r = Regs::boxed();
        let mut fr: alloc::boxed::Box<Frame<()>> = Frame::new();
        for (i, info) in FIELDS.iter().enumerate() {
            let f = Field::new(i as u8);
            let v = if info.w == W::B1 { 1 } else { 0x1234_5678 + i as i64 };
            Arm7::set(&mut r, &mut fr, f, v);
            assert_eq!(Arm7::get(&r, &fr, f), v, "{}", info.name);
        }
        assert_eq!(
            (r.r[13], r.pc, fr.head.counters[STEPS], fr.head.counters[THUMB_N]),
            (0x1234_5685, 0x1234_568D, 0x1234_5692, 0x1234_5697)
        );
    }

    /// N and Z as one word: each of the three states round-trips through the CPSR's bits; both set is refused.
    #[test]
    fn n_and_z_are_one_result_word() {
        let mut r = Regs::boxed();
        for (cpsr, nz) in [(0x4000_0000u32, 0u32), (0, 1), (0x8000_0000, 0x8000_0000)] {
            for cv in [0, 0x1000_0000, 0x2000_0000, 0x3000_0000] {
                assert!(r.set_flags(cpsr | cv | 0x13));
                assert_eq!((r.nz, r.flags()), (nz, cpsr | cv));
            }
        }
        assert!(!r.set_flags(0xC000_0000));
        assert_eq!(Regs::nz_of(0xC000_0000), None);
    }
}
