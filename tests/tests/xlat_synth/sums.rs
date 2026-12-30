// SPDX-License-Identifier: MPL-2.0

//! **Repeated multiply-and-adds**: `RPT CSR` over every row of the multiply-and-accumulate family, its iterations but
//! the last one sum in the block (`ngfxe_xlat_c55x::front`'s `sums`). Random operands, modes, buffers and steps; then for
//! each program many states: pointers that end at the registers, past the page or on a slow range, in and past their
//! buffers, words and accumulators at the edges of their ranges, any count, runs cut anywhere by the budget. In lockstep
//! against the interpreter, the bus's reads too, and every row that may be a sum is one in some of them.

use super::*;

use ngfxe_cpu_c55x::Mode;
use ngfxe_isa_c55x::encode::encode_bits;
use ngfxe_isa_c55x::operand::{ar_indirect, dual_indirect};
use ngfxe_xlat::exec::{Caps, Ctx};
use ngfxe_xlat::ir::{Bin, Func, Inst, Val};
use ngfxe_xlat_c55x::frame::HITS;
use ngfxe_xlat_native::{Native, NativeOptions};

/// The rows tried, and whether their repeats may be sums.
const ROWS: [(&str, bool); 17] = [
    ("10000011 mmmmmmnn nnnn00cc uwddbbgr", true),
    ("10000011 mmmmmmnn nnnn01cc uwddbbgr", true),
    ("10000011 mmmmmmnn nnnn11cc uwxxddgr", true),
    ("10000101 mmmmmmnn nnnn00cc uwxxddgr", true),
    ("10000101 mmmmmmnn nnnn01cc uwddbbgr", true),
    ("10000110 mmmmmmnn nnnnssdd 001guwUr", true),
    ("10000110 mmmmmmnn nnnnssdd 011guwUr", true),
    ("11010001 MMMMMMMM Urdd01cc", true),
    ("11010001 MMMMMMMM Urdd10cc", true),
    ("11010010 MMMMMMMM Urdd10ss", true),
    ("11010010 MMMMMMMM Urdd11ss", true),
    ("10000010 mmmmmmnn nnnn00cc uwddbbgr", false),
    ("10000010 mmmmmmnn nnnn01cc uwddbbgr", false),
    ("10000011 mmmmmmnn nnnn10cc uwddbbgr", false),
    ("10000100 mmmmmmnn nnnn01cc uwxxddgr", false),
    ("10000110 mmmmmmnn nnnnssdd 010guwUr", false),
    ("11010001 MMMMMMMM Urdd00cc", false),
];

/// `BRC0 = #k12`, `RPTB pmad`, `RPT CSR`, `RPT k8`, `ADD #k4, dst`, `B L7`.
const BRC0_K12: &str = "0001011E kkkkkkkk kkkk1001";
const RPTB: &str = "0000111E llllllll llllllll";
const RPT_CSR: &str = "0100100E xxxxx000";
const RPT_K8: &str = "0100110E kkkkkkkk";
const ADD_K4: &str = "0100000E kkkkDDDD";
const B_L7: &str = "0100101E 0LLLLLLL";
/// T2's code.
const T2: u32 = 6;

/// An executor that counts the sums its blocks kept: beside a sum's loop (the one loop with a read and no exit) the
/// code after it counts in the instruction cache's counter, which these blocks have no use for.
struct Counting<E> {
    exec: E,
    kept: u64,
}

/// Whether `v` holds an instruction `is` picks, at any depth.
fn any(v: &[Inst], is: &dyn Fn(&Inst) -> bool) -> bool {
    v.iter().any(|i| {
        is(i)
            || match i {
                Inst::If(_, a, b) => any(a, is) || any(b, is),
                Inst::Loop(b) => any(b, is),
                _ => false,
            }
    })
}

