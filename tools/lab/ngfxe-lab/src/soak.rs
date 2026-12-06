// SPDX-License-Identifier: MPL-2.0

//! **The measurements beside `lle_soak`**: three runs beside its trials on their machine and rig (`ngfxe_tests::soak`,
//! `tests/src/soak.rs`; `lle_soak`'s module docs describe the machine), each printing what it measured. Run as
//! `cargo run --release -p ngfxe-lab -- soak [stretches|dialogue|cadence] [BUILD]` (a filter: a kind, a build):
//!
//! - **Where the DSP-only batch runs** (`soak stretches`; `NGFXE_SOAK_STRETCHES` its budget in steps,
//!   `NGFXE_SOAK_STRETCHES_FROM` and `NGFXE_SOAK_SAMPLE` a finer look at one stretch): the steps the batch takes, per
//!   1 M-step sample, as stretches: where `lle_batch`'s family-A rows fork.
//! - **The `F0/10` dialogue** (`soak dialogue`): the layer-1 dialogue in HLE mode and in LLE mode, both `--net off`;
//!   then LLE runs with the DSP's first `ALL_RSSI_RESULTS` given the model's header, flags, or both — which of the
//!   answer's learned fields turns the MCU from `F0/03` and rescans to `F0/56` and `F0/10`.
//! - **The second cadence** (`soak cadence`; 04.08, whose addresses are known): how often family A's L1 scheduler
//!   reaches its background task — the synthesiser's render — while the start-up tune plays, under LLE mode's timing
//!   (the tune on time with the instruction cache), the uncached timing (the same waits: the tune 1.71× late) and no
//!   wait states (1.83×): the scheduler's entries a frame, the renders a second and their intervals, the DSP's busy
//!   share by its cycles, and the frame counter and its limit as the scheduler reads them — \[D,
//!   cost-model-dependent\].
//!
//! What it prints are counts, steps, times, addresses and message ids; the transcripts (the firmware's data) live in
//! memory only.

use std::fmt::Write as _;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use ngfxe_assembly::Assembled;
use ngfxe_cpu_c55x::Lead3;
use ngfxe_emu_machine::RunStop;
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{l1, midi, res};
use ngfxe_mdi::transcript::{Dir, Transcript};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::fabric::Fab;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::{DspAccess, DspAccessKind, DspTiming};
use ngfxe_node_upp::lle::{DspObserver, DspStep};
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::builds::upp::Background;

use ngfxe_tests::rig::{Rig, runner, upp};
use ngfxe_tests::soak::{Build, Record, SAMPLE, SECOND, Watch, builds, histogram, machine, run_sampled, secs};
use ngfxe_tests::{fail, knob, read_image};

// --- where the DSP-only batch runs ---------------------------------------------------------------------------------------

/// The stretches' measurement: past family B's second band scan (~468.4 M) and family A's first two.
const STRETCHES_TO: u64 = 600_000_000;

/// The measurement: `--dsp lle`, the permissive watchdog (`lle_batch`'s machine), to [`STRETCHES_TO`].
fn stretches(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let mut a = Rig::lle().machine(&image)?;
    let mut r = Watch::default();
    let mut rec = Record::default();
    // `NGFXE_SOAK_STRETCHES_FROM` and `NGFXE_SOAK_SAMPLE`: a finer look at one stretch
    let (until, from, sample) = (
        knob::budget("NGFXE_SOAK_STRETCHES", STRETCHES_TO),
        knob::budget("NGFXE_SOAK_STRETCHES_FROM", 0),
        knob::budget("NGFXE_SOAK_SAMPLE", SAMPLE).max(1),
    );
    if from != 0 {
        let s = a.machine.run(&mut r, from);
        c.eq("the run reaches the stretch", format!("{s:?}"), "Reached".to_owned())?;
    }
    let stop = run_sampled(&mut a, &mut r, &mut rec, until, Instant::now(), sample);
    let mut out = format!(
        "{} soak stretches: to step {until} ({stop:?}): the DSP-only batch's stretches (from, to: batches, steps):",
        b.name
    );
    for (from, to, nb, ns) in &rec.stretches {
        let _ = write!(out, "\n    {from}..{to} ({} .. {}): {nb}, {ns}", secs(*from), secs(*to));
    }
    say(&out);
    c.eq("the run reaches its end", format!("{stop:?}"), "Reached".to_owned())
}

// --- the F0/10 dialogue: the MCU's layer-1 requests, HLE mode against LLE mode ---------------------------------------

