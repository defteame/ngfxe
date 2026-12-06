// SPDX-License-Identifier: MPL-2.0

//! **The audio chain after the synthesiser**, measured beside `lle_sound` on its machine and rig (`ngfxe_tests::sound`,
//! `tests/src/sound.rs`; `lle_sound`'s module docs describe the machine), the start-up tune under `--dsp lle` with a
//! step observer on agent 1 — the synthesiser's stores and the two filter stages' calls, coefficients and stores where
//! the build's row says they lie (`ngfxe_tests::builds::upp::Chain`) — and the codec interface's frames over the same
//! span: each stage held to a model of its FIR, the gains between the stages and to the codec, printed. Run as `cargo
//! run --release -p ngfxe-lab -- sound [BUILD]`.
//!
//! What it prints are counts, steps, gains in dB and the models' agreement: no word the DSP wrote.

use std::fmt::Write as _;

use ngfxe_emu_machine::RunStop;
use ngfxe_ip_upp::uif::codec::FRAME_WORDS;
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::fabric::Fab;
use ngfxe_testkit::trial;
use ngfxe_testkit::trial::{Checks, Failed, Trial, say};
use ngfxe_tests::builds::upp::Chain;
use ngfxe_tests::die;

use ngfxe_tests::analysis;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{runner, upp};
use ngfxe_tests::sound::{Build, CHUNK, builds, codec_of, machine};

// --- the audio chain after the synthesiser -------------------------------------------------------------------------

/// A stage as the DSP called it: its coefficients (read at its first call), its shift, its calls, where its
/// coefficients lie.
#[derive(Clone, Debug, Default)]
struct Stage {
    coefs: Vec<i16>,
    shift: u16,
    calls: u64,
    base: u32,
}

#[derive(Default)]
struct ChainLog {
    /// (step, group, word address, value): group 0 the synthesiser's stores, 1 stage 1's, 2 stage 2's.
    stores: Vec<(u64, u8, u32, i16)>,
    s1: Stage,
    s2: Stage,
}

struct ChainObs {
    c: Chain,
    log: std::sync::Arc<std::sync::Mutex<ChainLog>>,
    from: u64,
}

fn peek_word(fab: &Fab, w: u32) -> u16 {
    let mut b = [0u8; 2];
    let _ = fab.dsp_peek_program(2 * w, &mut b);
    u16::from_be_bytes(b)
}

impl ngfxe_node_upp::lle::DspObserver<Fab> for ChainObs {
    fn step(
        &mut self,
        core: &ngfxe_cpu_c55x::Lead3<Fab>,
        fab: &Fab,
        accesses: &[ngfxe_node_upp::lle::one_fabric::DspAccess],
        _how: ngfxe_node_upp::lle::DspStep,
    ) {
        use ngfxe_node_upp::lle::one_fabric::DspAccessKind;
        let at = fab.ctx().steps;
        if at < self.from {
            return;
        }
        let Some(pc) = core.last().bundle else { return };
        let mut l = self.log.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let r = core.regs();
        let xar = |i: usize| u32::from(r.arh[i]) << 16 | u32::from(r.ar[i]);
        for (k, st) in [(1u8, self.c.s1), (2u8, self.c.s2)] {
            let Some((entry, _)) = st else { continue };
            if pc != entry {
                continue;
            }
            // stage 1: AR0 → [taps, coefficients, delay line, index]; stage 2: AR1 → the same four
            let d = if k == 1 { xar(0) } else { xar(1) };
            let taps = u32::from(peek_word(fab, d));
            let base = u32::from(peek_word(fab, d + 1));
            let shift = r.t[0];
            let s = if k == 1 { &mut l.s1 } else { &mut l.s2 };
            if s.calls == 0 {
                s.coefs = (0..taps.min(64)).map(|i| peek_word(fab, base + i) as i16).collect();
                s.shift = if k == 1 { shift } else { 0 };
                s.base = base;
            }
            s.calls += 1;
        }
        let group = if self.c.synth_stores.contains(&pc) {
            Some(0u8)
        } else if self.c.s1.is_some_and(|s| s.1.contains(&pc)) {
            Some(1)
        } else if self.c.s2.is_some_and(|s| s.1.contains(&pc)) {
            Some(2)
        } else if self.c.mid.contains(&pc) {
            Some(3)
        } else {
            None
        };
        if let Some(g) = group {
            for x in accesses.iter().filter(|x| x.kind == DspAccessKind::DataWrite) {
                l.stores.push((at, g, x.addr, x.value as i16));
            }
        }
        if self.c.s2_in.contains(&pc) {
            for x in accesses.iter().filter(|x| x.kind == DspAccessKind::DataRead) {
                l.stores.push((at, 4, x.addr, x.value as i16));
            }
        }
    }
}

