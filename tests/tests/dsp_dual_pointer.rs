// SPDX-License-Identifier: MPL-2.0

//! Decides, by what the kernel computes, how the Lead3 reads a dual operand whose two members use one pointer with one
//! modification: v4's circular FIR, its dual MAC `MAC *AR4+, uns(*CDP), AC3 :: MAC *AR4+, uns(*CDP), AC0` (A 04.08
//! `0x01D422`, A 06.34 `0x01D44E`, family B `0x01A0A0`, each its kernel's entry + `0xA8`). SPRU374G §3.4 rejects two
//! different modifications, allows one unmodified and does not name the same modification twice.
//!
//! The kernel (A 04.08 `0x01D37A`, A 06.34 `0x01D3A6`, family B `0x019FF8`), read from its code: a filter over a
//! circular line of 32-bit states (CDP; BKC = 2N words from BSAC, the descriptor's word 0; the saved index at the word
//! word 1 points to), with N recursive taps (AR0; BK03 = N from BSA01, word 2) and N + 1 feed-forward taps (AR4; BK47 =
//! N + 1 from BSA45 = word 2 + N); N is word 3, the shifts T1–T3 words 4–6, BRC0 word 7 (the samples less one), the
//! samples in and out through AR3 \[C: the steps; S: the roles\]. Per sample AR0 walks its N taps twice, N steps each,
//! and ends where it began; AR4 walks its low pass (N + 1 steps, the last by T0 = 2), its high pass (N steps) and the
//! dual MAC. AR4 ends where it began, and the feed-forward taps stay fixed from sample to sample, only if the dual MAC
//! moves AR4 by one \[D\].
//!
//! Its output is `rnd(HI(sat(H << T3 + L << (T3 − 16))))`, H and L the sums over the states' high and low words: the
//! pairs `SUB #10h, T3, T3 || SFTS AC2, T3, AC2` and `ADD #10h, T3, T3 || ADD AC3 << T3, AC2` shift by T3 as it was
//! before each pair, a pair's execute phase reading before either half writes \[C:doc, SPRU371F Table 1-4\].
//!
//! The experiment sets the recursive taps to 0, T2 = 16 (each state is its sample in the high word) and T3 = 0, so the
//! kernel is an FIR of its N + 1 feed-forward taps, `y[n] = rnd(HI(Σ B[i]·x[n−i]))`. Taps and samples come from a
//! seeded generator (no firmware constant). The kernel runs from `main`'s first idle once for each reading of the dual
//! MAC, its two operands rewritten in the RAM it runs from:
//!
//! - once (`*AR4` and `*AR4+`): both members read one word, AR4 advances once;
//! - twice (`*AR4` and `*(AR4 + T0)`, T0 = 2): both read one word, AR4 advances twice (the sequential reading, the
//!   second member reading the word after, gives the same output: that member's AC0 is dead, overwritten by the next
//!   sample's MPY or the kernel's SAT);
//! - as it is: the core's reading, the delta register's `L3-DUAL-ONE-MOD`.
//!
//! The reading whose output is the FIR of the taps, sample for sample, decides: on the six builds once is off in 0 of
//! 24 samples and twice in 21 \[C\], so the Lead3 advances the pointer once \[D\]. The trial pins only the verdict. An
//! absent die is a loud skip.

use ngfxe_tests::lead3;

use lead3::kernel_builds as builds;
use ngfxe_c55x_kit::dct4::call::{Ended, call};
use ngfxe_cpu_c55x::{BareBus, Lead3};
use ngfxe_fw_mcu::dsp::dsp_image;
use ngfxe_isa_c55x::decode::decode;
use ngfxe_isa_c55x::encode::encode;
use ngfxe_isa_c55x::field::letters;
use ngfxe_isa_c55x::table::ROWS;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::soft_dual::Gen;

/// The circular FIR's entry per build (`Kernels::circular_fir` in `ngfxe_tests::builds::upp`).
fn entry_of(build: &str) -> u32 {
    ngfxe_tests::builds::upp::facts(build)
        .kernels
        .expect("a kernel build (lead3::kernel_builds)")
        .circular_fir
}

