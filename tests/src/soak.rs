// SPDX-License-Identifier: MPL-2.0

//! The soaks' rig: the builds and their pins, the machine and its runner, the soak's record and sampler, and the
//! wake-ups' account.
//!
//! `tests/tests/lle_soak.rs` describes the machine and the soaks; `ngfxe-lab soak` uses this module too.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Instant;

use crate::builds::upp::{Background, NoClass, Row};
use ngfxe_assembly::{AnyNode, Assembled, BasicRunner};
use ngfxe_dsp::shadow::Comparator;
use ngfxe_emu_core::{DiagEvent, NodeId};
use ngfxe_emu_machine::{Fire, Flow, MachineEvent, RunStop, Runner};
use ngfxe_ip_upp::ctsi;
use ngfxe_mdi::msg::res;
use ngfxe_mdi::transcript::{Dir, Item, Transcript};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::{Failed, say};

pub use crate::rig::Rig;
/// The machine's UPP node (from the rig).
pub use crate::rig::upp;

// --- the builds and their pins ---------------------------------------------------------------------------------------

/// A target build and what the trials pin on it, from its row in `crate::builds::upp`.
#[derive(Clone, Copy)]
pub struct Build {
    /// The build.
    pub name: &'static str,
    /// The comparator's table at 200 s: `lle_shadow six`'s pins.
    pub rows_200s: &'static [Row],
    /// The records of no class at 200 s.
    pub extras_200s: &'static [NoClass],
    /// The comparator's table at 30 minutes, pinned as measured.
    pub rows_soak: &'static [Row],
    /// The records of no class at 30 minutes.
    pub extras_soak: &'static [NoClass],
    /// The `PN_ALIVE` probes in the 30 minutes, every one answered by the DSP's code.
    pub probes_soak: usize,
    /// The time server's `F2/03` builder and the instruction after its `cm_send` call, watched in the calibration
    /// controls.
    pub calibration: (u32, u32),
    /// Family A's L1 background task's addresses (`soak cadence`), known for 04.08 only.
    pub background: Option<Background>,
}

/// The registered events (`0x407`) in the 30 minutes on every build \[C\]: the power-on's arrival, then one every
/// `RET + 1` = 65,537 sleep clocks (2.0 s), the heartbeat the DSP's RET writes leave; all but one interval is 2.00 s.
pub const ARRIVALS_SOAK: u64 = 899;

/// Every tested `upp` build whose DSP program runs on the emulated Lead3, with `Shadow`'s 200 s table and the soak
/// measured.
pub fn builds() -> Vec<Build> {
    crate::builds()
        .trialled()
        .family("upp")
        .lle()
        .upp()
        .into_iter()
        .filter_map(|b| {
            let (shadow, soak) = (b.shadow.as_ref()?, b.soak.as_ref()?);
            Some(Build {
                name: b.name,
                rows_200s: shadow.far.rows,
                extras_200s: shadow.far.extras,
                rows_soak: soak.rows_soak,
                extras_soak: soak.extras_soak,
                probes_soak: soak.probes_soak,
                calibration: shadow.calibration,
                background: soak.background,
            })
        })
        .collect()
}

// --- the constants ---------------------------------------------------------------------------------------------------

/// Steps per guest second (the UPP's 26 MHz system clock).
pub const SECOND: u64 = ngfxe_ip_upp::clock::SYSCLK_HZ;
/// Liveness's span and the soak's first clause: 200 guest seconds.
pub const S200: u64 = 200 * SECOND;
/// The soak: 30 guest minutes, 46.8 G steps.
pub const SOAK: u64 = 1_800 * SECOND;
/// Steps between samples: 1 M, 38.5 ms of phone time.
pub const SAMPLE: u64 = 1_000_000;
/// Samples between checkpoints (the transcript drained, the NOR's counts read).
const CHECKPOINT_SAMPLES: u64 = 100;
/// The sleep clock (the CTSI counts the exact ratio).
const SLEEP_HZ: f64 = 32_768.0;
/// The DSP's crash records in the API RAM: v24's bus-error record (`0x6342..=0x6347`) and v27's (`0x6348..=0x6349`).
pub const CRASH_WORDS: std::ops::RangeInclusive<u32> = 0x6342..=0x6349;
/// How far a shadow run is held equal to the LLE run (the boot).
pub const SAME_TO: u64 = 400_000_000;
/// The points up to [`SAME_TO`] where the two runs are compared.
pub const SAME_POINTS: u64 = 16;
/// The control's leaked byte: v27's crash record's first word (`0x6348`, API RAM byte `0x690`), which no path of these
/// runs writes.
pub const LEAK_OFF: u32 = 0x690;
/// How far the calibration's controls run: past the model's answer (the request at ~8.7–14.3 M steps, answered 2¹⁶
/// sleep clocks, 52 M steps, later).
pub const CALIBRATION_TO: u64 = 70_000_000;

