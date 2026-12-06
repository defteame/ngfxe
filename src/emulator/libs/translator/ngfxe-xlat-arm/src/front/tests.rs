// SPDX-License-Identifier: MPL-2.0

//! **The front end's unit tests**: blocks made over a small code image and run on the engine's safe executor (where a
//! block ends, its exits, counts and cycles, the branches it follows, the journal). The SingleStepTests check
//! (`tests/singlestep.rs`) holds the instructions' semantics to the interpreter.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_xlat::build::ExitKind;
use ngfxe_xlat::exec::{Ctx, Executor, Safe};
use ngfxe_xlat::frame::Frame;
use ngfxe_xlat::frame::{CYCLES, NCTR, STEPS};
use ngfxe_xlat::mem::TlbEntry;

use super::{Block, MAX_INSNS, Src, Window, make};
use crate::guest::{ARENA, ARM_N, Arm7, JCAP, JENTRY, JHOP, JPAGES, JVA, PAGE, READS, Regs, THUMB_N, TLB_BITS, WRITES};

/// The wait states of the tests' code window: `seq16`, `nonseq16`, `seq32`, `nonseq32`.
pub(crate) const WS: [u8; 4] = [1, 2, 3, 5];

/// A code image as the front end reads it (the tests' [`Src`]).
#[derive(Clone, Debug, Default)]
pub(crate) struct Code {
    pub(crate) mem: BTreeMap<u32, u8>,
    pub(crate) windows: Vec<Window>,
    pub(crate) not_ok: Vec<u32>,
    pub(crate) stops: Vec<(u32, bool)>,
}

impl Code {
    fn byte(&self, a: u32) -> u8 {
        self.mem.get(&a).copied().unwrap_or(0)
    }

    /// The big-endian word at `a`.
    pub(crate) fn word(&self, a: u32) -> u32 {
        u32::from_be_bytes([self.byte(a), self.byte(a + 1), self.byte(a + 2), self.byte(a + 3)])
    }

    /// `bytes` laid at `a`.
    pub(crate) fn lay(&mut self, a: u32, bytes: &[u8]) {
        for (k, &b) in bytes.iter().enumerate() {
            self.mem.insert(a + k as u32, b);
        }
    }
}

impl Src for Code {
    fn code32(&self, pc: u32) -> u32 {
        self.word(pc)
    }

    fn code16(&self, pc: u32) -> u16 {
        u16::from_be_bytes([self.byte(pc), self.byte(pc + 1)])
    }

    fn window(&self, pc: u32) -> Option<Window> {
        self.windows.iter().copied().find(|w| w.holds(pc, 1))
    }

    fn windows(&self) -> Vec<Window> {
        self.windows.clone()
    }

    fn ok(&self, pc: u32) -> bool {
        !self.not_ok.contains(&pc)
    }

    fn stop(&self, pc: u32, thumb: bool) -> bool {
        self.stops.contains(&(pc, thumb))
    }

    fn literal(&self, a: u32) -> Option<u32> {
        (a & 3 == 0).then(|| self.word(a))
    }
}

/// Thumb halfwords from `base` in a 64 KiB window there.
pub(crate) fn thumb_code(base: u32, ops: &[u16]) -> Code {
    let mut c = Code {
        windows: vec![Window {
            base,
            end: base + 0x1_0000,
            ws: WS,
        }],
        ..Code::default()
    };
    for (k, op) in ops.iter().enumerate() {
        c.lay(base + 2 * k as u32, &op.to_be_bytes());
    }
    c
}

/// ARM words from `base` in a 64 KiB window there.
pub(crate) fn arm_code(base: u32, ops: &[u32]) -> Code {
    let mut c = Code {
        windows: vec![Window {
            base,
            end: base + 0x1_0000,
            ws: WS,
        }],
        ..Code::default()
    };
    for (k, op) in ops.iter().enumerate() {
        c.lay(base + 4 * k as u32, &op.to_be_bytes());
    }
    c
}

/// The tests' window's charges.
fn waits() -> super::Waits {
    super::Waits::of(&thumb_code(0, &[]).windows[0])
}

/// A block's run: its register file, frame, arena and exit.
pub(crate) struct Run {
    pub(crate) regs: Box<Regs>,
    pub(crate) frame: Box<Frame<()>>,
    pub(crate) mem: Vec<u8>,
    pub(crate) site: u16,
}

