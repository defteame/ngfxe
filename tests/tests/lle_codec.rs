// SPDX-License-Identifier: MPL-2.0

//! The codec path in LLE mode on the tested builds' dies (a firmware trial of the `default` tier; a loud skip without
//! the dies). On `Rig::lle`'s machine, run to the end of the start-up beep (the MCU's `F3/00` tone record on, then off)
//! with the UIF's codec interface (`ngfxe_ip_upp::uif::codec`), each build holds:
//!
//! - the interface starts when the MCU has written `UIFCRCR` and powered the companion's codec (`AudioCtrlR` bit 12);
//!   its frames come every 3,250 steps (8 kHz), and the DSP's v4 moves five words each way in every frame it serves,
//!   none past a frame, no frame short;
//! - the tone the DSP plays is the one the MCU asked for: the earpiece words over the beep, taken at 40 kHz (five a
//!   frame) with the dither removed (the sum of neighbouring words nulls 20 kHz), peak within [`TONE_HZ_BOUND`] of the
//!   `F3/00` record's frequency (its first component, Hz × 4; read at run time, never printed or kept). At any other
//!   frame rate the DSP's tone generator would put the tone elsewhere. Family A needs LLE mode's instruction cache:
//!   without it the DSP, busy in the FCCH search, takes the beep's records ~186 ms late, after the codec is powered
//!   down;
//! - the mixer's `dsp` source gets the clips, none late, none dropped;
//! - over the interface's first frames, the plain batches and sleep skips are byte-identical to the general-only step,
//!   and the full audit finds nothing;
//! - the control (`ngfxe_node_upp::lle::LleDevs::codec_unfitted`): without the interface no frame runs, no word
//!   moves and the `dsp` source stays silent.
//!
//! Knobs (`ngfxe_tests::timing`): `NGFXE_LLE_TIMING` replaces LLE mode's timing, for region scans; `NGFXE_LLE_NET=1`
//! puts the default cell on the air, as a measurement. The checks hold only for LLE mode's timing with no network
//! (with the cell, the full audit finds a quiet window at the cell's air, `mfi.cell`).
//!
//! The analysis, fixed before the run: the beep's words from 15 ms after the DSP takes the tone's record (its ramp is
//! ~10 ms) to 5 ms before it takes the tone's end, a Hann window, the peak searched from 100 Hz to 3,900 Hz in 1 Hz
//! steps, then ±2 Hz around it in 0.01 Hz steps.

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::timing;

use ngfxe_assembly::{Assembled, BasicRunner};
use ngfxe_emu_machine::{Audit, RunStop};
use ngfxe_ip_upp::uif::codec::FRAME_WORDS;
use ngfxe_mdi::isi;
use ngfxe_mdi::mdit;
use ngfxe_mdi::msg::{audio, res};
use ngfxe_mdi::transcript::Dir;
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::analysis::hann;
use ngfxe_tests::analysis::power_at;
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, runner, upp};
use ngfxe_tests::sound::{STEPS_A_MS, codec_of};
use ngfxe_vnet::VnetCell;

/// The tested `upp` LLE builds of the first DSP generation, whose start-up beep this trial reads (the later
/// generation's codec interface is held by `ngfxe-ip-upp`'s `uif_codec`).
fn builds() -> Vec<&'static str> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .first_dsp_generation()
        .ids()
}

/// How far the beep is looked for: past it on every build (RM-37 ~14.7–17.3 M steps, RH-20 ~16.4–21.8 M, RM-4's 8.11
/// ~40.9–43.1 M, its MCU starting after the power key's second \[C:run\]).
const BUDGET: u64 = 60_000_000;
/// Steps between the looks for the tone's records.
const CHUNK: u64 = 250_000;
/// The earpiece words' rate: five a frame at 8 kHz.
const WORD_HZ: f64 = 40_000.0;
/// The bound on the measured tone around the record's frequency, fixed before the run.
const TONE_HZ_BOUND: f64 = 2.0;
/// The audit's and the fast variants' stretches past the interface's start.
const AUDIT_STEPS: u64 = 40_000;
/// Family A's audit stretch, three frames: its DSP is in the FCCH search there, every access audited.
const AUDIT_STEPS_A: u64 = 10_000;
const VARIANT_STEPS: u64 = 400_000;
/// The control's stretch past the interface's start (in the fitted run).
const CONTROL_STEPS: u64 = 2_000_000;
/// The tone record's payload: its byte 1 bit 0 the tone on, bytes 4–5 the first component's Hz × 4 (big-endian).
const PAYLOAD: usize = isi::OFF_MSG_ID + 1;

/// `ngfxe run --dsp lle --net off --wdt-permissive --mdi-transcript FILE` on the die; the codec interface unfitted
/// for the control.
fn machine(image: &[u8], unfitted: bool, timing: Option<DspTiming>) -> Result<Box<Assembled>, Failed> {
    let mut a = Rig {
        // `NGFXE_LLE_NET`
        net: timing::net_from_env().then(VnetCell::default),
        timing,
        transcript: true,
        ..Rig::lle()
    }
    .machine(image)?;
    upp(&mut a).fab_mut().devs_mut().lle_mut().unwrap().codec_unfitted = unfitted;
    Ok(a)
}

