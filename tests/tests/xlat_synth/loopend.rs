// SPDX-License-Identifier: MPL-2.0

//! **Single repeats at a loop's end, branches out of loops**: programs whose plain single repeat (`RPT k8`, `RPT
//! CSR`) repeats a block-repeat loop's last bundle (one level, external or local; two levels, the repeat at the inner
//! level's end, at the outer's, or at the end both share), and programs that branch out of running block repeats (a
//! conditional branch past one level, from level 1 into level 0's code past level 1, past both, an unconditional one
//! reached past a forward branch within the loop, a branch back to the loop's own set-up). In lockstep against the
//! interpreter, with steps the interpreter alone makes at random so blocks also start inside a repeat and inside a
//! loop. The repeated bundles and the branches out run in blocks.
//!
//! Then conditional branches as a running external loop's last bundle (one level: past its end, back to its start, back
//! to its set-up; two levels: from level 1's last bundle into level 0's code or past both, from the bundle both end at
//! back into level 0's code or past both, from level 0's last bundle past level 1's loop), taken in an iteration where
//! the loop goes on, in its last, or not at all. They run in blocks too.
//!
//! Then calls inside running block repeats (from one level, from level 1 inside level 0, from level 0 after level 1's
//! loop; `CALL` and `CALLCC`), to a subroutine with or without a loop of its own that returns by `RET` or `RETCC`, and
//! interrupts taken inside the loops whose service returns by `RETI`: the call saves the loop context and clears it, the
//! return restores the loops running. They run in blocks too, the calls and the returns.
//!
//! Then an operating system's context switch between two tasks, called from inside running loops too: RETA and CFCT
//! stored to the running task's block, SP and SSP swapped with the other task's (a soft-dual packet of `MOV Smem, SP`
//! and `MOV SP, Smem` either way round, or a store then a load), the other task's RETA and CFCT loaded and the return
//! into it; and an interrupt service on stacks of its own (`MOV k16, SP/SSP`, restored by `MOV Smem, SP/SSP`). They run
//! in blocks too, the switch's return with them, but for a store of RETA under an execute-conditionally.
//!
//! Beside them, what stays the interpreter's: `RPTCC`'s bundle as a loop's last, a branch out of a local loop or back
//! within it, a branch into level 1's loop and out of level 0's where REA1, rewritten through its MMR, lies past
//! level 0's end, a conditional branch as a local loop's last bundle, an unconditional one as a loop's last. Exact,
//! every such bundle the interpreter's, the stops the interpreter's.

use super::*;

use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::ar_indirect;
use ngfxe_xlat_c55x::front::BusRules;

/// `ADD #k4, dst`.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `SUB #k4, dst`.
const SUB_K4: &str = "0100001E kkkkDDDD";
/// `MOV K16, dst` (an AR's code 8 + n).
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
/// `MOV K8, Smem`.
const MOV_K8_SMEM: &str = "11100110 MMMMMMMM KKKKKKKK";
/// `MOV K16, Smem`.
const MOV_K16_SMEM: &str = "11111011 MMMMMMMM KKKKKKKK KKKKKKKK";
/// `BRC0 = #k12`, `BRC1 = #k12` (BRS1 too), `CSR = #k12`.
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
const BRC1_K12: &str = "0001011E kkkkkkkk kkkk1010";
const CSR_K12: &str = "0001011E kkkkkkkk kkkk1000";
/// `RPT k8`, `RPT CSR`, `RPTCC k8, cond`.
const RPT_K8: &str = "0100110E kkkkkkkk";
const RPT_CSR: &str = "0100100E xxxxx000";
const RPTCC: &str = "0000000E xCCCCCCC kkkkkkkk";
/// `RPTB pmad`, `RPTBLOCAL pmad` (the offset of the body's last bundle from its start).
const RPTB: &str = "0000111E llllllll llllllll";
const RPTBLOCAL: &str = "0100101E 1lllllll";
/// `BCC L8, cond`, `B L16` (relative to the next instruction).
const BCC_L8: &str = "0000010E xCCCCCCC LLLLLLLL";
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
/// `CALL P24`; `CALLCC P24, cond`; `RET`; `RETCC cond`; `RETI`.
const CALL_P24: &str = "01101100 PPPPPPPP PPPPPPPP PPPPPPPP";
const CALLCC_P24: &str = "01101001 xCCCCCCC PPPPPPPP PPPPPPPP PPPPPPPP";
const RET: &str = "0100100E xxxxx100";
const RETCC: &str = "0000001E xCCCCCCC xxxxxxxx";
const RETI: &str = "0100100E xxxxx101";
/// `MOV RETA, dbl(Lmem)`; `MOV dbl(Lmem), RETA`.
const RETA_TO_LMEM: &str = "11101011 MMMMMMMM xxxx01xx";
const LMEM_TO_RETA: &str = "11101101 MMMMMMMM xxxx011x";
/// `MOV Smem, SP`; `MOV Smem, SSP`; `MOV SP, Smem`; `MOV SSP, Smem`.
const SMEM_TO_SP: &str = "11011100 MMMMMMMM 0111xx10";
const SMEM_TO_SSP: &str = "11011100 MMMMMMMM 1000xx10";
const SP_TO_SMEM: &str = "11100101 MMMMMMMM 011110xx";
const SSP_TO_SMEM: &str = "11100101 MMMMMMMM 100010xx";
/// `MOV k16, SP`; `MOV k16, SSP`.
const K16_TO_SP: &str = "01111000 kkkkkkkk kkkkkkkk xxx1000x";
const K16_TO_SSP: &str = "01111000 kkkkkkkk kkkkkkkk xxx0001x";
/// `MOV src, dst` (T2's code 6, AR6's 14, AR7's 15).
const MOV_REG: &str = "0010001E SSSSDDDD";
/// The context switch's task blocks (RETA's long word, the saved SP, the saved SSP), task 1's stacks, the service's
/// stacks and its save area (data words, page 0: clear of the code, the other stacks and the pointers' walks).
const TCB: [u32; 2] = [0x2000, 0x2004];
const TASK1_STACKS: (u32, u32) = (0x2800, 0x2A00);
const SERVICE_STACKS: (u32, u32) = (0x2400, 0x2600);
const SAVE: u32 = 0x2100;
/// A long word the switch stores RETA to under an execute-conditionally (AR1).
const SCRATCH: u32 = 0x2200;
/// Task 1's code (bytes), between the subroutine's and the service's.
const TASK1: u32 = 0x00_B000;
/// The RAM the pointers move through (AR2, AR3).
const DATA: [u32; 2] = [0x9000, 0xA400];
/// AR4's code among the registers (`SUB #k4, AR4`, a condition on it).
const AR4: u32 = 12;
/// REA1L's MMR (`MmrReg::ReaL(1)`).
const REA1L: u32 = 0x43;

/// A condition's code (`unit::cond`): `src RELOP #0`, group 0 `==`, 1 `!=`, 4 `>`; the register's code.
const fn relop(group: u32, reg: u32) -> u32 {
    group << 4 | reg
}

/// What a fixed-up field reaches: a label, or a loop's last bundle once placed.
enum To {
    Label(usize),
    At(Option<usize>),
}