impl Run {
    /// Over a fresh arena, every register 0 but those of `init`.
    pub(crate) fn new(init: &[(usize, u32)]) -> Run {
        let mut regs = Regs::boxed();
        for &(i, v) in init {
            regs.r[i] = v;
        }
        let mut frame: Box<Frame<()>> = Frame::new();
        frame.head.budget = u64::MAX;
        Run {
            regs,
            frame,
            mem: vec![0u8; ARENA],
            site: 0,
        }
    }

    /// The virtual page holding `va` mapped at `phys` of the arena, written too where `write`.
    pub(crate) fn map(&mut self, va: u32, phys: usize, write: bool) {
        let page = u64::from(va & !((1 << PAGE) - 1));
        let i = ((va >> PAGE) as usize) & ((1 << TLB_BITS) - 1);
        self.regs.tlb[i] = TlbEntry {
            read: page,
            write: if write { page } else { TlbEntry::NONE },
            addend: (phys as u64).wrapping_sub(page),
        };
    }

    /// Block `b` run on the safe executor from the frame's counters at 0.
    pub(crate) fn run(&mut self, b: &Block) -> &mut Run {
        let mut e = Safe::new();
        let code = <Safe as Executor<Arm7>>::compile(&mut e, &b.func);
        for i in 0..NCTR {
            *self.frame.head.counter_mut(i) = 0;
        }
        let mut ports = ();
        self.site = <Safe as Executor<Arm7>>::run(
            &mut e,
            &code,
            &mut Ctx {
                regs: &mut self.regs,
                mem: &mut self.mem,
                frame: &mut self.frame,
                ports: &mut ports,
                writes: None,
                lookup: None,
            },
        );
        self
    }

    /// The counters with the exit's own part added, as the dispatcher hands them back.
    pub(crate) fn counts(&self, b: &Block) -> [u64; NCTR] {
        let e = &b.exits[usize::from(self.site)];
        core::array::from_fn(|i| self.frame.head.counter(i).wrapping_add(e.counts[i] as u64))
    }
}

/// A straight Thumb line to a `BX lr`: the registers, N and Z as one word, C and V, the counts and the cycles, the
/// computed exit's pc and state in the register file, the block's span.
#[test]
fn a_thumb_line_to_a_computed_exit() {
    // MOVS r0, #1; ADDS r0, #0xFF; LSLS r1, r0, #24; BX lr
    let c = thumb_code(0x2000, &[0x2001, 0x30FF, 0x0601, 0x4770]);
    let b = make(&c, 0x2000, true, false).expect("a block");
    assert_eq!(
        (b.len, b.why, b.spans.as_slice()),
        (4, "a branch", &[(0x2000, 0x2008)][..])
    );
    assert_eq!(b.dyns.len(), 1, "BX is a computed exit");
    let mut r = Run::new(&[(14, 0x2101)]);
    r.run(&b);
    let w = waits();
    let ex = &b.exits[usize::from(r.site)];
    assert_eq!((ex.kind, ex.pc), (ExitKind::End, None));
    assert_eq!(
        (r.regs.r[0], r.regs.r[1], r.regs.pc, r.regs.thumb),
        (0x100, 0, 0x2100, true)
    );
    assert_eq!(
        (r.regs.nz, r.regs.c, r.regs.v),
        (0, true, false),
        "LSLS: Z, C from bit 8"
    );
    let n = r.counts(&b);
    assert_eq!((n[STEPS], n[THUMB_N], n[ARM_N]), (4, 4, 0));
    assert_eq!(
        n[CYCLES],
        (4 * w.p16 + w.r16) as u64,
        "four prefetches and BX's refill into Thumb"
    );
}