/// The dialogue's budget: past both families' first band scan's answer (04.08 115.7 M, family B 100.9 M) and where the
/// HLE's dialogue ends in `F0/10`.
const DIALOGUE_TO: u64 = 400_000_000;
/// `ALL_RSSI_RESULTS`: its header's bytes, its records' flags (the first at byte 14, one every 4 bytes, 40 records;
/// `ngfxe_dsp_hle_mdi::evidence`).
const RSSI_HEADER: usize = 10;
const RSSI_FLAGS: usize = 14;
const RSSI_RECORDS: usize = 40;
/// The d2m ring: its first byte in the API RAM and its length (`mdi::D2M_BASE`, 250 elements of two bytes).
const D2M_RING: usize = 0x1F4;
const RING_BYTES: usize = 500;

/// The layer-1 dialogue of a transcript, in order: the MCU's requests (m2d on `0xF0`) and layer 1's answers (d2m on
/// `0xF0` or `0x3C`), each with its step; an `ALL_RSSI_RESULTS` with its header and its first record's flags (protocol
/// facts).
fn l1_dialogue(t: &Transcript) -> String {
    let mut s = String::new();
    for x in t.records() {
        let e = x.as_entry();
        let (resource, msg) = (e.resource(), e.msg_id());
        let layer1 = match x.dir {
            Dir::M2d => resource == res::GSM_DSP_CS,
            Dir::D2m => resource == res::GSM_DSP_CS || resource == res::L1_DSP,
        };
        if !layer1 {
            continue;
        }
        let _ = write!(s, " {} {resource:02X}/{msg:02X}@{}", x.dir.name(), secs(x.at));
        if x.dir == Dir::D2m && msg == l1::ALL_RSSI_RESULTS && x.bytes.len() > RSSI_FLAGS {
            let _ = write!(
                s,
                "[hdr {:02X}{:02X} flags {:02X}]",
                x.bytes[RSSI_HEADER],
                x.bytes[RSSI_HEADER + 1],
                x.bytes[RSSI_FLAGS]
            );
        }
    }
    s
}

/// What the experiment's patched runs replace in the DSP's first `ALL_RSSI_RESULTS` before the MCU takes it: the
/// model's values (header 0, flags 0); and the method's positive control, the strongest record's level lifted above
/// −104 dBm, which PH takes for a candidate carrier and searches (a carrier reported at −60 dBm is followed by `F0/56`
/// naming it).
#[derive(Clone, Copy, Debug)]
enum Patch {
    Header,
    Flags,
    Both,
    Level,
}

/// The positive control's level: −60 dBm (a carrier above the threshold), and where the first record's level lies.
const LEVEL_CANDIDATE: u8 = 0xC4;
const RSSI_LEVEL0: usize = 15;

/// Runs `a` to `to`, the transcript drained into `bytes`.
fn run_drained(a: &mut Assembled, to: u64, bytes: &mut Vec<u8>) -> RunStop {
    let mut r = runner();
    let mut at = upp(a).fab().ctx().steps;
    loop {
        at = (at + 10_000_000).min(to);
        let s = a.machine.run(&mut r, at);
        r.lines.clear();
        let _ = upp(a).drain_mdi_transcript(|x| bytes.extend_from_slice(x));
        if !matches!(s, RunStop::Reached) || at >= to {
            return s;
        }
    }
}