/// An instruction whose field `field` is known only once the program is laid out: `to`'s offset from `base`, or its
/// address where `abs`.
struct Fix {
    pos: usize,
    bits: &'static str,
    fields: Vec<(u8, u32)>,
    field: u8,
    base: usize,
    abs: bool,
    to: To,
}

/// A program under construction: its bytes, the fields to fix, its labels and the bundles whose runs are counted.
#[derive(Default)]
struct Prog {
    bytes: Vec<u8>,
    fixes: Vec<Fix>,
    labels: Vec<Option<usize>>,
    marked: Vec<usize>,
}

impl Prog {
    fn ins(&mut self, bits: &str, fields: &[(u8, u32)], e: bool) {
        let enc = encode_bits(bits, fields, e, None, &[]).unwrap_or_else(|err| panic!("{bits}: {err:?}"));
        self.bytes.extend_from_slice(enc.bytes());
    }

    /// A soft-dual packet of two memory rows: `first` on the dual operand `x` (its register, its modifier: 0 `*ARn`,
    /// 1 `*ARn+`), `second` on `y`.
    fn soft(&mut self, first: &str, second: &str, x: (u32, u32), y: (u32, u32)) {
        let enc = |bits: &str| encode_bits(bits, &[(b'M', 0)], false, None, &[]).unwrap();
        let (dx, dy) = ((x.0 << 3 | x.1) as u8, (y.0 << 3 | y.1) as u8);
        let p = ngfxe_isa_c55x::soft_dual::encode_memory(&enc(first), &enc(second), dx, dy)
            .unwrap_or_else(|err| panic!("{first} || {second}: {err:?}"));
        self.bytes.extend_from_slice(p.bytes());
    }

    /// An instruction with field `field` fixed later, `base` the offset it counts from (`None`: its end).
    fn fixed(&mut self, bits: &'static str, fields: &[(u8, u32)], field: u8, abs: bool, to: To) -> usize {
        let pos = self.bytes.len();
        let mut all = fields.to_vec();
        all.push((field, 0));
        self.ins(bits, &all, false);
        let base = self.bytes.len();
        self.fixes.push(Fix {
            pos,
            bits,
            fields: fields.to_vec(),
            field,
            base,
            abs,
            to,
        });
        self.fixes.len() - 1
    }

    fn label(&mut self) -> usize {
        self.labels.push(None);
        self.labels.len() - 1
    }

    fn here(&mut self, l: usize) {
        self.labels[l] = Some(self.bytes.len());
    }

    /// The next bundle's runs are counted ([`Tally::marked`]).
    fn mark(&mut self) {
        self.marked.push(self.bytes.len());
    }

    fn bcc(&mut self, cond: u32, l: usize) {
        self.fixed(BCC_L8, &[(b'C', cond)], b'L', false, To::Label(l));
    }

    fn b(&mut self, l: usize) {
        self.fixed(B_L16, &[], b'L', false, To::Label(l));
    }

    /// A block repeat's set-up, its last bundle placed by [`Prog::last`]; the fix's index.
    fn rptb(&mut self, local: bool) -> usize {
        let bits = if local { RPTBLOCAL } else { RPTB };
        self.fixed(bits, &[], b'l', false, To::At(None))
    }

    /// The loop set up by fix `r` has its last bundle here.
    fn last(&mut self, r: usize) {
        self.fixes[r].to = To::At(Some(self.bytes.len()));
    }

    /// The bytes, every field fixed; the marked bundles' addresses.
    fn finish(mut self) -> (Vec<u8>, Vec<u32>) {
        for f in &self.fixes {
            let to = match f.to {
                To::Label(l) => self.labels[l].expect("a label placed"),
                To::At(at) => at.expect("a loop's last bundle placed"),
            };
            let width = f.bits.bytes().filter(|&c| c == f.field).count() as u32;
            let v = if f.abs {
                i64::from(synth::CODE) + to as i64
            } else {
                to as i64 - f.base as i64
            };
            let v = (v as u64 & ((1u64 << width) - 1)) as u32;
            let mut fields = f.fields.clone();
            fields.push((f.field, v));
            let enc = encode_bits(f.bits, &fields, false, None, &[]).unwrap();
            self.bytes[f.pos..f.pos + enc.bytes().len()].copy_from_slice(enc.bytes());
        }
        let marked = self.marked.iter().map(|&m| synth::CODE + m as u32).collect();
        (self.bytes, marked)
    }

    /// A plain bundle: an accumulator stepped, or a store through AR3.
    fn plain(&mut self, rng: &mut Rng) {
        if rng.chance(2, 3) {
            self.ins(
                ADD_K4,
                &[(b'k', rng.bits(4) as u32), (b'D', rng.below(4) as u32)],
                false,
            );
        } else {
            self.ins(
                MOV_K8_SMEM,
                &[(b'M', ar_indirect(3, 1)), (b'K', rng.bits(8) as u32)],
                false,
            );
        }
    }

    /// A call of the subroutine at `synth::SUB`, marked: `CALL P24`, or now and then `CALLCC P24` while AR4 is not 0.
    fn call(&mut self, rng: &mut Rng) {
        self.mark();
        if rng.chance(1, 4) {
            self.ins(CALLCC_P24, &[(b'C', relop(1, AR4)), (b'P', synth::SUB)], false);
        } else {
            self.ins(CALL_P24, &[(b'P', synth::SUB)], false);
        }
    }

    fn ar4_down(&mut self) {
        self.ins(SUB_K4, &[(b'k', 1), (b'D', AR4)], false);
    }

    /// `RPT k8` (0, a few, or past the unrolled length) or `RPT CSR`.
    fn rpt(&mut self, rng: &mut Rng) {
        if rng.chance(1, 5) {
            self.ins(RPT_CSR, &[], false);
            return;
        }
        let k = match rng.below(5) {
            0 => 0,
            1..=3 => 1 + rng.below(12),
            _ => 30 + rng.below(16),
        };
        self.ins(RPT_K8, &[(b'k', k as u32)], false);
    }

    /// A repeated bundle, marked: an accumulator stepped, AR4 counted down, a store through AR2, or a parallel pair.
    fn repeated(&mut self, rng: &mut Rng) {
        self.mark();
        match rng.below(4) {
            0 => self.ins(
                ADD_K4,
                &[(b'k', 1 + rng.below(15) as u32), (b'D', rng.below(2) as u32)],
                false,
            ),
            1 => self.ar4_down(),
            2 => self.ins(
                MOV_K8_SMEM,
                &[(b'M', ar_indirect(2, 1)), (b'K', rng.bits(8) as u32)],
                false,
            ),
            _ => {
                self.ar4_down();
                self.ins(ADD_K4, &[(b'k', 1 + rng.below(4) as u32), (b'D', 1)], true);
            }
        }
    }
}

/// The kinds of program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum World {
    /// A plain single repeat over a block-repeat loop's last bundle.
    RepeatAtEnd,
    /// Branches out of running block repeats.
    BranchOut,
    /// `RPTCC`'s bundle as a loop's last: the interpreter's.
    CondRepeatAtEnd,
    /// Branches out of a local loop, or back within it: the interpreter stops.
    LocalOut,
    /// REA1 rewritten past level 0's end, then a branch there: loops that do not nest, the interpreter stops.
    NonNesting,
    /// Conditional branches as a running external loop's last bundle.
    BranchAtEnd,
    /// A conditional branch out as a local loop's last bundle: the interpreter stops where the loop goes on.
    LocalBranchAtEnd,
    /// An unconditional branch out as a loop's last bundle: the interpreter's.
    JumpAtEnd,
    /// Calls inside running block repeats, the returns restoring them, and interrupts inside the loops.
    CallInLoop,
    /// An operating system's context switch between two tasks (RETA and CFCT stored and loaded, SP and SSP swapped,
    /// the return into the other task), called from inside running loops too, and an interrupt service on its own
    /// stacks.
    Switch,
}

