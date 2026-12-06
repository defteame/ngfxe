// SPDX-License-Identifier: MPL-2.0

//! **`c_step` with agent 1 running**: what a step of the LLE machine costs while the Lead3 runs beside the MCU, apart
//! from the DSP's own instructions — the cost model,
//! `T(guest second) ≈ 26 M × c_step + N_instr × c_instr + N_phase × c_phase`.
//!
//! **A measurement belongs on a quiet machine**; anywhere else a run only checks that the harness works. Run it as
//! `cargo run --release -p ngfxe-lab -- speed` (`NGFXE_SPEED_BUILDS`, a comma
//! list, default `rh20-0408,rm37-0310`; `NGFXE_SPEED_REPS`, default 3; `NGFXE_SPEED_OUT`, a file outside the tree for
//! the JSON report). Each figure is the fastest of the repetitions: the wall time of the timed loop alone, its setup (a
//! snapshot's restore, a trace's decoding) left out.
//!
//! Per build, from snapshots the instrument makes once, untimed (`lle_machine`'s machine):
//!
//! - **the busy stretch** — agent 1 running beside the MCU, awake: family A's power-on search (14–24 M steps: the RX
//!   window open, v2 every 768 steps), family B's first band scan (12–42 M); and, on family B, **the asleep stretch** —
//!   its second band scan with the MCU asleep (468–480 M), where the DSP-only batch runs: `T_machine` as built and
//!   without the DSP-only batch (`UppNode::set_dsp_batch(false)`), with the deterministic proxy — steps, the variants'
//!   steps, item 16b's runs, the DSP-only batches, the DSP's instructions and cycles, the device phases;
//! - **the DSP's own instructions, alone** — the same stretch's DSP steps, recorded once by a step observer
//!   (`dsp_trace`, LSD1), run again on a bare `Lead3` restored from the machine core's `lead3` section at the
//!   stretch's start, over a bus that answers every read from the recording (`Replay`: no device, no region, no wait;
//!   each step's bundle checked against the recording's): `T_core`, so `c_instr = T_core / N_instr` on exactly the
//!   machine's mix;
//! - **`c_step` with agent 1 running** `= (T_machine − T_core) / N_steps`: the MCU's step, the step machinery, item
//!   16b's bracket, the device phases and the DSP's accesses through the machine's bus beyond a bare one — everything a
//!   step pays but the DSP core's own execution; without the DSP-only batch (every step pays it: the model's `c_step`)
//!   and as built (what the batch leaves);
//! - **the gated baselines** over the MCU's boot with the DSP held (0.5–8 M steps, before the rings are ready): the
//!   LLE machine and the HLE machine, each general-only (every step the general step) and as they run (plain batches,
//!   sleep skips) — what agent 1 costs while it is gated (one test a step).
//!
//! What it prints and writes are times, counts and ratios; the dies are read at run time, never kept, and the
//! recording lives in memory only.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ngfxe_assembly::Assembled;
use ngfxe_cpu_c55x::trace::{Kind, Reader, id};
use ngfxe_cpu_c55x::{BusFault, C55xBus, Config, LEAD3_SECTION, Lead3, vector_address};
use ngfxe_emu_core::{IrqInputs, Origin, Processor};
use ngfxe_emu_machine::{RunStop, Stats};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::corpus::Root;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::builds::upp::SpeedStretches;
use ngfxe_tests::die;
use ngfxe_tests::dsp_trace::{self, MachineTracer, Until, machine};
use ngfxe_tests::fail;
use ngfxe_tests::knob;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, runner, upp};
use serde_json::{Value, json};

/// A build's stretches: its row's (`ngfxe_tests::builds::upp::SpeedStretches`).
fn stretches(build: &str) -> SpeedStretches {
    ngfxe_tests::builds()
        .trialled()
        .get(build)
        .and_then(|b| b.upp())
        .and_then(|f| f.speed)
        .unwrap_or_else(|| panic!("{build}: no speed stretches in its row (ngfxe-trial-builds' src/upp.rs)"))
}

