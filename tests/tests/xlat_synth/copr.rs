// SPDX-License-Identifier: MPL-2.0

//! **TI's hardware extensions in blocks** (`copr()`, `ngfxe_cpu_c55x::copr`): programs of the extensions' bundles, built
//! with the encoder (never cut from firmware), in every arrangement `ngfxe_isa_c55x::copr` makes one operation of and in
//! those outside the data flows, straight, under single repeats and in block repeats, among plain instructions. Two
//! cores run each program in lockstep, one interpreting every bundle and one running the dispatcher's blocks wherever it
//! can enter one, each beside its own coprocessor: the A-DSP's extensions (`ngfxe_ip_tiku::hwe`, as TIKU's node drives
//! them), or a test one ([`Toy`]) whose results take every pattern (ACx and ACy each written or not, any 40-bit value).
//! After every block and step the registers, the counts, the memory, the bus's data reads and writes and the
//! coprocessor's whole state must match.

use super::case::data_pages;
use super::*;

use ngfxe_cpu_c55x::copr::{CoprOp, CoprResult, Shape as CoprShape};
use ngfxe_ip_tiku::hwe::{Flow, Hwe, Op as HweOp};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::{ar_indirect, dual_indirect};
use ngfxe_isa_c55x::soft_dual;
use ngfxe_isa_c55x::table::Qual;

/// The coprocessor beside a case's core.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Coproc {
    /// The A-DSP's extensions, driven as TIKU's node drives them (its bus's `copr`).
    Hwe(Box<Hwe>),
    /// A test coprocessor.
    Toy(Toy),
}

impl Coproc {
    /// Runs `op` as TIKU's node does: an arrangement outside the data flows is a no-operation the coprocessor counts.
    pub(super) fn run(&mut self, op: &CoprOp) -> CoprResult {
        match self {
            Coproc::Hwe(h) => {
                let flow = match op.shape {
                    None => {
                        h.nop();
                        return CoprResult::default();
                    }
                    Some(CoprShape::Xy) => Flow::Xy,
                    Some(CoprShape::Dual) => Flow::Dual,
                    Some(CoprShape::Acc) => Flow::Acc,
                    Some(CoprShape::Long) => Flow::Long,
                };
                let out = h.run(&HweOp {
                    code: op.code,
                    flow,
                    acx: op.acx,
                    acy: op.acy,
                    mem: op.mem,
                });
                CoprResult {
                    acx: out.acx,
                    acy: out.acy,
                }
            }
            Coproc::Toy(t) => t.run(op),
        }
    }

    /// The operations it ran.
    pub(super) fn ops(&self) -> u64 {
        match self {
            Coproc::Hwe(h) => h.n_ops,
            Coproc::Toy(t) => t.n,
        }
    }
}

/// A test coprocessor: every operation folded into its state, its results drawn from it, so that an operation made twice,
/// left out, reordered or handed other operands shows in all that follow; ACx and ACy each written or not, any 40-bit
/// value; nothing written for an arrangement outside the data flows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Toy {
    h: u64,
    n: u64,
}

impl Toy {
    fn run(&mut self, op: &CoprOp) -> CoprResult {
        const M40: u64 = 0xFF_FFFF_FFFF;
        let shape: u64 = match op.shape {
            None => 0,
            Some(CoprShape::Xy) => 1,
            Some(CoprShape::Dual) => 2,
            Some(CoprShape::Acc) => 3,
            Some(CoprShape::Long) => 4,
        };
        let x = self.h.rotate_left(7)
            ^ u64::from(op.code)
            ^ shape << 8
            ^ op.acx.rotate_left(13)
            ^ op.acy.rotate_left(29)
            ^ u64::from(op.mem[0]) << 3
            ^ u64::from(op.mem[1]) << 21
            ^ u64::from(op.mem[2]) << 43;
        self.h = (x ^ x >> 31).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.n += 1;
        if op.shape.is_none() {
            return CoprResult::default();
        }
        CoprResult {
            acx: (self.h >> 62 & 1 != 0).then_some(self.h >> 5 & M40),
            acy: (self.h >> 61 & 3 != 0).then_some(self.h.rotate_left(23) & M40),
        }
    }
}