/// A run to `to`, its lines dropped: whether it reached it.
fn run(a: &mut Assembled, r: &mut BasicRunner, to: u64) -> bool {
    let s = a.machine.run(r, to);
    r.lines.clear();
    matches!(s, RunStop::Reached)
}

/// The tone records the DSP took so far: (step, on, the first component's Hz × 4).
fn tones(a: &mut Assembled, bytes: &mut Vec<u8>) -> Result<Vec<(u64, bool, u16)>, Failed> {
    let _ = upp(a).drain_mdi_transcript(|b| bytes.extend_from_slice(b));
    let (_, t) = mdit::decode(bytes).map_err(|e| fail(format!("{e:?}")))?;
    Ok(t.records()
        .filter(|r| {
            r.dir == Dir::M2d && r.as_entry().resource() == res::DSP_AUDIO && r.as_entry().msg_id() == audio::TONE
        })
        .map(|r| {
            let b = |i: usize| r.bytes.get(PAYLOAD + i).copied().unwrap_or(0);
            (r.at, b(1) & 1 != 0, u16::from_be_bytes([b(4), b(5)]))
        })
        .collect())
}

/// The strongest frequency of `x` at `rate`.
fn strongest(x: &[f64], rate: f64) -> f64 {
    let x = &hann(x);
    let scan = |lo: f64, hi: f64, step: f64| {
        let mut best = (lo, f64::MIN);
        let mut f = lo;
        while f <= hi {
            let p = power_at(x, rate, f);
            if p > best.1 {
                best = (f, p);
            }
            f += step;
        }
        best.0
    };
    let coarse = scan(100.0, 3_900.0, 1.0);
    scan(coarse - 2.0, coarse + 2.0, 0.01)
}

fn one_build(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let timing = timing::from_env();
    let mut a = machine(&image, false, timing)?;
    let mut r = runner();
    let mut bytes = Vec::new();
    // to the interface's first start
    let mut at = 0;
    while codec_of(&mut a).n_starts == 0 {
        at += CHUNK;
        if at > BUDGET || !run(&mut a, &mut r, at) {
            return Err(fail("the codec interface never started"));
        }
    }
    let start = codec_of(&mut a).start;
    // the machine at the interface's start, for the fast variants and the audit
    let own = (a.machine.save().map_err(fail)?, start);
    // frame by frame to the tone's end: the DSP's earpiece words, each frame read at its last step
    let mut words: Vec<(u64, [i16; FRAME_WORDS])> = Vec::new();
    let (on, off, hz4) = loop {
        let k = codec_of(&mut a);
        if !k.on {
            return Err(fail("the interface stopped before the tone ended"));
        }
        let due = k.due();
        if !run(&mut a, &mut r, due - 1) {
            return Err(fail("the machine stopped in the beep"));
        }
        let k = codec_of(&mut a);
        let mut w = [0i16; FRAME_WORDS];
        for (j, x) in w.iter_mut().enumerate().take(usize::from(k.tx_n)) {
            *x = k.tx[j] as i16;
        }
        words.push((due, w));
        if !run(&mut a, &mut r, due) {
            return Err(fail("the machine stopped in the beep"));
        }
        // the transcript read every 32 frames (4 ms), within the 5 ms the analysis window leaves before the end
        if words.len().is_multiple_of(32) {
            let t = tones(&mut a, &mut bytes)?;
            if let (Some(on), Some(off)) = (t.iter().find(|x| x.1), t.iter().find(|x| !x.1)) {
                break (on.0, off.0, on.2);
            }
        }
        if due > BUDGET {
            return Err(fail("no tone on and off by the budget"));
        }
    };
    let k = codec_of(&mut a);
    let asked = f64::from(hz4) / 4.0;
    let (w0, w1) = (on + 15 * STEPS_A_MS, off.saturating_sub(5 * STEPS_A_MS));
    let stream: Vec<f64> = words
        .iter()
        .filter(|(t, _)| *t > w0 && *t <= w1)
        .flat_map(|(_, w)| w.iter().map(|&x| f64::from(x)))
        .collect();
    let smooth: Vec<f64> = stream.windows(2).map(|p| (p[0] + p[1]) / 2.0).collect();
    let heard = strongest(&smooth, WORD_HZ);
    let as_8k = strongest(&smooth, 8_000.0);
    let mixed = upp(&mut a)
        .fab()
        .devs()
        .audio()
        .source_counters(ngfxe_part_audio::SourceId(1))
        .unwrap();
    say(&format!(
        "{build} ({}): the codec interface started at step {start}; the tone's record taken at step {on}, its end's at \
         {off} ({:.1} ms); {} frame(s) of {} step(s), {} served ({} short), {} word(s) read ({} past a frame), {} \
         written ({} past a frame); the words over {} ms: the strongest {heard:.2} Hz at 40 kHz ({as_8k:.2} Hz were \
         they 8 kHz), the record's {asked:.2} Hz; the mixer's dsp source {} clip(s), {} late, {} dropped",
        timing.map_or_else(|| "LLE mode's timing".to_owned(), |t| format!("a scan's timing, {t:?}")),
        (off - on) as f64 / STEPS_A_MS as f64,
        k.n_frames,
        k.frame_ticks,
        k.n_played,
        k.n_short,
        k.n_read,
        k.n_underrun,
        k.n_written,
        k.n_overrun,
        (w1 - w0) / STEPS_A_MS,
        mixed.n_clips,
        mixed.n_late,
        mixed.n_dropped
    ));
    c.eq("a frame every 3,250 steps (8 kHz)", k.frame_ticks, 3_250)?;
    c.eq(
        "none read or written past a frame, none short",
        (k.n_underrun, k.n_overrun, k.n_short),
        (0, 0, 0),
    )?;
    c.ok(
        "the DSP served the frames",
        k.n_played > 0 && k.n_written == 5 * k.n_played,
    )?;
    c.ok(
        &format!("the tone within {TONE_HZ_BOUND} Hz of the record's"),
        (heard - asked).abs() <= TONE_HZ_BOUND,
    )?;
    c.ok(
        "the mixer's dsp source heard it",
        mixed.n_clips > 0 && mixed.n_late == 0 && mixed.n_dropped == 0,
    )?;
    let (snap, own_start) = own;
    variants_and_audit(build, &image, &snap, own_start, c)?;
    control(build, &image, start + CONTROL_STEPS, c)
}