// --- the machine and its runner --------------------------------------------------------------------------------------

pub use crate::fail;

pub use crate::read_image;
/// The soaks' budget: 30 guest minutes, or `NGFXE_SOAK_BUDGET` (steps) for a look by hand.
pub fn soak_budget() -> u64 {
    crate::knob::budget("NGFXE_SOAK_BUDGET", SOAK)
}

/// `ngfxe run --dsp MODE --net off` on the die, `--wdt-permissive` unless `strict`, the MDI transcript recorded.
pub fn machine(image: &[u8], dsp: DspSetup, strict: bool) -> Result<Box<Assembled>, Failed> {
    Ok(Rig {
        strict,
        transcript: true,
        ..Rig::of(dsp)
    }
    .machine(image)?)
}

/// A step as guest seconds.
pub fn secs(step: u64) -> String {
    format!("{:.2} s", step as f64 / SECOND as f64)
}

/// The soaks' runner: `BasicRunner` for the cadences, its lines dropped; power-offs, resets, model stops and
/// `Shadow`'s findings kept.
#[derive(Default)]
pub struct Watch {
    /// The inner runner.
    pub inner: BasicRunner,
    /// The power-offs: step and cause.
    pub offs: Vec<(u64, String)>,
    /// The resets: step and reason.
    pub resets: Vec<(u64, String)>,
    /// The models' stops: step and report.
    pub stops: Vec<(u64, String)>,
    /// `Shadow`'s findings, counted by kind.
    pub findings: BTreeMap<String, u64>,
    /// The first few findings, with their steps.
    pub first_findings: Vec<(u64, String)>,
}

/// How many findings are kept with their text.
const FINDINGS_KEPT: usize = 8;

impl Runner<AnyNode> for Watch {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        let flow = self.inner.fire(nodes, f);
        self.inner.lines.clear();
        flow
    }

    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        let text = format!("{d}");
        if let Some(rest) = text.strip_prefix(ngfxe_node_upp::lle::shadow::LINE_PREFIX) {
            let kind = rest.split_whitespace().next().unwrap_or("").to_owned();
            *self.findings.entry(kind).or_default() += 1;
            if self.first_findings.len() < FINDINGS_KEPT {
                self.first_findings.push((d.step, text));
            }
        }
    }

    fn event(&mut self, e: &MachineEvent<'_>) {
        match e {
            MachineEvent::PowerOff { step, off_cause, .. } => self.offs.push((*step, (*off_cause).to_owned())),
            MachineEvent::Reset { step, note } => self.resets.push((
                *step,
                note.reason
                    .map_or_else(String::new, |(r, nm)| format!("reason 0x{r:02X} {}", nm.unwrap_or(""))),
            )),
            MachineEvent::ModelStop { step, report } => self.stops.push((*step, (*report).to_owned())),
            _ => {}
        }
        self.inner.event(e);
        self.inner.lines.clear();
    }
}

// --- the soak's record -----------------------------------------------------------------------------------------------

/// What a soak kept as it went.
#[derive(Default)]
pub struct Record {
    /// The registered events (`0x407`, the wake-ups) the CTSI counted, per sample.
    pub arrivals: Vec<Arrival>,
    /// The predictor's registered events on its private controller (`Shadow` only): (step, count) where the count
    /// moved.
    pub model_arrivals: Vec<(u64, u64)>,
    /// Samples at which the phone was unpowered.
    pub unpowered: u64,
    /// The DSP-only batch: its steps per sample, as stretches `(from, to, batches, steps)`.
    pub stretches: Vec<(u64, u64, u64, u64)>,
    /// The NOR's program and erase counts at each checkpoint where they moved: (step, programs, erases).
    pub nor: Vec<(u64, u64, u64)>,
    /// The comparator's table at 200 s (`Shadow` only).
    pub table_200s: Option<(Vec<Counted>, Vec<NoClass>)>,
    /// The transcript's bytes.
    pub transcript: Vec<u8>,
    /// Host seconds to reach 200 guest seconds.
    pub wall_200s: f64,
}