// ---- the programs -----------------------------------------------------------------------------------------------

/// `MACM[R][40] … >> #16` with `copr()`: `ACy = copr(k8, ACx, Xmem, Ymem)`.
const MACM: &str = "10000110 mmmmmmnn nnnnssdd 010guwUr";
/// The dual MACs with `copr()`: `ACx, ACy = copr(k8, ACx, ACy, Xmem, Ymem, Cmem)`, the code's bit 4 clear and set.
const DUAL_84: &str = "10000100 mmmmmmnn nnnn00cc uwddbbgr";
const DUAL_85: &str = "10000101 mmmmmmnn nnnn01cc uwddbbgr";
/// The 24-bit form, `dbl(Lmem) = ACx, copr()`.
const STORE: &str = "11101011 MMMMMMMM kkss00kk";
/// The 16-bit form, `copr(k6)`.
const K6: &str = "0101111E 01kkkkkk";
/// `ADD dbl(Lmem), ACx, ACy`.
const ADD_DBL: &str = "11101101 MMMMMMMM ssdd000x";
/// The `0x54` family (`ADD[R]V`, `SQA[R]`, `SQS[R]`, `MPY[R]`, `SQR[R]`, `ROUND`, `SAT[R]` `ACx, ACy`).
const ACC: [&str; 7] = [
    "0101010E ddss000r",
    "0101010E ddss001r",
    "0101010E ddss010r",
    "0101010E ddss011r",
    "0101010E ddss100r",
    "0101010E ddss101r",
    "0101010E ddss110r",
];
/// `MOV K16, dst` (an AR's code 8 + n).
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
/// `ADD #k4, dst`, a plain instruction between the extensions'.
const ADD_K4: &str = "0100000E kkkkDDDD";
/// `B L16` (relative to the next instruction).
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
/// `RPT #k8`: the next bundle `k + 1` times.
const RPT_K8: &str = "0100110E kkkkkkkk";
/// `MOV #k12, BRC0`, then a local block repeat whose last bundle starts `l` bytes past it (`RPTBLOCAL`).
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
const RPTBLOCAL: &str = "0100101E 1lllllll";

/// The DCT/IDCT's codes (`ngfxe_ip_tiku::hwe::dct::code`).
const DCT_CODES: [u8; 20] = [
    0x24, 0x20, 0x21, 0x33, 0x32, 0x26, 0x27, 0x25, 0x22, 0x23, 0x2D, 0x2F, 0x2E, 0x3A, 0x3B, 0x29, 0x28, 0x2C, 0x2A,
    0x2B,
];

/// The arrangements, for the cases' tally.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Form {
    /// The qualified `MACM` (`Xy`).
    Xy,
    /// A qualified dual MAC (`Dual`).
    Dual,
    /// The 24-bit store and a `0x54` row (`Acc`).
    StoreAcc,
    /// The soft-dual `ADD dbl(Xmem)` and the store (`Long`).
    SoftLong,
    /// `ADD dbl(Lmem) || copr(k6)` (`Long`).
    LongK6,
    /// A `0x54` row `|| copr(k6)` (`Acc`).
    AccK6,
    /// An arrangement outside the data flows (no-operation).
    Nop,
}

/// A program under construction: its bytes, and the arrangements it holds.
#[derive(Default)]
struct Prog {
    bytes: Vec<u8>,
    forms: Vec<Form>,
}

impl Prog {
    fn ins(&mut self, bits: &str, fields: &[(u8, u32)], e: bool, quals: &[Qual]) -> &mut Self {
        let enc = encode_bits(bits, fields, e, None, quals).unwrap_or_else(|err| panic!("{bits}: {err:?}"));
        self.bytes.extend_from_slice(enc.bytes());
        self
    }
}

/// The ARs the programs point with, each set at the program's start: AR2 to AR5.
const ARS: [u32; 4] = [2, 3, 4, 5];