/// The DSP's 32-bit accumulation as both stages set it (SATD and FRCT set, M40 clear: the Lead3's ST1, `L3-ST1-LAYOUT`):
/// each product doubled, every sum saturated to 32 bits; `c[k]` against `x[n − k]`.
fn fir_acc(c: &[i16], x: &[i16], n: usize) -> i64 {
    let sat = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let mut acc = 0i64;
    for (k, &ck) in c.iter().enumerate() {
        let xv = if n >= k { i64::from(x[n - k]) } else { 0 };
        acc = sat(acc + 2 * i64::from(ck) * xv);
    }
    acc
}

/// Stage 1's store: the sum shifted by T0, its high word (`MOV HI(AC0 << T0)`).
fn stage1_model(c: &[i16], x: &[i16], n: usize, shift: u16) -> i16 {
    let v = fir_acc(c, x, n) << (shift & 0xF);
    (v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) >> 16) as i16
}

/// Stage 2's store: the sum shifted left once, saturated, rounded, its high word (`MOV rnd(HI(saturate(AC << #1)))`).
fn stage2_model(c: &[i16], x: &[i16], n: usize) -> i16 {
    let sat = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let v = sat(sat(fir_acc(c, x, n) << 1) + 0x8000);
    (v >> 16) as i16
}

/// A filter's gain at `f` Hz at `rate`, dB: its coefficients' DTFT (Q15, times `scale`).
fn fir_gain_db(c: &[i16], f: f64, rate: f64, scale: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * f / rate;
    let (mut re, mut im) = (0.0f64, 0.0f64);
    for (k, &ck) in c.iter().enumerate() {
        let a = w * k as f64;
        re += f64::from(ck) * analysis::cos(a);
        im -= f64::from(ck) * analysis::sin(a);
    }
    analysis::db((re * re + im * im) * scale * scale / (32_768.0 * 32_768.0))
}

/// The gain between two series at `f` Hz (dB): the mean Goertzel power of Hann-windowed blocks of 20 ms, each series
/// at its own rate, normalised by the block's length squared.
fn gain_between(a: &[f64], ra: f64, b: &[f64], rb: f64, f: f64) -> f64 {
    let pw = |x: &[f64], r: f64| -> f64 {
        let n = (r * 0.020) as usize;
        let blocks: Vec<f64> = x
            .chunks_exact(n)
            .map(|c| analysis::power_at(&analysis::hann(c), r, f) / (n * n) as f64)
            .collect();
        blocks.iter().sum::<f64>() / blocks.len().max(1) as f64
    };
    analysis::db(pw(b, rb) / pw(a, ra))
}

