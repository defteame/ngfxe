// SPDX-License-Identifier: MPL-2.0

//! The MFI's receive sample format through the DSP's own receive code (firmware trials on the tested builds' dies; a
//! loud skip without them).
//!
//! The MFI's model hands the DSP 16-bit words through `MFIRXSR`, I then Q, 2 samples a symbol, 32 words an interrupt
//! (`ngfxe_ip_upp::mfi`), a format read off v2's code \[D\]. Here the code itself is run: the Lead3 boots on the bare
//! harness to `main`'s first idle (`lead3::boot`); v2's mode word is set to the frequency-correction search (1) and its
//! discard count to 0; v2 is raised 16 times, its `MFIRXSR` reads answered from a burst of `ngfxe-um`'s modulator (the
//! FCCH, a tone a quarter of a symbol rate up), 16 samples an interrupt. The kernel filters and decimates the samples
//! and sums them, derotated by a quarter turn a sample, into its search buffer (the ring family A spins on without it),
//! so an FCCH in the expected format comes out as one phasor. The bounds, set before the first run:
//!
//! - the FCCH at 2 samples a symbol, I then Q: the phasors' coherence `|Σz| / Σ|z|` over the burst's middle ≥ 0.99;
//! - the same samples, Q then I (a conjugate: the tone a quarter rate down): the phasors' mean magnitude ≤ 5 % of the
//!   first run's;
//! - the FCCH at 4 samples a symbol, fed as the MFI's 2: coherence ≤ 0.1.
//!
//! Every address the trial writes or reads is found in the die's code at run time (v2's handler and its kernel, by
//! their instructions' shapes, a load from an absolute data address in either of its forms, `*abs16(#k16)` or
//! `*(#k23)` as the 3100's builds write it) and never kept; the samples are synthetic; it prints counts and ratios.

use ngfxe_tests::lead3;

use std::collections::VecDeque;

use ngfxe_cpu_c55x::{BareBus, BusFault, C55xBus, Config, LEAD3_SECTION, Lead3, Step};
use ngfxe_emu_core::{IrqInputs, Origin, Processor};
use ngfxe_fw_mcu::dsp::{Flash, Program, dsp_image};
use ngfxe_isa_c55x::table::Flow;
use ngfxe_isa_c55x::{Disasm, Modes};
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{between, ti_num};
use ngfxe_um::burst::{AirBurst, Link, Slot};
use ngfxe_um::iq::{Iq, IqFormat};
use ngfxe_um::modem::channel::Channel;

/// `MFIRXSR` as a DSP port (MFI `+0x014`, `o = 2p`).
const MFIRXSR: u16 = 0x848A;
/// The MFI's receive vector.
const V2: u8 = 2;
/// Interrupts a run feeds: 16 blocks of 16 samples (the FCCH's 148 bits at 2 samples a symbol cover 18).
const BLOCKS: usize = 16;
/// The phasors compared: the burst's middle, past the filter's warm-up and the burst's ramp (each interrupt writes two
/// phasors with the search's flag word 0).
const MIDDLE: std::ops::Range<usize> = 4..28;
/// How far one interrupt's handler may run.
const BUDGET: u64 = 400_000;
/// The FCCH's amplitude in the samples, LSB (the modulator's reference at the burst's 0 dBm).
const AMPLITUDE: i32 = 4096;

/// The bare harness with `MFIRXSR` answered from a queue of words.
struct SampleBus {
    inner: BareBus,
    words: VecDeque<u16>,
    reads: u64,
    empty: u64,
}

impl C55xBus for SampleBus {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.inner.fetch(addr, buf)
    }

    fn read(&mut self, word: u32, at: Origin) -> Result<u16, BusFault> {
        self.inner.read(word, at)
    }

    fn write(&mut self, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.write(word, value, at)
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        if port == MFIRXSR {
            self.reads += 1;
            return Ok(self.words.pop_front().unwrap_or_else(|| {
                self.empty += 1;
                0
            }));
        }
        self.inner.io_read(port, at)
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.inner.io_write(port, value, at)
    }
}