/// Where the pointers start: data words of page 0, past the program (`synth::CODE`'s words) and its stack; in a case of
/// circular pointers, their buffers' starts (BSA23 for AR2 and AR3, BSA45 for AR4 and AR5), each pointer an index
/// below [`BUFFER`].
const DATA: [u16; 4] = [0x9000, 0xA400, 0xB800, 0xCC00];
/// A circular buffer's size (BK03, BK47).
const BUFFER: u16 = 0x200;

/// Two different ARs of [`ARS`]: no instruction modifies one pointer twice (the interpreter stops).
fn two_ars(rng: &mut Rng) -> (u32, u32) {
    let a = rng.below(4) as usize;
    let b = (a + 1 + rng.below(3) as usize) % 4;
    (ARS[a], ARS[b])
}

/// Dual operands on two different ARs, each with any modifier (Table 6-2).
fn dual_ops(rng: &mut Rng) -> (u32, u32) {
    let (a, b) = two_ars(rng);
    (
        dual_indirect(a, rng.below(8) as u32),
        dual_indirect(b, rng.below(8) as u32),
    )
}

/// A single (or long) memory operand: one of [`ARS`] with a modifier that takes no extension word (Table 6-2: not
/// `0110`, `0111`, nor `1000`, the special group's). No direct one: DP's page would put a store into the program.
fn smem_op(rng: &mut Rng) -> u32 {
    const CODES: [u32; 13] = [0, 1, 2, 3, 4, 5, 9, 10, 11, 12, 13, 14, 15];
    ar_indirect(rng.pick(&ARS), rng.pick(&CODES))
}

/// A code for the qualified `MACM` (`001` then five bits): the DCT/IDCT's mostly.
fn xy_code(rng: &mut Rng) -> u8 {
    if rng.chance(3, 4) {
        rng.pick(&DCT_CODES)
    } else {
        0x20 | rng.bits(5) as u8
    }
}

/// A code for a dual MAC (`010` then five bits): the motion estimation's init at a distance SPRU098 gives, or its
/// running codes, or any.
fn dual_code(rng: &mut Rng) -> u8 {
    match rng.below(10) {
        0..=2 => 0x50 | rng.pick(&[0b001u8, 0b010, 0b100, 0b101, 0b110]) << 1 | rng.bits(1) as u8,
        3..=8 => 0x40 | rng.bits(4) as u8,
        _ => 0x40 | rng.bits(5) as u8,
    }
}

/// A code an `Acc` or a `Long` arrangement carries: the pixel interpolation's (its init and its running codes) or the
/// DCT/IDCT's mostly, else any of `limit` and below.
fn acc_code(rng: &mut Rng, limit: u8) -> u8 {
    let c = match rng.below(10) {
        0..=1 => rng.bits(4) as u8,
        2..=6 => 0x10 + rng.below(14) as u8,
        7..=8 => rng.pick(&DCT_CODES),
        _ => rng.bits(8) as u8,
    };
    if c > limit { c & limit } else { c }
}

