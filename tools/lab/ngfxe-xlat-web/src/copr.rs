// SPDX-License-Identifier: MPL-2.0

//! **TI's hardware extensions' browser leg**: programs of their `copr()` bundles over the browser executor — blocks
//! lowered to wasm, the coprocessor's call imported by the modules whose blocks hold one, compiled by the engine that
//! runs this module and called through its function table (`JsHost<C55x<Ram80K>>`, the A-DSP's geometry) — each held to
//! a shadow interpreter after every block and step: the registers, the cycles, the memory and the coprocessor's whole
//! state. The coprocessor is the A-DSP's extensions (`ngfxe_ip_tiku::hwe`, driven as TIKU's node drives them), or a
//! test one whose results take every pattern (each accumulator written or not, any 40-bit value). The programs are
//! built with the encoder, in every arrangement `ngfxe_isa_c55x::copr` makes one operation of and some outside the data
//! flows, straight and under single and block repeats: no firmware, no recorded world.

use ngfxe_cpu_c55x::copr::{CoprOp, CoprResult, Shape};
use ngfxe_cpu_c55x::{BusFault, C55xBus, Config, Lead3, Step};
use ngfxe_emu_core::Origin;
use ngfxe_ip_tiku::hwe::{Flow, Hwe, Op as HweOp};
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::{ar_indirect, dual_indirect};
use ngfxe_isa_c55x::soft_dual;
use ngfxe_isa_c55x::table::Qual;
use ngfxe_xlat::exec::Access;
use ngfxe_xlat_c55x::dispatch::{DispatchOptions, Dispatcher, Ram};
use ngfxe_xlat_c55x::front::{FrontOptions, IoMode, Unit};
use ngfxe_xlat_c55x::{C55x, Geometry, Ports, Ram80K};
use ngfxe_xlat_testkit::replay::start_regs;
use ngfxe_xlat_wasm::exec::{Waiting, WasmExec, WasmOptions};
use ngfxe_xlat_wasm::js::JsHost;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::prog::{Rng, ins};

/// The bundles a case runs.
const STEPS: u64 = 3_000;
/// The cases: each a program and a state, the test coprocessor in every other.
const CASES: u64 = 24;

/// Where the program lies (program bytes), and where its pointers start (data words of page 0).
const CODE: u32 = 0x8000;
const DATA: [u16; 4] = [0x9000, 0xA400, 0xB800, 0xCC00];
/// The ARs the programs point with.
const ARS: [u32; 4] = [2, 3, 4, 5];

/// The coprocessor beside a core.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Coproc {
    /// The A-DSP's extensions.
    Hwe(Box<Hwe>),
    /// A test coprocessor: every operation folded into its state, its results drawn from it.
    Toy(u64),
}

impl Coproc {
    /// Runs `op` as TIKU's node does (`Fab::copr`).
    fn run(&mut self, op: &CoprOp) -> CoprResult {
        match self {
            Coproc::Hwe(h) => {
                let flow = match op.shape {
                    None => {
                        h.nop();
                        return CoprResult::default();
                    }
                    Some(Shape::Xy) => Flow::Xy,
                    Some(Shape::Dual) => Flow::Dual,
                    Some(Shape::Acc) => Flow::Acc,
                    Some(Shape::Long) => Flow::Long,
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
            Coproc::Toy(h) => {
                const M40: u64 = 0xFF_FFFF_FFFF;
                let x = h.rotate_left(7)
                    ^ u64::from(op.code)
                    ^ u64::from(op.shape.is_some()) << 8
                    ^ op.acx.rotate_left(13)
                    ^ op.acy.rotate_left(29)
                    ^ u64::from(op.mem[0]) << 3
                    ^ u64::from(op.mem[1]) << 21
                    ^ u64::from(op.mem[2]) << 43;
                *h = (x ^ x >> 31).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                if op.shape.is_none() {
                    return CoprResult::default();
                }
                CoprResult {
                    acx: (*h >> 62 & 1 != 0).then_some(*h >> 5 & M40),
                    acy: (*h >> 61 & 3 != 0).then_some(h.rotate_left(23) & M40),
                }
            }
        }
    }
}

/// A bus of an 80 K-word RAM in its window, the coprocessor beside the core.
#[derive(Clone)]
struct Bus {
    ram: Vec<u8>,
    copr: Coproc,
    fast_reads: u64,
    fast_writes: u64,
}

impl C55xBus for Bus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = self.ram.get((addr as usize + i) & 0xFF_FFFF).copied().unwrap_or(0);
        }
        buf.len()
    }
    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        let a = (word & 0x7F_FFFF) as usize * 2;
        match self.ram.get(a..a + 2) {
            Some(b) => Ok(u16::from_be_bytes([b[0], b[1]])),
            None => Err(BusFault::Unmapped),
        }
    }
    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        let a = (word & 0x7F_FFFF) as usize * 2;
        match self.ram.get_mut(a..a + 2) {
            Some(b) => {
                b.copy_from_slice(&value.to_be_bytes());
                Ok(())
            }
            None => Err(BusFault::Unmapped),
        }
    }
    fn io_read(&mut self, _: u16, _: Origin) -> Result<u16, BusFault> {
        Err(BusFault::Unmapped)
    }
    fn io_write(&mut self, _: u16, _: u16, _: Origin) -> Result<(), BusFault> {
        Err(BusFault::Unmapped)
    }
    fn copr(&mut self, op: &CoprOp) -> Option<CoprResult> {
        Some(self.copr.run(op))
    }
}