/// A plain single repeat at a loop's end, in one of five shapes.
fn repeat_at_end(p: &mut Prog, rng: &mut Rng) {
    p.ins(BRC0_K12, &[(b'k', rng.below(5) as u32)], false);
    match rng.below(5) {
        0 | 1 => {
            // one level, external or local
            let r = p.rptb(rng.chance(1, 3));
            for _ in 0..rng.below(2) {
                p.plain(rng);
            }
            p.rpt(rng);
            p.last(r);
            p.repeated(rng);
        }
        2 => {
            // two levels, the repeat at level 1's end, level 0 going on past it
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(rng.chance(1, 3));
            if rng.chance(1, 2) {
                p.plain(rng);
            }
            p.rpt(rng);
            p.last(r1);
            p.repeated(rng);
            p.last(r0);
            p.plain(rng);
        }
        3 => {
            // two levels ending at one bundle, the repeated one
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(rng.chance(1, 3));
            p.plain(rng);
            p.rpt(rng);
            p.last(r1);
            p.last(r0);
            p.repeated(rng);
        }
        _ => {
            // two levels, the repeat at level 0's end after level 1's loop
            let r0 = p.rptb(false);
            let r1 = p.rptb(rng.chance(1, 3));
            p.plain(rng);
            p.last(r1);
            p.plain(rng);
            p.rpt(rng);
            p.last(r0);
            p.repeated(rng);
        }
    }
}

/// A branch out of a running block repeat, in one of five shapes; the branch marked.
fn branch_out(p: &mut Prog, rng: &mut Rng) {
    p.ins(BRC0_K12, &[(b'k', rng.below(6) as u32)], false);
    let out = p.label();
    match rng.below(5) {
        0 => {
            // one level: a conditional branch past its end
            let r = p.rptb(false);
            if rng.chance(1, 2) {
                p.plain(rng);
            }
            p.ar4_down();
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.last(r);
            p.plain(rng);
            if rng.chance(1, 2) {
                p.plain(rng);
            }
            p.here(out);
            p.plain(rng);
        }
        1 => {
            // two levels: from level 1 into level 0's code past level 1's end
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(false);
            p.ar4_down();
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.last(r1);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
            p.last(r0);
            p.plain(rng);
        }
        2 => {
            // two levels: from level 1 past both
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(false);
            p.ar4_down();
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.last(r1);
            p.plain(rng);
            p.last(r0);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
        }
        3 => {
            // an unconditional branch out, reached where a forward branch within the loop is not taken
            let skip = p.label();
            let r = p.rptb(false);
            p.ar4_down();
            p.bcc(relop(1, AR4), skip);
            p.mark();
            p.b(out);
            p.here(skip);
            p.last(r);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
        }
        _ => {
            // a branch back to the loop's own set-up while AR4 is above 0: the loop again from its start
            let top = p.label();
            p.here(top);
            let r = p.rptb(false);
            p.plain(rng);
            p.ar4_down();
            p.mark();
            p.bcc(relop(4, AR4), top);
            p.last(r);
            p.plain(rng);
        }
    }
}

/// `RPTCC` over a loop's last bundle (AR4 counted down while not 0), at one level or two.
fn cond_repeat_at_end(p: &mut Prog, rng: &mut Rng) {
    p.ins(BRC0_K12, &[(b'k', rng.below(5) as u32)], false);
    let two = rng.chance(1, 2);
    let r0 = p.rptb(!two && rng.chance(1, 3));
    let r1 = two.then(|| {
        p.plain(rng);
        p.rptb(rng.chance(1, 3))
    });
    p.plain(rng);
    p.ins(RPTCC, &[(b'k', rng.below(20) as u32), (b'C', relop(1, AR4))], false);
    p.last(r1.unwrap_or(r0));
    p.mark();
    p.ar4_down();
    if two {
        p.last(r0);
        p.plain(rng);
    }
}

/// A branch out of a local loop (one level, or level 1 inside an external level 0), or back within it.
fn local_out(p: &mut Prog, rng: &mut Rng) {
    p.ins(BRC0_K12, &[(b'k', 1 + rng.below(5) as u32)], false);
    let out = p.label();
    match rng.below(3) {
        0 => {
            let r = p.rptb(true);
            p.plain(rng);
            p.ar4_down();
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.last(r);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
        }
        1 => {
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(true);
            p.ar4_down();
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.last(r1);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
            p.last(r0);
            p.plain(rng);
        }
        _ => {
            let top = p.label();
            let r = p.rptb(true);
            p.here(top);
            p.plain(rng);
            p.ar4_down();
            p.mark();
            p.bcc(relop(1, AR4), top);
            p.last(r);
            p.plain(rng);
        }
    }
}

/// Two levels; inside level 1, REA1's low word rewritten through its MMR (AR0) to a bundle past level 0's end, then a
/// branch there: into level 1's loop and out of level 0's.
fn non_nesting(p: &mut Prog, rng: &mut Rng) {
    p.ins(BRC0_K12, &[(b'k', 1 + rng.below(4) as u32)], false);
    let t = p.label();
    let r0 = p.rptb(false);
    p.plain(rng);
    let r1 = p.rptb(false);
    if rng.chance(1, 2) {
        p.plain(rng);
    }
    p.fixed(MOV_K16_SMEM, &[(b'M', ar_indirect(0, 0))], b'K', true, To::Label(t));
    p.mark();
    p.b(t);
    p.last(r1);
    p.plain(rng);
    p.last(r0);
    p.plain(rng);
    p.here(t);
    p.plain(rng);
}

/// A call inside a running external block repeat, in one of three shapes: from one level; from level 1 inside level 0;
/// from level 0 after level 1's loop (never the loop's last bundle); or, one piece in four, a local loop with no call,
/// where an interrupt's return restores a local level (the interpreter's).
fn call_in_loop(p: &mut Prog, rng: &mut Rng) {
    p.ins(BRC0_K12, &[(b'k', rng.below(4) as u32)], false);
    if rng.chance(1, 4) {
        let r = p.rptb(true);
        p.plain(rng);
        p.last(r);
        p.plain(rng);
        return;
    }
    match rng.below(3) {
        0 => {
            let r = p.rptb(false);
            for _ in 0..rng.below(2) {
                p.plain(rng);
            }
            p.call(rng);
            p.plain(rng);
            p.last(r);
            p.plain(rng);
        }
        1 => {
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(false);
            if rng.chance(1, 2) {
                p.plain(rng);
            }
            p.call(rng);
            p.plain(rng);
            p.last(r1);
            p.plain(rng);
            p.last(r0);
            p.plain(rng);
        }
        _ => {
            let r0 = p.rptb(false);
            let r1 = p.rptb(false);
            p.plain(rng);
            p.last(r1);
            p.plain(rng);
            p.call(rng);
            p.plain(rng);
            p.last(r0);
            p.plain(rng);
        }
    }
}