/// Appends one of the extensions' bundles in a random arrangement; `mac` keeps to the multiply-accumulates' (the two
/// qualified rows, which a single repeat may repeat).
fn copr_bundle(rng: &mut Rng, p: &mut Prog, mac: bool) {
    let ac = |rng: &mut Rng| rng.bits(2) as u32;
    let bit = |rng: &mut Rng| rng.bits(1) as u32;
    let form = match rng.below(if mac { 10 } else { 20 }) {
        0..=4 => Form::Xy,
        5..=9 => Form::Dual,
        10..=11 => Form::StoreAcc,
        12..=14 => Form::SoftLong,
        15..=16 => Form::LongK6,
        17..=18 => Form::AccK6,
        _ => Form::Nop,
    };
    match form {
        Form::Xy => {
            let c = u32::from(xy_code(rng));
            let (x, y) = dual_ops(rng);
            p.ins(
                MACM,
                &[
                    (b'm', x),
                    (b'n', y),
                    (b's', ac(rng)),
                    (b'd', ac(rng)),
                    (b'g', c >> 4 & 1),
                    (b'u', c >> 3 & 1),
                    (b'w', c >> 2 & 1),
                    (b'U', c >> 1 & 1),
                    (b'r', c & 1),
                ],
                false,
                &[Qual::Copr],
            );
        }
        Form::Dual => {
            let c = u32::from(dual_code(rng));
            let row = if c & 0x10 != 0 { DUAL_85 } else { DUAL_84 };
            let (x, y) = dual_ops(rng);
            // ACx and ACy now and then one accumulator (the core stops there, as at a dual MAC's)
            let d = ac(rng);
            let b = if rng.chance(1, 32) { d } else { ac(rng) };
            p.ins(
                row,
                &[
                    (b'm', x),
                    (b'n', y),
                    (b'c', rng.bits(2) as u32),
                    (b'd', d),
                    (b'b', b),
                    (b'u', c >> 3 & 1),
                    (b'w', c >> 2 & 1),
                    (b'g', c >> 1 & 1),
                    (b'r', c & 1),
                ],
                false,
                &[Qual::Copr],
            );
        }
        Form::StoreAcc => {
            // the code's high nibble the row's `OOO r`, its low the store's `k`
            let c = u32::from(acc_code(rng, 0xDF));
            p.ins(
                STORE,
                &[(b'M', smem_op(rng)), (b'k', c & 15), (b's', ac(rng))],
                false,
                &[],
            );
            p.ins(
                ACC[(c >> 5) as usize % 7],
                &[(b'd', ac(rng)), (b's', ac(rng)), (b'r', c >> 4 & 1)],
                true,
                &[],
            );
        }
        Form::SoftLong => {
            // ADD dbl(*Xmem), ACx, ACy :: dbl(*Ymem) = ACz, copr(): the code `000 x` then the store's `k`
            let c = u32::from(acc_code(rng, 0x1F));
            let add = encode_bits(
                ADD_DBL,
                &[(b's', ac(rng)), (b'd', ac(rng)), (b'x', c >> 4 & 1)],
                false,
                None,
                &[],
            )
            .unwrap();
            let store = encode_bits(STORE, &[(b'k', c & 15), (b's', ac(rng))], false, None, &[]).unwrap();
            let (x, y) = dual_ops(rng);
            let pk = soft_dual::encode_memory(&add, &store, x as u8, y as u8).unwrap();
            p.bytes.extend_from_slice(pk.bytes());
        }
        Form::LongK6 => {
            let c = u32::from(acc_code(rng, 0x3F));
            p.ins(
                ADD_DBL,
                &[(b'M', smem_op(rng)), (b's', ac(rng)), (b'd', ac(rng)), (b'x', bit(rng))],
                false,
                &[],
            );
            p.ins(K6, &[(b'k', c)], true, &[]);
        }
        Form::AccK6 => {
            let c = u32::from(acc_code(rng, 0x3F));
            p.ins(
                ACC[rng.below(7) as usize],
                &[(b'd', ac(rng)), (b's', ac(rng)), (b'r', bit(rng))],
                false,
                &[],
            );
            p.ins(K6, &[(b'k', c)], true, &[]);
        }
        Form::Nop => match rng.below(3) {
            // copr() on a long load, the store alone, copr(k6) after a MAC
            0 => {
                p.ins(
                    "11101101 MMMMMMMM xxdd100g",
                    &[(b'M', smem_op(rng)), (b'd', ac(rng)), (b'g', bit(rng))],
                    false,
                    &[Qual::Copr],
                );
            }
            1 => {
                p.ins(
                    STORE,
                    &[(b'M', smem_op(rng)), (b'k', rng.bits(4) as u32), (b's', ac(rng))],
                    false,
                    &[],
                );
            }
            _ => {
                p.ins("0101011E ddsstt0r", &[(b'd', ac(rng)), (b's', ac(rng))], false, &[]);
                p.ins(K6, &[(b'k', rng.bits(6) as u32)], true, &[]);
            }
        },
    }
    p.forms.push(form);
}