/// An LLE run to the step after the DSP posted `rec` (its first `ALL_RSSI_RESULTS`, at `post`), the record's fields
/// replaced in the d2m ring before the MCU takes it — the MCU runs in the step before agent 1 (items 6–16, then 16b, of
/// `docs/architecture/machine.md#the-step`), and takes a record only on the `0x405` the DSP's post raised, steps
/// later — then on to [`DIALOGUE_TO`]: the dialogue, and where in the ring the record was found.
fn patched_run(image: &[u8], post: u64, rec: &[u8], patch: Patch) -> Result<(String, String), Failed> {
    let mut a = machine(image, DspSetup::Lle, false)?;
    let mut bytes = Vec::new();
    let s = run_drained(&mut a, post + 1, &mut bytes);
    if !matches!(s, RunStop::Reached) {
        return Err(fail(format!("the run to the post stopped: {s:?}")));
    }
    let where_ = {
        let f = upp(&mut a).fab_mut();
        let id = f.ids().mdi;
        let ram = f.stores_mut().bytes_mut(id);
        let at = |s: usize, k: usize| D2M_RING + (s + k) % RING_BYTES;
        let start = (0..RING_BYTES).find(|&s| rec.iter().enumerate().all(|(k, b)| ram.get(at(s, k)) == Some(b)));
        let Some(s0) = start else {
            return Err(fail("the record is not in the d2m ring as the tap read it"));
        };
        let mut set = |k: usize, v: u8| {
            if let Some(x) = ram.get_mut(at(s0, k)) {
                *x = v;
            }
        };
        if matches!(patch, Patch::Header | Patch::Both) {
            set(RSSI_HEADER, 0);
            set(RSSI_HEADER + 1, 0);
        }
        if matches!(patch, Patch::Flags | Patch::Both) {
            for k in 0..RSSI_RECORDS {
                let off = RSSI_FLAGS + 4 * k;
                if off < rec.len() {
                    set(off, 0);
                }
            }
        }
        if matches!(patch, Patch::Level) {
            set(RSSI_LEVEL0, LEVEL_CANDIDATE);
        }
        format!("the record at ring byte {s0}")
    };
    let _ = run_drained(&mut a, DIALOGUE_TO, &mut bytes);
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    Ok((l1_dialogue(&t), where_))
}

/// The `F0/10` dialogue (a measurement): the layer-1 dialogue in HLE mode and in LLE mode, both `--net off`; then LLE
/// runs with the DSP's first `ALL_RSSI_RESULTS` given the model's header, flags, or both — which of the answer's
/// learned fields turns the MCU from `F0/03` and rescans (LLE mode) to `F0/56` and `F0/10`.
fn dialogue(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    // HLE mode: the HLE's memory map (`MemoryMap::Hle`), the HLE at the DSP's slot
    let mut h = Rig {
        transcript: true,
        ..Rig::of(DspSetup::Hle)
    }
    .machine(&image)?;
    let mut hb = Vec::new();
    let _ = run_drained(&mut h, DIALOGUE_TO, &mut hb);
    let (_, ht) = mdit::decode(&hb).map_err(|e| fail(format!("{e:?}")))?;
    say(&format!("{} soak dialogue: HLE mode:{}", b.name, l1_dialogue(&ht)));
    // LLE mode, as the machine is
    let mut l = machine(&image, DspSetup::Lle, false)?;
    let mut lb = Vec::new();
    let _ = run_drained(&mut l, DIALOGUE_TO, &mut lb);
    let (_, lt) = mdit::decode(&lb).map_err(|e| fail(format!("{e:?}")))?;
    say(&format!("{} soak dialogue: LLE mode:{}", b.name, l1_dialogue(&lt)));
    let first = lt.records().find(|x| {
        let e = x.as_entry();
        x.dir == Dir::D2m && e.resource() == res::L1_DSP && e.msg_id() == l1::ALL_RSSI_RESULTS
    });
    let Some(first) = first else {
        return Err(fail("no ALL_RSSI_RESULTS in the LLE run"));
    };
    for p in [Patch::Level, Patch::Header, Patch::Flags, Patch::Both] {
        let (d, where_) = patched_run(&image, first.at, &first.bytes, p)?;
        say(&format!(
            "{} soak dialogue: LLE mode, the first ALL_RSSI_RESULTS (@{}) given the model's {p:?} ({where_}):{d}",
            b.name,
            secs(first.at)
        ));
    }
    c.ok("the dialogue measured", true)
}

// --- the second cadence: family A's L1 background task ---------------------------------------------------------------

/// The frame timing counter and its limit as the DSP's ports (`CTSIFTC`, `CTSIFTCLR`).
const PORT_FTC: u32 = 0x8072;
const PORT_FTCLR: u32 = 0x8073;
/// The TDMA frame in steps (4.615 ms).
const FRAME: u64 = 120_000;
/// The measurement's end: past family A's start-up tune under each timing (its end ~190 M under LLE mode's, 275.6 M
/// uncached, ~290 M with no wait states).
const CADENCE_TO: u64 = 330_000_000;
/// The scheduler's entries printed.
const VISITS_SHOWN: usize = 12;

/// One entry of the L1's scheduler: its step, the frame counter and its limit as it read them next, and whether the
/// render was called before the next entry.
#[derive(Clone, Copy)]
struct Visit {
    at: u64,
    ftc: Option<u16>,
    ftclr: Option<u16>,
    called: bool,
}

