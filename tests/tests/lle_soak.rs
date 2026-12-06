// SPDX-License-Identifier: MPL-2.0

//! The soaks on the tested builds' dies: no-network parity (`--ignored`, run by the long tier's step `lle-soaks` or by
//! hand; loud skips without the dies). The machine is `ngfxe_tests::soak::machine` (`--net off`, reading (a)) with the
//! strict watchdog (a starvation powers the phone off); the landmarks halt the run at a reset's reason.
//!
//! - `lle_soak lle BUILD`: 30 guest minutes in LLE mode. By 200 guest seconds every `PN_ALIVE` probe (an m2d record on
//!   `0xDA`) is answered by a d2m record on `0xDA` before the next (in LLE mode every d2m record is the DSP's code's).
//!   At the end: no reset of any reason (`0x09`, `0x0A`, `0x0B`, `0x18`), 0 watchdog starvations, the phone powered at
//!   every sample, no DSP stop, every probe answered, every m2d record taken, and the DSP's crash records in the API
//!   RAM zero (v24's bus-error record, data words `0x6342`–`0x6347`, and v27's, `0x6348`–`0x6349`). The NOR's program
//!   and erase counts are recorded (the MCU's permanent memory; the DSP's reset counters are FTD 62.04/82.04). The
//!   DSP's FTD fatal and warning FIFOs (FTD 82.03, 82.07–82.10) are at DSP addresses not located, so not read.
//! - `lle_soak shadow BUILD`: the same in `Shadow`: the comparator's table at 200 s as `lle_shadow six` pins it, and at
//!   30 minutes every predicted class paired with 0 missing, 0 outside a window, 0 extra and 0 field mismatches. The
//!   song's end the DSP posts (`E9/14`) stays pending: on the one fabric the HLE cannot read the song.
//! - The wake-ups, in both soaks: the registered wake-ups (`0x407`, the CTSI's arrivals at RET) against the DSP's RET
//!   writes (the MDI transcript's writes at `CTSIRETHR`/`CTSIRETLR`, none by the MCU) and their cadence (each
//!   arrival's time from SCC at the next sample; LLE mode's SCC restarts at every arrival), recorded beside the HLE's
//!   own registrations in `Shadow` and the \[S\] cadence rows \[D, cost-model-dependent\].
//! - `lle_soak same BUILD`: a `shadow` run's sections (all but `machine`, whose identity list names the mode) are the
//!   `lle` run's at 16 points of a 400 M-step boot. The negative control: the `shadow` machine's slot writes one API
//!   RAM byte (`ShadowSlot::control_leak_api_ram`, the predictor's only path to the machine), and the next comparison
//!   names the section it moved.
//! - `lle_soak calibration BUILD`: under reading (a) with LLE mode's timing the MCU's time server sends its one
//!   `F2/03` before the DSP registers; the send is refused and never retried, so on 04.08 and family B the Shadow soak
//!   has no `F2/03 → F2/04` pair to compare. Two controls in `Shadow` where the DSP registers first (the timing without
//!   wait states, `DspTiming::NONE`, and reading (b), `RingsGate::Access`) show whether the DSP's code then answers and
//!   the comparator pairs the answer.
//!
//! `ngfxe-lab soak` makes the related measurements on the same rig. The trials print counts, steps, times, addresses,
//! message ids and hashes; the transcript stays in memory. `NGFXE_SOAK_BUDGET` (steps; default 30 minutes) shortens the
//! soaks; `NGFXE_BUILDS` and `NGFXE_SOAK_BUILDS` (comma lists; default every build) narrow the builds.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::soak;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::time::Instant;

use ngfxe_assembly::Assembled;
use ngfxe_emu_machine::RunStop;
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{ctrl, res};
use ngfxe_mdi::transcript::{Dir, Transcript};
use ngfxe_mdi::{self as mdi, MACHINE_MASK};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::lle::one_fabric::{DspTiming, RingsGate};
use ngfxe_testkit::trial::{self, Checks, Failed, say};