/// A main program of the extensions' bundles: the pointers set (each an index into its circular buffer where
/// `circular`), then runs of them straight, single repeats over one, and local block repeats over one to three, among
/// plain instructions; then a branch back to the start.
pub(super) fn copr_main(rng: &mut Rng, circular: bool) -> (Vec<u8>, Vec<Form>) {
    let mut p = Prog::default();
    for (i, &n) in ARS.iter().enumerate() {
        let at = if circular {
            rng.below(u64::from(BUFFER)) as u32
        } else {
            u32::from(DATA[i]) + rng.below(0x100) as u32
        };
        p.ins(MOV_K16, &[(b'K', at), (b'D', 8 + n)], false, &[]);
    }
    for _ in 0..6 {
        match rng.below(6) {
            0..=2 => {
                for _ in 0..1 + rng.below(4) {
                    copr_bundle(rng, &mut p, false);
                }
            }
            3 => {
                p.ins(RPT_K8, &[(b'k', rng.below(24) as u32)], false, &[]);
                copr_bundle(rng, &mut p, true);
            }
            4 => {
                // BRC0 = #k, then a local block repeat over one to three of them: `RPTBLOCAL`'s operand the offset of
                // the body's last bundle from the body's start
                let mut body = Prog::default();
                for _ in 0..rng.below(3) {
                    copr_bundle(rng, &mut body, false);
                }
                let l = body.bytes.len() as u32;
                copr_bundle(rng, &mut body, false);
                p.ins(BRC0_K12, &[(b'k', 1 + rng.below(20) as u32)], false, &[]);
                p.ins(RPTBLOCAL, &[(b'l', l)], false, &[]);
                p.bytes.extend_from_slice(&body.bytes);
                p.forms.extend(body.forms);
            }
            _ => {
                p.ins(
                    ADD_K4,
                    &[(b'k', rng.bits(4) as u32), (b'D', rng.bits(4) as u32 & 3)],
                    false,
                    &[],
                );
            }
        }
    }
    // B L16 back to the start: relative to the next instruction, three bytes on; then NOPs, so that the memory's
    // random bytes after it are never read as its parallel second
    let back = -(p.bytes.len() as i32 + 3);
    p.ins(B_L16, &[(b'L', back as u32 & 0xFFFF)], false, &[]);
    p.bytes.extend_from_slice(&[0x20, 0x20]);
    (p.bytes, p.forms)
}

// ---- the cases ----------------------------------------------------------------------------------------------------

/// What a run of the cases did.
#[derive(Default, Debug)]
pub(super) struct CoprTally {
    pub(super) cases: u64,
    pub(super) steps: u64,
    pub(super) translated_steps: u64,
    /// The coprocessor's operations, and those blocks made.
    pub(super) ops: u64,
    pub(super) ops_in_blocks: u64,
    /// The arrangements the programs held: [`Form`]'s order.
    pub(super) forms: [u64; 7],
    /// Cases that ended at a stop (both cores alike), by the stop's words.
    pub(super) stopped: u64,
    pub(super) stops: std::collections::BTreeMap<String, u64>,
    /// The translator's refusals of the extensions' bundles (its reasons that name `copr()`), by reason: none in these
    /// programs, whose every arrangement is the block's.
    pub(super) refusals: std::collections::BTreeMap<String, u64>,
    pub(super) mismatches: Vec<String>,
}