/// ARM data processing: the shifter's leftovers in every instruction, the S forms' flags, a failed condition counting
/// the prefetch alone, a register-specified shift one more cycle.
#[test]
fn arm_data_processing_keeps_the_shifter_and_the_flags() {
    // MOVS r0, #0x80000000 (an immediate rotated: C = ARM_SIGN); ADDNE r1, r1, #1 (passes: Z clear); ORREQ r2, r2, #1
    // (fails); MOV r3, r0, LSR r4 (a register shift, r4 = 31); B . (a loop back edge)
    let ops = [0xE3B0_0102, 0x1281_1001, 0x0382_2001, 0xE1A0_3430, 0xEAFF_FFFE];
    let c = arm_code(0x4000, &ops);
    let b = make(&c, 0x4000, false, false).expect("a block");
    assert_eq!(b.len, 5);
    let mut r = Run::new(&[(1, 10), (2, 20), (4, 31)]);
    r.run(&b);
    let w = waits();
    assert_eq!(
        (r.regs.r[0], r.regs.r[1], r.regs.r[2], r.regs.r[3]),
        (0x8000_0000, 11, 20, 1)
    );
    assert_eq!(
        (r.regs.nz, r.regs.c),
        (0x8000_0000, true),
        "MOVS: N, C := shifterCarryOut's low bit"
    );
    assert_eq!(
        (r.regs.so, r.regs.sco),
        (1, 0),
        "the last shifter: r0 LSR 31 = 1, its carry bit 30 = 0"
    );
    let ex = &b.exits[usize::from(r.site)];
    assert_eq!(
        (ex.kind, ex.pc),
        (ExitKind::End, Some(0x4010)),
        "the back edge leaves, to be linked"
    );
    assert!(b.func.chains.contains(&r.site));
    let n = r.counts(&b);
    assert_eq!((n[STEPS], n[ARM_N]), (5, 5));
    assert_eq!(
        n[CYCLES],
        (5 * w.p32 + 1 + w.r32) as u64,
        "five prefetches, the register shift's 1, B's refill"
    );
}

/// A static branch into the block's own window is followed (two segments, the branch's refill counted); a `BL` pair in
/// Thumb too; a branch to a stop ends the block at a `Recheck` exit, never a link.
#[test]
fn static_branches_are_followed_but_into_a_stop() {
    // 0x6000: MOVS r0, #1; B 0x6010 / 0x6010: MOVS r1, #2; BL 0x6100 (the pair) / 0x6100: MOVS r2, #3; B 0x6200 (a stop)
    let mut c = thumb_code(0x6000, &[0x2001, 0xE005]);
    c.lay(0x6010, &[0x21, 0x02, 0xF0, 0x00, 0xF8, 0x75]);
    c.lay(0x6100, &[0x22, 0x03, 0xE0, 0x7D]);
    c.stops.push((0x6200, true));
    let b = make(&c, 0x6000, true, false).expect("a block");
    assert_eq!(b.len, 7);
    assert_eq!(b.spans, [(0x6000, 0x6004), (0x6010, 0x6016), (0x6100, 0x6104)]);
    let mut r = Run::new(&[]);
    r.run(&b);
    let ex = &b.exits[usize::from(r.site)];
    assert_eq!(
        (ex.kind, ex.pc),
        (ExitKind::Recheck, Some(0x6200)),
        "a stop: the run ends there"
    );
    assert!(!b.func.chains.contains(&r.site));
    assert_eq!((r.regs.r[0], r.regs.r[1], r.regs.r[2], r.regs.r[14]), (1, 2, 3, 0x6017));
    let w = waits();
    assert_eq!(
        r.counts(&b)[CYCLES],
        (7 * w.p16 + 3 * w.r16) as u64,
        "three refills: B, BL, B"
    );
}

/// The budget's check before every instruction but the first: a run of fewer steps than the block leaves at a `Recheck`
/// exit at the next instruction, its counts those of the steps it ran.
#[test]
fn the_budget_is_checked_before_each_instruction() {
    let c = thumb_code(0x2000, &[0x2001, 0x2102, 0x2203, 0x4770]);
    let b = make(&c, 0x2000, true, false).expect("a block");
    let mut r = Run::new(&[]);
    r.frame.head.budget = 2;
    r.run(&b);
    let ex = &b.exits[usize::from(r.site)];
    assert_eq!((ex.kind, ex.pc), (ExitKind::Recheck, Some(0x2004)));
    assert_eq!((r.regs.r[0], r.regs.r[1], r.regs.r[2]), (1, 2, 0));
    assert_eq!(r.counts(&b)[STEPS], 2);
}