use ngfxe_tests::fail;
use ngfxe_tests::knob;
use ngfxe_tests::lead3::API_RAM;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, runner, upp};
use ngfxe_tests::sha16;
use ngfxe_tests::soak::sections;
use ngfxe_tests::soak::watch_hit;
use soak::*;

// --- the soak, --dsp lle ---------------------------------------------------------------------------------------------

/// The m2d cursors and the crash records' words at the end.
fn api_ram(a: &mut Assembled) -> ((u16, u16), Vec<u16>) {
    let f = upp(a).fab();
    let ram = f.stores().bytes(f.ids().mdi);
    let cursors = (
        mdi::rd16(ram, MACHINE_MASK, mdi::M2D_HEAD),
        mdi::rd16(ram, MACHINE_MASK, mdi::M2D_TAIL),
    );
    let crash = CRASH_WORDS
        .map(|w| mdi::rd16(ram, MACHINE_MASK, mdi::M2D_BASE + 2 * (w - API_RAM.start())))
        .collect();
    (cursors, crash)
}

/// The clauses both soaks check at the end.
fn common_clauses(
    a: &mut Assembled,
    r: &Watch,
    rec: &Record,
    stop: &RunStop,
    until: u64,
    c: &mut Checks,
) -> Result<(), Failed> {
    let n = upp(a);
    let steps = n.fab().ctx().steps;
    let starved = n.fab().devs().uem().n_wd_starvations;
    let dsp_stop = n.lle().and_then(|l| l.last_stop.clone());
    c.eq(
        "the run reaches its budget",
        (format!("{stop:?}"), steps),
        ("Reached".to_owned(), until),
    )?;
    c.eq(
        "no reset of any reason (0x09, 0x0A, 0x0B, 0x18 among them)",
        r.resets.clone(),
        Vec::new(),
    )?;
    c.eq("no power-off", r.offs.clone(), Vec::new())?;
    c.eq("powered at every sample", rec.unpowered, 0)?;
    c.eq("no model stop", r.stops.clone(), Vec::new())?;
    c.eq("no DSP stop", dsp_stop, None)?;
    c.eq("0 watchdog starvations", starved, 0)
}

/// `lle_soak lle`.
fn soak_lle(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let until = soak_budget();
    let mut a = machine(&image, DspSetup::Lle, true)?;
    let mut r = Watch::default();
    let mut rec = Record::default();
    let t0 = Instant::now();
    let stop = run_sampled(&mut a, &mut r, &mut rec, until, t0, SAMPLE);
    let wall = t0.elapsed().as_secs_f64();
    let (_, t) = mdit::decode(&rec.transcript).map_err(|e| fail(format!("{e:?}")))?;
    report_soak(b, "lle_soak lle", &mut a, &r, &rec, &t, &stop, wall)?;
    let (arrived, dsp_writes, mcu_writes) = wakeups(b.name, &mut a, &rec, &t, "lle_soak lle");
    // the first clause at 200 s, then the soak's
    let p = probes(&t);
    if until >= S200 {
        let by_200s: Vec<&(u64, Option<u64>)> = p.iter().filter(|(at, _)| *at < S200).collect();
        c.ok(
            "200 s: at least one PN_ALIVE probe, every one answered by the DSP's code",
            !by_200s.is_empty() && by_200s.iter().all(|(_, x)| x.is_some()),
        )?;
    }
    common_clauses(&mut a, &r, &rec, &stop, until, c)?;
    c.ok(
        "every PN_ALIVE probe answered by the DSP's code",
        p.iter().all(|(_, x)| x.is_some()),
    )?;
    let ((head, tail), crash) = api_ram(&mut a);
    c.eq("every m2d record taken (the ring empty)", head, tail)?;
    c.ok(
        "the DSP's crash records (v24's, v27's) zero in the API RAM",
        crash.iter().all(|w| *w == 0),
    )?;
    // the wake-ups: every registered event comes from a RET the DSP wrote
    c.eq("the wake-ups: the MCU writes no RET", mcu_writes, 0)?;
    c.ok("the wake-ups: the DSP writes RET", dsp_writes > 0)?;
    c.ok("the wake-ups: registered events arrive", arrived > 0)?;
    // the soak's pins (pinned as measured), over the whole 30 minutes only
    if until == SOAK {
        c.eq("the PN_ALIVE probes in 30 minutes, as pinned", p.len(), b.probes_soak)?;
        c.eq(
            "the wake-ups: the registered events in 30 minutes, as pinned",
            arrived,
            ARRIVALS_SOAK,
        )?;
    }
    Ok(())
}

