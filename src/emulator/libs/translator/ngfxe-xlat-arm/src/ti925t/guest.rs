// SPDX-License-Identifier: MPL-2.0

//! The TI925T as the engine's guest: the register file ([`Regs`]) and a soft TLB over the machine's arena, every access
//! little-endian. The TLB's shape, the arena's span, the journal's place and layout and the two access counters are the
//! ARM7TDMI's ([`crate::guest`]).
//!
//! **What a block assumes**, checked by the dispatcher at a run's entry: the state (in the block's key), and N and Z
//! not both set ([`Regs::set_flags`]). No block reads or writes the CPSR's other bits or the banked registers: every
//! instruction that does is the interpreter's. The MMU's permissions and the privilege are in the TLB's entries alone,
//! so the dispatcher empties the TLB when either changes.

use core::mem::offset_of;

use ngfxe_xlat::field::{Field, FieldInfo, W};
use ngfxe_xlat::frame::{CYCLES, Frame, Head, INSTR, NCTR, STEPS};
use ngfxe_xlat::guest::{Guest, Table, Tag};
use ngfxe_xlat::mem::{Mem, TlbEntry};

pub use crate::guest::{ARENA, JCAP, JENTRY, JHOP, JPAGES, JVA, PAGE, READS, TLB_BITS, TLB_N, WRITES};

/// The frame's counter the blocks count the memory's fold in: the eighths of a cycle of their time ([`CYCLES`]) that
/// are the window's, for the core's census.
pub const FOLDS: usize = 5;

/// The register file with a soft TLB of [`TLB_N`] entries.
pub type Regs = RegsOf<TLB_N>;

/// The register file. `#[repr(C)]`: the executors reach each field at its offset. Its soft TLB of `N` entries, 24 bytes
/// each, lies inside it, so it lives boxed ([`RegsOf::boxed`]) and is never copied.
#[derive(Debug)]
#[repr(C)]
pub struct RegsOf<const N: usize> {
    /// r0–r15 of the current mode (no block reads r15).
    pub r: [u32; 16],
    /// N and Z as the result they were set from: N its bit 31, Z its being 0. Never both (only a write of the CPSR or
    /// an `MRC` to r15 sets both; the dispatcher refuses that state, [`Regs::nz_of`]).
    pub nz: u32,
    /// C.
    pub c: bool,
    /// V.
    pub v: bool,
    /// A computed exit's next instruction.
    pub pc: u32,
    /// A computed exit's state.
    pub thumb: bool,
    /// The last data access's address, a block transfer's first word's (the dispatcher fills the TLB from a miss's).
    pub va: u32,
    /// The journal entries written ([`JVA`]).
    pub jidx: u32,
    /// 1 in a run inside a node's lead (the MCU run ahead of a DSP, set back where the DSP's part ends early): every
    /// store journals its old value as the lockstep's blocks do. 0 elsewhere.
    pub lead: u32,
    /// The soft TLB ([`Mem::Tlb`]).
    pub tlb: [TlbEntry; N],
    /// The TI915T's alone from here ([`crate::ti915t`]). N and Z as a 64-bit result: [`Regs::nz`], or
    /// [`NZ_BOTH`] for both set.
    pub nzx: u64,
    /// The CPSR's bits 27-0 but T: the mode and the interrupt masks, which a block's `MSR` moves.
    pub psr: u32,
    /// The masks (I, F) of the interrupt lines that are up: a block that would clear one leaves before.
    pub held: u32,
    /// The cache operations the blocks ran.
    pub caches: u32,
}

/// N and Z both set, as [`Regs::nzx`] holds them.
pub const NZ_BOTH: u64 = 0x1_8000_0000;

impl<const N: usize> Default for RegsOf<N> {
    /// Every register 0, N and Z clear, the TLB empty. Build it only boxed: its TLB passes the stack-size lints' 16 KiB
    /// threshold.
    #[allow(clippy::large_stack_frames, clippy::large_stack_arrays)]
    fn default() -> RegsOf<N> {
        RegsOf {
            r: [0; 16],
            nz: 1,
            c: false,
            v: false,
            pc: 0,
            thumb: false,
            va: 0,
            jidx: 0,
            lead: 0,
            tlb: [TlbEntry::EMPTY; N],
            nzx: 1,
            psr: 0,
            held: 0,
            caches: 0,
        }
    }
}