/// What the observer keeps (not state: the measurement's).
#[derive(Default)]
struct CadenceLog {
    /// The scheduler's entries.
    visits: Vec<Visit>,
    /// The render's entries (steps).
    renders: Vec<u64>,
    /// The core's cycles by the cost model (its bundles, its interrupts' entries, its stalls: not its `IDLE`) and its
    /// local time in master ticks, at the first step of each 1 M steps; the master ticks of a cycle (`num / den`).
    samples: Vec<(u64, u64, u64)>,
    ratio: (u64, u64),
}

/// The observer (`UppNode::observe_dsp`): the scheduler's and the render's entries, the counter's reads after each
/// scheduler entry, the core's cycles against its local time.
struct Cadence {
    at: Background,
    log: Arc<Mutex<CadenceLog>>,
}

impl DspObserver<Fab> for Cadence {
    fn step(&mut self, core: &Lead3<Fab>, fab: &Fab, accesses: &[DspAccess], _how: DspStep) {
        let mut l = self.log.lock().unwrap_or_else(PoisonError::into_inner);
        let at = fab.ctx().steps;
        if l.samples.last().is_none_or(|s| s.0 / SAMPLE != at / SAMPLE) {
            l.samples.push((at, core.cycles(), core.local().0));
            let c = core.clock();
            l.ratio = (c.num, c.den);
        }
        if let Some(pc) = core.last().bundle {
            if pc == self.at.scheduler {
                l.visits.push(Visit {
                    at,
                    ftc: None,
                    ftclr: None,
                    called: false,
                });
            } else if pc == self.at.render_call {
                if let Some(v) = l.visits.last_mut() {
                    v.called = true;
                }
            } else if pc == self.at.render {
                l.renders.push(at);
            }
        }
        if let Some(v) = l.visits.last_mut() {
            for a in accesses.iter().filter(|a| a.kind == DspAccessKind::IoRead) {
                if a.addr == PORT_FTC && v.ftc.is_none() {
                    v.ftc = Some(a.value);
                } else if a.addr == PORT_FTCLR && v.ftclr.is_none() {
                    v.ftclr = Some(a.value);
                }
            }
        }
    }
}

/// `v`'s count, least and greatest, as text.
fn spread(v: &[u16]) -> String {
    match (v.iter().min(), v.iter().max()) {
        (Some(lo), Some(hi)) => format!("{} from {lo:04X} to {hi:04X}", v.len()),
        _ => "none".to_owned(),
    }
}