/// The dual MAC's offset from the entry.
const DUAL: u32 = 0xA8;

/// A dual operand's field: the pointer AR`n` and the mode (SPRU374G Table 6-2: 0 `*ARn`, 1 `*ARn+`, 3 `*(ARn + T0)`).
const fn xy(n: u32, mode: u32) -> u32 {
    n << 3 | mode
}

/// The taps' count less one (N) and the samples of one call.
const N: u16 = 8;
const SAMPLES: u16 = 24;

/// The data words the experiment uses: internal RAM above the API RAM, which the boot neither fills nor copies.
const DESC: u32 = 0x6800;
const INDEX: u32 = 0x6810;
const STATES: u32 = 0x6820;
const TAPS: u32 = 0x6840;
const XS: u32 = 0x6860;

/// The FIR of taps `b` over samples `x` from zero states, as the kernel rounds it (`rnd(HI(…))`: add 2^15, take bits
/// 31–16), the products scaled by `f` (FRCT's doubling, 1 or 2).
fn fir(b: &[i16], x: &[i16], f: i64) -> Vec<i16> {
    (0..x.len())
        .map(|n| {
            let s: i64 = (0..b.len())
                .filter(|&i| i <= n)
                .map(|i| i64::from(b[i]) * i64::from(x[n - i]) * f)
                .sum();
            ((s + 0x8000) >> 16) as i16
        })
        .collect()
}

/// Rewrites the dual MAC at `at` with its Xmem and Ymem fields `m` and `n` (every other field kept).
fn rewrite(core: &mut Lead3<BareBus>, bus: &mut BareBus, at: u32, m: u32, n: u32) {
    let mut w = [0u8; 8];
    for (k, b) in w.iter_mut().enumerate() {
        *b = bus.byte(at + k as u32).unwrap();
    }
    let insn = decode(&w);
    let k = insn.known().unwrap();
    let row = &ROWS[usize::from(k.row)];
    let (ls, count) = letters(row);
    let fields: Vec<(u8, u32)> = ls[..count]
        .iter()
        .map(|&l| {
            let v = match l {
                b'm' => m,
                b'n' => n,
                _ => insn.field(l).unwrap().0,
            };
            (l, v)
        })
        .collect();
    let e = encode(usize::from(k.row), &fields, insn.parallel(), None, &[]).unwrap();
    assert_eq!(e.bytes().len(), usize::from(insn.len), "the rewrite keeps the length");
    bus.load(at, e.bytes());
    core.invalidate(at, at + u32::from(insn.len));
}

/// One run of the kernel on `b` and `x` with the dual MAC's operands `ops` (none: as it is): the samples out, or how it
/// ended otherwise.
fn run(
    core: &mut Lead3<BareBus>,
    bus: &mut BareBus,
    entry: u32,
    ops: Option<(u32, u32)>,
    b: &[i16],
    x: &[i16],
) -> Result<Vec<i16>, String> {
    if let Some((m, n)) = ops {
        rewrite(core, bus, entry + DUAL, m, n);
    }
    let w = |v: i16| v as u16;
    bus.put_words(
        DESC,
        &[STATES as u16, INDEX as u16, TAPS as u16, N, 16, 16, 0, SAMPLES - 1],
    );
    // the state index: odd, the high words at the even addresses (the kernel's `dbl(*CDP)` store and its passes)
    bus.put_words(INDEX, &[1]);
    bus.put_words(STATES, &vec![0; usize::from(2 * N)]);
    let mut taps = vec![0u16; usize::from(N)];
    taps.extend(b.iter().map(|&v| w(v)));
    bus.put_words(TAPS, &taps);
    bus.put_words(XS, &x.iter().map(|&v| w(v)).collect::<Vec<_>>());
    let r = core.regs_mut();
    (r.dph, r.mdp05, r.mdp67, r.dp) = (0, 0, 0, 0);
    r.ar[2] = DESC as u16;
    r.ar[3] = XS as u16;
    r.ac[0] = 0;
    let rep = call(core, bus, entry, 200_000);
    match rep.ended {
        Ended::Returned => Ok((0..u32::from(SAMPLES))
            .map(|i| bus.word(XS + i).unwrap() as i16)
            .collect()),
        Ended::Stopped(s) => Err(format!("stop at {:06X}: {}", s.pc, s.stop)),
        Ended::Idle => Err("idle".to_owned()),
        Ended::Budget => Err(format!("budget at {:06X}", rep.pc)),
    }
}