impl<const N: usize> RegsOf<N> {
    /// A register file as [`RegsOf::default`] makes it, on the heap. Never inlined: the stack it takes would be its
    /// caller's, who would touch all of it at each call.
    #[must_use]
    #[inline(never)]
    #[allow(clippy::large_stack_frames)]
    pub fn boxed() -> alloc::boxed::Box<RegsOf<N>> {
        alloc::boxed::Box::default()
    }

    /// The result word of a CPSR's N and Z ([`Regs::nz`], the ARM7TDMI's); `None` for both set.
    #[must_use]
    pub const fn nz_of(cpsr: u32) -> Option<u32> {
        crate::guest::Regs::nz_of(cpsr)
    }

    /// The flags as the CPSR's bits 31–28.
    #[must_use]
    pub const fn flags(&self) -> u32 {
        (self.nz & 0x8000_0000) | ((self.nz == 0) as u32) << 30 | (self.c as u32) << 29 | (self.v as u32) << 28
    }

    /// The TI915T's flags as the CPSR's bits 31-28.
    #[must_use]
    pub const fn flags_x(&self) -> u32 {
        let z = self.nzx == 0 || self.nzx >> 32 != 0;
        (self.nzx as u32 & 0x8000_0000) | (z as u32) << 30 | (self.c as u32) << 29 | (self.v as u32) << 28
    }

    /// Takes the flags of `cpsr` as the TI915T's blocks hold them.
    pub fn set_flags_x(&mut self, cpsr: u32) {
        self.nzx = match cpsr >> 30 {
            3 => NZ_BOTH,
            2 => 0x8000_0000,
            1 => 0,
            _ => 1,
        };
        self.c = cpsr & (1 << 29) != 0;
        self.v = cpsr & (1 << 28) != 0;
    }

    /// Takes the flags of `cpsr` (`false`, nothing taken, where N and Z are both set).
    pub fn set_flags(&mut self, cpsr: u32) -> bool {
        let Some(nz) = Self::nz_of(cpsr) else {
            return false;
        };
        self.nz = nz;
        self.c = cpsr & (1 << 29) != 0;
        self.v = cpsr & (1 << 28) != 0;
        true
    }

    /// Field `f` of the file and of the frame's head `h` ([`Guest::get`]).
    pub(crate) fn field(&self, h: &Head, f: Field) -> i64 {
        match f.index() {
            i @ 0..=15 => i64::from(self.r[i]),
            16 => i64::from(self.nz),
            17 => i64::from(self.c),
            18 => i64::from(self.v),
            19 => i64::from(self.pc),
            20 => i64::from(self.thumb),
            21 => i64::from(self.va),
            22 => i64::from(self.jidx),
            i @ 23..=29 => h.slot(i - 23) as i64,
            30 => i64::from(self.lead),
            31 => self.nzx as i64,
            32 => i64::from(self.psr),
            33 => i64::from(self.held),
            34 => i64::from(self.caches),
            _ => 0,
        }
    }

    /// Sets it ([`Guest::set`]).
    pub(crate) fn set_field(&mut self, h: &mut Head, f: Field, v: i64) {
        match f.index() {
            i @ 0..=15 => self.r[i] = v as u32,
            16 => self.nz = v as u32,
            17 => self.c = v != 0,
            18 => self.v = v != 0,
            19 => self.pc = v as u32,
            20 => self.thumb = v != 0,
            21 => self.va = v as u32,
            22 => self.jidx = v as u32,
            i @ 23..=29 => *h.slot_mut(i - 23) = v as u64,
            30 => self.lead = v as u32,
            31 => self.nzx = v as u64,
            32 => self.psr = v as u32,
            33 => self.held = v as u32,
            34 => self.caches = v as u32,
            _ => {}
        }
    }
}