impl ngfxe_emu_core::StepCrossing for SampleBus {}

/// The search kernel's words, found in the die's code: v2's discard count and mode word; in the mode-1 kernel the
/// search ring's write pointer and base, the flag word that makes it write two phasors an interrupt, the energy ring's
/// pointer, and the word whose bit 1 turns the kernel's AGC on.
#[derive(Debug)]
struct Kernel {
    count: u32,
    mode: u32,
    ptr: u32,
    ring: u32,
    flag: u32,
    energy: u32,
    agc: u32,
}

fn kernel(image: &[u8]) -> Result<Kernel, Failed> {
    let d = dsp_image(image).map_err(|e| fail(format!("{e}")))?;
    let program = Program::of(Flash::of(image).map_err(fail)?, &d.boot);
    let modes = Modes {
        c54cm: false,
        arms: true,
        cpl: true,
    };
    let walk = |from: u32, n: usize| -> Vec<String> {
        let mut out = Vec::new();
        let mut at = from;
        for _ in 0..n {
            let Some(code) = program.code(at) else { break };
            let insn = ngfxe_isa_c55x::decode(code);
            out.push(format!("{}", Disasm::new(&insn, at, modes)));
            if insn.row().is_none() || insn.row().is_some_and(|r| r.flow == Flow::Ret) {
                break;
            }
            at += u32::from(insn.len.max(1));
        }
        out
    };
    let v2 = d.vectors.get(usize::from(V2)).ok_or_else(|| fail("no v2"))?.target;
    let h = walk(v2, 30);
    let find = |v: &[String], p: &dyn Fn(&str) -> bool| v.iter().position(|t| p(t));
    // a load from an absolute data address into `reg`, in either form: `*abs16(#k16)` (DPH 0 in v2) or `*(#k23)`
    let absolute = |t: &str, reg: &str| {
        (t.starts_with("MOV *abs16(#") || t.starts_with("MOV *(#")) && t.ends_with(&format!("), {reg}"))
    };
    let count = find(&h, &|t| absolute(t, "AR2"))
        .and_then(|i| between(&h[i], "#", ")"))
        .ok_or_else(|| fail("v2: no discard count"))?;
    let m = find(&h, &|t| absolute(t, "AR3")).ok_or_else(|| fail("v2: no mode"))?;
    let mode = between(&h[m], "#", ")").ok_or_else(|| fail("v2: the mode word"))?;
    let call = h[m..]
        .iter()
        .find(|t| t.starts_with("CALL "))
        .ok_or_else(|| fail("v2: no search kernel"))?;
    let k1 = ti_num(call.trim_start_matches("CALL ")).ok_or_else(|| fail("v2: the kernel's entry"))?;
    // the kernel to its return: RH-20's returns after 107 instructions; the 3100's, which keeps a derotation path per
    // search mode, runs longer before its energy store and AGC test
    let k = walk(k1, 240);
    let ptr = find(&k, &|t| absolute(t, "AR4"))
        .and_then(|i| between(&k[i], "#", ")"))
        .ok_or_else(|| fail("kernel: no ring pointer"))?;
    let ring = find(&k, &|t| t.ends_with(", BSA45"))
        .and_then(|i| between(&k[i], "#", ","))
        .ok_or_else(|| fail("kernel: no ring base"))?;
    let ar2: Vec<u32> = k
        .iter()
        .filter(|t| absolute(t, "AR2"))
        .filter_map(|t| between(t, "#", ")"))
        .collect();
    let (&flag, &energy) = (
        ar2.first().ok_or_else(|| fail("kernel: no flag word"))?,
        ar2.get(1).ok_or_else(|| fail("kernel: no energy pointer"))?,
    );
    // the AGC word's bit 1: tested through AR3 (`MOV #k, AR3` before `BTSTNOT #1, *AR3`), or in place at its absolute
    // address, `BTST #1, *abs16(#k), TC1` (the 1600's 07.02)
    let agc = match find(&k, &|t| t.starts_with("BTSTNOT #1, *AR3")) {
        Some(b) => k[..b]
            .iter()
            .rev()
            .find(|t| t.starts_with("MOV #") && t.ends_with(", AR3"))
            .and_then(|t| between(t, "#", ",")),
        None => k
            .iter()
            .find(|t| t.starts_with("BTST #1, *abs16(#") || t.starts_with("BTST #1, *(#"))
            .and_then(|t| between(t, "(#", ")")),
    }
    .ok_or_else(|| fail("kernel: no AGC test"))?;
    Ok(Kernel {
        count,
        mode,
        ptr,
        ring,
        flag,
        energy,
        agc,
    })
}