/// The fast variants against the general step, and the full audit, over the interface's first frames, from `snap`
/// (the machine saved just past the interface's start at `start`).
fn variants_and_audit(build: &str, image: &[u8], snap: &[u8], start: u64, c: &mut Checks) -> Result<(), Failed> {
    // three machines from the interface's start: the general step alone, the default, and the audited
    let from = |general: bool| -> Result<Box<Assembled>, Failed> {
        let mut m = machine(image, false, timing::from_env())?;
        m.machine.load(snap).map_err(|e| fail(format!("{e:?}")))?;
        m.machine.set_general_only(general);
        Ok(m)
    };
    let (mut g, mut f) = (from(true)?, from(false)?);
    let (mut rg, mut rf) = (runner(), runner());
    let to = start + VARIANT_STEPS;
    c.ok(
        "the general-only run reaches the stretch's end",
        run(&mut g, &mut rg, to),
    )?;
    c.ok("the default run reaches it", run(&mut f, &mut rf, to))?;
    let frames = codec_of(&mut g).n_frames;
    let (bg, bf) = (g.machine.save().map_err(fail)?, f.machine.save().map_err(fail)?);
    c.ok(
        &format!("the plain batches and sleep skips equal the general step over {frames} frame(s)"),
        bg == bf,
    )?;
    let mut u = from(false)?;
    let mut ru = runner();
    u.machine.audit_mode(Audit::Full);
    let at = upp(&mut u).fab().ctx().steps;
    let before = codec_of(&mut u).n_frames;
    let steps = if family_a(build) { AUDIT_STEPS_A } else { AUDIT_STEPS };
    let su = u.machine.run(&mut ru, at + steps);
    let audited = codec_of(&mut u).n_frames - before;
    say(&format!(
        "{build}: the full audit over {steps} steps from step {at}, the interface running since {start}: \
         {audited} frame(s), {su:?}"
    ));
    c.eq("the audited run finds nothing", format!("{su:?}"), "Reached".to_owned())?;
    c.ok("the audited stretch ends frames", audited > 0)
}

/// Family A (RH-20's builds), by the build's row.
fn family_a(build: &str) -> bool {
    ngfxe_tests::builds::upp::family_of(build) == Some(ngfxe_tests::builds::upp::ProgramFamily::A)
}

/// The control: the interface unfitted.
fn control(build: &str, image: &[u8], to: u64, c: &mut Checks) -> Result<(), Failed> {
    let mut k = machine(image, true, None)?;
    let mut rk = runner();
    let _ = run(&mut k, &mut rk, to);
    let kc = codec_of(&mut k);
    let clips = upp(&mut k)
        .fab()
        .devs()
        .audio()
        .source_counters(ngfxe_part_audio::SourceId(1))
        .unwrap()
        .n_clips;
    say(&format!(
        "{build}: the control (no codec interface) to step {to}: {} frame(s), {} word(s) moved, {clips} clip(s)",
        kc.n_frames,
        kc.n_read + kc.n_written
    ));
    c.eq(
        "the control: no frame, no word, no clip",
        (kc.n_frames, kc.n_read + kc.n_written, clips),
        (0, 0, 0),
    )
}

fn main() {
    let mut trials = Vec::new();
    for build in builds() {
        let name = format!(
            "lle_codec {build}: the codec interface's frames at 8 kHz, the start-up beep's tone in the DSP's words, the \
             mixer; the fast variants, the audit, the control"
        );
        trials.push(trial::on_die(&name, build, false, move |c| one_build(build, c)));
    }
    trial::run_within_jobs(trials);
}