/// One cadence run: LLE mode with the DSP's timing `timing`, observed to [`CADENCE_TO`]; what it says.
fn cadence_run(image: &[u8], at: Background, timing: DspTiming) -> Result<String, Failed> {
    let mut a = machine(image, DspSetup::Lle, false)?;
    upp(&mut a).set_dsp_timing(timing);
    let log = Arc::new(Mutex::new(CadenceLog::default()));
    let _ = upp(&mut a).observe_dsp(Some(Box::new(Cadence {
        at,
        log: Arc::clone(&log),
    })));
    let mut bytes = Vec::new();
    let stop = run_drained(&mut a, CADENCE_TO, &mut bytes);
    let _ = upp(&mut a).observe_dsp(None);
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let l = log.lock().unwrap_or_else(PoisonError::into_inner);
    // the tune: the play's answer to the song's end, as the DSP posted them
    let posted = |msg: u8| {
        t.records()
            .find(|x| x.dir == Dir::D2m && x.as_entry().resource() == res::DSP_MIDI && x.as_entry().msg_id() == msg)
            .map(|x| x.at)
    };
    let (Some(play), Some(end)) = (posted(midi::answer(midi::PLAY)), posted(midi::ENDED)) else {
        return Ok(format!("{stop:?}: no whole tune by step {CADENCE_TO}"));
    };
    let span = end - play;
    let frames = span as f64 / FRAME as f64;
    let inside = |s: u64| (play..end).contains(&s);
    let visits: Vec<Visit> = l.visits.iter().copied().filter(|v| inside(v.at)).collect();
    let calls = visits.iter().filter(|v| v.called).count();
    let renders: Vec<u64> = l.renders.iter().copied().filter(|s| inside(*s)).collect();
    let gaps: Vec<f64> = renders
        .windows(2)
        .map(|w| (w[1] - w[0]) as f64 / SECOND as f64)
        .collect();
    // the DSP's busy share over the tune: its cycles (not its IDLE) against its local time, at the samples nearest the
    // play and the end
    let at_or_after = |s: u64| l.samples.iter().find(|x| x.0 >= s).copied();
    let busy = match (at_or_after(play), at_or_after(end)) {
        (Some(a), Some(b)) if b.2 > a.2 => {
            100.0 * (b.1 - a.1) as f64 * l.ratio.0 as f64 / l.ratio.1.max(1) as f64 / (b.2 - a.2) as f64
        }
        _ => f64::NAN,
    };
    // the scheduler's entries that did not call the render though the frame had the render's 3E8h left
    let roomy = visits
        .iter()
        .filter(|v| !v.called)
        .filter(|v| matches!((v.ftc, v.ftclr), (Some(c), Some(lr)) if lr.wrapping_sub(c) >= 0x3E8))
        .count();
    // what the scheduler read at the entries it called the render from, and at the others: the counter, and the limit
    // less the counter
    let read = |called: bool| {
        let (mut ftc, mut left) = (Vec::new(), Vec::new());
        for v in visits.iter().filter(|v| v.called == called) {
            if let Some(c) = v.ftc {
                ftc.push(c);
                if let Some(lr) = v.ftclr {
                    left.push(lr.wrapping_sub(c));
                }
            }
        }
        format!(
            "the counter {}; the limit less the counter {}",
            spread(&ftc),
            spread(&left)
        )
    };
    let mut shown = String::new();
    for v in visits.iter().take(VISITS_SHOWN) {
        let _ = write!(
            shown,
            " @{} FTC={} FTCLR={}{};",
            v.at,
            v.ftc.map_or_else(|| "-".to_owned(), |x| format!("{x:04X}")),
            v.ftclr.map_or_else(|| "-".to_owned(), |x| format!("{x:04X}")),
            if v.called { " -> render" } else { "" }
        );
    }
    Ok(format!(
        "{stop:?}; the tune from the play's answer @{play} to the song's end @{end}: {} ({frames:.0} frames); the \
         scheduler entered {} time(s) ({:.2} a frame), the render called from {calls} of them and entered {} time(s) \
         ({:.1} a second, one every {:.1} frames); the intervals between renders:{}; the DSP busy {busy:.1} % of the \
         tune's time by its cycles (its IDLE not counted); at the entries that called the render: {}; at the others: \
         {} -- {roomy} of them with 3E8h or more of the frame left; the first entries:{shown}",
        secs(span),
        visits.len(),
        visits.len() as f64 / frames,
        renders.len(),
        renders.len() as f64 / (span as f64 / SECOND as f64),
        frames / (renders.len().max(1) as f64),
        histogram(&gaps, 8),
        read(true),
        read(false),
    ))
}

/// The second cadence (a measurement): how often family A's L1 reaches its background task — the synthesiser's render —
/// while its start-up tune plays, under LLE mode's timing, uncached, and with no wait states.
fn cadence(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let Some(at) = b.background else {
        say(&format!(
            "{} soak cadence: no background-task addresses for this build (04.08's only)",
            b.name
        ));
        return c.ok("nothing to measure", true);
    };
    let image = read_image(b.name)?;
    for (what, timing) in [
        ("LLE mode's timing", DspTiming::UPP8M),
        (
            "the uncached timing (the same waits, nothing cached)",
            DspTiming::UPP8M_UNCACHED,
        ),
        ("no wait states", DspTiming::NONE),
    ] {
        let said = cadence_run(&image, at, timing)?;
        say(&format!("{} soak cadence: {what}: {said}", b.name));
    }
    c.ok("the cadence measured", true)
}

// --- the runs ---------------------------------------------------------------------------------------------------------

/// A run's body.
type Body = fn(Build, &mut Checks) -> Result<(), Failed>;

/// The instrument's runs: each measurement on each of the soaks' builds.
pub(crate) fn trials() -> Vec<Trial> {
    let kinds: [(&str, Body); 3] = [
        (
            "soak stretches: where the DSP-only batch runs (a measurement)",
            stretches,
        ),
        (
            "soak dialogue: the F0/10 dialogue -- the MCU's layer-1 requests in HLE and LLE mode, and which learned \
             field moves them (a measurement)",
            dialogue,
        ),
        (
            "soak cadence: the second cadence -- how often family A's L1 reaches the synthesiser's render while its \
             start-up tune plays, under LLE mode's timing, uncached and with no wait states (a measurement)",
            cadence,
        ),
    ];
    let mut trials = Vec::new();
    for b in builds() {
        for (what, f) in kinds {
            let name = format!("{what} {}", b.name);
            trials.push(trial::on_die(&name, b.name, false, move |c| f(b, c)));
        }
    }
    trials
}
