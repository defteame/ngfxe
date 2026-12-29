// SPDX-License-Identifier: MPL-2.0

//! **The front end's unit tests**: blocks made over a small little-endian code image and run on the engine's safe
//! executor (where a block ends, its exits and counts, the branches it follows, its options, the journal). The
//! SingleStepTests check (`tests/singlestep_ti925t.rs`) holds the instructions' semantics to the interpreter.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_xlat::build::{ExitKind, ExitSite};
use ngfxe_xlat::exec::{Ctx, Executor, Safe};
use ngfxe_xlat::frame::{CYCLES, Frame, INSTR, NCTR, STEPS};
use ngfxe_xlat::ir::Inst;
use ngfxe_xlat::mem::TlbEntry;

use super::{Block, Core, FrontOptions, MAX_INSNS, ResumeSite, Src, Window, make_cached, make_status, make_with};
use crate::ti925t::guest::{
    ARENA, FOLDS, JCAP, JENTRY, JHOP, JPAGES, JVA, PAGE, READS, Regs, TLB_BITS, Ti925t, WRITES,
};

/// A code image as the front end reads it.
#[derive(Clone, Debug, Default)]
struct Code {
    mem: BTreeMap<u32, u8>,
    windows: Vec<Window>,
    not_ok: Vec<u32>,
    /// Words the source does not hold as plain memory ([`Src::literal`]).
    unread: Vec<u32>,
    stops: Vec<(u32, bool)>,
    entries: Vec<(u32, bool)>,
    /// The places that read a device ([`Src::far`]).
    far: Vec<u32>,
}

impl Code {
    fn byte(&self, a: u32) -> u8 {
        self.mem.get(&a).copied().unwrap_or(0)
    }

    fn lay16(&mut self, a: u32, ops: &[u16]) {
        for (k, b) in ops.iter().flat_map(|op| op.to_le_bytes()).enumerate() {
            self.mem.insert(a + k as u32, b);
        }
    }

    fn lay32(&mut self, a: u32, ops: &[u32]) {
        for (k, b) in ops.iter().flat_map(|op| op.to_le_bytes()).enumerate() {
            self.mem.insert(a + k as u32, b);
        }
    }
}

impl Src for Code {
    fn code32(&self, pc: u32) -> u32 {
        u32::from_le_bytes(core::array::from_fn(|k| self.byte(pc + k as u32)))
    }

    fn code16(&self, pc: u32) -> u16 {
        u16::from_le_bytes(core::array::from_fn(|k| self.byte(pc + k as u32)))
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

    fn entry(&self, pc: u32, thumb: bool) -> bool {
        self.entries.contains(&(pc, thumb))
    }

    fn far(&self, pc: u32) -> bool {
        self.far.contains(&pc)
    }

    fn literal(&self, a: u32) -> Option<u32> {
        (!self.unread.contains(&(a & !3))).then(|| self.code32(a))
    }
}

/// No code in a 64 KiB window at `base`: its fold one eighth of a cycle an instruction (`ws[0]`), its other wait states
/// anything (nothing reads them).
fn window(base: u32) -> Code {
    Code {
        windows: vec![Window {
            base,
            end: base + 0x1_0000,
            ws: [1, 2, 3, 5],
        }],
        ..Code::default()
    }
}

/// Thumb halfwords from `base` in a 64 KiB window there.
fn thumb_code(base: u32, ops: &[u16]) -> Code {
    let mut c = window(base);
    c.lay16(base, ops);
    c
}

/// ARM words from `base` in a 64 KiB window there.
fn arm_code(base: u32, ops: &[u32]) -> Code {
    let mut c = window(base);
    c.lay32(base, ops);
    c
}

/// The block at `pc` with the default options.
fn make(c: &Code, pc: u32, thumb: bool) -> Block {
    make_with(c, pc, thumb, &FrontOptions::default()).expect("a block")
}

/// A block's run: its register file, frame, arena and exit.
struct Run {
    regs: Box<Regs>,
    frame: Box<Frame<()>>,
    mem: Vec<u8>,
    budget: u64,
    site: u16,
}

impl Run {
    /// Over a fresh arena, every register 0 but those of `init`.
    fn new(init: &[(usize, u32)]) -> Run {
        let mut regs = Regs::boxed();
        for &(i, v) in init {
            regs.r[i] = v;
        }
        Run {
            regs,
            frame: Frame::new(),
            mem: vec![0u8; ARENA],
            budget: 1 << 32,
            site: 0,
        }
    }

    /// The page holding `va` mapped at `phys` of the arena, written too where `write`.
    fn map(&mut self, va: u32, phys: usize, write: bool) {
        let page = u64::from(va & !((1 << PAGE) - 1));
        let i = ((va >> PAGE) as usize) & ((1 << TLB_BITS) - 1);
        self.regs.tlb[i] = TlbEntry {
            read: page,
            write: if write { page } else { TlbEntry::NONE },
            addend: (phys as u64).wrapping_sub(page),
        };
    }