/// The arm behind each sum's loop in `v` counts one in `counter`; how many sums there are.
fn count_sums(v: &mut [Inst], counter: u32) -> usize {
    let mut n = 0;
    let mut behind = false;
    for i in v {
        match i {
            Inst::Loop(b) => {
                let sum = any(b, &|i| matches!(i, Inst::Read(..))) && !any(b, &|i| matches!(i, Inst::Exit(_)));
                if sum {
                    behind = true;
                } else {
                    n += count_sums(b, counter);
                }
            }
            Inst::If(_, a, b) if behind => {
                let arm = if a.is_empty() { b } else { a };
                arm.push(Inst::Bin(counter, Bin::Add, Val::V(counter), Val::C(1)));
                behind = false;
                n += 1;
            }
            Inst::If(_, a, b) => n += count_sums(a, counter) + count_sums(b, counter),
            _ => {}
        }
    }
    n
}

impl<E: Executor<C55x>> Executor<C55x> for Counting<E> {
    type Code = E::Code;
    fn caps(&self) -> Caps {
        self.exec.caps()
    }
    fn compile(&mut self, f: &Func) -> E::Code {
        let mut f = f.clone();
        let hits = f.epilogue.iter().find_map(|i| match i {
            Inst::Store(at, Val::V(v)) if *at == <C55x as ngfxe_xlat::guest::Guest>::COUNTERS[HITS] => Some(*v),
            _ => None,
        });
        // the counter's variable, or one of its own where the passes left it a constant
        let counter = hits.unwrap_or_else(|| {
            let v = f.nvars;
            f.nvars += 1;
            f.prologue.push(Inst::Set(v, Val::C(0)));
            for i in &mut f.epilogue {
                if let Inst::Store(at, to) = i
                    && *at == <C55x as ngfxe_xlat::guest::Guest>::COUNTERS[HITS]
                {
                    *to = Val::V(v);
                }
            }
            v
        });
        count_sums(&mut f.body, counter);
        self.exec.compile(&f)
    }
    fn ready(&mut self, code: &E::Code) -> bool {
        self.exec.ready(code)
    }
    fn run(&mut self, code: &E::Code, ctx: &mut Ctx<'_, C55x>) -> u16 {
        let site = self.exec.run(code, ctx);
        self.kept += core::mem::take(&mut ctx.frame.head.counters[HITS]);
        site
    }
}

/// A program: its code, and what every state of it shares.
struct Case {
    code: Vec<u8>,
    modes: Vec<(Mode, bool)>,
    bk: [u16; 3],
    /// Words the translator holds for slow.
    slow: Option<(u32, u32)>,
    unit: Unit,
    segment: u32,
    text: String,
}

fn ins(code: &mut Vec<u8>, bits: &str, fields: &[(u8, u32)]) {
    // an operand with a constant or an address behind the instruction has this one
    let enc = [None, Some(0x180)]
        .into_iter()
        .find_map(|ext| encode_bits(bits, fields, false, ext, &[]).ok())
        .unwrap_or_else(|| panic!("{bits} {fields:?}"));
    code.extend_from_slice(enc.bytes());
}