/// A miss — an unmapped page, a misaligned access, a write to a page mapped for reads — leaves at the instruction's
/// side exit with the state as it found it; mapped, the same code runs through.
#[test]
fn a_miss_is_a_precise_side_exit() {
    // MOVS r0, #5; STR r0, [r1, #4]; LDR r2, [r1, #4]; BX lr
    let c = thumb_code(0x2000, &[0x2005, 0x6048, 0x684A, 0x4770]);
    let b = make(&c, 0x2000, true, false).expect("a block");
    let mut r = Run::new(&[(1, 0x3_0000), (14, 0x2001)]);
    r.run(&b);
    let ex = &b.exits[usize::from(r.site)];
    assert_eq!((ex.kind, ex.pc), (ExitKind::Side, Some(0x2002)), "the STR misses");
    assert_eq!((r.regs.r[0], r.regs.va), (5, 0x3_0004));
    assert_eq!(r.counts(&b)[STEPS], 1, "the MOVS alone ran");
    r.map(0x3_0000, 0x10_0000, false);
    r.run(&b);
    assert_eq!(
        b.exits[usize::from(r.site)].pc,
        Some(0x2002),
        "a page mapped for reads: the write misses"
    );
    r.map(0x3_0000, 0x10_0000, true);
    r.run(&b);
    assert_eq!(b.exits[usize::from(r.site)].kind, ExitKind::End);
    assert_eq!(
        (r.regs.r[2], &r.mem[0x10_0004..0x10_0008]),
        (5, &[0u8, 0, 0, 5][..]),
        "big-endian, in the arena"
    );
    let n = r.counts(&b);
    assert_eq!((n[READS], n[WRITES]), (1, 1));
    let mut r = Run::new(&[(1, 0x3_0001), (14, 0x2001)]);
    r.map(0x3_0000, 0x10_0000, true);
    r.run(&b);
    assert_eq!(
        b.exits[usize::from(r.site)].pc,
        Some(0x2002),
        "misaligned: the interpreter's"
    );
}

/// What the interpreter keeps ends the block before it, or makes none: SWI, MSR, MRS, Thumb's MUL, MULS, a stored R15,
/// an instruction not yet seen, a stop past the block's first; the window's end; the longest.
#[test]
fn the_forms_left_to_the_interpreter_end_the_block() {
    let one = |c: &Code, pc: u32, thumb: bool| make(c, pc, thumb, false).map(|b| (b.len, b.why));
    assert_eq!(
        one(&thumb_code(0, &[0x2001, 0xDF00]), 0, true).map(|x| x.0),
        Ok(1),
        "SWI"
    );
    assert!(one(&thumb_code(0, &[0xDF00]), 0, true).is_err(), "SWI first: no block");
    assert_eq!(
        one(&thumb_code(0, &[0x2001, 0x4348]), 0, true).map(|x| x.0),
        Ok(1),
        "MUL"
    );
    for op in [
        0xE129_F000u32,
        0xE10F_0000,
        0xE011_0392,
        0xE581_F000,
        0xEF00_0000,
        0xF000_0000,
    ] {
        let c = arm_code(0, &[0xE3A0_0001, op]);
        assert_eq!(one(&c, 0, false).map(|x| x.0), Ok(1), "{op:08X}");
    }
    let mut c = thumb_code(0, &[0x2001, 0x2102, 0x2203]);
    c.not_ok.push(4);
    assert_eq!(one(&c, 0, true), Ok((2, "an instruction not seen, or a landmark")));
    let mut c = thumb_code(0, &[0x2001, 0x2102, 0x2203, 0xDF00]);
    c.stops.push((2, true));
    let b = make(&c, 0, true, false).expect("a block");
    assert_eq!(
        (b.len, b.why, b.exits.last().map(|e| (e.kind, e.pc))),
        (1, "a stop", Some((ExitKind::Recheck, Some(2))))
    );
    assert_eq!(
        one(&c, 2, true).map(|x| x.0),
        Ok(2),
        "a stop is a block's first: it begins there"
    );
    let c = thumb_code(0xFFFC, &[0x2001, 0x2102]);
    let mut c2 = c.clone();
    c2.windows[0] = Window {
        base: 0,
        end: 0x1_0000,
        ws: WS,
    };
    assert_eq!(one(&c2, 0xFFFC, true), Ok((2, "the window's end")));
    let c = thumb_code(0, &[0x2001; 80]);
    assert_eq!(one(&c, 0, true), Ok((MAX_INSNS, "the block's longest")));
}