    /// Block `b` run on the safe executor from its start, or from a resume point: the exit it left at, and the counters
    /// as a dispatcher hands them back.
    fn run<'b>(&mut self, b: &'b Block, from: Option<&ResumeSite>) -> (&'b ExitSite, [u64; NCTR]) {
        let owed = from.map_or([0; NCTR], |r| r.counts);
        let mut e = Safe::new();
        let code = <Safe as Executor<Ti925t>>::compile(&mut e, &b.func);
        self.frame.head.start_run(
            self.budget + owed[CYCLES] as u64,
            u64::MAX,
            from.map_or(0, |r| u64::from(r.entry)),
        );
        self.site = <Safe as Executor<Ti925t>>::run(
            &mut e,
            &code,
            &mut Ctx {
                regs: &mut self.regs,
                mem: &mut self.mem,
                frame: &mut self.frame,
                ports: &mut (),
                writes: None,
                lookup: None,
            },
        );
        let ex = &b.exits[usize::from(self.site)];
        let n = core::array::from_fn(|i| self.frame.head.counter(i).wrapping_add((ex.counts[i] - owed[i]) as u64));
        (ex, n)
    }

    /// The little-endian word at `a` of the arena.
    fn word(&self, a: usize) -> u32 {
        u32::from_le_bytes([self.mem[a], self.mem[a + 1], self.mem[a + 2], self.mem[a + 3]])
    }
}

/// A straight Thumb line to a `BX lr`: the registers, N and Z as one word, C and V, the steps and their eighths counted
/// (the fold apart too), the computed exit's pc and state in the register file, the block's span.
#[test]
fn a_thumb_line_to_a_computed_exit() {
    // MOVS r0, #1; ADDS r0, #0xFF; LSLS r1, r0, #24; BX lr
    let b = make(&thumb_code(0x2000, &[0x2001, 0x30FF, 0x0601, 0x4770]), 0x2000, true);
    assert_eq!(
        (b.len, b.why, b.spans.as_slice()),
        (4, "a branch", &[(0x2000, 0x2008)][..])
    );
    assert_eq!(b.dyns.len(), 1, "BX is a computed exit");
    let mut r = Run::new(&[(14, 0x2100)]);
    r.regs.v = true;
    let (ex, n) = r.run(&b, None);
    assert_eq!((ex.kind, ex.pc), (ExitKind::End, None));
    assert_eq!(
        (r.regs.r[0], r.regs.r[1], r.regs.pc, r.regs.thumb),
        (0x100, 0, 0x2100, false),
        "bit 0 clear: ARM"
    );
    assert_eq!(
        (r.regs.nz, r.regs.c, r.regs.v),
        (0, true, false),
        "LSLS: Z, C from bit 8; ADDS cleared V"
    );
    // three one-cycle instructions and a branch, each with the window's fold
    assert_eq!(
        n,
        [4, 0, 3 * 9 + 25, 0, 0, 4],
        "four steps, their eighths, no second count of them"
    );
}

/// ARM data processing: the S forms' flags with the shifter's carry, a failed condition's step, a register's amount,
/// r15 read 8 ahead; a back edge leaves to be linked.
#[test]
fn arm_data_processing_and_its_flags() {
    // MOVS r0, #0x80000000 (a rotated immediate: C its bit 31); ADDNE r1, r1, #1; ORREQ r2, r2, #1; MOVS r3, r0, LSR
    // r4; SUB r5, pc, #4; B .
    let ops = [
        0xE3B0_0102,
        0x1281_1001,
        0x0382_2001,
        0xE1B0_3430,
        0xE24F_5004,
        0xEAFF_FFFE,
    ];
    let b = make(&arm_code(0x4000, &ops), 0x4000, false);
    assert_eq!(b.len, 6);
    let mut r = Run::new(&[(1, 10), (2, 20), (4, 32)]);
    let (ex, n) = r.run(&b, None);
    assert_eq!(r.regs.r[..6], [0x8000_0000, 11, 20, 0, 32, 0x4014]);
    assert_eq!((r.regs.nz, r.regs.c), (0, true), "LSR by 32: 0, C the last bit out");
    assert_eq!((ex.kind, ex.pc), (ExitKind::End, Some(0x4014)));
    assert!(b.func.chains.contains(&r.site), "the back edge is a chain point");
    // a cycle each, ORREQ's failed too, the shift by a register two, the branch three; a fold each
    assert_eq!(
        (n[STEPS], n[INSTR], n[CYCLES], n[FOLDS]),
        (6, 0, 6 + 8 * (1 + 1 + 1 + 2 + 1 + 3), 6)
    );
}

/// A static branch into the block's own window is followed, a `BL` pair in Thumb too, as far as the options let it; a
/// branch to a stop ends the block at a `Recheck` exit, never a link.
#[test]
fn static_branches_are_followed_but_into_a_stop() {
    // 0x6000: MOVS r0, #1; B 0x6010 / 0x6010: MOVS r1, #2; BL 0x6100 (the pair) / 0x6100: MOVS r2, #3; B 0x6200 (a
    // stop)
    let mut c = thumb_code(0x6000, &[0x2001, 0xE005]);
    c.lay16(0x6010, &[0x2102, 0xF000, 0xF875]);
    c.lay16(0x6100, &[0x2203, 0xE07D]);
    c.stops.push((0x6200, true));
    let b = make(&c, 0x6000, true);
    assert_eq!(b.len, 7);
    assert_eq!(b.spans, [(0x6000, 0x6004), (0x6010, 0x6016), (0x6100, 0x6104)]);
    let mut r = Run::new(&[]);
    let (ex, n) = r.run(&b, None);
    assert_eq!((ex.kind, ex.pc), (ExitKind::Recheck, Some(0x6200)));
    assert!(!b.func.chains.contains(&r.site), "no link leads into a stop");
    assert_eq!((r.regs.r[0], r.regs.r[1], r.regs.r[2], r.regs.r[14]), (1, 2, 3, 0x6017));
    assert_eq!(n[STEPS], 7);
    // the options: no branch followed, jumps alone, another block's entry not run into
    let len = |follow: u8, split: bool, c: &Code| {
        let o = FrontOptions {
            follow,
            split,
            ..FrontOptions::default()
        };
        let b = make_with(c, 0x6000, true, &o).expect("a block");
        (b.len, b.exits.last().and_then(|e| e.pc))
    };
    assert_eq!(len(0, false, &c), (2, Some(0x6010)));
    assert_eq!(len(1, false, &c), (5, Some(0x6100)));
    c.entries.push((0x6012, true));
    assert_eq!(len(2, true, &c), (3, Some(0x6012)), "it ends before another's entry");
    assert_eq!(len(2, false, &c).0, 7, "only where it is asked to");
}