/// How a timed run steps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    /// The machine as built: plain batches, sleep skips, the DSP-only batch.
    AsBuilt,
    /// The same with the node declining the DSP-only batch (`UppNode::set_dsp_batch(false)`, the reference).
    NoDspBatch,
    /// Every step the general step (`Machine::set_general_only`).
    General,
}

fn ns(d: Duration) -> f64 {
    d.as_secs_f64() * 1e9
}

// ---------------------------------------------------------------------------------------------------------------
// the machine's stretches

/// The HLE machine (`--dsp hle`, the HLE's memory map `MemoryMap::Hle`: the product default), otherwise
/// `dsp_trace::machine`'s.
fn hle(image: &[u8]) -> Result<Box<Assembled>, Failed> {
    Ok(Rig::of(DspSetup::Hle).machine(image)?)
}

/// What a stretch counted (the deterministic proxy).
#[derive(Clone, Copy, Debug, Default)]
struct Proxy {
    steps: u64,
    general: u64,
    plain: u64,
    sleeping: u64,
    skipped: u64,
    item16b: u64,
    dsp_batches: u64,
    dsp_batch_steps: u64,
    instr: u64,
    cycles: u64,
    phases: u64,
}

fn counts(a: &mut Assembled) -> Proxy {
    let s: Stats = *a.machine.stats();
    let n = upp(a);
    let (instr, cycles) = n
        .lle()
        .map_or((0, 0), |l| (l.agent.core().instret(), l.agent.core().cycles()));
    Proxy {
        steps: n.fab().ctx().steps,
        general: s.general_steps,
        plain: s.plain_steps,
        sleeping: s.sleeping_steps,
        skipped: s.sleep_skipped,
        item16b: s.item16b,
        dsp_batches: s.dsp_batches,
        dsp_batch_steps: s.dsp_batch_steps,
        instr,
        cycles,
        phases: n.device_phases(),
    }
}

fn delta(a: Proxy, b: Proxy) -> Proxy {
    Proxy {
        steps: b.steps - a.steps,
        general: b.general - a.general,
        plain: b.plain - a.plain,
        sleeping: b.sleeping - a.sleeping,
        skipped: b.skipped - a.skipped,
        item16b: b.item16b - a.item16b,
        dsp_batches: b.dsp_batches - a.dsp_batches,
        dsp_batch_steps: b.dsp_batch_steps - a.dsp_batch_steps,
        instr: b.instr - a.instr,
        cycles: b.cycles - a.cycles,
        phases: b.phases - a.phases,
    }
}

fn proxy_json(p: Proxy) -> Value {
    json!({
        "steps": p.steps, "general": p.general, "plain": p.plain, "sleeping": p.sleeping, "skipped": p.skipped,
        "item16b": p.item16b, "dsp_batches": p.dsp_batches, "dsp_batch_steps": p.dsp_batch_steps,
        "dsp_instructions": p.instr, "dsp_cycles": p.cycles, "device_phases": p.phases,
    })
}

/// The fastest of `reps` timed runs of a machine from `snap` (made by `make`) to step `to`, stepping as `mode` says:
/// (the time, the proxy).
fn timed(
    make: &dyn Fn() -> Result<Box<Assembled>, Failed>,
    snap: &[u8],
    to: u64,
    mode: Mode,
    reps: u64,
) -> Result<(Duration, Proxy), Failed> {
    let mut best = Duration::MAX;
    let mut proxy = Proxy::default();
    for _ in 0..reps {
        let mut a = make()?;
        let id = a.id;
        a.machine
            .restore(snap, &id, "the stretch's start")
            .map_err(|e| fail(format!("{e:?}")))?;
        a.machine.set_general_only(mode == Mode::General);
        if mode == Mode::NoDspBatch {
            upp(&mut a).set_dsp_batch(false);
        }
        let before = counts(&mut a);
        let mut r = runner();
        let t0 = Instant::now();
        let s = a.machine.run(&mut r, to);
        let dt = t0.elapsed();
        if !matches!(s, RunStop::Reached) {
            return Err(fail(format!("the stretch ended early: {s:?}")));
        }
        best = best.min(dt);
        proxy = delta(before, counts(&mut a));
    }
    Ok((best, proxy))
}