/// A random program over row `row`: the repeat alone, or in a block repeat, before its last bundle or as it.
fn draw(rng: &mut Rng, row: &str) -> Case {
    let mut fields: Vec<(u8, u32)> = Vec::new();
    // three pointers apart mostly, seldom one in two operands
    let first = rng.below(8) as u32;
    let second = if rng.chance(1, 12) {
        first
    } else {
        (first + 1 + rng.below(7) as u32) % 8
    };
    for f in *b"mnMcuwsdbgUr" {
        let width = row.bytes().filter(|&c| c == f).count() as u32;
        if width == 0 {
            continue;
        }
        // the plain steps mostly
        let step = |rng: &mut Rng, all: u64| {
            if rng.chance(2, 3) {
                rng.below(3) as u32
            } else {
                rng.below(all) as u32
            }
        };
        let v = match f {
            b'm' => dual_indirect(first, step(rng, 8)),
            b'n' => dual_indirect(second, step(rng, 8)),
            b'M' if rng.chance(1, 16) => (rng.bits(7) as u32) << 1,
            b'M' => ar_indirect(first, step(rng, 12)),
            b'c' => step(rng, 4),
            // a rounding is no sum: seldom
            b'r' => u32::from(rng.chance(1, 8)),
            _ => rng.bits(width) as u32,
        };
        fields.push((f, v));
    }
    let of = |fields: &[(u8, u32)], f: u8| fields.iter().position(|x| x.0 == f);
    if let (Some(d), Some(b)) = (of(&fields, b'd'), of(&fields, b'b'))
        && fields[d].1 == fields[b].1
    {
        fields[b].1 = (fields[b].1 + 1) % 4;
    }
    if let (Some(s), Some(d)) = (of(&fields, b's'), of(&fields, b'd'))
        && rng.chance(7, 8)
    {
        fields[s].1 = fields[d].1;
    }

    let mut code = Vec::new();
    let shape = rng.below(4);
    let looped = shape >= 2;
    if looped {
        ins(&mut code, BRC0_K12, &[(b'k', rng.below(4) as u32)]);
    }
    let rptb = code.len();
    if looped {
        ins(&mut code, RPTB, &[(b'l', 0)]);
    }
    let body = code.len();
    ins(&mut code, ADD_K4, &[(b'k', 1), (b'D', T2)]);
    if rng.chance(1, 6) {
        ins(&mut code, RPT_K8, &[(b'k', rng.below(80) as u32)]);
    } else {
        ins(&mut code, RPT_CSR, &[]);
    }
    let mut last = code.len();
    ins(&mut code, row, &fields);
    if shape == 2 {
        last = code.len();
    }
    ins(&mut code, ADD_K4, &[(b'k', 1), (b'D', T2)]);
    if looped {
        let mut at = Vec::new();
        ins(&mut at, RPTB, &[(b'l', (last - body) as u32)]);
        code[rptb..body].copy_from_slice(&at);
    }
    let back = 0x80 - (code.len() as u32 + 2);
    ins(&mut code, B_L7, &[(b'L', back)]);
    // NOPs behind it: a random byte there could make the branch one half of a pair, another in every state
    code.extend_from_slice(&[0x20; 16]);

    let mut modes: Vec<(Mode, bool)> = [Mode::Frct, Mode::Satd, Mode::Smul, Mode::M40, Mode::Rdm]
        .into_iter()
        .map(|m| (m, rng.chance(1, 2)))
        .collect();
    modes.push((Mode::Sxmd, rng.chance(5, 6)));
    for m in [
        Mode::Ar0lc,
        Mode::Ar1lc,
        Mode::Ar2lc,
        Mode::Ar3lc,
        Mode::Ar4lc,
        Mode::Ar5lc,
        Mode::Ar6lc,
        Mode::Ar7lc,
        Mode::Cdplc,
    ] {
        modes.push((m, rng.chance(1, 3)));
    }
    let bk = core::array::from_fn(|_| match rng.below(12) {
        0 => 0,
        1 => 0x1000 + rng.bits(15) as u16,
        2 => 1 << rng.below(9),
        _ => 1 + rng.below(90) as u16,
    });
    let slow = rng.chance(1, 3).then(|| {
        let lo = 0x60 + rng.below(0x200) as u32;
        (lo, lo + 1 + rng.below(96) as u32)
    });
    Case {
        text: format!("{row} {fields:?}, shape {shape}, {modes:?}, buffers {bk:?}, slow {slow:x?}"),
        code,
        modes,
        bk,
        slow,
        unit: if rng.chance(1, 2) { Unit::Cycles } else { Unit::Bundles },
        segment: rng.pick(&[16, 2, 1, 0]),
    }
}