/// One sample's arrivals. LLE mode's SCC restarts at each arrival, so it counts the sleep clocks since the last one.
#[derive(Clone, Copy)]
pub struct Arrival {
    /// The step the sample was taken at.
    pub at: u64,
    /// The arrivals the CTSI counted since the last sample.
    pub n: u64,
    /// The last arrival's step, from SCC.
    pub last: f64,
}

/// A class's counts as measured, by its name (a [`Row`]'s owned twin).
pub type Counted = (String, [u64; 9]);

/// The comparator's table as rows (the classes that saw a record) and the records of no class.
pub fn table(c: &Comparator) -> (Vec<Counted>, Vec<NoClass>) {
    let rows = c
        .map()
        .iter()
        .enumerate()
        .filter_map(|(k, cl)| {
            let n = c.counts(k);
            (n.predicted != 0 || n.actual != 0).then(|| {
                (
                    cl.name.to_owned(),
                    [
                        n.predicted,
                        n.actual,
                        n.paired,
                        n.mismatched,
                        n.out_of_window,
                        n.missing,
                        n.extra,
                        n.pending_predicted,
                        n.pending_actual,
                    ],
                )
            })
        })
        .collect();
    let extras = c.unknown().iter().map(|(&(r, m), &n)| (r, m, n)).collect();
    (rows, extras)
}

/// The rows as lines.
pub fn show_table(rows: &[Counted], extras: &[NoClass]) -> String {
    let mut s = String::from(
        "    class: predicted posted paired mismatched out-of-window missing extra pending(predicted/posted)",
    );
    for (name, v) in rows {
        let _ = write!(
            s,
            "\n    {name}: {} {} {} {} {} {} {} {}/{}",
            v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7], v[8]
        );
    }
    let _ = write!(s, "\n    of no class:");
    for (r, m, n) in extras {
        match m {
            Some(m) => {
                let _ = write!(s, " {r:02X}/{m:02X} x{n}");
            }
            None => {
                let _ = write!(s, " {r:02X}/-- x{n}");
            }
        }
    }
    s
}

/// Runs `a` to `until` or its stop, sampling every `sample` steps into `rec`; returns the stop.
pub fn run_sampled(
    a: &mut Assembled,
    r: &mut Watch,
    rec: &mut Record,
    until: u64,
    t0: Instant,
    sample: u64,
) -> RunStop {
    let mut at = upp(a).fab().ctx().steps;
    let (mut regev, mut batch) = (upp(a).fab().devs().ctsi().n_regev, (0u64, 0u64));
    let mut model_arrived = 0u64;
    let mut nor = (u64::MAX, u64::MAX);
    let mut k = 0u64;
    loop {
        let before = at;
        at = (at + sample).min(until);
        let stop = a.machine.run(r, at);
        k += 1;
        let st = a.machine.stats();
        let (nb, ns) = (st.dsp_batches, st.dsp_batch_steps);
        let n = upp(a);
        let f = n.fab();
        let now = f.ctx().now;
        if !f.power().on {
            rec.unpowered += 1;
        }
        // the wake-ups since the last sample
        let c = f.devs().ctsi();
        if c.n_regev != regev {
            let since = f64::from(c.scc_peek(now)) + 1.0;
            rec.arrivals.push(Arrival {
                at: f.ctx().steps,
                n: c.n_regev - regev,
                last: now as f64 - since * SECOND as f64 / SLEEP_HZ,
            });
            regev = c.n_regev;
        }
        if let Some(s) = f.devs().dsp().shadow() {
            let m = s.predictor.hle().n_ev_arrived;
            if m != model_arrived {
                rec.model_arrivals.push((f.ctx().steps, m));
                model_arrived = m;
            }
        }
        // the batch's stretches
        if ns != batch.1 {
            let (db, ds) = (nb - batch.0, ns - batch.1);
            match rec.stretches.last_mut() {
                Some(last) if last.1 == before => {
                    last.1 = at;
                    last.2 += db;
                    last.3 += ds;
                }
                _ => rec.stretches.push((before, at, db, ds)),
            }
            batch = (nb, ns);
        }
        // the checkpoints: the transcript drained, the NOR's counts
        if k.is_multiple_of(CHECKPOINT_SAMPLES) || at >= until || !matches!(stop, RunStop::Reached) {
            let x = (f.devs().nor().nor.n_program, f.devs().nor().nor.n_erase);
            if x != nor {
                rec.nor.push((f.ctx().steps, x.0, x.1));
                nor = x;
            }
            let bytes = &mut rec.transcript;
            let _ = n.drain_mdi_transcript(|b| bytes.extend_from_slice(b));
        }
        // 200 guest seconds: the comparator's table (Shadow), the wall time
        let n = upp(a);
        if before < S200 && at >= S200 {
            rec.wall_200s = t0.elapsed().as_secs_f64();
            let now = n.fab().ctx().now;
            if let Some(s) = n.fab().devs().dsp().shadow() {
                rec.table_200s = Some(table(&s.finished(now)));
            }
        }
        if !matches!(stop, RunStop::Reached) || at >= until {
            return stop;
        }
    }
}