/// The budget's check before every instruction but the first: an instruction runs while the eighths before it are below
/// the budget, as the interpreter runs every instruction that starts before its bound; a run of fewer leaves at a
/// `Recheck` exit at the next instruction, its counts those of the steps it ran.
#[test]
fn the_budget_is_checked_before_each_instruction() {
    let b = make(&thumb_code(0x2000, &[0x2001, 0x2102, 0x2203, 0x4770]), 0x2000, true);
    for (budget, steps) in [(1, 1), (9, 1), (10, 2), (18, 2), (19, 3)] {
        let mut r = Run::new(&[]);
        r.budget = budget;
        let (ex, n) = r.run(&b, None);
        assert_eq!(
            (ex.kind, n[STEPS], n[CYCLES]),
            (ExitKind::Recheck, steps, 9 * steps),
            "a budget of {budget}"
        );
    }
    let mut r = Run::new(&[]);
    r.budget = 18;
    let (ex, _) = r.run(&b, None);
    assert_eq!(ex.pc, Some(0x2004));
    assert_eq!((r.regs.r[0], r.regs.r[1], r.regs.r[2]), (1, 2, 0));
}

/// A load pays its interlock with the instructions after it, read at translation and kept in the block's spans (the
/// last instruction's too); one the source does not hold leaves the load to the interpreter.
#[test]
fn a_load_pays_its_interlock() {
    // LDR r0, [r1]; CMP r0, #0 (uses it: one cycle more); LDRB r2, [r1]; MOVS r3, #1; CMP r2, #0 (the second next uses
    // it: one more); BX lr
    let ops = [0x6808, 0x2800, 0x780A, 0x2301, 0x2A00, 0x4770];
    let c = thumb_code(0x2000, &ops);
    let b = make(&c, 0x2000, true);
    assert_eq!(b.len, 6);
    let mut r = Run::new(&[(1, 0x3_0000), (14, 0x2001)]);
    r.map(0x3_0000, 0x10_0000, false);
    let (ex, n) = r.run(&b, None);
    assert_eq!(ex.kind, ExitKind::End);
    assert_eq!((n[STEPS], n[CYCLES]), (6, 6 + 8 * (2 + 1 + 2 + 1 + 1 + 3)));
    // a block of one load: its two successors' words are its spans
    let mut c = thumb_code(0x2000, &[0x780A, 0x2301, 0x2A00]);
    c.not_ok.push(0x2002);
    let b = make(&c, 0x2000, true);
    assert_eq!(b.len, 1);
    assert!(b.spans.contains(&(0x2000, 0x2004)), "{:x?}", b.spans);
    // ... and where the source does not hold them, the load is the interpreter's
    c.unread.push(0x2000);
    assert!(make_with(&c, 0x2000, true, &FrontOptions::default()).is_err());
    // past the load's 1 KiB block nothing is read and nothing paid
    let b = make(&thumb_code(0x23FE, &[0x6808, 0x2800, 0x4770]), 0x23FE, true);
    let mut r = Run::new(&[(1, 0x3_0000), (14, 0x2001)]);
    r.map(0x3_0000, 0x10_0000, false);
    let (_, n) = r.run(&b, None);
    assert_eq!((n[STEPS], n[CYCLES]), (3, 2 * 9 + 25));
}

/// A multiply's early termination by its operand, as the block computes it at run time; under a failed condition a
/// cycle.
#[test]
fn a_multiply_pays_its_operand() {
    // MUL r0, r3, r2; B .
    let b = make(&arm_code(0x4000, &[0xE000_0293, 0xEAFF_FFFE]), 0x4000, false);
    for (rs, m) in [
        (0x12u32, 1u64),
        (0x1234, 2),
        (0x12_3456, 3),
        (0x1234_5678, 4),
        (0xFFFF_FF00, 1),
    ] {
        let mut r = Run::new(&[(2, rs), (3, 3)]);
        let (_, n) = r.run(&b, None);
        assert_eq!(n[CYCLES], 2 + 8 * (2 + m + 3), "MUL by {rs:#x}");
    }
    // UMULL r0, r4, r3, r2 by all ones: m 4; MULNE with Z set: a cycle
    let b = make(
        &arm_code(0x4000, &[0xE084_0293, 0x1000_0293, 0xEAFF_FFFE]),
        0x4000,
        false,
    );
    let mut r = Run::new(&[(2, u32::MAX), (3, 3)]);
    r.regs.nz = 0;
    let (_, n) = r.run(&b, None);
    assert_eq!(n[CYCLES], 3 + 8 * ((3 + 4) + 1 + 3));
    // Thumb MULS r0, r1: by r0 as it was
    let b = make(&thumb_code(0x2000, &[0x4348, 0x4770]), 0x2000, true);
    let mut r = Run::new(&[(0, 0x1_0000), (1, 3), (14, 0x2001)]);
    let (_, n) = r.run(&b, None);
    assert_eq!(n[CYCLES], 2 + 8 * ((2 + 3) + 3));
}