/// A machine made by `make`, run to `at`, saved.
fn snapshot_at(make: &dyn Fn() -> Result<Box<Assembled>, Failed>, at: u64) -> Result<Vec<u8>, Failed> {
    let mut a = make()?;
    let mut r = runner();
    let s = a.machine.run(&mut r, at);
    if !matches!(s, RunStop::Reached) {
        return Err(fail(format!("the run to {at} ended early: {s:?}")));
    }
    let id = a.id;
    a.machine.snapshot(id).map_err(fail)
}

// ---------------------------------------------------------------------------------------------------------------
// the DSP's instructions alone: a recording replayed on a bare core

/// One recorded step: the bundle's address (if it ran one), the lines its boundary sampled, its accesses' span.
struct RStep {
    bundle: Option<u32>,
    lines: u64,
    acc: (u32, u32),
}

/// A recording decoded for the replay (outside the timed loop).
struct Recording {
    steps: Vec<RStep>,
    /// Every access in order: (kind, address, value).
    acc: Vec<(Kind, u32, u16)>,
    /// The program bytes the recording's windows show (address, byte), sorted and deduplicated.
    prog: Vec<(u32, u8)>,
}

fn recording(trace: &[u8]) -> Result<Recording, Failed> {
    let (h, r) = Reader::open(trace).map_err(|e| fail(format!("{e:?}")))?;
    let mut regs = h.regs;
    let mut out = Recording {
        steps: Vec::new(),
        acc: Vec::new(),
        prog: Vec::new(),
    };
    let mut prog = std::collections::BTreeMap::new();
    for rec in r {
        let rec = rec.map_err(|e| fail(format!("{e:?}")))?;
        // the vector records an entry or a software interrupt read, at the pointers before the step
        let (ivpd, ivph) = (regs[usize::from(id::IVPD)] as u16, regs[usize::from(id::IVPH)] as u16);
        for (vector, record) in [
            rec.entry.map(|e| (e.vector, e.record)),
            rec.fetch.map(|f| (f.vector, f.record)),
        ]
        .into_iter()
        .flatten()
        {
            let at = vector_address(ivpd, ivph, vector);
            for (k, byte) in record.iter().enumerate() {
                prog.entry(at + k as u32).or_insert(*byte);
            }
        }
        for &(i, v) in &rec.regs {
            regs[usize::from(i)] = v;
        }
        let a0 = out.acc.len() as u32;
        out.acc.extend(rec.accesses.iter().map(|a| (a.kind, a.addr, a.value)));
        if let Some(b) = rec.bundle {
            for (k, byte) in b.window.iter().enumerate() {
                prog.entry(b.pc + k as u32).or_insert(*byte);
            }
        }
        out.steps.push(RStep {
            bundle: rec.bundle.map(|b| b.pc),
            lines: regs[usize::from(id::LINES)],
            acc: (a0, out.acc.len() as u32),
        });
    }
    out.prog = prog.into_iter().collect();
    Ok(out)
}

/// The replay's bus: program bytes from the recording's windows, every read from the recording in order (no device,
/// no region, no wait), writes taken and dropped; a read the recording does not hold next is counted.
struct Replay<'a> {
    rec: &'a Recording,
    /// The program bytes as a dense page map for the fetch: (base, bytes) of each run of consecutive addresses.
    runs: &'a [(u32, Vec<u8>)],
    at: usize,
    mismatches: u64,
}

impl Replay<'_> {
    fn next(&mut self, kind: Kind, addr: u32) -> u16 {
        match self.rec.acc.get(self.at) {
            Some(&(k, a, v)) if k == kind && a == addr => {
                self.at += 1;
                v
            }
            _ => {
                self.mismatches += 1;
                0
            }
        }
    }
}