impl CoprTally {
    /// Fails with the first mismatches, if any.
    pub(super) fn check(&self) {
        assert!(
            self.mismatches.is_empty(),
            "the translator disagreed with the interpreter beside the coprocessor:\n{}",
            self.mismatches.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}

/// How a case's coprocessor and translator are set.
#[derive(Clone, Copy, Debug)]
pub(super) struct CoprCase {
    /// The test coprocessor ([`Toy`]), else the A-DSP's extensions.
    pub(super) toy: bool,
    /// No coprocessor on the bus: the core stops at the first of the extensions' bundles, and a block hands it over.
    pub(super) none: bool,
    /// The bundles a case runs.
    pub(super) steps: u32,
}

/// The dispatcher of case `k` over `exec`: the budget in bundles or cycles, its segments, resume points, the port
/// rule, links and the recheck ends' checks varied by case, as TIKU's A-DSP sets them in some.
fn copr_translator<E: Executor<C55x>>(k: u32, cache: bool, exec: E) -> Dispatcher<E> {
    let o = DispatchOptions {
        hot: 1,
        chain: k.is_multiple_of(2),
        front: FrontOptions {
            io: if k % 4 == 1 { IoMode::FirstBundle } else { IoMode::Any },
            segment: [8, 2, 1, 0][(k / 4 % 4) as usize],
            unit: if k % 3 == 2 { Unit::Cycles } else { Unit::Bundles },
            resumes: !k.is_multiple_of(5),
            icache: cache,
            link_rechecks: k / 3 % 2 == 1,
            copr: true,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    Dispatcher::of(exec, o)
}

/// One case over `exec`: case `k` of `seed`'s programs on a tamed random state of [`MODEL`]'s cores, the pointers in page
/// 0's data, run in lockstep as `c` says.
pub(super) fn copr_case<E: Executor<C55x>>(seed: u64, k: u32, c: CoprCase, exec: E, t: &mut CoprTally) {
    let cfg = model_config();
    let cs = case_seed(seed, &[0xC0B2, u64::from(k)]);
    let mut rng = Rng::new(cs);
    // linear pointers in three cases of four, else circular ones, each in a buffer that holds it
    let circular = k.is_multiple_of(4);
    let (main, forms) = copr_main(&mut rng, circular);
    for f in &forms {
        t.forms[*f as usize] += 1;
    }
    let mut st = synth::state(&mut rng, cfg.model, synth::CODE);
    synth::tame(&mut rng, cfg.model, &mut st, true);
    ngfxe_c55x_ref::model::status::set_flag(cfg.model, &mut st, Flag::C54cm, false);
    data_pages(cfg.model, &mut st, 0);
    let mut mem = synth::memory(&mut rng, cfg.model, &st);
    mem.put_prog(synth::CODE, &main);
    let ccfg = ngfxe_c55x_kit::core_config(&cfg);
    let mut regs = ngfxe_c55x_kit::regs_of(&st, cfg.model);
    regs.cdp = 0xE000 + rng.below(0x100) as u16;
    regs.cdph = 0;
    // small steps for the T modifiers, either way
    regs.t[0] = (rng.below(17) as u16).wrapping_sub(8);
    regs.t[1] = (rng.below(17) as u16).wrapping_sub(8);
    // AR2-AR5 linear, or circular in buffers at the data's starts (CDP linear)
    regs.st[2] &= !(0b11_1100 | 1 << 8);
    if circular {
        regs.st[2] |= 0b11_1100;
        regs.bk[0] = BUFFER;
        regs.bk[1] = BUFFER;
        regs.bsa[1] = DATA[0];
        regs.bsa[2] = DATA[2];
    }
    // revision 2's cores here have no instruction cache
    let cache = cfg.model == RefModel::Lead3Mdp && k % 3 == 1;
    let mut a: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    let mut b: Box<Lead3<SynthBus>> = Box::new(Lead3::new(ccfg));
    for core in [&mut a, &mut b] {
        core.force_pc(synth::CODE);
        *core.regs_mut() = regs;
        core.regs_mut().pc = synth::CODE;
        core.set_irq_inputs(IrqInputs(0));
        if cache {
            ngfxe_cpu_c55x::status::set(
                ngfxe_cpu_c55x::StatusLayout::Lead3,
                core.regs_mut(),
                ngfxe_cpu_c55x::Mode::Caen,
                true,
            );
        }
    }
    let mut ba = SynthBus::new(&mem);
    ba.copr = (!c.none).then(|| {
        if c.toy {
            Coproc::Toy(Toy::default())
        } else {
            Coproc::Hwe(Box::default())
        }
    });
    if cache {
        ba.cache = Some([0, 2, 3][(k / 3 % 3) as usize]);
    }
    let mut bb = ba.clone();
    let mut xl = copr_translator(k, cache, exec);
    t.cases += 1;
    let ops_of = |bus: &SynthBus| bus.copr.as_ref().map_or(0, Coproc::ops);
    let mut i = 0u32;
    while i < c.steps {
        let before = ops_of(&bb);
        let ran = xl.try_run(&mut b, &mut bb, u64::from(c.steps - i), None).unwrap_or(0);
        let n = if ran > 0 {
            t.translated_steps += ran;
            t.ops_in_blocks += ops_of(&bb) - before;
            for _ in 0..ran {
                let _ = a.step(&mut ba);
            }
            ran as u32
        } else {
            let (sa, sb) = (a.step(&mut ba), b.step(&mut bb));
            if sa != sb {
                t.mismatches
                    .push(format!("case {k} seed {cs:#x} step {i}: outcomes {sa:?} / {sb:?}"));
                return;
            }
            if sa == Step::Stopped {
                if a.stopped() != b.stopped() {
                    t.mismatches.push(format!(
                        "case {k} seed {cs:#x} step {i}: stops {:?} / {:?}",
                        a.stopped(),
                        b.stopped()
                    ));
                }
                t.stopped += 1;
                let why = a.stopped().map_or_else(String::new, |r| {
                    let s = r.stop.to_string();
                    s.chars().take(90).collect()
                });
                if ngfxe_host::roots::flag("NGFXE_XLAT_SYNTH_COPR_STOPS") {
                    println!(
                        "case {k} seed {cs:#x}: stopped at bundle {i}, pc {:06X} (the program {:06X}-{:06X}): {why}",
                        a.regs().pc,
                        synth::CODE,
                        synth::CODE + main.len() as u32
                    );
                }
                *t.stops.entry(why).or_default() += 1;
                t.steps += u64::from(i) + 1;
                t.ops += ops_of(&ba);
                refusals(&xl, t);
                return;
            }
            1
        };
        if a.regs() != b.regs()
            || a.instret() != b.instret()
            || a.cycles() != b.cycles()
            || a.local() != b.local()
            || a.tripwires() != b.tripwires()
            || a.icache() != b.icache()
            || ba.ram != bb.ram
            || ba.copr != bb.copr
            || (ba.reads, ba.writes) != (bb.reads, bb.writes)
        {
            t.mismatches.push(format!(
                "case {k} seed {cs:#x} step {i} ({}): {:?}; instret {}/{} cycles {}/{}; memory the same {}; the \
                 coprocessor the same {} ({} / {} operations); data reads {}/{} writes {}/{}",
                if ran > 0 { "after a block" } else { "after a step" },
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs()),
                b.instret(),
                a.instret(),
                b.cycles(),
                a.cycles(),
                ba.ram == bb.ram,
                ba.copr == bb.copr,
                ops_of(&bb),
                ops_of(&ba),
                bb.reads,
                ba.reads,
                bb.writes,
                ba.writes,
            ));
            return;
        }
        i += n;
    }
    t.steps += u64::from(c.steps);
    t.ops += ops_of(&ba);
    refusals(&xl, t);
}

/// The translator's refusals of the extensions' bundles in a case, into the tally (its reasons that name `copr()`).
fn refusals<E: Executor<C55x>>(xl: &Dispatcher<E>, t: &mut CoprTally) {
    for (why, n) in xl.stats().why {
        if why.contains("copr()") {
            *t.refusals.entry(why.to_string()).or_default() += n;
        }
    }
}

/// `cases` cases of `seed` over the safe executor, as `c` says.
pub(super) fn copr_run(seed: u64, cases: u32, c: CoprCase) -> CoprTally {
    let mut t = CoprTally::default();
    for k in 0..cases {
        copr_case(seed, k, c, Safe::new(), &mut t);
    }
    t
}

/// What a run did, as a line.
fn said(what: &str, t: &CoprTally) -> String {
    format!(
        "xlat_synth copr {what}: {} cases ({} stopped), {} steps, {} run translated; {} operations, {} of them in \
         blocks; arrangements {:?}; stops {:?}; the extensions' bundles refused {:?}; {} mismatches",
        t.cases,
        t.stopped,
        t.steps,
        t.translated_steps,
        t.ops,
        t.ops_in_blocks,
        t.forms,
        t.stops,
        t.refusals,
        t.mismatches.len()
    )
}

/// The cases' common checks: exact; most run to their end; every arrangement drawn; most operations in blocks.
pub(super) fn held(what: &str, t: &CoprTally) {
    println!("{}", said(what, t));
    t.check();
    assert!(t.stopped * 10 <= t.cases, "too many cases stopped: {}", said(what, t));
    assert!(
        t.forms.iter().all(|&n| n > 0),
        "an arrangement never drawn: {}",
        said(what, t)
    );
    assert!(
        t.ops_in_blocks * 2 > t.ops,
        "too few operations in blocks: {}",
        said(what, t)
    );
    assert!(
        t.refusals.is_empty(),
        "the extensions' bundles refused: {}",
        said(what, t)
    );
}

/// Beside the A-DSP's extensions, over the safe executor: every operation's result as the interpreter's.
#[test]
fn copr_bundles_translate_exactly_beside_the_extensions() {
    let c = CoprCase {
        toy: false,
        none: false,
        steps: 1_500,
    };
    held("beside the extensions", &copr_run(0xC0B2_0001, 160, c));
}

/// Beside the test coprocessor, whose results take every pattern (each accumulator written or not, any 40 bits, one
/// accumulator for both).
#[test]
fn copr_bundles_translate_exactly_beside_a_test_coprocessor() {
    let c = CoprCase {
        toy: true,
        none: false,
        steps: 1_500,
    };
    held("beside a test coprocessor", &copr_run(0xC0B2_0002, 160, c));
}

/// The desktop executor, beside both coprocessors in turn.
#[test]
fn copr_bundles_translate_exactly_on_the_desktop_executor() {
    use ngfxe_xlat_native::{Native, NativeOptions};
    let mut t = CoprTally::default();
    for k in 0..120 {
        let exec = Native::new(NativeOptions {
            log_writes: true,
            ..NativeOptions::default()
        })
        .unwrap();
        let c = CoprCase {
            toy: k % 2 == 1,
            none: false,
            steps: 1_500,
        };
        copr_case(0xC0B2_0003, k, c, exec, &mut t);
    }
    held("on the desktop executor", &t);
}

/// Made through the wire, as the browser's second worker makes blocks from copies (the front end's options among
/// them), beside both coprocessors in turn.
#[test]
fn copr_bundles_translate_exactly_through_the_wire() {
    let mut t = CoprTally::default();
    for k in 0..120 {
        let exec = Scheduled::new(Safe::new(), Schedule::Instant).through_wire(Box::new(Maker::<SynthBus>::new()));
        let exec = if k % 2 == 0 { exec } else { exec.one_round() };
        let c = CoprCase {
            toy: k % 3 == 1,
            none: false,
            steps: 1_200,
        };
        copr_case(0xC0B2_0004, k, c, exec, &mut t);
    }
    held("through the wire", &t);
}

/// A bus with no coprocessor whose blocks were made as if it had one: the block leaves at the extensions' first bundle
/// with nothing done, and the interpreter stops there as it stops on its own.
#[test]
fn a_bus_without_the_coprocessor_stops_where_the_interpreter_does() {
    let c = CoprCase {
        toy: false,
        none: true,
        steps: 400,
    };
    let t = copr_run(0xC0B2_0005, 40, c);
    println!("{}", said("with no coprocessor", &t));
    t.check();
    assert_eq!(
        (t.stopped, t.ops),
        (t.cases, 0),
        "every case stops, nothing run: {}",
        said("none", &t)
    );
}