/// A miss (an unmapped page, a misaligned access, a write to a page mapped for reads) leaves at the instruction's side
/// exit with the state as it found it; mapped, the same code runs through, its accesses little-endian.
#[test]
fn a_miss_is_a_precise_side_exit() {
    // MOVS r0, #5; STR r0, [r1, #4]; LDRH r2, [r1, #4]; BX lr
    let b = make(&thumb_code(0x2000, &[0x2005, 0x6048, 0x888A, 0x4770]), 0x2000, true);
    let mut r = Run::new(&[(1, 0x3_0000), (2, 9), (14, 0x2001)]);
    let (ex, n) = r.run(&b, None);
    assert_eq!((ex.kind, ex.pc), (ExitKind::Side, Some(0x2002)), "the STR misses");
    assert_eq!((r.regs.r[0], r.regs.va), (5, 0x3_0004));
    assert_eq!((n[STEPS], n[WRITES]), (1, 0), "the MOVS alone ran");
    r.map(0x3_0000, 0x10_0000, false);
    assert_eq!(r.run(&b, None).0.pc, Some(0x2002), "a page mapped for reads");
    r.map(0x3_0000, 0x10_0000, true);
    let (ex, n) = r.run(&b, None);
    assert_eq!(ex.kind, ExitKind::End);
    assert_eq!((r.regs.r[2], &r.mem[0x10_0004..0x10_0008]), (5, &[5u8, 0, 0, 0][..]));
    assert_eq!((n[STEPS], n[READS], n[WRITES]), (4, 1, 1));
    r.regs.r[1] = 0x3_0001;
    assert_eq!(
        r.run(&b, None).0.pc,
        Some(0x2002),
        "misaligned: the alignment fault or the rotation is the interpreter's"
    );
}

/// What the interpreter keeps ends the block before it: the forms the front end's head lists; an instruction the source
/// refuses, a stop past the block's first, the window's end; the longest block.
#[test]
fn the_forms_left_to_the_interpreter_end_the_block() {
    // MOV r9, #1; the instruction; zeros (ANDEQ r0, r0, r0)
    let arm = |op: u32| make(&arm_code(0x1000, &[0xE3A0_9001, op]), 0x1000, false).len;
    for (op, what) in [
        (0xE129_F000u32, "MSR"),
        (0xE10F_0000, "MRS"),
        (0xEF00_0000, "SWI"),
        (0xE120_0070, "BKPT"),
        (0xE7F0_00F0, "an undefined slot"),
        (0xEE01_0F10, "MCR"),
        (0xEE11_0F10, "MRC"),
        (0xEE00_0F00, "CDP"),
        (0xED90_0F00, "LDC"),
        (0xED80_0F00, "STC"),
        (0xF3A0_0001, "the NV space"),
        (0xE100_0091, "SWP"),
        (0xE140_0091, "SWPB"),
        (0xE4B1_0004, "LDRT"),
        (0xE4E1_0001, "STRBT"),
        (0xE1B0_F00E, "MOVS pc, lr"),
        (0xE25E_F004, "SUBS pc, lr, #4"),
        (0xE8D0_8001, "LDM^ with r15"),
        (0xE8C0_0006, "STM^"),
        (0xE8B0_0000, "an empty list"),
        (0xE8BF_0001, "LDM off r15"),
        (0xE5BF_0004, "r15 written back"),
        (0xE790_100F, "r15 as an offset"),
        (0xE5D0_F000, "LDRB into r15"),
        (0xE5C0_F000, "STRB of r15"),
        (0xE1D0_F0B0, "LDRH into r15"),
        (0xE1A0_021F, "a register's amount on r15"),
        (0xE000_0F91, "MUL by r15"),
        (0xE000_0190, "MUL into its operand"),
        (0xE080_0291, "UMULL into one register"),
        (0xE59F_0001, "a literal known to be misaligned"),
    ] {
        assert_eq!(arm(op), 1, "{what} ({op:08X})");
    }
    for (op, what) in [
        (0xE580_F000u32, "STR of r15"),
        (0xE92D_800F, "STM with r15"),
        (0xE8B0_0001, "LDM into its base"),
        (0xE5B0_0004, "LDR into its base"),
        (0xE000_0291, "MUL"),
        (0xE010_0291, "MULS"),
        (0xE091_0392, "UMULLS"),
        (0xE59F_0000, "a literal"),
    ] {
        assert_eq!(
            arm(op),
            2 + 62,
            "{what} ({op:08X}) is translated, and the zeros after it"
        );
    }
    let thumb = |op: u16| make(&thumb_code(0x1000, &[0x2001, op]), 0x1000, true).len;
    assert!(thumb(0x4348) > 1, "MUL is translated");
    for (op, what) in [
        (0xDF00u16, "SWI"),
        (0xBE00, "BKPT"),
        (0xDE00, "an undefined slot"),
        (0xE800, "a BLX suffix"),
        (0x47F0, "BLX"),
        (0x4608, "MOV of two low registers by the high form"),
        (0x4587, "CMP r15"),
        (0xB400, "an empty PUSH"),
        (0xC800, "an empty LDMIA"),
        (0x4778, "BX r15 at 0x1002"),
    ] {
        assert_eq!(thumb(op), 1, "{what} ({op:04X})");
    }
    let swi = thumb_code(0, &[0xDF00]);
    let none = make_with(&swi, 0, true, &FrontOptions::default()).map(|b| b.len);
    assert_eq!(none, Err("SWI"), "the first: no block");
    let mut c = thumb_code(0, &[0x2001, 0x2102, 0x2203, 0xDF00]);
    c.not_ok.push(4);
    assert_eq!(make(&c, 0, true).len, 2);
    c.stops.push((2, true));
    let b = make(&c, 0, true);
    assert_eq!(
        (b.len, b.why, b.exits.last().map(|e| (e.kind, e.pc))),
        (1, "a stop", Some((ExitKind::Recheck, Some(2))))
    );
    assert_eq!(make(&c, 2, true).len, 1, "a stop is a block's first: it begins there");
    let mut c = thumb_code(0xFFFC, &[0x2001, 0x2102]);
    c.windows[0].end = 0x1_0000;
    let b = make(&c, 0xFFFC, true);
    assert_eq!((b.len, b.why), (2, "the window's end"));
    let b = make(&thumb_code(0, &[0x2001; 80]), 0, true);
    assert_eq!((b.len, b.why), (MAX_INSNS, "the block's longest"));
}