/// A state for `case`, its registers `regs` but for what the repeats read, and the words. No interrupt is taken: on
/// revision 2 a register read as `Ymem` is a bus error's request, which waits here.
fn state(
    rng: &mut Rng,
    case: &Case,
    mut regs: ngfxe_cpu_c55x::Regs,
    cores: [&mut Lead3<SynthBus>; 2],
    buses: [&mut SynthBus; 2],
) {
    let kind = rng.below(5);
    // the same few thousand words again and again
    let words: Vec<u8> = (0..0x1003)
        .flat_map(|_| {
            let w: u16 = match kind {
                0 => rng.pick(&[0x8000, 0x8000, 0x7FFF, 0xFFFF]),
                1 => 0x8000,
                2 => (rng.below(64) as u16).wrapping_sub(32),
                3 if rng.chance(1, 40) => 0x8000,
                _ => rng.bits(16) as u16,
            };
            w.to_be_bytes()
        })
        .collect();
    for bus in buses {
        for part in bus.ram.chunks_mut(words.len()) {
            part.copy_from_slice(&words[..part.len()]);
        }
        let at = synth::CODE as usize;
        bus.ram[at..at + case.code.len()].copy_from_slice(&case.code);
    }
    let layout = model_config_status();
    for &(m, on) in &case.modes {
        ngfxe_cpu_c55x::status::set(layout, &mut regs, m, on);
    }
    ngfxe_cpu_c55x::status::set(layout, &mut regs, Mode::Intm, true);
    regs.pc = synth::CODE;
    (regs.arh, regs.mdp05, regs.mdp67, regs.dph, regs.cdph) = ([0; 8], 0, 0, 0, 0);
    (regs.loop_ctx, regs.rptc) = (0, 0);
    regs.dp = 0x100 + rng.bits(12) as u16;
    regs.bk = case.bk;
    let circular = case.modes.iter().any(|&(m, on)| m == Mode::Cdplc && on);
    for (k, b) in regs.bsa.iter_mut().enumerate() {
        *b = match rng.below(6) {
            0 => rng.below(0x100) as u16,
            1 => 0xFFFF - rng.below(0x60) as u16,
            _ => 0x100 + rng.below(0xF000) as u16,
        };
        // a linear CDP's buffer has no say
        if k == 4 && !circular {
            *b = 0;
        }
    }
    let pointer = |rng: &mut Rng, ring: Option<u16>| match ring {
        Some(size) if rng.chance(9, 10) => rng.below(u64::from(size.max(1))) as u16,
        Some(_) => rng.bits(10) as u16,
        None => match rng.below(6) {
            0 => 0x60 + rng.below(0x80) as u16,
            1 => 0xFFFF - rng.below(0x80) as u16,
            2 => rng.below(0x80) as u16,
            _ => 0x100 + rng.below(0xFE00) as u16,
        },
    };
    let lc = [
        Mode::Ar0lc,
        Mode::Ar1lc,
        Mode::Ar2lc,
        Mode::Ar3lc,
        Mode::Ar4lc,
        Mode::Ar5lc,
        Mode::Ar6lc,
        Mode::Ar7lc,
    ];
    let round = |m: Mode| case.modes.iter().any(|&(x, on)| x == m && on);
    for (n, mode) in lc.into_iter().enumerate() {
        let size = round(mode).then(|| case.bk[usize::from(n > 3)]);
        regs.ar[n] = pointer(rng, size);
    }
    regs.cdp = pointer(rng, circular.then_some(case.bk[2]));
    for t in &mut regs.t {
        *t = match rng.below(8) {
            0 => rng.bits(16) as u16,
            1 => 0,
            _ => (rng.below(33) as u16).wrapping_sub(16),
        };
    }
    for a in &mut regs.ac {
        let near = |rng: &mut Rng, at: i64| at + rng.below(0x1_0000) as i64 - 0x8000;
        let v = match rng.below(6) {
            0 => near(rng, 1 << 31),
            1 => near(rng, -(1 << 31)),
            2 => near(rng, 1 << 39),
            3 => rng.bits(40) as i64,
            _ => near(rng, 0) << rng.below(14),
        };
        *a = v as u64 & ngfxe_cpu_c55x::regs::AC_MASK;
    }
    regs.csr = match rng.below(12) {
        0 => rng.below(6) as u16,
        1 => 300 + rng.below(1500) as u16,
        _ => 4 + rng.below(60) as u16,
    };
    for c in cores {
        c.force_pc(synth::CODE);
        *c.regs_mut() = regs;
    }
}

/// The status registers' layout of the cases' core.
fn model_config_status() -> ngfxe_cpu_c55x::StatusLayout {
    ngfxe_c55x_kit::core_config(&model_config()).status
}