fn chain(b: &Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let ch = b.chain;
    // the start-up tune: from its play (~70–78 M steps) to past its end
    let (from, until) = (80_000_000u64, 190_000_000u64);
    let mut a = machine(&image, DspSetup::Lle, &[], None)?;
    let log = std::sync::Arc::new(std::sync::Mutex::new(ChainLog::default()));
    let _ = upp(&mut a).observe_dsp(Some(Box::new(ChainObs {
        c: ch,
        log: std::sync::Arc::clone(&log),
        from,
    })));
    let mut r = runner();
    // the codec's words over the same span, frame by frame
    let mut frames: Vec<(u64, [i16; FRAME_WORDS])> = Vec::new();
    let mut at = 0u64;
    let t0 = std::time::Instant::now();
    loop {
        let k = codec_of(&mut a);
        let st = if k.on && at >= from {
            let due = k.due();
            let st = a.machine.run(&mut r, due - 1);
            let k = codec_of(&mut a);
            let mut w = [0i16; FRAME_WORDS];
            for (j, x) in w.iter_mut().enumerate().take(usize::from(k.tx_n)) {
                *x = k.tx[j] as i16;
            }
            let st2 = a.machine.run(&mut r, due);
            frames.push((due, w));
            at = due;
            if matches!(st, RunStop::Reached) { st2 } else { st }
        } else {
            at = (at + CHUNK).min(until);
            a.machine.run(&mut r, at)
        };
        r.lines.clear();
        if !matches!(st, RunStop::Reached) || at >= until {
            break;
        }
    }
    let wall = t0.elapsed().as_secs_f64();
    let _ = upp(&mut a).observe_dsp(None);
    let l = log.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // each group's words in the order the DSP stored them
    // (the stages run on the slice the synthesiser rendered in the cycle before: a stage's words stored before the
    // synthesiser's first captured ones belong to a slice rendered before the capture, and are left out)
    let first0 = l.stores.iter().find(|s| s.1 == 0).map_or(0, |s| s.0);
    let series = |g: u8| -> Vec<i16> {
        l.stores
            .iter()
            .filter(|s| s.1 == g && (g == 0 || s.0 > first0))
            .map(|s| s.3)
            .collect()
    };
    let (x0, y1, y2, ym, x2) = (series(0), series(1), series(2), series(3), series(4));
    let mut out = format!(
        "{}: sound chain, the start-up tune {from}..{until} under --dsp lle in {wall:.0} s: the synthesiser's words {}, \
         stage 1's {}, stage 2's {}; the codec's frames {}",
        b.name,
        x0.len(),
        y1.len(),
        y2.len(),
        frames.len()
    );
    let mut exact = (0usize, 0usize, 0usize, 0usize);
    if ch.s1.is_some() {
        let (s1, s2) = (&l.s1, &l.s2);
        // the model over the stream, its first slice (the filters' history) left out
        let n1 = y1.len().min(x0.len());
        exact.1 = n1.saturating_sub(160);
        exact.0 = (160..n1)
            .filter(|&n| stage1_model(&s1.coefs, &x0, n, s1.shift) == y1[n])
            .count();
        // stage 2's input is the frequency-domain block's output (the slice as stage 2 reads it), not stage 1's
        let n2 = y2.len().min(x2.len());
        exact.3 = n2.saturating_sub(160);
        exact.2 = (160..n2).filter(|&n| stage2_model(&s2.coefs, &x2, n) == y2[n]).count();
        let sum = |c: &[i16]| c.iter().map(|&v| i64::from(v)).sum::<i64>();
        let _ = write!(
            out,
            "\n  stage 1: {} taps (coefficients at data word {:04X}, their sum {}), shift {}, {} call(s); the model bit for \
             bit: {} of {} words\n  stage 2: {} taps (coefficients at {:04X}, their sum {}), {} call(s); the model: {} of \
             {} words",
            s1.coefs.len(),
            s1.base,
            sum(&s1.coefs),
            s1.shift,
            s1.calls,
            exact.0,
            exact.1,
            s2.coefs.len(),
            s2.base,
            sum(&s2.coefs),
            s2.calls,
            exact.2,
            exact.3
        );
        let _ = write!(
            out,
            "\n  the stages' gains from their coefficients (16 kHz; stage 1, stage 2, both), dB:"
        );
        for f in [
            100.0, 250.0, 500.0, 1_000.0, 2_000.0, 3_000.0, 4_000.0, 6_000.0, 7_500.0,
        ] {
            let g1 = fir_gain_db(&s1.coefs, f, 16_000.0, 2.0);
            let g2 = fir_gain_db(&s2.coefs, f, 16_000.0, 4.0);
            let _ = write!(out, " {f:.0} Hz {g1:+.1} {g2:+.1} {:+.1};", g1 + g2);
        }
        if ngfxe_host::roots::flag("NGFXE_SOUND_FIRST") {
            // the mismatches' spread and the first few, for the note's diagnosis (words and sums only)
            let spread =
                |y: &[i16], m: &dyn Fn(usize) -> i16| -> (std::collections::BTreeMap<i32, usize>, Vec<usize>) {
                    let bad: Vec<usize> = (160..y.len()).filter(|&n| m(n) != y[n]).collect();
                    let d = bad.iter().fold(std::collections::BTreeMap::new(), |mut acc, &n| {
                        *acc.entry(i32::from(y[n]) - i32::from(m(n))).or_default() += 1;
                        acc
                    });
                    (d, bad)
                };
            let (d1, _) = spread(&y1[..y1.len().min(x0.len())], &|n| {
                stage1_model(&s1.coefs, &x0, n, s1.shift)
            });
            let (d2, bad2) = spread(&y2[..y2.len().min(x2.len())], &|n| stage2_model(&s2.coefs, &x2, n));
            let _ = write!(
                out,
                "\n    stage 1's mismatches (the DSP's word minus the model's): {d1:?}"
            );
            let _ = write!(
                out,
                "\n    stage 2's mismatches: {:?}",
                d2.iter().take(12).collect::<Vec<_>>()
            );
            for &n in bad2.iter().take(4) {
                let _ = write!(
                    out,
                    "\n    stage 2 word {n}: the DSP {}, the model {}, the sum {:#x}",
                    y2[n],
                    stage2_model(&s2.coefs, &x2, n),
                    fir_acc(&s2.coefs, &x2, n)
                );
            }
        }
    }
    if ch.s1.is_some() {
        // the frequency-domain block's gain against its input's level, slice by slice, in 6 dB bins
        let mut bins: std::collections::BTreeMap<i32, (f64, usize)> = std::collections::BTreeMap::new();
        let _ = &ym;
        for (a, b) in y1.chunks_exact(160).zip(x2.chunks_exact(160)) {
            let e = |v: &[i16]| v.iter().map(|&x| f64::from(x) * f64::from(x)).sum::<f64>() / 160.0;
            let (ea, eb) = (e(a), e(b));
            if ea > 0.0 && eb > 0.0 {
                let level = analysis::db(ea / (32_768.0 * 32_768.0));
                let bin = (level / 6.0).floor() as i32 * 6;
                let g = bins.entry(bin).or_insert((0.0, 0));
                g.0 += analysis::db(eb / ea);
                g.1 += 1;
            }
        }
        let _ = write!(
            out,
            "
  the frequency-domain block's gain by its input's level (dBFS bin: mean dB, slices):"
        );
        for (bin, (sum, n)) in &bins {
            let _ = write!(out, " {bin}..{}: {:+.1} ({n});", bin + 6, sum / *n as f64);
        }
    }
    // end to end: the synthesiser's last words (16 kHz) to the earpiece's (40 kHz, dither removed)
    let last = if ch.s2.is_some() { &y2 } else { &x0 };
    let a16: Vec<f64> = last.iter().map(|&v| f64::from(v)).collect();
    let w: Vec<i16> = frames.iter().flat_map(|f| f.1).collect();
    let e40 = analysis::dither_free(&w);
    let rms = |v: &[f64]| (v.iter().map(|x| x * x).sum::<f64>() / v.len().max(1) as f64).sqrt();
    let _ = write!(
        out,
        "\n  end to end, the synthesiser's last words (16 kHz, rms {:.0}) to the earpiece's (40 kHz, rms {:.0}): {:+.2} dB \
         rms;",
        rms(&a16),
        rms(&e40),
        analysis::db((rms(&e40) * rms(&e40)) / (rms(&a16) * rms(&a16)).max(1e-9))
    );
    for f in [250.0, 1_000.0, 2_000.0, 4_000.0, 6_000.0] {
        let _ = write!(
            out,
            " {f:.0} Hz {:+.1} dB;",
            gain_between(&a16, 16_000.0, &e40, 40_000.0, f)
        );
    }
    if ch.s1.is_some() {
        let a0: Vec<f64> = x0.iter().map(|&v| f64::from(v)).collect();
        let _ = write!(out, "\n  the synthesiser's out0 to the earpiece's:");
        for f in [250.0, 1_000.0, 4_000.0] {
            let _ = write!(
                out,
                " {f:.0} Hz {:+.1} dB;",
                gain_between(&a0, 16_000.0, &e40, 40_000.0, f)
            );
        }
    }
    say(&out);
    c.ok("chain: the synthesiser's words seen", !x0.is_empty())?;
    if ch.s1.is_some() {
        c.eq("chain: stage 1 bit for bit", exact.0, exact.1)?;
        c.eq("chain: stage 2 bit for bit", exact.2, exact.3)?;
    }
    Ok(())
}

// --- the runs ---------------------------------------------------------------------------------------------------------

/// The instrument's runs: the chain on each of the sound's builds with its die.
pub(crate) fn trials() -> Vec<Trial> {
    builds()
        .into_iter()
        .filter(|b| die(b.name).is_some())
        .map(|b| {
            let n = format!(
                "sound chain {}: the audio chain after the synthesiser, measured",
                b.name
            );
            trial::on_die(&n, b.name, false, move |c| chain(&b, c))
        })
        .collect()
}