/// A block's ports: none but the coprocessor.
struct CoprPorts<'a>(&'a mut Coproc);

impl Ports for CoprPorts<'_> {
    fn read(&mut self, _: u16, _: u32) -> (u16, Access) {
        (0, Access::Refused)
    }
    fn write(&mut self, _: u16, _: u16, _: u32) -> Access {
        Access::Refused
    }
    fn copr(&mut self, op: &CoprOp) -> Option<CoprResult> {
        Some(self.0.run(op))
    }
}

impl Ram for Bus {
    fn with_parts(&mut self, f: &mut dyn FnMut(&mut [u8], &mut dyn Ports)) {
        f(&mut self.ram, &mut CoprPorts(&mut self.copr));
    }
    fn counted(&mut self, reads: u64, writes: u64) {
        self.fast_reads += reads;
        self.fast_writes += writes;
    }
}

impl ngfxe_emu_core::StepCrossing for Bus {}

/// The extensions' rows (`ngfxe_isa_c55x::copr`) and a few plain ones.
const MACM: &str = "10000110 mmmmmmnn nnnnssdd 010guwUr";
const DUAL_84: &str = "10000100 mmmmmmnn nnnn00cc uwddbbgr";
const DUAL_85: &str = "10000101 mmmmmmnn nnnn01cc uwddbbgr";
const STORE: &str = "11101011 MMMMMMMM kkss00kk";
const K6: &str = "0101111E 01kkkkkk";
const ADD_DBL: &str = "11101101 MMMMMMMM ssdd000x";
const SQA: &str = "0101010E ddss001r";
const MOV_K16: &str = "01110110 KKKKKKKK KKKKKKKK DDDD10xx";
const B_L16: &str = "0000011E LLLLLLLL LLLLLLLL";
const RPT_K8: &str = "0100110E kkkkkkkk";
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
const RPTBLOCAL: &str = "0100101E 1lllllll";