/// [`World::CallInLoop`]'s subroutine (at `synth::SUB`) and interrupt service (at `synth::ISR`), with their returns'
/// addresses (marked): the subroutine a few plain bundles, in one case in two a single repeat of its own (a block repeat
/// of its own would take the caller's level registers, which a call does not save), then `RET`, or `RETCC` while AR4
/// is not 0 before it; the service a few plain bundles and `RETI`.
fn sub_and_service(rng: &mut Rng) -> (Vec<u8>, Vec<u8>, Vec<u32>) {
    let mut s = Prog::default();
    for _ in 0..1 + rng.below(3) {
        s.plain(rng);
    }
    if rng.chance(1, 2) {
        s.ins(RPT_K8, &[(b'k', rng.below(12) as u32)], false);
        s.plain(rng);
    }
    let mut marked = Vec::new();
    if rng.chance(1, 3) {
        marked.push(synth::SUB + s.bytes.len() as u32);
        s.ins(RETCC, &[(b'C', relop(1, AR4))], false);
        s.plain(rng);
    }
    marked.push(synth::SUB + s.bytes.len() as u32);
    s.ins(RET, &[], false);
    // NOPs past the returns, so no byte after one pairs with it
    s.bytes.extend_from_slice(&[0x20; 4]);
    let (sub, _) = s.finish();
    let mut i = Prog::default();
    for _ in 0..1 + rng.below(3) {
        i.plain(rng);
    }
    marked.push(synth::ISR + i.bytes.len() as u32);
    i.ins(RETI, &[], false);
    i.bytes.extend_from_slice(&[0x20; 4]);
    let (isr, _) = i.finish();
    (sub, isr, marked)
}

/// [`World::Switch`]'s task 0 piece: a call of the context switch inside running loops ([`call_in_loop`]), or, one
/// piece in three, outside any.
fn switch_piece(p: &mut Prog, rng: &mut Rng) {
    if rng.chance(1, 3) {
        p.plain(rng);
        p.call(rng);
        p.plain(rng);
    } else {
        call_in_loop(p, rng);
    }
}

/// [`World::Switch`]'s context switch (at `synth::SUB`), interrupt service (at `synth::ISR`) and task 1 (at
/// [`TASK1`]), with the switch's and the service's rows marked (the service's `RETI` last), and the switch's `RET`.
///
/// The switch, AR6 at the running task's block and AR7 at the other's saved SP (in one case in two after a store of
/// RETA under an execute-conditionally, AR1 at a scratch word): RETA and CFCT stored (`*AR6+`); SP
/// then SSP swapped with the other task's, each a soft-dual packet (the load first, or the store) or a store then a
/// load; the pointers turned to the other task's; its RETA and CFCT loaded; `RET` (the fast return goes to the RETA
/// loaded and restores the loop context from its CFCT; the slow one pops the other task's stacks). The service saves SP
/// and SSP (AR5), loads its own (`MOV k16`), runs a few plain bundles, restores them (`MOV Smem`) and returns. Task 1
/// runs plain bundles and calls the switch, with no loop of its own (task 0's level registers stay as task 0 left
/// them).
fn switch_and_service(rng: &mut Rng) -> (Vec<u8>, Vec<u8>, Vec<u8>, Vec<u32>, u32) {
    let mut marked = Vec::new();
    let mut s = Prog::default();
    // in one case in two, first a store of RETA under an execute-conditionally on AC0 or AC1 above 0 (a standalone
    // `XCC`, or the paired one after it): the interpreter's, as its flush is charged only where it runs
    if rng.chance(1, 2) {
        let c = relop(4, rng.below(2) as u32) as u8;
        if rng.chance(1, 2) {
            s.bytes.extend_from_slice(&[0x96, c]);
            s.ins(RETA_TO_LMEM, &[(b'M', ar_indirect(1, 0))], false);
        } else {
            s.ins(RETA_TO_LMEM, &[(b'M', ar_indirect(1, 0))], false);
            s.bytes.extend_from_slice(&[0x9E, c]);
        }
    }
    marked.push(synth::SUB + s.bytes.len() as u32);
    s.ins(RETA_TO_LMEM, &[(b'M', ar_indirect(6, 1))], false);
    // SP's swap steps both pointers on to SSP's
    for (load, store, step) in [(SMEM_TO_SP, SP_TO_SMEM, 1), (SMEM_TO_SSP, SSP_TO_SMEM, 0)] {
        marked.push(synth::SUB + s.bytes.len() as u32);
        match rng.below(3) {
            0 => s.soft(load, store, (7, step), (6, step)),
            1 => s.soft(store, load, (6, step), (7, step)),
            _ => {
                s.ins(store, &[(b'M', ar_indirect(6, step))], false);
                marked.push(synth::SUB + s.bytes.len() as u32);
                s.ins(load, &[(b'M', ar_indirect(7, step))], false);
            }
        }
    }
    // AR6 and AR7 at the blocks' SSP: AR7 to the running task's SP, AR6 to the other task's block (through T2)
    s.ins(MOV_REG, &[(b'S', 15), (b'D', 6)], false);
    s.ins(SUB_K4, &[(b'k', 1), (b'D', 14)], false);
    s.ins(MOV_REG, &[(b'S', 14), (b'D', 15)], false);
    s.ins(MOV_REG, &[(b'S', 6), (b'D', 14)], false);
    s.ins(SUB_K4, &[(b'k', 3), (b'D', 14)], false);
    marked.push(synth::SUB + s.bytes.len() as u32);
    s.ins(LMEM_TO_RETA, &[(b'M', ar_indirect(6, 0))], false);
    let ret = synth::SUB + s.bytes.len() as u32;
    marked.push(ret);
    s.ins(RET, &[], false);
    s.bytes.extend_from_slice(&[0x20; 4]);
    let (switch, _) = s.finish();
    let mut i = Prog::default();
    i.ins(SP_TO_SMEM, &[(b'M', ar_indirect(5, 1))], false);
    i.ins(SSP_TO_SMEM, &[(b'M', ar_indirect(5, 0))], false);
    marked.push(synth::ISR + i.bytes.len() as u32);
    i.ins(K16_TO_SP, &[(b'k', SERVICE_STACKS.0)], false);
    marked.push(synth::ISR + i.bytes.len() as u32);
    i.ins(K16_TO_SSP, &[(b'k', SERVICE_STACKS.1)], false);
    for _ in 0..1 + rng.below(2) {
        i.plain(rng);
    }
    marked.push(synth::ISR + i.bytes.len() as u32);
    i.ins(SMEM_TO_SSP, &[(b'M', ar_indirect(5, 2))], false);
    marked.push(synth::ISR + i.bytes.len() as u32);
    i.ins(SMEM_TO_SP, &[(b'M', ar_indirect(5, 0))], false);
    marked.push(synth::ISR + i.bytes.len() as u32);
    i.ins(RETI, &[], false);
    i.bytes.extend_from_slice(&[0x20; 4]);
    let (isr, _) = i.finish();
    let mut k = Prog::default();
    let top = k.label();
    k.here(top);
    for _ in 0..1 + rng.below(3) {
        k.plain(rng);
    }
    k.ins(CALL_P24, &[(b'P', synth::SUB)], false);
    k.plain(rng);
    k.b(top);
    k.bytes.extend_from_slice(&[0x20, 0x20]);
    let (task1, _) = k.finish();
    (switch, isr, task1, marked, ret)
}