impl C55xBus for Replay<'_> {
    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        let i = self.runs.partition_point(|(base, _)| *base <= addr);
        let Some((base, bytes)) = i.checked_sub(1).and_then(|i| self.runs.get(i)) else {
            return 0;
        };
        let off = (addr - base) as usize;
        let Some(src) = bytes.get(off..) else { return 0 };
        let n = src.len().min(buf.len());
        buf[..n].copy_from_slice(&src[..n]);
        n
    }
    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        Ok(self.next(Kind::DataRead, word))
    }
    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        let _ = self.next(Kind::DataWrite, word);
        let _ = value;
        Ok(())
    }
    fn io_read(&mut self, port: u16, _: Origin) -> Result<u16, BusFault> {
        Ok(self.next(Kind::IoRead, u32::from(port)))
    }
    fn io_write(&mut self, port: u16, value: u16, _: Origin) -> Result<(), BusFault> {
        let _ = self.next(Kind::IoWrite, u32::from(port));
        let _ = value;
        Ok(())
    }
}

impl ngfxe_emu_core::StepCrossing for Replay<'_> {}

/// Consecutive program bytes grouped into runs.
fn runs(prog: &[(u32, u8)]) -> Vec<(u32, Vec<u8>)> {
    let mut out: Vec<(u32, Vec<u8>)> = Vec::new();
    for &(a, b) in prog {
        match out.last_mut() {
            Some((base, bytes)) if *base + bytes.len() as u32 == a => bytes.push(b),
            _ => out.push((a, vec![b])),
        }
    }
    out
}

/// The core's own time over the recording: the fastest of `reps` replays from the `lead3` section `section`, with
/// each step's bundle checked against the recording's. (the time, instructions retired, steps diverged, reads
/// mismatched).
fn replay_core(section: &[u8], rec: &Recording, reps: u64) -> Result<(Duration, u64, u64, u64), Failed> {
    let runs = runs(&rec.prog);
    let mut best = Duration::MAX;
    let mut result = (0, 0, 0);
    for _ in 0..reps {
        let mut core: Lead3<Replay<'_>> = Lead3::new(Config::lead3());
        ngfxe_emu_state::load(LEAD3_SECTION.name, &mut core, section).map_err(|e| fail(format!("{e:?}")))?;
        let mut bus = Replay {
            rec,
            runs: &runs,
            at: 0,
            mismatches: 0,
        };
        let i0 = core.instret();
        let mut lines = u64::MAX;
        let mut diverged = 0u64;
        let t0 = Instant::now();
        for s in &rec.steps {
            if s.lines != lines {
                lines = s.lines;
                core.set_irq_inputs(IrqInputs(lines));
            }
            bus.at = s.acc.0 as usize;
            let _ = core.step(&mut bus);
            if core.last().bundle != s.bundle {
                diverged += 1;
            }
        }
        let dt = t0.elapsed();
        best = best.min(dt);
        result = (core.instret() - i0, diverged, bus.mismatches);
    }
    Ok((best, result.0, result.1, result.2))
}

// ---------------------------------------------------------------------------------------------------------------

/// The busy stretch's measurement.
struct Stretch {
    /// The machine as built.
    t_machine: Duration,
    proxy: Proxy,
    /// The machine with the node declining the DSP-only batch (the reference).
    t_no_batch: Duration,
    proxy_no_batch: Proxy,
    /// The core alone over the stretch's instructions.
    t_core: Duration,
    recorded: usize,
}

/// A stretch's start, as three byte strings: its snapshot, the recording of its DSP steps and the core's `lead3`
/// section there.
type Recorded = (Vec<u8>, Vec<u8>, Vec<u8>);