/// A conditional `BX` and a conditional `LDR pc` are conditional computed exits: taken, the block leaves there with the
/// target in the register file; not, it goes on.
#[test]
fn conditional_r15_writers_are_conditional_computed_exits() {
    // CMP r0, #0; BXEQ r1; LDRNE pc, [r2]; (MOV r3, #7: never reached); SWI
    let ops = [0xE350_0000, 0x012F_FF11, 0x1592_F000, 0xE3A0_3007, 0xEF00_0000];
    let c = arm_code(0x4000, &ops);
    let b = make(&c, 0x4000, false, false).expect("a block");
    assert_eq!((b.len, b.dyns.len()), (4, 2));
    let w = waits();
    let mut r = Run::new(&[(0, 0), (1, 0x4101)]);
    r.run(&b);
    assert_eq!(
        (r.regs.pc, r.regs.thumb, b.exits[usize::from(r.site)].kind),
        (0x4100, true, ExitKind::End)
    );
    assert_eq!(
        r.counts(&b)[CYCLES],
        (2 * w.p32 + w.r16) as u64,
        "BXEQ taken: its refill into Thumb"
    );
    let mut r = Run::new(&[(0, 1), (2, 0x5000)]);
    r.map(0x5000, 0x8000, false);
    r.mem[0x8000..0x8004].copy_from_slice(&0x4202u32.to_be_bytes());
    r.run(&b);
    assert_eq!(
        (r.regs.pc, r.regs.thumb),
        (0x4200, false),
        "LDRNE pc taken: ARMWritePC drops the low bits"
    );
    let n = r.counts(&b);
    assert_eq!(
        (n[STEPS], n[READS], n[CYCLES]),
        (3, 1, (3 * w.p32 + w.d32 + w.r32) as u64)
    );
    let mut r = Run::new(&[(0, 1), (2, 0x5000)]);
    r.map(0x5000, 0x8000, false);
    r.mem[0x8000..0x8004].copy_from_slice(&0x0090_0000u32.to_be_bytes());
    r.run(&b);
    assert_eq!(
        b.exits[usize::from(r.site)].pc,
        Some(0x4008),
        "a target in no window: the interpreter's"
    );
    assert_eq!(r.counts(&b)[STEPS], 2);
}