/// The counts a piece starts with: BRC0 (`k` from 0 to `brc - 1`) and AR4 (1 to 8), so that a branch on AR4 at the
/// loop's last bundle is taken in an iteration where the loop goes on, in its last, or not at all.
fn counts(p: &mut Prog, rng: &mut Rng, brc: u64) {
    p.ins(BRC0_K12, &[(b'k', rng.below(brc) as u32)], false);
    p.ins(MOV_K16, &[(b'K', 1 + rng.below(8) as u32), (b'D', 8 + 4)], false);
}

/// A conditional branch as a running external loop's last bundle, in one of eight shapes; the branch marked.
fn branch_at_end(p: &mut Prog, rng: &mut Rng) {
    counts(p, rng, 8);
    let out = p.label();
    match rng.below(8) {
        0 => {
            // one level: past its end when AR4 reaches 0
            let r = p.rptb(false);
            if rng.chance(1, 2) {
                p.plain(rng);
            }
            p.ar4_down();
            p.last(r);
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
        }
        1 => {
            // one level: back to its start while AR4 is above 0 (the body again as the decision left the level)
            let top = p.label();
            let r = p.rptb(false);
            p.here(top);
            p.plain(rng);
            p.ar4_down();
            p.last(r);
            p.mark();
            p.bcc(relop(4, AR4), top);
            p.plain(rng);
        }
        2 => {
            // two levels: from level 1's last bundle into level 0's code past it
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(false);
            p.ar4_down();
            p.last(r1);
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
            p.last(r0);
            p.plain(rng);
        }
        3 => {
            // two levels: from level 1's last bundle past both
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(false);
            p.ar4_down();
            p.last(r1);
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.plain(rng);
            p.last(r0);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
        }
        4 => {
            // two levels ending at the branch: back into level 0's code before level 1's set-up while AR4 is above 0
            let top = p.label();
            let r0 = p.rptb(false);
            p.here(top);
            p.plain(rng);
            let r1 = p.rptb(false);
            p.ar4_down();
            p.last(r1);
            p.last(r0);
            p.mark();
            p.bcc(relop(4, AR4), top);
            p.plain(rng);
        }
        5 => {
            // two levels ending at the branch: past both
            let r0 = p.rptb(false);
            p.plain(rng);
            let r1 = p.rptb(false);
            p.ar4_down();
            p.last(r1);
            p.last(r0);
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
        }
        6 => {
            // level 0's last bundle past level 1's loop: past its end
            let r0 = p.rptb(false);
            let r1 = p.rptb(false);
            p.plain(rng);
            p.last(r1);
            p.plain(rng);
            p.ar4_down();
            p.last(r0);
            p.mark();
            p.bcc(relop(0, AR4), out);
            p.plain(rng);
            p.here(out);
            p.plain(rng);
        }
        _ => {
            // back to the loop's own set-up while AR4 is above 0: the loop again from its start
            let top = p.label();
            p.here(top);
            let r = p.rptb(false);
            p.plain(rng);
            p.ar4_down();
            p.last(r);
            p.mark();
            p.bcc(relop(4, AR4), top);
            p.plain(rng);
        }
    }
}

/// A conditional branch out as a local loop's last bundle (one level, or level 1 inside an external level 0).
fn local_branch_at_end(p: &mut Prog, rng: &mut Rng) {
    counts(p, rng, 8);
    let out = p.label();
    if rng.chance(1, 2) {
        let r = p.rptb(true);
        p.plain(rng);
        p.ar4_down();
        p.last(r);
        p.mark();
        p.bcc(relop(0, AR4), out);
        p.plain(rng);
        p.here(out);
        p.plain(rng);
    } else {
        let r0 = p.rptb(false);
        p.plain(rng);
        let r1 = p.rptb(true);
        p.ar4_down();
        p.last(r1);
        p.mark();
        p.bcc(relop(0, AR4), out);
        p.plain(rng);
        p.here(out);
        p.plain(rng);
        p.last(r0);
        p.plain(rng);
    }
}

/// An unconditional branch out as an external loop's last bundle: the loop's one pass.
fn jump_at_end(p: &mut Prog, rng: &mut Rng) {
    p.ins(BRC0_K12, &[(b'k', rng.below(5) as u32)], false);
    let out = p.label();
    let r = p.rptb(false);
    p.plain(rng);
    p.last(r);
    p.mark();
    p.b(out);
    p.plain(rng);
    p.here(out);
    p.plain(rng);
}

/// A main program of `world`: the pointers and counts set (AR0 at REA1L's MMR, AR2, AR3 in the RAM, AR4 small, CSR,
/// BRC1 and BRS1), then pieces of the world's kind, then a branch back to the start. The marked bundles' addresses.
fn loopend_main(world: World, rng: &mut Rng) -> (Vec<u8>, Vec<u32>) {
    let mut p = Prog::default();
    p.ins(MOV_K16, &[(b'K', REA1L), (b'D', 8)], false);
    for (i, d) in DATA.iter().enumerate() {
        p.ins(
            MOV_K16,
            &[(b'K', d + rng.below(0x100) as u32), (b'D', 10 + i as u32)],
            false,
        );
    }
    p.ins(MOV_K16, &[(b'K', 1 + rng.below(10) as u32), (b'D', 8 + 4)], false);
    p.ins(CSR_K12, &[(b'k', rng.below(40) as u32)], false);
    p.ins(BRC1_K12, &[(b'k', rng.below(4) as u32)], false);
    let (piece, n): (fn(&mut Prog, &mut Rng), u32) = match world {
        World::RepeatAtEnd => (repeat_at_end, 3),
        World::BranchOut => (branch_out, 4),
        World::CondRepeatAtEnd => (cond_repeat_at_end, 2),
        World::LocalOut => (local_out, 2),
        World::NonNesting => (non_nesting, 1),
        World::BranchAtEnd => (branch_at_end, 3),
        World::LocalBranchAtEnd => (local_branch_at_end, 2),
        World::JumpAtEnd => (jump_at_end, 2),
        World::CallInLoop => (call_in_loop, 3),
        World::Switch => (switch_piece, 3),
    };
    for _ in 0..n {
        piece(&mut p, rng);
        if rng.chance(1, 2) {
            p.plain(rng);
        }
    }
    let start = p.label();
    p.labels[start] = Some(0);
    p.b(start);
    p.bytes.extend_from_slice(&[0x20, 0x20]);
    p.finish()
}

/// What a run of the cases did.
#[derive(Default, Debug)]
struct Tally {
    cases: u64,
    steps: u64,
    translated: u64,
    /// Steps both cores interpreted at random (a block's start where none would be).
    forced: u64,
    stopped: u64,
    /// The marked bundles' runs (but the random steps'), and those the interpreter made.
    marked: u64,
    marked_interp: u64,
    /// The interrupt service's `RETI` run in blocks, and by the interpreter (the calls' and the switches' worlds).
    reti: u64,
    reti_interp: u64,
    /// The returns, the subroutine's (`RET`, `RETCC`) or the context switch's (`RET`), run in blocks and by the
    /// interpreter (the calls' and the switches' worlds).
    ret: u64,
    ret_interp: u64,
    stops: std::collections::BTreeMap<String, u64>,
    mismatches: Vec<String>,
}