/// Makes [`Recorded`] for the stretch `(from, to)`.
fn record_stretch(build: &str, image: &[u8], (from, to): (u64, u64), c: &mut Checks) -> Result<Recorded, Failed> {
    let lle_make = || machine(image).map_err(fail);
    let snap = snapshot_at(&lle_make, from)?;
    let mut a = lle_make()?;
    let id = a.id;
    a.machine
        .restore(&snap, &id, "busy")
        .map_err(|e| fail(format!("{e:?}")))?;
    let section = {
        let n = upp(&mut a);
        let l = n.lle_mut().ok_or_else(|| fail("no agent 1"))?;
        ngfxe_emu_state::save(LEAD3_SECTION.name, l.agent.core_mut()).map_err(|e| fail(format!("{e:?}")))?
    };
    let (tracer, out) = {
        let n = upp(&mut a);
        let core = n.lle().ok_or_else(|| fail("no agent 1"))?.agent.core();
        MachineTracer::new(&format!("{build} busy"), core, Until::Records(u64::MAX))
    };
    let _ = upp(&mut a).observe_dsp(Some(Box::new(tracer)));
    let mut r = runner();
    let s = a.machine.run(&mut r, to);
    c.eq(
        "the recorded stretch runs to its end",
        format!("{s:?}"),
        "Reached".to_owned(),
    )?;
    let _ = upp(&mut a).observe_dsp(None);
    Ok((snap, dsp_trace::finish(&out), section))
}

/// A stretch with agent 1 running: the machine's time as built and without the DSP-only batch, the
/// core's alone over the same instructions.
fn stretch(build: &str, image: &[u8], span: (u64, u64), reps: u64, c: &mut Checks) -> Result<Stretch, Failed> {
    let (snap, trace, section) = record_stretch(build, image, span, c)?;
    let rec = recording(&trace)?;
    let lle_make = || machine(image).map_err(fail);
    let (t_machine, proxy) = timed(&lle_make, &snap, span.1, Mode::AsBuilt, reps)?;
    let (t_no_batch, proxy_no_batch) = timed(&lle_make, &snap, span.1, Mode::NoDspBatch, reps)?;
    let (t_core, instr, diverged, mism) = replay_core(&section, &rec, reps)?;
    c.eq("the replay retired the stretch's instructions", instr, proxy.instr)?;
    c.eq("the replay followed the recording", (diverged, mism), (0, 0))?;
    c.eq(
        "with and without the DSP-only batch, the same instructions",
        proxy_no_batch.instr,
        proxy.instr,
    )?;
    Ok(Stretch {
        t_machine,
        proxy,
        t_no_batch,
        proxy_no_batch,
        t_core,
        recorded: rec.steps.len(),
    })
}

/// The gated baselines: the LLE and HLE machines general-only, then as they run.
fn gated(image: &[u8], (from, to): (u64, u64), reps: u64) -> Result<[(Duration, Proxy); 4], Failed> {
    let lle_make = || machine(image).map_err(fail);
    let hle_make = || hle(image);
    let (sl, sh) = (snapshot_at(&lle_make, from)?, snapshot_at(&hle_make, from)?);
    Ok([
        timed(&lle_make, &sl, to, Mode::General, reps)?,
        timed(&hle_make, &sh, to, Mode::General, reps)?,
        timed(&lle_make, &sl, to, Mode::AsBuilt, reps)?,
        timed(&hle_make, &sh, to, Mode::AsBuilt, reps)?,
    ])
}

fn per((t, p): (Duration, Proxy)) -> f64 {
    ns(t) / p.steps.max(1) as f64
}

fn gated_json(x: (Duration, Proxy)) -> Value {
    json!({ "s": x.0.as_secs_f64(), "ns_per_step": per(x), "proxy": proxy_json(x.1) })
}

