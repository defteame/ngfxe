// SPDX-License-Identifier: MPL-2.0

//! Liveness under the permissive watchdog on the tested builds' dies (default tier; a loud skip without the dies).
//!
//! The machine is `lle_machine`'s with the MDI transcript recorded (`ngfxe_tests::soak::machine`; a reset's reason
//! intercepted and printed, the run halted there). Each run goes to 200 guest seconds (5.2 G steps: the 28.2 s silent
//! window before the first `PN_ALIVE` probe and three of its 56.4 s periods \[S\]) or the machine's stop, and must
//! reach the budget with:
//!
//! - no reset (`reset(0x09)`, `DSP_NO_RESPONSE`, `mdi_dsp_wd`, above all, and none other) and no DSP stop;
//! - the phone powered throughout (sampled at every checkpoint, and no power-off event);
//! - at least one `PN_ALIVE` probe answered by the DSP's code: an m2d record on resource `0xDA` followed, before the
//!   next probe, by a d2m record on `0xDA` (LLE mode has no HLE, so every d2m record is the DSP's code's);
//! - every m2d record taken: the m2d ring empty at the end (the MCU's send task stalls behind untaken records);
//! - no MIDI-player loop: the MCU opens the MIDI player at most [`MIDI_OPENS_MAX`] times.
//!
//! Watchdog starvations are printed, not checked (`lle_soak` checks them under the strict watchdog).
//!
//! The trial prints counts, steps and records' headers, never a payload. `NGFXE_LIVENESS_BUDGET` (steps; default 200
//! guest seconds) replaces the budget for a look by hand; `NGFXE_BUILDS` and `NGFXE_LIVENESS_BUILDS` (comma lists;
//! default every build) narrow the builds.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::RunStop;
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{midi, res};
use ngfxe_mdi::transcript::Dir;
use ngfxe_mdi::{self as mdi, MACHINE_MASK};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::fail;
use ngfxe_tests::knob;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::upp;
use ngfxe_tests::soak::{S200, Watch, machine, probes, secs};

/// The tested LLE builds, narrowed by `NGFXE_BUILDS` and `NGFXE_LIVENESS_BUILDS`.
fn builds() -> Vec<&'static str> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .selected()
        .named_by("NGFXE_LIVENESS_BUILDS")
        .ids()
}

/// The MIDI player's opens a run may make: the start-up tune's and a few more. When the DSP's synthesiser refuses the
/// song, 06.34's MCU re-opens and reloads the player every 0.32 s (623 times in 200 s) and the DSP is never silent for
/// the probe's window. The song check needs two readings of the core (the delta register's `L3-MOV-HI-TA`: `MOV TAx,
/// HI(ACx)` clears the accumulator's low word, which the check's address arithmetic needs; `L3-MPYMU`); with them the
/// player opens once and the MCU probes 06.34 at 160.00 s.
const MIDI_OPENS_MAX: u64 = 4;

/// Steps between the checkpoints (the power sampled, the transcript drained).
const CHUNK: u64 = 100_000_000;

/// The m2d ring's head and tail cursors, where the die's DSP program lays them (`rig::asks`; else the first layout's).
fn m2d_left(a: &mut Assembled, image: &[u8]) -> (u16, u16) {
    let cursors = ngfxe_tests::rig::asks(image, true)
        .map_or(mdi::Layout::RINGS_250_250, |asks| ngfxe_tests::rig::layout_of(&asks))
        .cursors;
    let f = upp(a).fab();
    let ram = f.stores().bytes(f.ids().mdi);
    (
        mdi::rd16(ram, MACHINE_MASK, cursors),
        mdi::rd16(ram, MACHINE_MASK, cursors + 2),
    )
}