/// The dispatcher of case `k` over `exec`, the TIKU node's bus rules on where `rules` (the calls' and the switches'
/// worlds: calls inside loops and context switches are TIKU's, [`BusRules::FAR_WRITES`]), the code through the
/// instruction cache where `cache`.
fn translator<E: Executor<C55x>>(k: u32, exec: E, rules: bool, cache: bool) -> Dispatcher<E> {
    let o = DispatchOptions {
        hot: 1,
        chain: k.is_multiple_of(2),
        front: FrontOptions {
            segment: [8, 2, 1, 0][(k / 4 % 4) as usize],
            unit: if k % 3 == 2 { Unit::Cycles } else { Unit::Bundles },
            resumes: !k.is_multiple_of(5),
            link_rechecks: k / 3 % 2 == 1,
            bus: if rules { BusRules::ALL } else { BusRules::NONE },
            icache: cache,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    Dispatcher::of(exec, o)
}

/// One step both cores interpret: `Some(true)` where they stopped alike (noted), `None` where they differ (noted).
fn both_step(
    a: &mut Lead3<SynthBus>,
    b: &mut Lead3<SynthBus>,
    ba: &mut SynthBus,
    bb: &mut SynthBus,
    t: &mut Tally,
    at: &str,
) -> Option<bool> {
    let (sa, sb) = (a.step(ba), b.step(bb));
    if sa != sb {
        t.mismatches.push(format!("{at}: outcomes {sa:?} / {sb:?}"));
        return None;
    }
    if sa == Step::Stopped {
        if a.stopped() != b.stopped() {
            t.mismatches
                .push(format!("{at}: stops {:?} / {:?}", a.stopped(), b.stopped()));
            return None;
        }
        t.stopped += 1;
        let why = a
            .stopped()
            .map_or_else(String::new, |r| r.stop.to_string().chars().take(90).collect());
        *t.stops.entry(why).or_default() += 1;
        return Some(true);
    }
    Some(false)
}

/// Case `k` of `seed` in `world` over `exec`, `steps` bundles in lockstep. The calls' and the switches' odd cases run
/// their code through the instruction cache in memory that waits ([`WAITS`]), where a return's restored loop context
/// matters to the set-up fetches the translation owes after it (`Tx::setup_due`).
fn loopend_case<E: Executor<C55x>>(world: World, seed: u64, k: u32, steps: u32, exec: E, t: &mut Tally) {
    let waits = matches!(world, World::CallInLoop | World::Switch) && k % 2 == 1;
    WAITS.set(waits);
    loopend_run(world, seed, k, steps, exec, t, waits);
    WAITS.set(false);
}

fn loopend_run<E: Executor<C55x>>(world: World, seed: u64, k: u32, steps: u32, exec: E, t: &mut Tally, waits: bool) {
    let cfg = RefConfig::new(RefModel::Lead3Mdp);
    let cs = case_seed(seed, &[0x1EA5, world as u64, u64::from(k)]);
    let mut rng = Rng::new(cs);
    let (main, mut marked) = loopend_main(world, &mut rng);
    let calls = matches!(world, World::CallInLoop | World::Switch);
    let switch = world == World::Switch;
    // the returns counted apart: the switch's, or the subroutine's (the service's RETI, the last marked, aside)
    let (sub, isr, task1, rets) = if switch {
        let (sub, isr, task1, rows, ret) = switch_and_service(&mut rng);
        marked.extend(rows);
        (sub, isr, task1, vec![ret])
    } else if calls {
        let (sub, isr, returns) = sub_and_service(&mut rng);
        let rets = returns[..returns.len() - 1].to_vec();
        marked.extend(returns);
        (sub, isr, Vec::new(), rets)
    } else {
        (Vec::new(), Vec::new(), Vec::new(), Vec::new())
    };
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, true);
    ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::C54cm, false);
    st.mdp05 = 0;
    st.mdp67 = 0;
    st.dph = 0;
    if calls {
        // the dual stacks, the fast return (TIKU's) or the slow (a call on the 32-bit stack is the interpreter's); and
        // interrupts taken inside the loops: lines 2 to 15 enabled, INTM clear
        st.stack_mode = (cs & 1) as u8;
        st.ier = [0xFFFC, 0];
        ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::Intm, false);
    }
    if switch {
        // the switch's pointers (task 0 runs first: AR6 at its block, AR7 at task 1's saved SP) and the service's
        st.ar[1] = SCRATCH as u16;
        st.ar[5] = SAVE as u16;
        st.ar[6] = TCB[0] as u16;
        st.ar[7] = (TCB[1] + 2) as u16;
    }
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    mem.put_prog(synth::CODE, &main);
    if switch {
        // task 1, not yet run: its block holds its entry (CFCT 0) and its stacks, whose words return to its entry
        mem.put_prog(TASK1, &task1);
        mem.set_data(TCB[1], (TASK1 >> 16) as u16);
        mem.set_data(TCB[1] + 1, TASK1 as u16);
        mem.set_data(TCB[1] + 2, TASK1_STACKS.0 as u16);
        mem.set_data(TCB[1] + 3, TASK1_STACKS.1 as u16);
        mem.set_data(TASK1_STACKS.0, TASK1 as u16);
        mem.set_data(TASK1_STACKS.1, (TASK1 >> 16) as u16);
    }
    if calls {
        mem.put_prog(synth::SUB, &sub);
        mem.put_prog(synth::ISR, &isr);
        let base = u32::from(synth::VEC_PTR) << 8;
        for v in 0..32u32 {
            mem.put_prog(
                base + v * 8,
                &[
                    0x00,
                    (synth::ISR >> 16) as u8,
                    (synth::ISR >> 8) as u8,
                    synth::ISR as u8,
                ],
            );
            // a core that runs a vector's slot (bytes 4-7): the interrupt's index by mmap(), as the 6230's operating
            // systems have it (`MOV #v, mmap(@7Fh)`, as `case` lays it)
            if core_facts().vector_slot == ngfxe_cpu_c55x::VectorSlot::Executed {
                mem.put_prog(base + v * 8 + 4, &[0xE6, 0xFE, v as u8, 0x98]);
            }
        }
    }
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let mut regs = ngfxe_c55x_kit::regs_of(&st, RefModel::Lead3Mdp);
    regs.mdp05 = 0;
    regs.mdp67 = 0;
    regs.dph = 0;
    regs.st[2] &= !0x1FF;
    let mut a: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    let mut b: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    for core in [&mut a, &mut b] {
        core.force_pc(synth::CODE);
        *core.regs_mut() = regs;
        core.regs_mut().pc = synth::CODE;
        core.set_irq_inputs(IrqInputs(0));
        if waits {
            // CAEN: the code through the instruction cache
            ngfxe_cpu_c55x::status::set(
                ngfxe_cpu_c55x::StatusLayout::Lead3,
                core.regs_mut(),
                ngfxe_cpu_c55x::Mode::Caen,
                true,
            );
        }
    }
    let mut ba = SynthBus::new(&mem);
    if waits {
        // a fill a line, a half block or the whole block
        ba.cache = Some([0, 2, 3][(k / 2 % 3) as usize]);
    }
    let mut bb = ba.clone();
    let mut xl = translator(k, exec, calls, waits);
    let mut force = Rng::new(cs ^ 0x5EED_1EA5);
    // the interrupt inputs (the calls' world alone): a request now and then, held a few boundaries; a block's budget
    // the steps to the next change, so a run never crosses one
    let mut sched = vec![0u64; steps as usize];
    if calls {
        let mut irq = Rng::new(cs ^ 0x1A7E_1EA5);
        let mut lines = 0u64;
        for l in sched.iter_mut() {
            if irq.chance(1, 64) {
                lines = if irq.chance(1, 2) {
                    0
                } else {
                    1u64 << (2 + irq.below(14))
                };
            }
            *l = lines;
        }
    }
    let mut horizon = vec![steps; steps as usize];
    let mut next = steps;
    for j in (0..steps as usize).rev() {
        horizon[j] = next;
        if j == 0 || sched[j] != sched[j - 1] {
            next = j as u32;
        }
    }
    let mut set = 0u64;
    // the service's RETI: the last marked address of the calls' world
    let reti = if calls { marked.last().copied() } else { None };
    t.cases += 1;
    let mut i = 0u32;
    while i < steps {
        let at = format!("{world:?} case {k} seed {cs:#x} step {i}");
        if sched[i as usize] != set {
            set = sched[i as usize];
            a.set_irq_inputs(IrqInputs(set));
            b.set_irq_inputs(IrqInputs(set));
        }
        let budget = horizon[i as usize].min(steps) - i;
        let forced = force.chance(1, 6);
        let ran = if forced {
            0
        } else {
            xl.try_run(&mut b, &mut bb, u64::from(budget), None).unwrap_or(0)
        };
        let n = if ran > 0 {
            t.translated += ran;
            for _ in 0..ran {
                t.marked += u64::from(marked.contains(&a.regs().pc));
                t.reti += u64::from(reti == Some(a.regs().pc));
                t.ret += u64::from(rets.contains(&a.regs().pc));
                let _ = a.step(&mut ba);
            }
            ran as u32
        } else {
            if forced {
                t.forced += 1;
            } else if marked.contains(&a.regs().pc) {
                t.marked += 1;
                t.marked_interp += 1;
                t.reti_interp += u64::from(reti == Some(a.regs().pc));
                t.ret_interp += u64::from(rets.contains(&a.regs().pc));
            }
            match both_step(&mut a, &mut b, &mut ba, &mut bb, t, &at) {
                None => return,
                Some(true) => {
                    t.steps += u64::from(i) + 1;
                    return;
                }
                Some(false) => 1,
            }
        };
        if a.regs() != b.regs()
            || a.instret() != b.instret()
            || a.cycles() != b.cycles()
            || a.local() != b.local()
            || a.tripwires() != b.tripwires()
            || a.icache() != b.icache()
            || ba.ram != bb.ram
            || (ba.reads, ba.writes) != (bb.reads, bb.writes)
        {
            t.mismatches.push(format!(
                "{at} ({}): {:?}; instret {}/{} cycles {}/{}; memory the same {}",
                if ran > 0 { "after a block" } else { "after a step" },
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs()),
                b.instret(),
                a.instret(),
                b.cycles(),
                a.cycles(),
                ba.ram == bb.ram,
            ));
            return;
        }
        i += n;
    }
    t.steps += u64::from(steps);
}