/// A stretch's line and its JSON: the figures and `c_step = (T − T_core) / N` as built and without the batch.
fn stretch_report(build: &str, what: &str, span: (u64, u64), s: &Stretch) -> Value {
    let n = s.proxy.steps as f64;
    let c_instr = ns(s.t_core) / s.proxy.instr.max(1) as f64;
    let c_step = (ns(s.t_machine) - ns(s.t_core)) / n;
    let c_step_no_batch = (ns(s.t_no_batch) - ns(s.t_core)) / n;
    println!(
        "{build}: {what} {}..{} -- {:.1} ns a step as built ({:.3} s for {} steps; {} DSP-only batches, {} steps in \
         them), {:.1} without the DSP-only batch; {} DSP instructions, {:.2} a step; item 16b {} runs; {} device phases; \
         the DSP core alone {c_instr:.2} ns an instruction ({:.3} s); c_step with agent 1 running {c_step_no_batch:.1} ns \
         without the batch, {c_step:.1} ns with it",
        span.0,
        span.1,
        ns(s.t_machine) / n,
        s.t_machine.as_secs_f64(),
        s.proxy.steps,
        s.proxy.dsp_batches,
        s.proxy.dsp_batch_steps,
        ns(s.t_no_batch) / n,
        s.proxy.instr,
        s.proxy.instr as f64 / n,
        s.proxy.item16b,
        s.proxy.phases,
        s.t_core.as_secs_f64(),
    );
    json!({
        "from": span.0, "to": span.1, "machine_s": s.t_machine.as_secs_f64(), "proxy": proxy_json(s.proxy),
        "ns_per_step": ns(s.t_machine) / n, "no_dsp_batch_s": s.t_no_batch.as_secs_f64(),
        "no_dsp_batch_proxy": proxy_json(s.proxy_no_batch), "no_dsp_batch_ns_per_step": ns(s.t_no_batch) / n,
        "core_alone_s": s.t_core.as_secs_f64(), "c_instr_ns": c_instr, "c_step_ns": c_step,
        "c_step_no_dsp_batch_ns": c_step_no_batch, "recorded_steps": s.recorded,
    })
}

fn one_build(build: &str, c: &mut Checks) -> Result<Value, Failed> {
    let image = read_image(build)?;
    let st = stretches(build);
    let reps = crate::speed_reps();
    let b = stretch(build, &image, st.busy, reps, c)?;
    let busy = stretch_report(build, "busy (the MCU awake)", st.busy, &b);
    let asleep = match st.asleep {
        Some(span) => {
            let s = stretch(build, &image, span, reps, c)?;
            stretch_report(build, "asleep (the MCU asleep)", span, &s)
        }
        None => Value::Null,
    };
    let g = gated(&image, st.gated, reps)?;
    println!(
        "{build}: the gated MCU boot {}..{} general-only: LLE {:.1} ns a step, HLE {:.1}; as they run: LLE {:.1}, HLE \
         {:.1}",
        st.gated.0,
        st.gated.1,
        per(g[0]),
        per(g[1]),
        per(g[2]),
        per(g[3]),
    );
    Ok(json!({
        "build": build,
        "busy": busy,
        "asleep": asleep,
        "gated": {
            "from": st.gated.0, "to": st.gated.1, "lle_general_only": gated_json(g[0]),
            "hle_general_only": gated_json(g[1]), "lle": gated_json(g[2]), "hle": gated_json(g[3]),
        },
    }))
}

pub(crate) fn trials() -> Vec<Trial> {
    let builds: Vec<String> = knob::list("NGFXE_SPEED_BUILDS").unwrap_or_else(|| {
        // one build a DSP program, the first that has its stretches
        ngfxe_tests::builds()
            .trialled()
            .family("upp")
            .lle()
            .upp_where(|f| f.speed.is_some())
            .first_per_program()
            .ids()
            .into_iter()
            .map(str::to_owned)
            .collect()
    });
    let name = format!(
        "speed: c_step with agent 1 running on {} (a quiet machine's measurement)",
        builds.join(", ")
    );
    let missing: Vec<&String> = builds.iter().filter(|b| die(b).is_none()).collect();
    let t = if missing.is_empty() {
        let n = name.clone();
        Trial::test(name, move || {
            let mut c = Checks::new(&n);
            let mut report = Vec::new();
            for b in &builds {
                report.push(one_build(b, &mut c)?);
            }
            let doc = json!({
                "what": "c_step with agent 1 running",
                "profile": if cfg!(debug_assertions) { "debug-assertions on (not a measurement)" } else { "release" },
                "reps": crate::speed_reps(),
                "builds": report,
            });
            let text = serde_json::to_string_pretty(&doc).unwrap();
            println!("{text}");
            if let Some(p) = ngfxe_host::roots::process_env("NGFXE_SPEED_OUT").map(PathBuf::from) {
                std::fs::write(&p, text).map_err(fail)?;
            }
            c.finish()
        })
    } else {
        trial::absent(&name, &format!("no die for {missing:?}"))
    };
    vec![t.with_kind(Root::Cache.canonical())]
}