/// A conditional `BX` and a conditional `LDR pc` are conditional computed exits: taken, the block leaves there with the
/// target in the register file; not, it goes on. A loaded target stays in ARM state whatever its bit 0.
#[test]
fn conditional_r15_writers_are_conditional_computed_exits() {
    // CMP r0, #0; BXEQ r1; LDRNE pc, [r2], #4; (MOV r3, #7: never reached); SWI
    let ops = [0xE350_0000, 0x012F_FF11, 0x1492_F004, 0xE3A0_3007, 0xEF00_0000];
    let b = make(&arm_code(0x4000, &ops), 0x4000, false);
    assert_eq!((b.len, b.dyns.len()), (4, 2));
    let mut r = Run::new(&[(0, 0), (1, 0x4101)]);
    let (ex, n) = r.run(&b, None);
    assert_eq!(
        (r.regs.pc, r.regs.thumb, ex.kind, n[STEPS]),
        (0x4100, true, ExitKind::End, 2)
    );
    let mut r = Run::new(&[(0, 1), (2, 0x5000)]);
    r.map(0x5000, 0x8000, false);
    r.mem[0x8000..0x8004].copy_from_slice(&0x4203u32.to_le_bytes());
    let (_, n) = r.run(&b, None);
    assert_eq!((r.regs.pc, r.regs.thumb, r.regs.r[2]), (0x4200, false, 0x5004));
    assert_eq!((n[STEPS], n[READS]), (3, 1));
    let mut r = Run::new(&[(0, 1), (2, 0x5000)]);
    r.map(0x5000, 0x8000, false);
    r.mem[0x8000..0x8004].copy_from_slice(&0x0090_0000u32.to_le_bytes());
    let (ex, n) = r.run(&b, None);
    assert_eq!(
        (ex.pc, r.regs.pc),
        (None, 0x0090_0000),
        "a target in no window: its fetch is the core's"
    );
    assert_eq!((n[STEPS], n[READS], r.regs.r[2]), (3, 1, 0x5004));
}

/// A PC-relative word is read at translation, a span of the block's and still the load's one read; a target known at
/// translation is a static exit, into the other state where `BX` flips it, a `Recheck` at a stop.
#[test]
fn what_is_known_at_translation() {
    // LDR r0, [pc, #4]; LDR pc, [pc, #-4] (its word the next one's); 0x4104; 0x1234
    let mut c = arm_code(0x4000, &[0xE59F_0004, 0xE51F_F004, 0x4104, 0x1234]);
    let b = make(&c, 0x4000, false);
    // the code, the word after the first load (its interlock's), the two literals
    assert_eq!(
        b.spans,
        [(0x4000, 0x4008), (0x4004, 0x4008), (0x400C, 0x4010), (0x4008, 0x400C)]
    );
    let mut r = Run::new(&[]);
    let (ex, n) = r.run(&b, None);
    assert_eq!((ex.kind, ex.pc, b.dyns.len()), (ExitKind::End, Some(0x4104), 0));
    assert_eq!((r.regs.r[0], n[STEPS], n[READS]), (0x1234, 2, 2), "no page was mapped");
    c.stops.push((0x4104, false));
    let b = make(&c, 0x4000, false);
    assert_eq!(b.exits.last().map(|e| e.kind), Some(ExitKind::Recheck));
    assert!(b.func.chains.is_empty());
    // BX pc at a word's address: the ARM code after the next halfword
    let b = make(&thumb_code(0x4000, &[0x4778]), 0x4000, true);
    let mut r = Run::new(&[]);
    let (ex, _) = r.run(&b, None);
    assert_eq!((ex.pc, b.exit_thumb(r.site)), (Some(0x4004), false));
}