/// The FCCH as the modulator makes it, `n` samples at `osr` samples a symbol from bit 0's instant, ideal channel.
fn fcch(osr: u8, n: usize) -> Vec<Iq> {
    let slot = Slot {
        arfcn: 1,
        tn: 0,
        frame: 0,
        link: Link::Downlink,
    };
    let b = AirBurst::frequency_correction(slot);
    let fmt = IqFormat {
        osr,
        bits: 16,
        ref_dbm: 0,
        ref_amp: AMPLITUDE,
    };
    let mut out = vec![Iq::default(); n];
    let _ = Channel::new(0x0D32).receive(&b, &fmt, 0, &mut out);
    out
}

/// The phasors the kernel wrote for the words `words` (32 an interrupt), v2 raised once a block from `main`'s idle.
fn run(snap: &[u8], idle: &BareBus, k: &Kernel, words: &[u16]) -> Result<Vec<(i16, i16)>, Failed> {
    let mut core: Lead3<SampleBus> = Lead3::new(Config::lead3());
    ngfxe_emu_state::load(LEAD3_SECTION.name, &mut core, snap).map_err(|e| fail(format!("{e:?}")))?;
    let mut bus = SampleBus {
        inner: idle.clone(),
        words: VecDeque::new(),
        reads: 0,
        empty: 0,
    };
    let at = Origin::default();
    let old_agc = bus.inner.read(k.agc, at).map_err(|e| fail(format!("{e:?}")))?;
    for (w, v) in [
        (k.count, 0),
        (k.mode, 1),
        (k.flag, 0),
        (k.agc, old_agc & !2),
        // the ring pointers are indices into their circular buffers (the search starts both at 0, 04.08 0x429A66)
        (k.ptr, 0),
        (k.energy, 0),
    ] {
        bus.inner.write(w, v, at).map_err(|e| fail(format!("{e:?}")))?;
    }
    for block in words.chunks(32) {
        bus.words.extend(block.iter().copied());
        // raised until the handler's entry; the run ends at the RETI that returns to the interrupted context
        core.set_irq_inputs(IrqInputs(1 << V2));
        let i0 = core.instret();
        let mut from: Option<(u32, u16)> = None;
        loop {
            let (pc0, sp0) = (core.regs().pc, core.regs().sp);
            let s = core.step(&mut bus);
            let last = core.last();
            if from.is_none()
                && let Some((v, f)) = last.entry
                && v == V2
            {
                from = Some((f, sp0));
                core.set_irq_inputs(IrqInputs::NONE);
            }
            if s == Step::Stopped {
                return Err(fail(format!("the core stopped: {:?}", core.stopped())));
            }
            if let (Some((f, sp)), Some(at)) = (from, last.bundle) {
                let mut w = [0u8; 8];
                bus.inner.fetch(at, &mut w);
                let reti = ngfxe_isa_c55x::decode(&w).row().is_some_and(|r| r.flow == Flow::Reti);
                if reti && core.regs().pc == f && core.regs().sp == sp {
                    break;
                }
            }
            let _ = pc0;
            if core.instret() - i0 > BUDGET {
                return Err(fail("an interrupt ran past its budget"));
            }
        }
    }
    if bus.empty != 0 || !bus.words.is_empty() {
        return Err(fail(format!(
            "the kernel read {} word(s), {} of an empty queue, {} left",
            bus.reads,
            bus.empty,
            bus.words.len()
        )));
    }
    let n = 2 * words.len() / 32;
    Ok((0..n)
        .map(|i| {
            let re = bus.inner.word(k.ring + 2 * i as u32).unwrap_or(0) as i16;
            let im = bus.inner.word(k.ring + 2 * i as u32 + 1).unwrap_or(0) as i16;
            (re, im)
        })
        .collect())
}