/// The probes and their answers: each m2d `PN_ALIVE` with the first d2m record on `0xDA` after it and before the next
/// probe.
pub fn probes(t: &Transcript) -> Vec<(u64, Option<u64>)> {
    let alive: Vec<(Dir, u64)> = t
        .records()
        .filter(|r| r.as_entry().resource() == res::PN_ALIVE)
        .map(|r| (r.dir, r.at))
        .collect();
    let mut out = Vec::new();
    for (k, &(dir, at)) in alive.iter().enumerate() {
        if dir != Dir::M2d {
            continue;
        }
        let answer = alive[k + 1..]
            .iter()
            .take_while(|(d, _)| *d != Dir::M2d)
            .find(|(d, _)| *d == Dir::D2m)
            .map(|x| x.1);
        out.push((at, answer));
    }
    out
}

/// The DSP's RET writes in the transcript (the register writes at `CTSIRETHR`/`CTSIRETLR`): each write's step and the
/// RET it leaves (20 bits), from the CTSI's reset value.
fn ret_writes(t: &Transcript) -> Vec<(u64, u32)> {
    let (hr, lr) = (ctsi::BASE + ctsi::RETHR, ctsi::BASE + ctsi::RETLR);
    let mut ret = ctsi::RET_RESET;
    let mut out = Vec::new();
    for i in &t.items {
        if let Item::RegWrite { at, addr, value } = *i {
            if addr == hr {
                ret = (u32::from(value) << 4) | (ret & 0xF);
            } else if addr == lr {
                ret = (ret & !0xF) | (u32::from(value) & 0xF);
            } else {
                continue;
            }
            out.push((at, ret));
        }
    }
    out
}

/// The intervals, s, between arrivals whose times are known (a sample that counted one, after one that counted any);
/// how many samples counted more than one; and how many arrivals timed from SCC fall outside their sample (none
/// should).
pub fn intervals(arrivals: &[Arrival]) -> (Vec<f64>, u64, u64) {
    let mut out = Vec::new();
    let (mut several, mut outside) = (0, 0);
    for w in arrivals.windows(2) {
        if w[1].n == 1 && w[0].n >= 1 {
            out.push((w[1].last - w[0].last) / SECOND as f64);
        }
    }
    for x in arrivals {
        if x.n > 1 {
            several += 1;
        }
        let from = x.at.saturating_sub(SAMPLE) as f64;
        if x.last < from - 1.0 || x.last > x.at as f64 + 1.0 {
            outside += 1;
        }
    }
    (out, several, outside)
}

/// A histogram of `v` (seconds) in 10 ms bins, the most frequent first: "value s x count".
pub fn histogram(v: &[f64], shown: usize) -> String {
    let mut h: BTreeMap<i64, u64> = BTreeMap::new();
    for x in v {
        *h.entry((x * 100.0).round() as i64).or_default() += 1;
    }
    let mut bins: Vec<(i64, u64)> = h.into_iter().collect();
    bins.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut s = String::new();
    for (b, n) in bins.iter().take(shown) {
        let _ = write!(s, " {:.2} s x{n};", *b as f64 / 100.0);
    }
    if bins.len() > shown {
        let _ = write!(s, " ... {} more bin(s)", bins.len() - shown);
    }
    s
}