/// The lockstep's journal: a journaled block writes the hop's record at its top and each store's address, old value
/// and width before the store; an instruction the journal has no room for (the record's room counts as the first
/// instruction's) leaves at its side exit before it writes anything.
#[test]
fn a_journaled_block_keeps_every_old_value() {
    // STR r0, [r1]; STRB r0, [r1, #5]; BX lr
    let c = thumb_code(0x2000, &[0x6008, 0x7148, 0x4770]);
    let b = make(&c, 0x2000, true, true).expect("a block");
    let jphys = ARENA - 0x1_0000;
    let journaled = |init: &[(usize, u32)]| {
        let mut r = Run::new(init);
        r.map(0x3_0000, 0x10_0000, true);
        for p in 0..JPAGES {
            r.map(JVA + (p << PAGE), jphys + (p << PAGE) as usize, true);
        }
        r
    };
    let mut r = journaled(&[(0, 0x1122_3344), (1, 0x3_0000), (7, 0x77), (14, 0x2001)]);
    r.regs.nz = 0;
    r.regs.v = true;
    r.regs.so = 0x5050;
    r.regs.sco = u32::MAX;
    r.mem[0x10_0000..0x10_0008].copy_from_slice(&[9, 8, 7, 6, 5, 4, 3, 2]);
    r.run(&b);
    assert_eq!(
        (b.exits[usize::from(r.site)].kind, r.regs.jidx),
        (ExitKind::End, JHOP + 2)
    );
    let word = |m: &[u8], a: usize| u32::from_be_bytes([m[a], m[a + 1], m[a + 2], m[a + 3]]);
    let w = |k: usize| word(&r.mem, jphys + 4 * k);
    // the record: the key (Thumb), no steps before it, the width 0; the registers, N and Z, C and V, the shifter's
    let rec: Vec<u32> = (0..24).map(w).collect();
    assert_eq!(&rec[..4], &[0x2001, 0, 0, 0]);
    let mut regs = [0u32; 15];
    regs[0] = 0x1122_3344;
    regs[1] = 0x3_0000;
    regs[7] = 0x77;
    regs[14] = 0x2001;
    assert_eq!(&rec[4..19], &regs[..]);
    assert_eq!(&rec[19..], &[0, 2, 0x5050, u32::MAX, 0]);
    let e = |k: usize| {
        let a = jphys + (JHOP as usize + k) * JENTRY as usize;
        (word(&r.mem, a), word(&r.mem, a + 4), word(&r.mem, a + 8))
    };
    assert_eq!((e(0), e(1)), ((0x3_0000, 0x0908_0706, 4), (0x3_0005, 4, 1)));
    assert_eq!(&r.mem[0x10_0000..0x10_0008], &[0x11, 0x22, 0x33, 0x44, 5, 0x44, 3, 2]);
    // no room for the record: the side exit at the first instruction, nothing written
    let mut r = journaled(&[(1, 0x3_0000)]);
    r.regs.jidx = JCAP - JHOP + 1;
    r.run(&b);
    assert_eq!(
        (b.exits[usize::from(r.site)].kind, b.exits[usize::from(r.site)].pc),
        (ExitKind::Side, Some(0x2000))
    );
    assert_eq!((r.mem[0x10_0000], r.regs.jidx), (0, JCAP - JHOP + 1), "nothing written");
    // room for the record alone: it is written, the first store leaves at its side exit before it
    let mut r = journaled(&[(1, 0x3_0000)]);
    r.regs.jidx = JCAP - JHOP;
    r.run(&b);
    assert_eq!(
        (b.exits[usize::from(r.site)].kind, b.exits[usize::from(r.site)].pc),
        (ExitKind::Side, Some(0x2000))
    );
    let at = jphys + ((JCAP - JHOP) * JENTRY) as usize;
    assert_eq!(
        (r.mem[0x10_0000], r.regs.jidx, word(&r.mem, at), word(&r.mem, at + 8)),
        (0, JCAP, 0x2001, 0),
        "the record, no store"
    );
}

/// `PUSH`/`POP {pc}` and `STM` with the base in the list: one page, the words in order, the written-back base stored
/// where the base is not the lowest; a transfer across a page leaves at the side exit.
#[test]
fn block_transfers_word_by_word() {
    // PUSH {r0, r1, lr}; POP {r2, r3, pc}
    let c = thumb_code(0x2000, &[0xB503, 0xBD0C]);
    let b = make(&c, 0x2000, true, false).expect("a block");
    let mut r = Run::new(&[(0, 1), (1, 2), (13, 0x3_0100), (14, 0x2041)]);
    r.map(0x3_0000, 0x10_0000, true);
    r.run(&b);
    assert_eq!(
        (r.regs.r[2], r.regs.r[3], r.regs.r[13], r.regs.pc, r.regs.thumb),
        (1, 2, 0x3_0100, 0x2040, true)
    );
    let n = r.counts(&b);
    assert_eq!((n[READS], n[WRITES]), (3, 3));
    // STMIA r1!, {r0, r1}: the base not the lowest stores the written-back base
    let c = thumb_code(0x2000, &[0xC103, 0x4770]);
    let b = make(&c, 0x2000, true, false).expect("a block");
    let mut r = Run::new(&[(0, 7), (1, 0x3_0010), (14, 0x2001)]);
    r.map(0x3_0000, 0x10_0000, true);
    r.run(&b);
    assert_eq!(&r.mem[0x10_0010..0x10_0018], &[0, 0, 0, 7, 0, 3, 0, 0x18]);
    assert_eq!(r.regs.r[1], 0x3_0018);
    let mut r = Run::new(&[(0, 7), (1, 0x3_0FFC), (14, 0x2001)]);
    r.map(0x3_0000, 0x10_0000, true);
    r.map(0x3_1000, 0x10_1000, true);
    r.run(&b);
    assert_eq!(
        b.exits[usize::from(r.site)].pc,
        Some(0x2000),
        "across a page: the interpreter's"
    );
}