/// `|Σz| / Σ|z|` and the mean `|z|` over the middle.
fn coherence(z: &[(i16, i16)]) -> (f64, f64) {
    let m = &z[MIDDLE];
    let (mut sr, mut si, mut mag) = (0f64, 0f64, 0f64);
    for &(r, i) in m {
        let (r, i) = (f64::from(r), f64::from(i));
        sr += r;
        si += i;
        mag += (r * r + i * i).sqrt();
    }
    let c = if mag > 0.0 {
        (sr * sr + si * si).sqrt() / mag
    } else {
        0.0
    };
    (c, mag / m.len() as f64)
}

fn words(iq: &[Iq], swap: bool) -> Vec<u16> {
    iq.iter()
        .flat_map(|s| {
            if swap {
                [s.q as u16, s.i as u16]
            } else {
                [s.i as u16, s.q as u16]
            }
        })
        .collect()
}

fn one_build(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let d = dsp_image(&image).map_err(|e| fail(format!("{e}")))?;
    let mut boot = lead3::boot(
        build,
        &image,
        d.boot.init.ok_or_else(|| fail("no init"))?,
        d.boot.main.ok_or_else(|| fail("no main"))?,
    );
    c.ok("the boot reaches main's first idle", boot.gate.is_some())?;
    let snap = lead3::snapshot(&mut boot.core);
    let idle = boot.bus.inner.clone();
    let k = kernel(&image)?;
    let n = BLOCKS * 16;
    let two = fcch(2, n);
    let (c_ok, m_ok) = coherence(&run(&snap, &idle, &k, &words(&two, false))?);
    let (_, m_swap) = coherence(&run(&snap, &idle, &k, &words(&two, true))?);
    let (c_four, _) = coherence(&run(&snap, &idle, &k, &words(&fcch(4, n), false))?);
    say(&format!(
        "{build}: the FCCH through v2's search kernel — I then Q at 2 samples a symbol: coherence {c_ok:.4}, a phasor \
         {:.2} times the samples' amplitude; Q then I: mean magnitude {:.2} % of it; at 4 samples a symbol: coherence \
         {c_four:.4}",
        m_ok / f64::from(AMPLITUDE),
        100.0 * m_swap / m_ok.max(f64::MIN_POSITIVE)
    ));
    c.ok(
        "the phasors carry the tone (mean magnitude at least the samples' amplitude)",
        m_ok >= f64::from(AMPLITUDE),
    )?;
    c.ok(
        "I then Q at 2 samples a symbol: one phasor (coherence >= 0.99)",
        c_ok >= 0.99,
    )?;
    c.ok(
        "Q then I: the tone moved away (mean magnitude <= 5 %)",
        m_swap <= 0.05 * m_ok,
    )?;
    c.ok("4 samples a symbol: no phasor (coherence <= 0.1)", c_four <= 0.1)?;
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    // the kernel's shapes are the first DSP generation's code
    for build in ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .first_dsp_generation()
        .ids()
    {
        let name = format!("dsp_rx_kernel {build}: the MFI's sample format through the DSP's own search kernel");
        trials.push(trial::on_die(&name, build, false, move |c| one_build(build, c)));
    }
    trial::run_within_jobs(trials);
}