/// Prints the wake-ups' record: the RET writes, the arrivals, their cadence, and in `Shadow` the model's
/// registrations. Returns the arrivals and the DSP's and MCU's RET writes, as the CTSI counted them.
pub fn wakeups(build: &str, a: &mut Assembled, rec: &Record, t: &Transcript, what: &str) -> (u64, u64, u64) {
    let n = upp(a);
    let c = n.fab().devs().ctsi();
    let (arrived, dsp_writes, mcu_writes) = (c.n_regev, c.n_ret_dsp_writes, u64::from(c.n_ret_mcu_writes));
    let rets = ret_writes(t);
    let (iv, several, outside) = intervals(&rec.arrivals);
    let mut rets_by: BTreeMap<u32, u64> = BTreeMap::new();
    for (_, r) in &rets {
        *rets_by.entry(*r).or_default() += 1;
    }
    let mut common: Vec<(u32, u64)> = rets_by.into_iter().collect();
    common.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let shown: String = common.iter().take(6).fold(String::new(), |mut s, (r, k)| {
        let _ = write!(
            s,
            " RET {r} ({:.4} s to the next arrival) x{k};",
            (f64::from(*r) + 1.0) / SLEEP_HZ
        );
        s
    });
    let mut out = format!(
        "{build} {what}, the wake-ups: the DSP wrote RET's halves {} time(s) (the transcript) -- the CTSI counted {dsp_writes} \
         DSP write(s) and {mcu_writes} MCU write(s); {arrived} registered event(s) (0x407) arrived; the RET values the \
         DSP left most often:{shown} the intervals between arrivals timed from SCC ({} of them; {several} sample(s) \
         counted more than one; {outside} arrival(s) timed outside their sample):{}",
        rets.len(),
        iv.len(),
        histogram(&iv, 8)
    );
    if let Some((first, _)) = rets.first() {
        let _ = write!(out, "; the first RET write @{first} ({})", secs(*first));
    }
    if let Some(x) = rec.arrivals.first() {
        let _ = write!(out, "; the first arrival ~@{:.0} ({})", x.last, secs(x.last as u64));
    }
    if let Some(s) = n.fab().devs().dsp().shadow() {
        let h = s.predictor.hle();
        let _ = write!(
            out,
            "; the HLE beside it (Shadow's predictor, its private sleep controller): {} wake-up(s) registered, {} arrived",
            h.n_ev_registered, h.n_ev_arrived
        );
        let model: Vec<f64> = rec
            .model_arrivals
            .windows(2)
            .filter(|w| w[1].1 - w[0].1 == 1)
            .map(|w| (w[1].0 - w[0].0) as f64 / SECOND as f64)
            .collect();
        let _ = write!(
            out,
            "; the model's intervals by sample (1 M steps, +-38 ms):{}",
            histogram(&model, 6)
        );
    }
    // the DSP's CTSIDSPGPTR writes by value (the HLE writes none; the MCU's 0x407 handler reads it)
    let gptr = ctsi::BASE + ctsi::DSPGPTR;
    let mut gp: BTreeMap<u16, u64> = BTreeMap::new();
    for i in &t.items {
        if let Item::RegWrite { addr, value, .. } = *i
            && addr == gptr
        {
            *gp.entry(value).or_default() += 1;
        }
    }
    let _ = write!(out, "; the DSP's CTSIDSPGPTR writes (value x count): {gp:04X?}");
    // the first events in order: the RET the DSP leaves, each arrival's time from SCC
    let mut ev: Vec<(u64, String)> = rets
        .iter()
        .take(EVENTS_SHOWN)
        .map(|(at, r)| (*at, format!("RET {r}")))
        .chain(
            rec.arrivals
                .iter()
                .take(EVENTS_SHOWN)
                .map(|x| (x.last.max(0.0) as u64, format!("arrival x{}", x.n))),
        )
        .collect();
    ev.sort_by_key(|x| x.0);
    let _ = write!(out, "; the first events:");
    for (at, what) in ev.iter().take(EVENTS_SHOWN) {
        let _ = write!(out, " {} {what};", secs(*at));
    }
    say(&out);
    (arrived, dsp_writes, mcu_writes)
}

/// How many of the wake-ups' events are printed in order.
const EVENTS_SHOWN: usize = 48;

// --- shared with Shadow's trial --------------------------------------------------------------------------------------

/// A machine's sections by name, from its registry buffer (`Machine::save`), except `machine`, whose identity list
/// names the `--dsp` mode.
pub fn sections(payload: &[u8]) -> Vec<(String, Vec<u8>)> {
    ngfxe_emu_state::registry::Framing::new(payload)
        .map(|f| {
            let f = f.unwrap();
            (f.name_lossy(), payload[f.range].to_vec())
        })
        .filter(|(name, _)| name != "machine")
        .collect()
}

/// A `WATCH` line's pc, step and `r0` (`WATCH 0x… #n @step r0=…`).
pub fn watch_hit(text: &str) -> Option<(u32, u64, u32)> {
    let mut w = text.split_whitespace();
    if w.next()? != "WATCH" {
        return None;
    }
    let pc = u32::from_str_radix(w.next()?.trim_start_matches("0x"), 16).ok()?;
    let _ = w.next()?;
    let step = w.next()?.strip_prefix('@')?.parse().ok()?;
    let r0 = u32::from_str_radix(w.next()?.strip_prefix("r0=")?, 16).ok()?;
    Some((pc, step, r0))
}