/// The lockstep's journal, in the ARM7TDMI's layout, its words little-endian: the hop's record at a journaled block's
/// top (the two shifter words 0) and each store's address, old value and width. An instruction that leaves at its side
/// exit, for want of room or of the store's page, leaves the index where it was.
#[test]
fn a_journaled_block_keeps_every_old_value() {
    // STR r0, [r1]; STRB r0, [r1, #5]; BX lr
    let c = thumb_code(0x2000, &[0x6008, 0x7148, 0x4770]);
    let o = FrontOptions {
        journal: true,
        ..FrontOptions::default()
    };
    let b = make_with(&c, 0x2000, true, &o).expect("a block");
    let jphys = ARENA - 0x1_0000;
    let journaled = |init: &[(usize, u32)], write: bool| {
        let mut r = Run::new(init);
        r.map(0x3_0000, 0x10_0000, write);
        for p in 0..JPAGES {
            r.map(JVA + (p << PAGE), jphys + (p << PAGE) as usize, true);
        }
        r
    };
    let mut r = journaled(&[(0, 0x1122_3344), (1, 0x3_0000), (7, 0x77), (14, 0x2001)], true);
    r.regs.nz = 0;
    r.regs.v = true;
    r.mem[0x10_0000..0x10_0008].copy_from_slice(&[9, 8, 7, 6, 5, 4, 3, 2]);
    let (ex, n) = r.run(&b, None);
    assert_eq!((ex.kind, r.regs.jidx), (ExitKind::End, JHOP + 2));
    assert_eq!((n[READS], n[WRITES]), (0, 2), "the old values' reads are no accesses");
    let rec: Vec<u32> = (0..24).map(|k| r.word(jphys + 4 * k)).collect();
    let mut want = [0u32; 24];
    want[0] = 0x2001;
    want[4] = 0x1122_3344;
    want[5] = 0x3_0000;
    want[11] = 0x77;
    want[18] = 0x2001;
    want[20] = 2;
    assert_eq!(rec, want);
    let e = |k: u32| {
        let a = jphys + ((JHOP + k) * JENTRY) as usize;
        (r.word(a), r.word(a + 4), r.word(a + 8))
    };
    assert_eq!((e(0), e(1)), ((0x3_0000, 0x0607_0809, 4), (0x3_0005, 4, 1)));
    assert_eq!(&r.mem[0x10_0000..0x10_0008], &[0x44, 0x33, 0x22, 0x11, 5, 0x44, 3, 2]);
    // no room for the record; room for it alone; room for all, the page mapped for reads
    for (jidx, write, left) in [
        (JCAP - JHOP + 1, true, JCAP - JHOP + 1),
        (JCAP - JHOP, true, JCAP),
        (0, false, JHOP),
    ] {
        let mut r = journaled(&[(0, 7), (1, 0x3_0000)], write);
        r.regs.jidx = jidx;
        let (ex, n) = r.run(&b, None);
        assert_eq!((ex.kind, ex.pc, n[STEPS]), (ExitKind::Side, Some(0x2000), 0));
        assert_eq!((r.regs.jidx, r.mem[0x10_0000]), (left, 0), "no store, no entry of one");
    }
}

/// `PUSH` and `POP {pc}`, `STM` and `LDM` with the base in the list: the words in order in one page, a base that is not
/// the lowest stored as moved, a loaded one kept; `POP` stays in Thumb; a transfer across a page leaves at the side
/// exit.
#[test]
fn block_transfers_word_by_word() {
    // PUSH {r0, r1, lr}; POP {r2, r3, pc}
    let b = make(&thumb_code(0x2000, &[0xB503, 0xBD0C]), 0x2000, true);
    let mut r = Run::new(&[(0, 1), (1, 2), (13, 0x3_0100), (14, 0x2040)]);
    r.map(0x3_0000, 0x10_0000, true);
    let (_, n) = r.run(&b, None);
    assert_eq!(
        (r.regs.r[2], r.regs.r[3], r.regs.r[13], r.regs.pc, r.regs.thumb),
        (1, 2, 0x3_0100, 0x2040, true)
    );
    assert_eq!((n[STEPS], n[READS], n[WRITES]), (2, 3, 3));
    // STMIA r1!, {r0, r1}; STMDB r2!, {r2, r3, pc}; LDMIB r2!, {r2, r4}; BX lr
    let ops = [0xE8A1_0003, 0xE922_800C, 0xE9B2_0014, 0xE12F_FF1E];
    let b = make(&arm_code(0x2000, &ops), 0x2000, false);
    let mut r = Run::new(&[(0, 7), (1, 0x3_0010), (2, 0x3_0040), (3, 8), (14, 0x2000)]);
    r.map(0x3_0000, 0x10_0000, true);
    let (_, n) = r.run(&b, None);
    assert_eq!(
        (r.word(0x10_0010), r.word(0x10_0014), r.regs.r[1]),
        (7, 0x3_0018, 0x3_0018)
    );
    assert_eq!(
        [0x34, 0x38, 0x3C].map(|a| r.word(0x10_0000 + a)),
        [0x3_0040, 8, 0x2010],
        "the lowest as it stood; r15 12 ahead"
    );
    assert_eq!((r.regs.r[2], r.regs.r[4]), (8, 0x2010), "the load into the base wins");
    assert_eq!((n[READS], n[WRITES]), (2, 5));
    let mut r = Run::new(&[(0, 7), (1, 0x3_0FFC)]);
    r.map(0x3_0000, 0x10_0000, true);
    r.map(0x3_1000, 0x10_1000, true);
    let (ex, n) = r.run(&b, None);
    assert_eq!((ex.pc, n[STEPS]), (Some(0x2000), 0), "across a page: the interpreter's");
    assert_eq!((r.word(0x10_0FFC), r.regs.r[1]), (0, 0x3_0FFC));
}