fn one_build(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    // the soaks' machine and runner, under the permissive watchdog (LLE mode writes no Shadow findings)
    let mut a = machine(&image, DspSetup::Lle, false)?;
    let mut r = Watch::default();
    let until = knob::budget("NGFXE_LIVENESS_BUDGET", S200);
    let mut bytes = Vec::new();
    let mut unpowered = Vec::new();
    let mut at = 0;
    let t0 = std::time::Instant::now();
    let stop = loop {
        at = (at + CHUNK).min(until);
        let s = a.machine.run(&mut r, at);
        let n = upp(&mut a);
        let _ = n.drain_mdi_transcript(|b| bytes.extend_from_slice(b));
        if !n.fab().power().on {
            unpowered.push(n.fab().ctx().steps);
        }
        if !matches!(s, RunStop::Reached) || at >= until {
            break s;
        }
    };
    let wall = t0.elapsed().as_secs_f64();
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let n = upp(&mut a);
    let steps = n.fab().ctx().steps;
    let starved = n.fab().devs().uem().n_wd_starvations;
    let l = n.lle().unwrap();
    let (instret, idles, dsp_stop) = (l.agent.core().instret(), l.agent.stats().idles, l.last_stop.clone());
    // the codec interface: how often the MCU ran the audio path, and the frames the DSP served
    let (starts, frames) = upp(&mut a)
        .fab()
        .devs()
        .lle()
        .map_or((0, 0), |d| (d.codec.n_starts, d.codec.n_frames));
    let (head, tail) = m2d_left(&mut a, &image);
    let p = probes(&t);
    // the records, by direction and resource/message: how many and the first
    let mut by: BTreeMap<(&str, u8, u8), (u64, u64)> = BTreeMap::new();
    for rec in t.records() {
        let e = rec.as_entry();
        let x = by
            .entry((rec.dir.name(), e.resource(), e.msg_id()))
            .or_insert((0, rec.at));
        x.0 += 1;
    }
    let mut out = format!(
        "{build}: the run ended at step {steps} ({}; {stop:?}) after {wall:.0} s of host time; the DSP ran {instret} \
         instruction(s), {idles} IDLE(s), stop: {}; the watchdog's starvations {starved}; the m2d ring at the end \
         head {head} / tail {tail}; the codec interface started {starts} time(s), {frames} frame(s)",
        secs(steps),
        dsp_stop.as_deref().unwrap_or("none"),
    );
    for (step, why) in &r.resets {
        let _ = write!(out, "\n  reset at step {step} ({}): {why}", secs(*step));
    }
    for (step, why) in &r.offs {
        let _ = write!(out, "\n  powered off at step {step} ({}): {why}", secs(*step));
    }
    for (step, why) in &r.stops {
        let _ = write!(out, "\n  the machine stopped at step {step}: {why}");
    }
    let _ = write!(out, "\n  PN_ALIVE (0xDA) probes, m2d, and the DSP's answers, d2m:");
    if p.is_empty() {
        let _ = write!(out, " none");
    }
    for (probe, answer) in &p {
        // the DSP's last record before the probe: the silent window the MCU's probe follows
        let last = t
            .records()
            .filter(|r| r.dir == Dir::D2m && r.at < *probe)
            .map(|r| r.at)
            .max();
        let _ = write!(
            out,
            "\n    probe @{probe} ({}) -> {}; the DSP's last record before it @{}",
            secs(*probe),
            answer.map_or_else(
                || "no answer".to_owned(),
                |x| format!("answered @{x} ({}, {} steps later)", secs(x), x - probe)
            ),
            last.map_or_else(
                || "-".to_owned(),
                |l| format!("{l} ({}, {} before the probe)", secs(l), secs(probe - l))
            )
        );
    }
    let _ = write!(
        out,
        "\n  the records by direction and resource/message (count, the first):"
    );
    for ((d, res, msg), (count, first)) in &by {
        let _ = write!(out, " {d} {res:02X}/{msg:02X} x{count} @{first};");
    }
    say(&out);
    let opens = by.get(&("m2d", res::DSP_MIDI, midi::OPEN)).map_or(0, |x| x.0);
    c.eq(
        "the run reaches 200 guest seconds",
        format!("{stop:?}"),
        "Reached".to_owned(),
    )?;
    c.eq("no reset", r.resets.clone(), Vec::new())?;
    c.eq("no DSP stop", dsp_stop, None)?;
    c.ok(
        "the phone powered throughout",
        unpowered.is_empty() && r.offs.is_empty(),
    )?;
    // the first DSP generation's MCU probes its DSP with PN_ALIVE; the later generation's sends none in 200 s (06.22
    // [C:run])
    if ngfxe_tests::builds()
        .get(build)
        .is_some_and(|b| b.first_dsp_generation())
    {
        c.ok("at least one PN_ALIVE probe", !p.is_empty())?;
    }
    c.ok(
        "every PN_ALIVE probe answered by the DSP's code",
        p.iter().all(|(_, a)| a.is_some()),
    )?;
    c.ok(
        &format!("the MIDI player opened at most {MIDI_OPENS_MAX} times ({opens}): no re-open loop"),
        opens <= MIDI_OPENS_MAX,
    )?;
    c.eq("every m2d record taken", head, tail)
}

fn main() {
    let mut trials = Vec::new();
    for build in builds() {
        let name = format!(
            "lle_liveness {build}: liveness, 200 guest seconds under the permissive watchdog (no reset, PN_ALIVE \
             answered by the DSP's code)"
        );
        trials.push(trial::on_die(&name, build, false, move |c| one_build(build, c)));
    }
    trial::run_within_jobs(trials);
}