/// One of the extensions' bundles, its arrangement and code drawn by `rng`; its two dual operands on two different ARs
/// (the core stops at one pointer modified twice).
fn copr_bundle(rng: &mut Rng, out: &mut Vec<u8>) {
    let duals = |rng: &mut Rng| {
        let a = rng.below(4) as usize;
        let b = (a + 1 + rng.below(3) as usize) % 4;
        (dual_indirect(ARS[a], rng.bits(3)), dual_indirect(ARS[b], rng.bits(3)))
    };
    let smem = |rng: &mut Rng| {
        ar_indirect(
            ARS[rng.below(4) as usize],
            [0, 1, 2, 3, 4, 5, 9, 10, 11, 12][rng.below(10) as usize],
        )
    };
    let ac = |rng: &mut Rng| rng.bits(2);
    match rng.below(7) {
        0 => {
            let c = 0x20 | rng.bits(5);
            let (x, y) = duals(rng);
            let f = [
                (b'm', x),
                (b'n', y),
                (b's', ac(rng)),
                (b'd', ac(rng)),
                (b'g', c >> 4 & 1),
                (b'u', c >> 3 & 1),
                (b'w', c >> 2 & 1),
                (b'U', c >> 1 & 1),
                (b'r', c & 1),
            ];
            ins(out, MACM, &f, false, &[Qual::Copr]);
        }
        1 => {
            let c = 0x40 | rng.bits(5);
            let row = if c & 0x10 != 0 { DUAL_85 } else { DUAL_84 };
            let (x, y) = duals(rng);
            let f = [
                (b'm', x),
                (b'n', y),
                (b'c', rng.bits(2)),
                (b'd', ac(rng)),
                (b'b', ac(rng)),
                (b'u', c >> 3 & 1),
                (b'w', c >> 2 & 1),
                (b'g', c >> 1 & 1),
                (b'r', c & 1),
            ];
            ins(out, row, &f, false, &[Qual::Copr]);
        }
        2 => {
            ins(
                out,
                STORE,
                &[(b'M', smem(rng)), (b'k', rng.bits(4)), (b's', ac(rng))],
                false,
                &[],
            );
            ins(
                out,
                SQA,
                &[(b'd', ac(rng)), (b's', ac(rng)), (b'r', rng.bits(1))],
                true,
                &[],
            );
        }
        3 => {
            let add = encode_bits(
                ADD_DBL,
                &[(b's', ac(rng)), (b'd', ac(rng)), (b'x', rng.bits(1))],
                false,
                None,
                &[],
            );
            let store = encode_bits(STORE, &[(b'k', rng.bits(4)), (b's', ac(rng))], false, None, &[]);
            let (x, y) = duals(rng);
            let p = soft_dual::encode_memory(&add.unwrap(), &store.unwrap(), x as u8, y as u8).unwrap();
            out.extend_from_slice(p.bytes());
        }
        4 => {
            ins(
                out,
                ADD_DBL,
                &[(b'M', smem(rng)), (b's', ac(rng)), (b'd', ac(rng))],
                false,
                &[],
            );
            ins(out, K6, &[(b'k', rng.bits(6))], true, &[]);
        }
        5 => {
            ins(out, SQA, &[(b'd', ac(rng)), (b's', ac(rng))], false, &[]);
            ins(out, K6, &[(b'k', rng.bits(6))], true, &[]);
        }
        _ => {
            // outside the data flows: the store alone
            ins(
                out,
                STORE,
                &[(b'M', smem(rng)), (b'k', rng.bits(4)), (b's', ac(rng))],
                false,
                &[],
            );
        }
    }
}

/// A program: the pointers set, runs of the extensions' bundles straight, under a single repeat and in a local block
/// repeat, then a branch back to the start.
fn program(rng: &mut Rng) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, &n) in ARS.iter().enumerate() {
        let at = u32::from(DATA[i]) + rng.bits(8);
        ins(&mut out, MOV_K16, &[(b'K', at), (b'D', 8 + n)], false, &[]);
    }
    for _ in 0..6 {
        match rng.below(4) {
            0 | 1 => {
                for _ in 0..=rng.below(3) {
                    copr_bundle(rng, &mut out);
                }
            }
            2 => {
                ins(&mut out, RPT_K8, &[(b'k', rng.bits(4))], false, &[]);
                copr_bundle(rng, &mut out);
            }
            _ => {
                let mut body = Vec::new();
                copr_bundle(rng, &mut body);
                let l = body.len() as u32;
                copr_bundle(rng, &mut body);
                ins(&mut out, BRC0_K12, &[(b'k', 1 + rng.bits(4))], false, &[]);
                ins(&mut out, RPTBLOCAL, &[(b'l', l)], false, &[]);
                out.extend_from_slice(&body);
            }
        }
    }
    let back = -(out.len() as i32 + 3);
    ins(&mut out, B_L16, &[(b'L', back as u32 & 0xFFFF)], false, &[]);
    // NOPs after it: the memory's random bytes are never read as its parallel second
    out.extend_from_slice(&[0x20, 0x20]);
    out
}