/// r0–r15.
pub const R: [Field; 16] = crate::guest::R;
/// N and Z, as their result ([`Regs::nz`]).
pub const FNZ: Field = Field::new(16);
/// C.
pub const FC: Field = Field::new(17);
/// V.
pub const FV: Field = Field::new(18);
/// A computed exit's pc.
pub const PC: Field = Field::new(19);
/// A computed exit's state.
pub const THUMB: Field = Field::new(20);
/// The last data access's address.
pub const VA: Field = Field::new(21);
/// The lockstep's journal index.
pub const JIDX: Field = Field::new(22);
/// The frame's budget.
pub const BUDGET: Field = Field::new(23);
/// The frame's counters: steps (the instructions), one no block counts, the time in eighths of a cycle (the budget's),
/// the data reads, the data writes, the memory's fold in that time ([`FOLDS`]).
pub const COUNTERS: [Field; NCTR] = [
    Field::new(24),
    Field::new(25),
    Field::new(26),
    Field::new(27),
    Field::new(28),
    Field::new(29),
];
/// A lead run ([`Regs::lead`]).
pub const LEAD: Field = Field::new(30);
/// N and Z as [`Regs::nzx`] holds them: the TI915T's blocks' alone, as the next three.
pub const FNZX: Field = Field::new(31);
/// [`Regs::psr`].
pub const PSR: Field = Field::new(32);
/// [`Regs::held`].
pub const HELD: Field = Field::new(33);
/// [`Regs::caches`].
pub const CACHES: Field = Field::new(34);
/// The fields.
pub const NF: usize = 35;

/// The field table.
pub const FIELDS: [FieldInfo; NF] = fields::<TLB_N>();

/// The field table of the register file with a soft TLB of `N` entries.
pub(crate) const fn fields<const N: usize>() -> [FieldInfo; NF] {
    let r0 = offset_of!(RegsOf<N>, r);
    [
        FieldInfo::reg("r0", r0, W::B32),
        FieldInfo::reg("r1", r0 + 4, W::B32),
        FieldInfo::reg("r2", r0 + 8, W::B32),
        FieldInfo::reg("r3", r0 + 12, W::B32),
        FieldInfo::reg("r4", r0 + 16, W::B32),
        FieldInfo::reg("r5", r0 + 20, W::B32),
        FieldInfo::reg("r6", r0 + 24, W::B32),
        FieldInfo::reg("r7", r0 + 28, W::B32),
        FieldInfo::reg("r8", r0 + 32, W::B32),
        FieldInfo::reg("r9", r0 + 36, W::B32),
        FieldInfo::reg("r10", r0 + 40, W::B32),
        FieldInfo::reg("r11", r0 + 44, W::B32),
        FieldInfo::reg("r12", r0 + 48, W::B32),
        FieldInfo::reg("sp", r0 + 52, W::B32),
        FieldInfo::reg("lr", r0 + 56, W::B32),
        FieldInfo::reg("r15", r0 + 60, W::B32),
        FieldInfo::reg("nz", offset_of!(RegsOf<N>, nz), W::B32),
        FieldInfo::reg("c", offset_of!(RegsOf<N>, c), W::B1),
        FieldInfo::reg("v", offset_of!(RegsOf<N>, v), W::B1),
        FieldInfo::reg("exit pc", offset_of!(RegsOf<N>, pc), W::B32),
        FieldInfo::reg("exit thumb", offset_of!(RegsOf<N>, thumb), W::B1),
        FieldInfo::reg("va", offset_of!(RegsOf<N>, va), W::B32),
        FieldInfo::reg("jidx", offset_of!(RegsOf<N>, jidx), W::B32),
        FieldInfo::slot("frame budget", offset_of!(Head, budget)),
        FieldInfo::slot("frame steps", Head::counter_offset(STEPS)),
        FieldInfo::slot("frame counter 1", Head::counter_offset(INSTR)),
        FieldInfo::slot("frame eighths", Head::counter_offset(CYCLES)),
        FieldInfo::slot("frame reads", Head::counter_offset(READS)),
        FieldInfo::slot("frame writes", Head::counter_offset(WRITES)),
        FieldInfo::slot("frame folds", Head::counter_offset(FOLDS)),
        FieldInfo::reg("lead", offset_of!(RegsOf<N>, lead), W::B32),
        FieldInfo::reg("nzx", offset_of!(RegsOf<N>, nzx), W::B64),
        FieldInfo::reg("psr", offset_of!(RegsOf<N>, psr), W::B32),
        FieldInfo::reg("held", offset_of!(RegsOf<N>, held), W::B32),
        FieldInfo::reg("caches", offset_of!(RegsOf<N>, caches), W::B32),
    ]
}