fn said(what: &str, t: &Tally) -> String {
    format!(
        "xlat_synth loopend {what}: {} cases ({} stopped), {} steps, {} run translated, {} interpreted at random; the \
         marked bundles {} times, {} of them interpreted (RETI {} in blocks, {} interpreted; the returns {} in blocks, \
         {} interpreted); stops {:?}; {} mismatches",
        t.cases,
        t.stopped,
        t.steps,
        t.translated,
        t.forced,
        t.marked,
        t.marked_interp,
        t.reti,
        t.reti_interp,
        t.ret,
        t.ret_interp,
        t.stops,
        t.mismatches.len()
    )
}

/// Exact, with no stop outside `stops` (any where `None`).
fn exact(what: &str, t: &Tally, stops: Option<&[&str]>) -> String {
    let said = said(what, t);
    println!("{said}");
    assert!(
        t.mismatches.is_empty(),
        "the translator disagreed with the interpreter:\n{}",
        t.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    if let Some(s) = stops {
        for why in t.stops.keys() {
            assert!(
                s.iter().any(|w| why.contains(w)),
                "a stop not expected, {why:?}: {said}"
            );
        }
    }
    said
}

/// Exact; few stopped; most bundles in blocks, the marked ones too (where the interpreter ran every iteration of
/// the repeat, or every branch, they were half or more of the bundles, and most of the marked).
fn in_blocks(what: &str, t: &Tally) {
    let said = exact(what, t, None);
    assert!(t.stopped * 10 <= t.cases, "too many cases stopped: {said}");
    assert!(
        t.translated * 100 >= (t.steps - t.forced) * 80,
        "too few bundles in blocks: {said}"
    );
    assert!(t.marked > 1000, "too few marked bundles ran: {said}");
    assert!(
        t.marked_interp * 20 <= t.marked,
        "too many marked bundles the interpreter's: {said}"
    );
}

/// Exact; every marked bundle the interpreter's; the stops `stops` alone, at least `min_stopped` cases.
fn refused(what: &str, t: &Tally, stops: &[&str], min_stopped: u64) {
    let said = exact(what, t, Some(stops));
    assert!(t.marked > 0, "no marked bundle ran: {said}");
    assert_eq!(t.marked_interp, t.marked, "a marked bundle ran in a block: {said}");
    assert!(t.stopped >= min_stopped, "too few cases stopped: {said}");
}

/// The desktop executor.
fn native() -> impl Executor<C55x> {
    use ngfxe_xlat_native::{Native, NativeOptions};
    Native::new(NativeOptions {
        log_writes: true,
        ..NativeOptions::default()
    })
    .unwrap()
}

/// A plain single repeat over a loop's last bundle, over the safe executor.
#[test]
fn repeats_at_a_loop_s_end_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..160 {
        loopend_case(World::RepeatAtEnd, 0x1EA5_0001, k, 1_500, Safe::new(), &mut t);
    }
    in_blocks("repeats at a loop's end, the safe executor", &t);
}

/// Over the desktop executor.
#[test]
fn repeats_at_a_loop_s_end_run_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..100 {
        loopend_case(World::RepeatAtEnd, 0x1EA5_0002, k, 1_500, native(), &mut t);
    }
    in_blocks("repeats at a loop's end, the desktop executor", &t);
}

/// Branches out of running block repeats, over the safe executor.
#[test]
fn branches_out_of_loops_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..160 {
        loopend_case(World::BranchOut, 0x1EA5_0003, k, 1_500, Safe::new(), &mut t);
    }
    in_blocks("branches out of loops, the safe executor", &t);
}

/// Over the desktop executor.
#[test]
fn branches_out_of_loops_run_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..100 {
        loopend_case(World::BranchOut, 0x1EA5_0004, k, 1_500, native(), &mut t);
    }
    in_blocks("branches out of loops, the desktop executor", &t);
}

/// Conditional branches as a running external loop's last bundle, over the safe executor.
#[test]
fn branches_at_a_loop_s_end_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..160 {
        loopend_case(World::BranchAtEnd, 0x1EA5_0007, k, 1_500, Safe::new(), &mut t);
    }
    in_blocks("branches at a loop's end, the safe executor", &t);
}