/// `STMIA r2!, {r1, r2}` in ARM and Thumb state by either rule of the guest's core: the base stored as moved, which the
/// two guests' cores do, or as it stood.
#[test]
fn a_stored_base_is_the_moved_or_the_old_one_by_the_core_s_rule() {
    // the store; BX lr
    let arm = arm_code(0x2000, &[0xE8A2_0006, 0xE12F_FF1E]);
    let thumb = thumb_code(0x2000, &[0xC206, 0x4770]);
    for (c, thumb) in [(&arm, false), (&thumb, true)] {
        let by = |status, old_base| {
            let core = Core {
                status,
                old_base,
                cached: false,
            };
            super::make(c, 0x2000, thumb, &FrontOptions::default(), core).expect("a block")
        };
        let stored = |b: &Block| {
            let mut r = Run::new(&[(1, 0x11), (2, 0x3_0000), (14, 0x2041)]);
            r.map(0x3_0000, 0x10_0000, true);
            let (_, n) = r.run(b, None);
            assert_eq!((r.word(0x10_0000), r.regs.r[2], n[WRITES]), (0x11, 0x3_0008, 2));
            r.word(0x10_0004)
        };
        for status in FORMS {
            assert_eq!(stored(&by(status, false)), 0x3_0008);
            assert_eq!(stored(&by(status, true)), 0x3_0000);
        }
        let given = [make_with, make_status].map(|m| m(c, 0x2000, thumb, &FrontOptions::default()).expect("a block"));
        assert_eq!(given.map(|b| stored(&b)), [0x3_0008; 2], "the two guests' own");
    }
}

/// Of a core with caches the line an instruction comes from is waited for whatever its condition; a load the block knows
/// not to run waits for nothing else.
#[test]
fn a_condition_known_to_fail_waits_for_its_line_alone() {
    let compares = |cond: u32| {
        // MOVS r0, #1, a line's last word; LDR<cond> r1, [r2]; BX lr
        let c = arm_code(0x400C, &[0xE3B0_0001, cond << 28 | 0x0592_1000, 0xE12F_FF1E]);
        let b = make_cached(&c, 0x400C, false, &FrontOptions::default()).expect("a block");
        let mut n = 0;
        for x in &b.func.body {
            x.walk(&mut |y| n += usize::from(matches!(y, Inst::Mirrored { .. })));
        }
        (b.len, n)
    };
    // EQ: the two lines; NE: the word too
    assert_eq!([compares(0), compares(1)], [(3, 2), (3, 3)]);
}

/// Resume points: a run begun at one does what the code from there does, with the registers it finds (no value the code
/// before it knew), its counts without the instructions before it.
#[test]
fn a_run_may_begin_at_a_resume_point() {
    // MOVS r0, #1; MOVS r1, #2; ADDS r2, r0, r1; STR r2, [r3]; BX lr
    let c = thumb_code(0x2000, &[0x2001, 0x2102, 0x1842, 0x601A, 0x4770]);
    let o = FrontOptions {
        resumes: true,
        ..FrontOptions::default()
    };
    let b = make_with(&c, 0x2000, true, &o).expect("a block");
    assert_eq!(
        b.resumes.iter().map(|r| r.pc).collect::<Vec<_>>(),
        [0x2002, 0x2004, 0x2006, 0x2008]
    );
    let at = b.resumes.iter().find(|r| r.pc == 0x2004).expect("the ADDS's");
    let mut r = Run::new(&[(0, 0x10), (1, 0x20), (3, 0x3_0000), (14, 0x2001)]);
    r.map(0x3_0000, 0x10_0000, true);
    let (ex, n) = r.run(&b, Some(at));
    assert_eq!((ex.kind, r.regs.r[2], r.word(0x10_0000)), (ExitKind::End, 0x30, 0x30));
    assert_eq!((n[STEPS], n[READS], n[WRITES]), (3, 0, 1));
    r.budget = 1;
    let (ex, n) = r.run(&b, Some(at));
    assert_eq!((ex.pc, n[STEPS]), (Some(0x2006), 1), "the budget is the run's own");
}

/// MOV r0, #1; STR r0, [r1]; ADD r0, r0, #1; STR r0, [r1, #4]; STMIA r1, {r2-r12, lr}; ADD r0, r0, #1; STRB r0,
/// [r1, #8]; MOV r2, r0; BX lr: stores of each width and a long transfer, at 0x4000.
const LEAD_OPS: [u32; 9] = [
    0xE3A0_0001,
    0xE581_0000,
    0xE280_0001,
    0xE581_0004,
    0xE881_5FFC,
    0xE280_0001,
    0xE5C1_0008,
    0xE1A0_2000,
    0xE12F_FF1E,
];

/// The two forms of a lead run's journal: the TI925T's, the TI915T's.
const FORMS: [bool; 2] = [false, true];

/// A run of [`LEAD_OPS`] over a page of 0xA5 bytes at 0x3_0000 (r1), written too where `write`, the journal's index at
/// `jidx`; a lead run (`Regs::lead`) where `lead`. The block is of the TI915T's form where `status`, whose journal needs
/// no page of the TLB: the machine's lie at their places. The TI925T's finds the journal's pages, and one of the machine's
/// after them.
fn lead_run(status: bool, lead: bool, jidx: u32, write: bool) -> (Run, ExitSite, [u64; NCTR]) {
    let code = arm_code(0x4000, &LEAD_OPS);
    let made = if status { make_status } else { make_with };
    let b = made(&code, 0x4000, false, &FrontOptions::default()).expect("a block");
    let jphys = ARENA - 0x1_0000;
    let mut r = Run::new(&[(1, 0x3_0000), (3, 3), (14, 0x4100)]);
    r.map(0x3_0000, 0x10_0000, write);
    for p in 0..JPAGES {
        let (va, pa) = if status {
            (0x0030_0000 + (p << PAGE), 0x13_0000)
        } else {
            (JVA + (p << PAGE), jphys + (p << PAGE) as usize)
        };
        r.map(va, pa, true);
    }
    r.map(JVA + (JPAGES << PAGE), 0x12_0000, true);
    r.mem[0x10_0000..0x10_0040].fill(0xA5);
    r.regs.jidx = jidx;
    r.regs.lead = u32::from(lead);
    let (ex, n) = r.run(&b, None);
    let ex = ex.clone();
    (r, ex, n)
}