/// The soak's report.
#[allow(clippy::too_many_arguments)]
fn report_soak(
    b: Build,
    what: &str,
    a: &mut Assembled,
    r: &Watch,
    rec: &Record,
    t: &Transcript,
    stop: &RunStop,
    wall: f64,
) -> Result<(), Failed> {
    let st = *a.machine.stats();
    let n = upp(a);
    let f = n.fab();
    let steps = f.ctx().steps;
    let (starved, reloads) = (f.devs().uem().n_wd_starvations, f.devs().uem().n_wd_reloads);
    let l = n.lle().ok_or_else(|| fail("no LLE agent"))?;
    let (instret, idles, dsp_stop) = (l.agent.core().instret(), l.agent.stats().idles, l.last_stop.clone());
    let (starts, frames) = upp(a)
        .fab()
        .devs()
        .lle()
        .map_or((0, 0), |d| (d.codec.n_starts, d.codec.n_frames));
    let ((head, tail), crash) = api_ram(a);
    // the end's sections but `machine` as one digest, for comparing a `shadow` and an `lle` soak by hand
    let end = sections(&a.machine.save().map_err(fail)?);
    let mut all = Vec::new();
    for (name, bytes) in &end {
        all.extend_from_slice(name.as_bytes());
        all.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        all.extend_from_slice(bytes);
    }
    let mut out = format!(
        "{} {what}: to step {steps} ({}; {stop:?}) in {wall:.0} s of host time ({:.0} s to 200 guest s); the watchdog: \
         {reloads} reload(s), {starved} starvation(s); unpowered at {} sample(s); the DSP ran {instret} instruction(s), \
         {idles} IDLE(s), stop: {}; the m2d ring head {head} / tail {tail}; the crash records (words 0x6342..0x6349) \
         {crash:04X?}; the codec interface started {starts} time(s), {frames} frame(s); the DSP-only batch {} batch(es) \
         of {} step(s); the end's {} sections (but machine) sha256 {}",
        b.name,
        secs(steps),
        rec.wall_200s,
        rec.unpowered,
        dsp_stop.as_deref().unwrap_or("none"),
        st.dsp_batches,
        st.dsp_batch_steps,
        end.len(),
        sha16(&all),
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
    let p = probes(t);
    if p.is_empty() {
        let _ = write!(out, " none");
    }
    for (probe, answer) in &p {
        let last = t
            .records()
            .filter(|x| x.dir == Dir::D2m && x.at < *probe)
            .map(|x| x.at)
            .max();
        let _ = write!(
            out,
            "\n    probe @{probe} ({}) -> {}; the DSP's last record before it {}",
            secs(*probe),
            answer.map_or_else(
                || "no answer".to_owned(),
                |x| format!("answered @{x} ({} steps later)", x - probe)
            ),
            last.map_or_else(
                || "-".to_owned(),
                |l| format!("@{l} ({} before the probe)", secs(probe - l))
            )
        );
    }
    let mut by: BTreeMap<(&str, u8, u8), (u64, u64, u64)> = BTreeMap::new();
    for x in t.records() {
        let e = x.as_entry();
        let v = by
            .entry((x.dir.name(), e.resource(), e.msg_id()))
            .or_insert((0, x.at, x.at));
        v.0 += 1;
        v.2 = x.at;
    }
    let _ = write!(
        out,
        "\n  the records by direction and resource/message (count, the first, the last):"
    );
    for ((d, res, msg), (count, first, last)) in &by {
        let _ = write!(out, "\n    {d} {res:02X}/{msg:02X} x{count} @{first} .. @{last}");
    }
    let _ = write!(
        out,
        "\n  the NOR's program/erase counts where they moved (step: programs, erases):"
    );
    for (s, p, e) in &rec.nor {
        let _ = write!(out, " @{s} ({}): {p}, {e};", secs(*s));
    }
    let _ = write!(
        out,
        "\n  the DSP-only batch's stretches (from, to: batches, steps), the first 12:"
    );
    for (from, to, nb, ns) in rec.stretches.iter().take(12) {
        let _ = write!(out, " {from}..{to}: {nb}, {ns};");
    }
    if rec.stretches.len() > 12 {
        let _ = write!(out, " ... {} stretch(es) in all", rec.stretches.len());
    }
    say(&out);
    Ok(())
}

// --- the soak, --dsp shadow ------------------------------------------------------------------------------------------

/// `lle_soak shadow`.
fn soak_shadow(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let until = soak_budget();
    let mut a = machine(&image, DspSetup::Shadow, true)?;
    let mut r = Watch::default();
    let mut rec = Record::default();
    let t0 = Instant::now();
    let stop = run_sampled(&mut a, &mut r, &mut rec, until, t0, SAMPLE);
    let wall = t0.elapsed().as_secs_f64();
    let (_, t) = mdit::decode(&rec.transcript).map_err(|e| fail(format!("{e:?}")))?;
    report_soak(b, "lle_soak shadow", &mut a, &r, &rec, &t, &stop, wall)?;
    let _ = wakeups(b.name, &mut a, &rec, &t, "lle_soak shadow");
    let n = upp(&mut a);
    let now = n.fab().ctx().now;
    let mut report = String::new();
    n.write_dsp_report(&mut report).map_err(fail)?;
    let slot = n.fab().devs().dsp().shadow().ok_or_else(|| fail("no Shadow slot"))?;
    let cmp = slot.finished(now);
    let (rows, extras) = table(&cmp);
    say(&format!(
        "{} lle_soak shadow: the comparator at step {} ({}):\n{}\n  the findings by kind {:?}; the first {:?}\n{}",
        b.name,
        n.fab().ctx().steps,
        secs(n.fab().ctx().steps),
        show_table(&rows, &extras),
        r.findings,
        r.first_findings,
        report
            .lines()
            .filter(|l| l.starts_with("dsp-shadow"))
            .collect::<Vec<_>>()
            .join("\n")
    ));
    common_clauses(&mut a, &r, &rec, &stop, until, c)?;
    c.ok("no class missing from the evidence map", cmp.unmapped().is_empty())?;
    // at 200 s: lle_shadow six's pins (the first 200 s of the soak are its run)
    if until >= S200 {
        let (r200, x200) = rec.table_200s.clone().ok_or_else(|| fail("no table at 200 s"))?;
        say(&format!(
            "{} lle_soak shadow: the comparator at 200 s:\n{}",
            b.name,
            show_table(&r200, &x200)
        ));
        let want: Vec<Counted> = b.rows_200s.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect();
        c.eq(
            "200 s: the comparator's classes as lle_shadow six pins them",
            r200,
            want,
        )?;
        c.eq(
            "200 s: the records of no class as lle_shadow six pins them",
            x200,
            b.extras_200s.to_vec(),
        )?;
    }
    // at the end: no record missing, outside its window or extra, no field mismatched
    for (name, v) in &rows {
        c.eq(&format!("{name}: 0 missing"), v[5], 0)?;
        c.eq(&format!("{name}: 0 outside the window"), v[4], 0)?;
        c.eq(&format!("{name}: 0 extra"), v[6], 0)?;
        c.eq(&format!("{name}: 0 field mismatches"), v[3], 0)?;
    }
    // the soak's pins (pinned as measured), over the whole 30 minutes only
    if until == SOAK {
        let want: Vec<Counted> = b.rows_soak.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect();
        c.eq("30 minutes: the comparator's classes, as pinned", rows, want)?;
        c.eq(
            "30 minutes: the records of no class, as pinned",
            extras,
            b.extras_soak.to_vec(),
        )?;
    }
    Ok(())
}

// --- a shadow run is the lle run -------------------------------------------------------------------------------------

/// The sections of `x` and `y` that differ (by name); the registries must be the same.
fn differing(x: &[(String, Vec<u8>)], y: &[(String, Vec<u8>)]) -> Result<Vec<String>, Failed> {
    if x.iter().map(|s| &s.0).ne(y.iter().map(|s| &s.0)) {
        return Err(fail("the registries differ"));
    }
    Ok(x.iter()
        .zip(y)
        .filter(|(a, b)| a.1 != b.1)
        .map(|(a, _)| a.0.clone())
        .collect())
}

/// `lle_soak same`.
fn same(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let (mut l, mut s) = (
        machine(&image, DspSetup::Lle, true)?,
        machine(&image, DspSetup::Shadow, true)?,
    );
    let (mut rl, mut rs) = (Watch::default(), Watch::default());
    for k in 1..=SAME_POINTS {
        let p = SAME_TO * k / SAME_POINTS;
        let (el, es) = (l.machine.run(&mut rl, p), s.machine.run(&mut rs, p));
        c.eq(
            &format!("both runs reach step {p}"),
            format!("{es:?}"),
            format!("{el:?}"),
        )?;
        let (bl, bs) = (l.machine.save().map_err(fail)?, s.machine.save().map_err(fail)?);
        let d = differing(&sections(&bl), &sections(&bs))?;
        c.eq(
            &format!("every section of the shadow run the lle run's at step {p}"),
            d,
            Vec::<String>::new(),
        )?;
    }
    let nl = sections(&l.machine.save().map_err(fail)?).len();
    // the negative control: the slot writes one API RAM byte at its next device phase
    let before = {
        let f = upp(&mut s).fab();
        f.stores().bytes(f.ids().mdi)[LEAK_OFF as usize]
    };
    upp(&mut s)
        .fab_mut()
        .devs_mut()
        .dsp_mut()
        .shadow_mut()
        .ok_or_else(|| fail("no Shadow slot"))?
        .control_leak_api_ram(LEAK_OFF, before ^ 0x5A);
    let to = SAME_TO + SAMPLE;
    let (el, es) = (l.machine.run(&mut rl, to), s.machine.run(&mut rs, to));
    c.eq(
        "both runs reach the control's point",
        format!("{es:?}"),
        format!("{el:?}"),
    )?;
    let (bl, bs) = (l.machine.save().map_err(fail)?, s.machine.save().map_err(fail)?);
    let d = differing(&sections(&bl), &sections(&bs))?;
    let after = {
        let f = upp(&mut s).fab();
        f.stores().bytes(f.ids().mdi)[LEAK_OFF as usize]
    };
    say(&format!(
        "{}: lle_soak same: {SAME_POINTS} points to step {SAME_TO}, {nl} sections each, every one equal; the control (the \
         predictor's slot writes API RAM byte 0x{LEAK_OFF:03X}: 0x{before:02X} -> 0x{after:02X}) caught at step {to}: \
         the section(s) that differ {d:?}",
        b.name
    ));
    c.eq("the control's byte written", after, before ^ 0x5A)?;
    c.ok("the control caught: a section differs", !d.is_empty())
}

// --- the Shadow soak's F2/03 -> F2/04: the race's controls -----------------------------------------------------------

/// One run in `Shadow` at `timing` under `gate`, the time server's builder watched; returns its report.
fn calibration_run(b: Build, image: &[u8], timing: DspTiming, gate: RingsGate) -> Result<String, Failed> {
    let mut a = Rig {
        strict: true,
        watch: Some((vec![b.calibration.0, b.calibration.1], 8)),
        timing: Some(timing),
        transcript: true,
        ..Rig::of(DspSetup::Shadow)
    }
    .machine(image)?;
    upp(&mut a).set_rings_gate(gate);
    let mut r = runner();
    let mut bytes = Vec::new();
    let mut at = 0;
    let stop = loop {
        at = (at + 10_000_000).min(CALIBRATION_TO);
        let s = a.machine.run(&mut r, at);
        let _ = upp(&mut a).drain_mdi_transcript(|x| bytes.extend_from_slice(x));
        r.lines.retain(|l| l.text.starts_with("WATCH"));
        if !matches!(s, RunStop::Reached) || at >= CALIBRATION_TO {
            break s;
        }
    };
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let mut attempts = Vec::new();
    let mut open = None;
    for l in &r.lines {
        let Some((pc, step, r0)) = watch_hit(&l.text) else {
            continue;
        };
        if pc == b.calibration.0 {
            open = Some(step);
        } else if pc == b.calibration.1
            && let Some(s) = open.take()
        {
            attempts.push((s, r0.cast_signed()));
        }
    }
    let registration = t.records().find(|x| x.dir == Dir::D2m).map(|x| x.at);
    let first = |dir: Dir, msg: u8| {
        t.records()
            .find(|x| x.dir == dir && x.as_entry().resource() == res::DSP_CTRL && x.as_entry().msg_id() == msg)
            .map(|x| x.at)
    };
    let n = upp(&mut a);
    let now = n.fab().ctx().now;
    let cmp = n
        .fab()
        .devs()
        .dsp()
        .shadow()
        .ok_or_else(|| fail("no Shadow slot"))?
        .finished(now);
    let (rows, _) = table(&cmp);
    let f204 = rows.iter().find(|(n, _)| n == "F2/04 calibration").map(|x| x.1);
    Ok(format!(
        "{stop:?}; the time server's F2/03 attempts (step, cm_send's result) {attempts:?}; the DSP's first record @{}; \
         F2/03 taken @{}; the DSP's F2/04 @{}; the comparator's F2/04 row {f204:?}",
        registration.map_or_else(|| "-".to_owned(), |x| x.to_string()),
        first(Dir::M2d, ctrl::CAL_REQ).map_or_else(|| "-".to_owned(), |x| x.to_string()),
        first(Dir::D2m, ctrl::CAL_RESP).map_or_else(|| "-".to_owned(), |x| x.to_string()),
    ))
}

/// `lle_soak calibration`: the race under LLE mode's timing and reading (a), and the two controls.
fn calibration(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    for (what, timing, gate) in [
        (
            "LLE mode's timing, reading (a) (the machine)",
            DspTiming::UPP8M,
            RingsGate::Run,
        ),
        (
            "the timing without wait states, reading (a)",
            DspTiming::NONE,
            RingsGate::Run,
        ),
        (
            "LLE mode's timing, reading (b) (the API RAM's accesses stalled)",
            DspTiming::UPP8M,
            RingsGate::Access,
        ),
    ] {
        let said = calibration_run(b, &image, timing, gate)?;
        say(&format!("{} lle_soak calibration: {what}: {said}", b.name));
    }
    c.ok("the controls ran", true)
}

// --- the trials ------------------------------------------------------------------------------------------------------

/// A trial's body.
type Body = fn(Build, &mut Checks) -> Result<(), Failed>;

fn main() {
    let only = knob::list("NGFXE_SOAK_BUILDS");
    let selected = ngfxe_tests::builds().selected();
    let kinds: [(&str, Body); 4] = [
        (
            "lle_soak lle: 30 guest minutes, the strict watchdog: no DSP reset, 0 starvations, every probe \
             answered by the DSP's code; the wake-ups' record",
            soak_lle,
        ),
        (
            "lle_soak shadow: 30 guest minutes of Shadow: 0 missing, 0 extra, 0 outside a window, no \
             field mismatched; the wake-ups' model side",
            soak_shadow,
        ),
        (
            "lle_soak same: a shadow run's sections are an lle run's at 16 points of 400 M steps; the leak caught",
            same,
        ),
        (
            "lle_soak calibration: the Shadow soak's F2/03 -> F2/04 race and its two controls",
            calibration,
        ),
    ];
    let mut trials = Vec::new();
    // each build's trials together (the harness runs them in this order)
    for b in builds() {
        if !selected.has(b.name) || only.as_ref().is_some_and(|o| !o.iter().any(|x| x == b.name)) {
            continue;
        }
        for (what, f) in kinds {
            let name = format!("{what} {}", b.name);
            trials.push(trial::on_die(&name, b.name, true, move |c| f(b, c)));
        }
    }
    trial::run_within_jobs(trials);
}