fn experiment(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let nor = read_image(build)?;
    let img = dsp_image(&nor).map_err(|e| fail(format!("{build}: {e}")))?;
    let mut boot = lead3::boot(build, &nor, img.boot.init.unwrap(), img.boot.main.unwrap());
    c.ok("the boot reached main's first idle", boot.gate.is_some())?;
    let snap = lead3::snapshot(&mut boot.core);
    let entry = entry_of(build);
    // the dual MAC is where the delta register's `L3-DUAL-ONE-MOD` says: both members *AR4+
    {
        let (_, bus) = lead3::plain(&snap, &boot.bus);
        let mut w = [0u8; 8];
        for (k, b) in w.iter_mut().enumerate() {
            *b = bus.byte(entry + DUAL + k as u32).unwrap();
        }
        let insn = decode(&w);
        c.eq(
            "the dual MAC's operands: *AR4+ and *AR4+",
            (insn.field(b'm').map(|f| f.0), insn.field(b'n').map(|f| f.0)),
            (Some(xy(4, 1)), Some(xy(4, 1))),
        )?;
    }
    let mut g = Gen(0x5EED_D1B8);
    let b: Vec<i16> = (0..=N).map(|_| g.next(0x1000)).collect();
    let x: Vec<i16> = (0..SAMPLES).map(|_| g.next(0x2000)).collect();
    let want = [fir(&b, &x, 1), fir(&b, &x, 2)];
    let mut outs = Vec::new();
    for (name, ops) in [
        ("once", Some((xy(4, 0), xy(4, 1)))),
        ("twice", Some((xy(4, 0), xy(4, 3)))),
        ("as it is", None),
    ] {
        let (mut core, mut bus) = lead3::plain(&snap, &boot.bus);
        let out = run(&mut core, &mut bus, entry, ops, &b, &x);
        let verdict = match &out {
            Ok(y) => {
                let off: Vec<usize> = want
                    .iter()
                    .map(|w| y.iter().zip(w).filter(|(a, b)| a != b).count())
                    .collect();
                format!(
                    "returned; samples off the FIR of its taps: {} (products as they are), {} (doubled)",
                    off[0], off[1]
                )
            }
            Err(e) => e.clone(),
        };
        say(&format!(
            "{build} the circular FIR, its dual MAC read {name}: {verdict}"
        ));
        outs.push((name, out));
    }
    let fits = |y: &Result<Vec<i16>, String>| y.as_ref().is_ok_and(|y| want.iter().any(|w| w == y));
    c.ok(
        "once: the kernel is the FIR of its taps, sample for sample",
        fits(&outs[0].1),
    )?;
    c.ok(
        "twice: it is not (AR4 drifts a tap a sample)",
        outs[1].1.as_ref().is_ok_and(|y| !fits(&Ok(y.clone()))),
    )?;
    c.eq(
        "as it is (L3-DUAL-ONE-MOD): the output of once",
        outs[2].1.as_ref().ok(),
        outs[0].1.as_ref().ok(),
    )?;
    Ok(())
}

fn main() {
    let trials = builds()
        .into_iter()
        .map(|build| {
            let name = format!("the circular FIR against the FIR of its taps {build}");
            trial::on_die(&name, build, false, move |c| experiment(build, c))
        })
        .collect();
    trial::run_within_jobs(trials);
}