/// Case `k`'s core and bus: its program at [`CODE`], the accumulators drawn, the T registers small, the pages 0.
fn world(k: u64) -> (Box<Lead3<Bus>>, Bus) {
    let mut rng = Rng(0xC0B2_5EED ^ k.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut ram = vec![0u8; Ram80K::WINDOW_BYTES];
    for b in ram.iter_mut() {
        *b = rng.bits(8) as u8;
    }
    let code = program(&mut rng);
    let at = CODE as usize;
    ram[at..at + code.len()].copy_from_slice(&code);
    let mut core: Box<Lead3<Bus>> = Box::new(Lead3::new(Config::lead3()));
    {
        let r = core.regs_mut();
        start_regs(r);
        for a in &mut r.ac {
            *a = rng.next() & 0xFF_FFFF_FFFF;
        }
        r.t[0] = (rng.below(17) as u16).wrapping_sub(8);
        r.t[1] = (rng.below(17) as u16).wrapping_sub(8);
        r.cdp = 0xE000 + rng.bits(8) as u16;
    }
    core.force_pc(CODE);
    let copr = if k % 2 == 1 {
        Coproc::Toy(rng.next())
    } else {
        Coproc::Hwe(Box::default())
    };
    let bus = Bus {
        ram,
        copr,
        fast_reads: 0,
        fast_writes: 0,
    };
    (core, bus)
}

/// Case `k` over the browser executor, in lockstep with the interpreter: what it did, as `(bundles in blocks, the
/// extensions' operations, those blocks made)` (the counts the extensions keep; none for the test coprocessor).
fn lockstep(k: u64) -> Result<(u64, u64, u64), String> {
    let host = JsHost::<C55x<Ram80K>>::new().map_err(|e| format!("no browser executor here: {e:?}"))?;
    let exec = WasmExec::new(
        host,
        WasmOptions {
            batch: 1,
            waiting: Waiting::Interpret,
            ..WasmOptions::default()
        },
    );
    let options = DispatchOptions {
        hot: 1,
        chain: k % 4 < 2,
        front: FrontOptions {
            io: IoMode::FirstBundle,
            unit: if k.is_multiple_of(3) {
                Unit::Cycles
            } else {
                Unit::Bundles
            },
            link_rechecks: true,
            copr: true,
            ..FrontOptions::default()
        },
        ..DispatchOptions::default()
    };
    let mut xl = Dispatcher::<_, Ram80K>::of(exec, options);
    let (mut a, mut ba) = world(k);
    let (mut b, mut bb) = world(k);
    let (mut i, mut ran, mut in_blocks) = (0, 0, 0);
    let ops = |bus: &Bus| match &bus.copr {
        Coproc::Hwe(h) => h.n_ops,
        Coproc::Toy(_) => 0,
    };
    while i < STEPS {
        let before = ops(&bb);
        let n = xl.try_run(&mut b, &mut bb, STEPS - i, None).unwrap_or(0);
        ran += n;
        in_blocks += ops(&bb) - before;
        if n == 0 {
            let (sa, sb) = (a.step(&mut ba), b.step(&mut bb));
            if sa != sb {
                return Err(format!("case {k}: outcomes {sa:?} / {sb:?} at bundle {i}"));
            }
            if sa == Step::Stopped {
                // a rule the program broke: both stop alike, and the case ends there
                if a.stopped() != b.stopped() {
                    return Err(format!("case {k}: stops {:?} / {:?}", a.stopped(), b.stopped()));
                }
                break;
            }
        } else {
            for _ in 0..n {
                let _ = a.step(&mut ba);
            }
        }
        i += n.max(1);
        if a.regs() != b.regs() || a.cycles() != b.cycles() || ba.ram != bb.ram || ba.copr != bb.copr {
            return Err(format!(
                "case {k}: parted from the interpreter at bundle {i}, pc {:06X} (the coprocessor the same: {})",
                b.regs().pc,
                ba.copr == bb.copr
            ));
        }
    }
    // every arrangement in these programs is the block's: a refusal that names copr() is a hole
    if let Some((why, n)) = xl.stats().why.iter().find(|(w, _)| w.contains("copr()")) {
        return Err(format!("case {k}: the extensions' bundles refused {n} time(s): {why}"));
    }
    Ok((ran, ops(&ba), in_blocks))
}

/// The cases over the wasm executor, as a JSON line `{"kind":"copr","ok":…,"lines":[…],"failed":…}`.
#[wasm_bindgen]
#[allow(unreachable_pub, reason = "a wasm-bindgen export: the module's, not the crate's")]
#[must_use]
pub fn copr_gate() -> String {
    let mut lines = Vec::new();
    let mut failed = None;
    let (mut ran, mut ops, mut in_blocks) = (0, 0, 0);
    for k in 0..CASES {
        match lockstep(k) {
            Ok((r, o, b)) => {
                ran += r;
                ops += o;
                in_blocks += b;
            }
            Err(why) => {
                failed = Some(why);
                break;
            }
        }
    }
    if failed.is_none() && in_blocks * 2 <= ops {
        failed = Some(format!(
            "too few of the extensions' operations in blocks: {in_blocks} of {ops}"
        ));
    }
    lines.push(format!(
        "the extensions' bundles: {CASES} cases exact; {ran} of {} bundles in blocks; the extensions' {ops} \
         operations, {in_blocks} of them made by blocks",
        CASES * STEPS
    ));
    crate::gate_json("copr", &lines, failed.as_deref())
}