/// The TI925T guest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ti925t;

impl Guest for Ti925t {
    const TAG: Tag = Tag {
        id: 0x54,
        name: "ti925t",
    };

    type Regs = Regs;
    type Part = ();
    type Ports<'a> = ();
    type Block = crate::front::Block;
    /// A making's copies as data, its code little-endian.
    type Copied = crate::copies::Copied<Ti925t>;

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
        r.field(&fr.head, f)
    }

    fn set(r: &mut Regs, fr: &mut Frame<()>, f: Field, v: i64) {
        r.set_field(&mut fr.head, f, v);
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
            let base = if a.frame { size_of::<Head>() } else { size_of::<Regs>() };
            assert!(a.offset + size(a) <= base, "{} lies in its base", a.name);
            let tlb = offset_of!(Regs, tlb);
            assert!(
                a.frame || a.offset + size(a) <= tlb || a.offset >= tlb + size_of::<[TlbEntry; TLB_N]>(),
                "{} lies outside the TLB",
                a.name
            );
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
        let name = |f: Field| FIELDS[f.index()].name;
        assert_eq!(
            [FNZ, FC, FV, PC, THUMB, VA, JIDX, LEAD].map(name),
            ["nz", "c", "v", "exit pc", "exit thumb", "va", "jidx", "lead"]
        );
        assert_eq!((name(R[0]), name(R[13]), name(R[14])), ("r0", "sp", "lr"));
        assert_eq!(
            (
                name(BUDGET),
                name(COUNTERS[STEPS]),
                name(COUNTERS[READS]),
                name(COUNTERS[WRITES])
            ),
            ("frame budget", "frame steps", "frame reads", "frame writes")
        );
        assert!(Ti925t::MEM.fits(4) && Ti925t::MEM.bytes() == ARENA);
        assert_ne!(Ti925t::TAG.id, crate::guest::Arm7::TAG.id);
    }

    /// The safe executor's loads and stores: each field to its own place and back, no other changed.
    #[test]
    fn get_and_set_reach_every_field() {
        let mut r = Regs::boxed();
        let mut fr: alloc::boxed::Box<Frame<()>> = Frame::new();
        let value = |i: usize| {
            if FIELDS[i].w == W::B1 {
                1
            } else {
                0x1234_5678 + i as i64
            }
        };
        for i in 0..NF {
            Ti925t::set(&mut r, &mut fr, Field::new(i as u8), value(i));
        }
        for (i, info) in FIELDS.iter().enumerate() {
            assert_eq!(Ti925t::get(&r, &fr, Field::new(i as u8)), value(i), "{}", info.name);
        }
        assert_eq!(
            (r.r[13], r.nz, r.c, r.v, r.pc, r.thumb, r.va, r.jidx),
            (
                0x1234_5685,
                0x1234_5688,
                true,
                true,
                0x1234_568B,
                true,
                0x1234_568D,
                0x1234_568E
            )
        );
        let h = &fr.head;
        assert_eq!(
            (h.budget, h.counters[STEPS], h.counters[READS], h.counters[WRITES]),
            (0x1234_568F, 0x1234_5690, 0x1234_5693, 0x1234_5694)
        );
        assert_eq!(r.lead, 0x1234_5696);
    }

    /// N and Z as one word: each of the three states round-trips through the CPSR's bits, whatever the CPSR's others;
    /// both set is refused and nothing taken.
    #[test]
    fn n_and_z_are_one_result_word() {
        let mut r = Regs::boxed();
        for (cpsr, nz) in [(0x4000_0000u32, 0u32), (0, 1), (0x8000_0000, 0x8000_0000)] {
            for cv in [0, 0x1000_0000, 0x2000_0000, 0x3000_0000] {
                assert!(r.set_flags(cpsr | cv | 0x0FFF_FFD3));
                assert_eq!((r.nz, r.flags()), (nz, cpsr | cv));
            }
        }
        assert!(!r.set_flags(0xC000_0000));
        assert_eq!(
            (r.nz, r.c, r.v),
            (0x8000_0000, true, true),
            "a refused state takes nothing"
        );
    }
}