/// One state run in lockstep, in runs of random lengths; the bundles that ran in blocks, or what differs.
fn run_state<E: Executor<C55x>>(
    rng: &mut Rng,
    unit: Unit,
    [a, b]: [&mut Lead3<SynthBus>; 2],
    [ba, bb]: [&mut SynthBus; 2],
    xl: &mut Dispatcher<E>,
) -> Result<u64, String> {
    let steps = 12 + 3 * u64::from(b.regs().csr);
    let long = rng.chance(1, 2);
    let mut in_blocks = 0;
    let mut i = 0;
    while i < steps {
        let budget = 1 + if long { 4 * steps } else { rng.below(40) };
        let from = b.cycles();
        let pc = b.regs().pc;
        let ran = xl.try_run(b, bb, budget, None).unwrap_or(0);
        in_blocks += ran;
        for _ in 0..ran {
            if unit == Unit::Cycles && a.cycles() - from >= budget {
                return Err(format!("step {i}: a run past its {budget} cycles"));
            }
            let _ = a.step(ba);
        }
        if ran > budget {
            return Err(format!("step {i}: {ran} bundles of {budget}"));
        }
        if ran == 0 {
            let (sa, sb) = (a.step(ba), b.step(bb));
            if sa != sb {
                return Err(format!("step {i}: outcomes {sa:?} / {sb:?}"));
            }
        }
        let same = a.regs() == b.regs() && a.instret() == b.instret() && a.cycles() == b.cycles();
        if !same || (ba.reads, ba.writes) != (bb.reads, bb.writes) || a.stopped() != b.stopped() {
            return Err(format!(
                "step {i}, {ran} from {pc:#x}: reads {} / {}, {:?}",
                bb.reads,
                ba.reads,
                ngfxe_xlat_testkit::replay::regs_diff(b.regs(), a.regs())
            ));
        }
        if a.stopped().is_some() {
            break;
        }
        i += ran.max(1);
    }
    Ok(in_blocks)
}

/// `cases` programs of every row under `states` states each, over the executor `exec` makes.
fn sums<E: Executor<C55x>>(seed: u64, cases: u32, states: u32, exec: impl Fn() -> E) {
    let scale = std::env::var("NGFXE_XLAT_SYNTH_SCALE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1u32);
    let only = case::only_case();
    for (r, (row, may)) in ROWS.into_iter().enumerate() {
        let (mut kept, mut ran, mut of) = (0u64, 0u64, 0u64);
        for k in 0..cases * scale {
            if only.is_some_and(|o| o != k) {
                continue;
            }
            let mut rng = Rng::new(case_seed(seed, &[r as u64, u64::from(k)]));
            let c = draw(&mut rng, row);
            let opts = DispatchOptions {
                hot: 1,
                min_start: 1,
                front: FrontOptions {
                    segment: c.segment,
                    unit: c.unit,
                    ..FrontOptions::default()
                },
                ..DispatchOptions::default()
            };
            let mut xl = Dispatcher::of(Counting { exec: exec(), kept: 0 }, opts);
            if let Some((lo, hi)) = c.slow {
                xl.mark_slow(lo, hi);
            }
            let (mut a, mut b, mut ba, mut bb) = loop_case(1);
            let regs = *a.regs();
            for s in 0..states {
                if a.stopped().is_some() {
                    (a, b, ba, bb) = loop_case(1);
                    Blocks::<SynthBus>::rebind(&mut xl);
                }
                state(&mut rng, &c, regs, [&mut a, &mut b], [&mut ba, &mut bb]);
                let before = b.instret();
                ran += run_state(&mut rng, c.unit, [&mut a, &mut b], [&mut ba, &mut bb], &mut xl)
                    .unwrap_or_else(|e| panic!("row {r} case {k} state {s}: {e}\n{}", c.text));
                of += b.instret() - before;
            }
            kept += xl.exec.kept;
        }
        println!("{row}: {kept} sums, {ran} of {of} bundles in blocks");
        if only.is_none() {
            assert_eq!(kept > u64::from(cases), may, "{row}: {kept} sums");
        }
    }
}

/// Over the safe executor, on the Lead3.
#[test]
fn repeated_products_run_as_interpreted() {
    sums(0x7710_0001, 24, 10, Safe::new);
}

/// Revision 2's core.
#[test]
fn repeated_products_run_as_interpreted_on_revision_2() {
    rev2::rev2(|| sums(0x7710_0002, 24, 10, Safe::new));
}

/// Over the desktop executor.
#[test]
fn repeated_products_run_as_interpreted_on_the_desktop_executor() {
    sums(0x7710_0003, 16, 10, || {
        Native::new(NativeOptions {
            log_writes: true,
            ..NativeOptions::default()
        })
        .unwrap()
    });
}