/// A lead run journals every store's address, old value and width as the lockstep's blocks do, oldest first, and
/// nothing else; it ends as the plain run does, which journals nothing, and its journal undone newest first gives the
/// memory back.
#[test]
fn a_lead_run_journals_its_stores() {
    for status in FORMS {
        journals_its_stores(status);
    }
}

fn journals_its_stores(status: bool) {
    let (plain, pex, pn) = lead_run(status, false, 0, true);
    assert_eq!(plain.regs.jidx, 0, "outside a lead: nothing journaled");
    let (lead, lex, ln) = lead_run(status, true, 0, true);
    assert_eq!((lex.kind, lex.pc, ln), (pex.kind, pex.pc, pn));
    assert_eq!(lead.regs.r, plain.regs.r);
    assert_eq!(&lead.mem[0x10_0000..0x10_0040], &plain.mem[0x10_0000..0x10_0040]);
    let jphys = ARENA - 0x1_0000;
    let writes: Vec<(u32, u32, u32)> = (0..lead.regs.jidx)
        .map(|k| {
            let e = jphys + (k * JENTRY) as usize;
            (lead.word(e), lead.word(e + 4), lead.word(e + 8))
        })
        .collect();
    assert_eq!(writes.len(), 2 + 12 + 1, "two words, twelve of the transfer, a byte");
    assert_eq!(
        (writes[0], writes[1], writes[14]),
        ((0x3_0000, 0xA5A5_A5A5, 4), (0x3_0004, 0xA5A5_A5A5, 4), (0x3_0008, 0, 1)),
        "the byte's old value the transfer's r4"
    );
    assert_eq!(writes[2].0, 0x3_0000, "the transfer's first word over the first store");
    assert_eq!(writes[2].1, 1, "its old value the first store's");
    let mut mem = lead.mem[0x10_0000..0x10_0040].to_vec();
    for &(va, old, w) in writes.iter().rev() {
        let a = (va - 0x3_0000) as usize;
        mem[a..a + w as usize].copy_from_slice(&old.to_le_bytes()[..w as usize]);
    }
    assert!(
        mem.iter().all(|&b| b == 0xA5),
        "undone newest first, the memory as it was"
    );
}

/// A lead run's store with no room in the journal for its entries leaves at its side exit, its index and the memory as
/// they were.
#[test]
fn a_lead_run_leaves_where_its_journal_is_full() {
    for status in FORMS {
        // room for the first store's entry alone: the second leaves
        let (r, ex, n) = lead_run(status, true, JCAP - 1, true);
        assert_eq!((ex.kind, ex.pc, n[STEPS]), (ExitKind::Side, Some(0x400C), 3));
        assert_eq!((r.regs.jidx, r.word(0x10_0004)), (JCAP, 0xA5A5_A5A5));
        // no room at all: the first store leaves, nothing written
        let (r, ex, n) = lead_run(status, true, JCAP, true);
        assert_eq!((ex.kind, ex.pc, n[STEPS]), (ExitKind::Side, Some(0x4004), 1));
        assert_eq!((r.regs.jidx, r.word(0x10_0000)), (JCAP, 0xA5A5_A5A5));
    }
}

/// A lead run's store to a page that reads alone leaves before it: the TI925T's with no entry, the TI915T's with one for
/// the write it did not make.
#[test]
fn a_lead_run_s_store_to_a_page_that_reads_alone_leaves() {
    for status in FORMS {
        let (r, ex, n) = lead_run(status, true, 0, false);
        assert_eq!((ex.kind, ex.pc, n[STEPS]), (ExitKind::Side, Some(0x4004), 1));
        assert_eq!((r.regs.jidx, r.word(0x10_0000)), (u32::from(status), 0xA5A5_A5A5));
    }
}

/// A place known to read a device asks the run's with its word load alone, under a condition too: not a byte's or a
/// halfword's, a block transfer, a literal read at translation, or a load elsewhere; and only in the TI915T's blocks.
#[test]
fn a_place_that_reads_a_device_asks_for_its_word() {
    // LDR r0, [r1]; LDRNE r2, [r1, #4]!; LDRB r3, [r1]; LDRH r4, [r1]; LDMIA r1, {r5, r6}; LDR r7, [pc]; LDR r8, [r1]
    let mut c = arm_code(
        0x4000,
        &[
            0xE591_0000,
            0x15B1_2004,
            0xE5D1_3000,
            0xE1D1_40B0,
            0xE891_0060,
            0xE59F_7000,
            0xE591_8000,
            0xEAFF_FFFE,
        ],
    );
    c.far = (0..6).map(|k| 0x4000 + 4 * k).collect();
    let asked = |b: Result<Block, &str>| {
        let b = b.expect("a block");
        assert_eq!(b.len, 8);
        let mut at = Vec::new();
        for x in &b.func.body {
            x.walk(&mut |y| {
                if let Inst::FarRead2 { at: r15, .. } = y {
                    at.push(*r15);
                }
            });
        }
        at
    };
    let opts = FrontOptions::default();
    assert_eq!(asked(make_status(&c, 0x4000, false, &opts)), [0x4008, 0x400C]);
    assert_eq!(asked(make_with(&c, 0x4000, false, &opts)), []);
}