/// Over the desktop executor.
#[test]
fn branches_at_a_loop_s_end_run_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..100 {
        loopend_case(World::BranchAtEnd, 0x1EA5_0008, k, 1_500, native(), &mut t);
    }
    in_blocks("branches at a loop's end, the desktop executor", &t);
}

/// Calls inside running block repeats and the returns restoring them, interrupts inside the loops, over the safe
/// executor.
#[test]
fn calls_inside_loops_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..160 {
        loopend_case(World::CallInLoop, 0x1EA5_0009, k, 1_500, Safe::new(), &mut t);
    }
    in_blocks("calls inside loops, the safe executor", &t);
    assert!(
        t.reti > 200,
        "too few interrupt returns in blocks: {}",
        said("calls inside loops", &t)
    );
    // the subroutine's returns, in memory that waits too: their restored loop context no bar to the set-up fetches'
    // rule
    assert!(
        t.ret_interp * 20 <= t.ret,
        "too many of the subroutine's returns the interpreter's: {}",
        said("calls inside loops", &t)
    );
}

/// Over the desktop executor.
#[test]
fn calls_inside_loops_run_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..100 {
        loopend_case(World::CallInLoop, 0x1EA5_000A, k, 1_500, native(), &mut t);
    }
    in_blocks("calls inside loops, the desktop executor", &t);
    assert!(
        t.reti > 100,
        "too few interrupt returns in blocks: {}",
        said("calls inside loops", &t)
    );
    // the subroutine's returns, in memory that waits too: their restored loop context no bar to the set-up fetches'
    // rule
    assert!(
        t.ret_interp * 20 <= t.ret,
        "too many of the subroutine's returns the interpreter's: {}",
        said("calls inside loops", &t)
    );
}

/// Context switches between two tasks (RETA and CFCT stored and loaded, SP and SSP swapped by soft-dual packets or
/// a store and a load, the return into the other task, from inside running loops too) and an interrupt service on
/// stacks of its own (`MOV k16, SP/SSP`, `MOV Smem, SP/SSP`), over the safe executor.
#[test]
fn context_switches_run_in_blocks_exactly() {
    let mut t = Tally::default();
    for k in 0..160 {
        loopend_case(World::Switch, 0x1EA5_000B, k, 1_500, Safe::new(), &mut t);
    }
    in_blocks("context switches, the safe executor", &t);
    assert!(
        t.reti > 200,
        "too few interrupt returns in blocks: {}",
        said("context switches", &t)
    );
    // the switch's return after the stacks' swap, in memory that waits too: no guard on the words of the call the
    // block followed, its restored loop context no bar to the set-up fetches' rule
    assert!(
        t.ret_interp * 40 <= t.ret,
        "too many of the switch's returns the interpreter's: {}",
        said("context switches", &t)
    );
}

/// Over the desktop executor.
#[test]
fn context_switches_run_in_blocks_on_the_desktop_executor() {
    let mut t = Tally::default();
    for k in 0..100 {
        loopend_case(World::Switch, 0x1EA5_000C, k, 1_500, native(), &mut t);
    }
    in_blocks("context switches, the desktop executor", &t);
    assert!(
        t.reti > 100,
        "too few interrupt returns in blocks: {}",
        said("context switches", &t)
    );
    // the switch's return after the stacks' swap, in memory that waits too: no guard on the words of the call the
    // block followed, its restored loop context no bar to the set-up fetches' rule
    assert!(
        t.ret_interp * 40 <= t.ret,
        "too many of the switch's returns the interpreter's: {}",
        said("context switches", &t)
    );
}

/// What stays the interpreter's, over both executors: `RPTCC` at a loop's end (no stop), a branch out of a local loop
/// or back within it, loops that do not nest (the interpreter stops), a conditional branch as a local loop's last
/// bundle (the interpreter stops where the loop goes on), an unconditional one as a loop's last (no stop).
#[test]
fn what_stays_the_interpreter_s_stays_so() {
    const LOCAL: &str = "a branch in a local repeat block that is not forward within it";
    const NEST: &str = "a branch into level 1's loop and out of level 0's";
    for (world, stops, min) in [
        (World::CondRepeatAtEnd, &[][..], 0),
        (World::LocalOut, &[LOCAL][..], 20),
        (World::NonNesting, &[NEST][..], 40),
        (World::LocalBranchAtEnd, &[LOCAL][..], 15),
        (World::JumpAtEnd, &[][..], 0),
    ] {
        let mut t = Tally::default();
        for k in 0..60 {
            loopend_case(world, 0x1EA5_0005, k, 1_000, Safe::new(), &mut t);
        }
        refused(&format!("{world:?}, the safe executor"), &t, stops, min);
        let mut t = Tally::default();
        for k in 0..40 {
            loopend_case(world, 0x1EA5_0006, k, 1_000, native(), &mut t);
        }
        refused(&format!("{world:?}, the desktop executor"), &t, stops, min * 2 / 3);
    }
}

/// **A conditional branch as a loop's last bundle, fetched plainly** (`BusRules::PLAIN_FETCH`): past it the block knows
/// no repeat was set up, so the loop runs in blocks, its fetches charged, to its end and by the branch out.
#[test]
fn a_plain_fetch_at_a_loop_s_last_branch() {
    use ngfxe_cpu_c55x::regs::loop_ctx::{Kind, Levels};
    let mut p = Prog::default();
    let out = p.label();
    p.ar4_down();
    let last = p.bytes.len() as u32;
    p.bcc(relop(0, AR4), out);
    p.ins(ADD_K4, &[(b'k', 3), (b'D', 0)], false);
    p.here(out);
    let past = p.bytes.len() as u32;
    p.ins(ADD_K4, &[(b'k', 5), (b'D', 0)], false);
    let code = p.finish().0;
    for turns in [300, 301] {
        let (mut a, mut b, mut ba, mut bb) = loop_case(1);
        for bus in [&mut ba, &mut bb] {
            bus.cache = Some(2);
            bus.word_wait = cache::WORD_WAIT;
            let at = synth::CODE as usize;
            bus.ram[at..at + code.len()].copy_from_slice(&code);
        }
        for c in [&mut a, &mut b] {
            c.set_rate(13, 1);
            assert!(c.set_mode(ngfxe_cpu_c55x::Mode::Caen, false));
            let r = c.regs_mut();
            r.loop_ctx = Levels {
                l0: Some(Kind::External),
                l1: None,
            }
            .code()
            .unwrap();
            r.rsa[0] = synth::CODE;
            r.rea[0] = synth::CODE + last;
            r.brc[0] = turns - 1;
            r.ar[4] = 300;
            r.flow.ibq = [0, 0];
        }
        let mut xl = Dispatcher::new(
            Safe::new(),
            DispatchOptions {
                hot: 1,
                min_start: 1,
                front: FrontOptions {
                    icache: true,
                    bus: BusRules::PLAIN_FETCH,
                    ..FrontOptions::default()
                },
                ..DispatchOptions::default()
            },
        );
        let ran = lockstep(&mut a, &mut b, &mut ba, &mut bb, &mut xl, 600).unwrap();
        assert_eq!(a.regs().pc, synth::CODE + past);
        assert_eq!(a.regs().loop_ctx, 0);
        assert!(a.stopped().is_none() && b.stopped().is_none());
        assert!(ran > 550, "{ran} translated out of 600");
    }
}
