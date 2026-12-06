// SPDX-License-Identifier: MPL-2.0

//! `Shadow` on the tested builds' dies (loud skips without the dies): `--dsp shadow`, LLE mode's machine with the HLE
//! predicting beside the Lead3 from the MDI tap and the comparator between them.
//!
//! - `lle_shadow BUILD` (default tier, 04.08 and 03.10): as far as the DSP goes (pinned as measured: 04.08 to
//!   `lle_machine`'s budget, 200 M steps, no stop; 03.10 past its first band scan's answer), the table pinned
//!   (`shadow`), then `controls` on the run's records and `same_machine`;
//! - `lle_shadow six BUILD` (`--ignored`): each build to 200 s of phone time (5.2 G steps: no build stops), the table
//!   pinned;
//! - `lle_shadow batch BUILD` (`--ignored`): `batch`;
//! - `lle_shadow calibration BUILD` (`--ignored`): `calibration`.
//!
//! The trials print counts, steps, addresses and message ids, never a record's payload or a firmware byte.

use ngfxe_assembly::{AnyNode, Assembled, BasicRunner};
use ngfxe_dsp::shadow::Comparator;
use ngfxe_emu_core::{DiagEvent, NodeId};
use ngfxe_emu_machine::{Fire, Flow, MachineEvent, RunStop, Runner};
use ngfxe_mdi::mdit::{self, Header, Mode};
use ngfxe_mdi::msg::{ctrl, l1, midi, res};
use ngfxe_mdi::transcript::{Dir, Transcript};
use ngfxe_node_upp::config::DspSetup;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_testkit::trial::{self, Checks, Failed, say};
use ngfxe_tests::builds::upp::{NoClass, Shadow, ShadowPin as Pin};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{Rig, runner, upp};
use ngfxe_tests::soak::sections;
use ngfxe_tests::soak::watch_hit;
use ngfxe_tests::soak::{Counted, table};

/// A build with its `Shadow` pins and the MCU's time server's addresses (`ngfxe_tests::builds::upp::Shadow`).
type Build = ngfxe_tests::With<Shadow>;

/// The tested LLE builds whose comparator tables were measured.
fn builds() -> Vec<Build> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .having(|f| f.shadow.as_ref())
}

/// Steps between the checkpoints.
const CHUNK: u64 = 10_000_000;
/// At most this many mismatch lines are printed (none expected).
const SHOWN: usize = 8;
/// The step at which a `shadow` run's sections are an `lle` run's.
const SAME_AT: u64 = 20_000_000;
/// The calibration runs' budget: past the registration and the device sync on every build (04.08 11.05 M, 06.34
/// 14.30 M, family B 8.84 M) and 06.34's second request.
const CALIBRATION_BUDGET: u64 = 15_000_000;
/// The batch check's budget: past stretches the batch takes with the MCU asleep (family B's second band scan from
/// ~468.4 M steps, where `lle_batch`'s comparison ends; family A's past 26.1 M).
const BATCH_BUDGET: u64 = 480_000_000;

/// `Rig::of(dsp)` on the die, the MCU's pcs `watch` watched (`--watch`, the first `watch_max` hits).
fn machine(image: &[u8], dsp: DspSetup, watch: &[u32], watch_max: u32) -> Result<Box<Assembled>, Failed> {
    Ok(Rig {
        watch: Some((watch.to_vec(), watch_max)),
        ..Rig::of(dsp)
    }
    .machine(image)?)
}

/// Runs `a` in chunks to `budget` or the machine's stop, keeping the runner's lines `keep` wants and draining the MDI
/// transcript when one is written. Returns the stop and the transcript's bytes.
fn run_to(a: &mut Assembled, r: &mut BasicRunner, budget: u64, keep: fn(&str) -> bool) -> (RunStop, Vec<u8>) {
    let mut bytes = Vec::new();
    let mut at = upp(a).fab().ctx().steps;
    let stop = loop {
        at += CHUNK;
        let s = a.machine.run(r, at.min(budget));
        let _ = upp(a).drain_mdi_transcript(|b| bytes.extend_from_slice(b));
        r.lines.retain(|l| keep(&l.text));
        if !matches!(s, RunStop::Reached) || at >= budget {
            break s;
        }
    };
    (stop, bytes)
}

/// `--dsp shadow` on `build` to `pin`'s budget: the stop as pinned (none), the report printed, the comparator's table
/// pinned class by class with the records of no class, no class missing from the evidence map. Returns the MDI
/// transcript's bytes when `record`.
fn shadow(build: &str, image: &[u8], pin: Pin, record: bool, c: &mut Checks) -> Result<Vec<u8>, Failed> {
    let mut a = machine(image, DspSetup::Shadow, &[], 0)?;
    if record {
        upp(&mut a).record_mdi_transcript(&Header {
            mode: Mode::Shadow,
            firmware: 0,
        });
    }
    let mut r = runner();
    let (stop, bytes) = run_to(&mut a, &mut r, pin.budget, |t| t.starts_with("SHADOW mismatch"));
    let n = upp(&mut a);
    let now = n.fab().ctx().now;
    let (steps, pc) = (n.fab().ctx().steps, n.lle().unwrap().agent.core().regs().pc);
    let mut report = String::new();
    n.write_dsp_report(&mut report).map_err(fail)?;
    let slot = n.fab().devs().dsp().shadow().unwrap();
    let cmp = slot.finished(now);
    say(&format!(
        "{build}: --dsp shadow to step {steps} ({stop:?}); the comparator's report:\n{}{}",
        report
            .lines()
            .filter(|l| l.starts_with("dsp-shadow"))
            .collect::<Vec<_>>()
            .join("\n"),
        r.lines
            .iter()
            .take(SHOWN)
            .fold(String::new(), |s, l| s + "\n" + &l.text)
            + &if r.lines.len() > SHOWN {
                format!("\n... {} more mismatch line(s)", r.lines.len() - SHOWN)
            } else {
                String::new()
            }
    ));
    match pin.stop {
        Some((step, at)) => c.eq("the DSP stops where lle_machine pins it", (steps, pc), (step, at))?,
        None => c.eq(
            "the budget reached with no stop",
            format!("{stop:?}"),
            "Reached".to_owned(),
        )?,
    }
    c.ok("no class missing from the evidence map", cmp.unmapped().is_empty())?;
    let (rows, extras) = table(&cmp);
    let want: Vec<Counted> = pin.rows.iter().map(|(n, v)| ((*n).to_owned(), *v)).collect();
    c.eq("the comparator's classes, as pinned", rows, want)?;
    c.eq("the records of no class, as pinned", extras, pin.extras.to_vec())?;
    Ok(bytes)
}

/// Two fields of the MIDI player's load answer (`ngfxe_dsp_hle_mdi::evidence`'s `E9/05 load`): the status \[S\],
/// learned, and the request id \[C\], compared equal.
const MIDI_STATUS: usize = 10;
const MIDI_REQUEST_ID: usize = 11;
/// The resources layer 1's records come on: the model's and the DSP's.
const L1_RESOURCES: [u8; 2] = [res::GSM_DSP_CS, res::L1_DSP];
/// Its first record's first level byte and its header (`ngfxe_dsp_hle_mdi::evidence`'s `ALL_RSSI_RESULTS` fields: the
/// levels \[C\], compared by their side of −104 dBm; the header \[U\], learned).
const RSSI_LEVEL0: usize = 15;
const RSSI_HEADER: usize = 10;
/// A level above PH's −104 dBm threshold: a carrier the MCU would take for a candidate.
const LEVEL_CANDIDATE: u8 = 0xCE;

/// A fresh comparator over the evidence map, fed the DSP's d2m records `recs` as both sides, at their ticks. For the
/// controls, one byte of record `plant.0`'s prediction is replaced (`plant.1` ← `plant.2`) and a ring reset planted
/// after record `wipe_after`.
fn replayed(recs: &[(u64, Vec<u8>)], plant: Option<(usize, usize, u8)>, wipe_after: Option<usize>) -> Comparator {
    let mut cmp = Comparator::new(&ngfxe_dsp_hle_mdi::evidence::MAP);
    for (i, (at, b)) in recs.iter().enumerate() {
        let mut p = b.clone();
        if let Some((k, off, v)) = plant
            && k == i
            && let Some(x) = p.get_mut(off)
        {
            *x = v;
        }
        cmp.predicted(*at, &p);
        cmp.actual(*at, b);
        cmp.advance(*at);
        if wipe_after == Some(i) {
            cmp.wipe();
        }
    }
    cmp.finish(recs.last().map_or(0, |x| x.0), std::iter::empty());
    cmp
}

/// Negative controls on the run's d2m records against the DCT-4 evidence map (`replayed`): every classed record pairs
/// and nothing differs; a planted \[C\] byte (the load answer's request id) is caught, one pair, one field; a planted
/// \[S\] byte (its status) is learned, not compared; where the run holds a band scan's answer (03.10's; 04.08's comes
/// after 200 M), its \[C\] level lifted to −50 dBm, across PH's −104 dBm threshold, is caught and its \[U\] header
/// learned; a planted wipe after the first record (the registration) re-synchronises both sides: their next records
/// (the DSP's `23/04`, otherwise of no class) pair as the first (`Key::First`), and nothing is missing or extra.
fn controls(bytes: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let (_, t) = mdit::decode(bytes).map_err(|e| fail(format!("{e:?}")))?;
    let recs: Vec<(u64, Vec<u8>)> = t
        .records()
        .filter(|x| x.dir == Dir::D2m)
        .map(|x| (x.at, x.bytes.clone()))
        .collect();
    // the ISI header: byte 3 the resource, byte 9 the message id
    let find = |res: &[u8], msg: u8| {
        recs.iter()
            .position(|(_, b)| b.len() > MIDI_REQUEST_ID && res.contains(&b[3]) && b[9] == msg)
    };
    let load = find(&[res::DSP_MIDI], midi::answer(midi::LOAD)).ok_or_else(|| fail("no E9/05 answer in the run"))?;
    let map = &ngfxe_dsp_hle_mdi::evidence::MAP;
    let class = |name: &str| map.iter().position(|x| x.name == name).unwrap();
    let (midi, rssi, first) = (class("E9/05 load"), class("ALL_RSSI_RESULTS"), class("announcement"));
    let clean = |cmp: &Comparator, except: Option<usize>| {
        (0..map.len()).all(|x| {
            let n = cmp.counts(x);
            n.missing == 0
                && n.extra == 0
                && n.out_of_window == 0
                && n.pending_predicted == 0
                && n.pending_actual == 0
                && (Some(x) == except || n.mismatched == 0)
                && n.paired == n.actual
        })
    };
    let learned = |cmp: &Comparator, k: usize, field: &str| {
        cmp.learned()
            .iter()
            .find(|l| l.class == k && map[k].fields[l.field].name == field)
            .map_or(0, |l| l.differed)
    };
    // nothing planted
    let same = replayed(&recs, None, None);
    let paired: u64 = (0..map.len()).map(|x| same.counts(x).paired).sum();
    c.ok(
        "the negative controls: the DSP's records as both sides pair with no finding",
        clean(&same, None) && paired > 0,
    )?;
    // a planted [C] byte
    let id = recs[load].1[MIDI_REQUEST_ID] ^ 0xFF;
    let caught = replayed(&recs, Some((load, MIDI_REQUEST_ID, id)), None);
    let n = caught.counts(midi);
    c.eq(
        "the negative controls: a planted [C] byte (the load answer's request id) caught: one pair, one field",
        (n.mismatched, n.field_mismatches),
        (1, 1),
    )?;
    c.ok("... and nothing else differs", clean(&caught, Some(midi)))?;
    // a planted [S] byte
    let status = recs[load].1[MIDI_STATUS] ^ 0xFF;
    let guess = replayed(&recs, Some((load, MIDI_STATUS, status)), None);
    c.ok(
        "the negative controls: a planted [S] byte (the load answer's status) ignored: no finding",
        clean(&guess, None),
    )?;
    c.eq(
        "... and learned: one pair's status differed",
        learned(&guess, midi, "status"),
        1,
    )?;
    // the band scan's level and header
    let band = find(&L1_RESOURCES, l1::ALL_RSSI_RESULTS).filter(|&k| recs[k].1.len() > RSSI_LEVEL0);
    if let Some(k) = band {
        let level = replayed(&recs, Some((k, RSSI_LEVEL0, LEVEL_CANDIDATE)), None);
        let n = level.counts(rssi);
        c.eq(
            "the negative controls: a planted [C] byte (a level across -104 dBm) caught: one pair, one field",
            (n.mismatched, n.field_mismatches),
            (1, 1),
        )?;
        c.ok("... and nothing else differs", clean(&level, Some(rssi)))?;
        let header = recs[k].1[RSSI_HEADER] ^ 0xFF;
        let guess = replayed(&recs, Some((k, RSSI_HEADER, header)), None);
        c.ok(
            "the negative controls: a planted [U] byte (the header) ignored: no finding",
            clean(&guess, None),
        )?;
        c.eq(
            "... and learned: one pair's header differed",
            learned(&guess, rssi, "header"),
            1,
        )?;
    }
    // a planted wipe
    let wiped = replayed(&recs, None, Some(0));
    c.eq("the negative controls: the planted wipe counted", wiped.wipes, 1)?;
    c.ok("... a record follows it", recs.len() > 1)?;
    c.eq(
        "... both sides' next records pair as the first (the announcement's class twice)",
        wiped.counts(first).paired,
        same.counts(first).paired + 1,
    )?;
    c.ok("... and nothing missing, extra or differing", clean(&wiped, None))?;
    say(&format!(
        "the negative controls on the run's own {} d2m record(s): {paired} paired as both sides; the planted request \
         id caught ({} field); the planted status learned; {}the planted wipe after the first record re-synchronised \
         ({} first-record pair(s))",
        recs.len(),
        n.field_mismatches,
        if band.is_some() {
            "the planted level caught and the header learned; "
        } else {
            "no band scan's answer in the run; "
        },
        wiped.counts(first).paired
    ));
    Ok(())
}

/// A `shadow` run's sections are an `lle` run's at [`SAME_AT`].
fn same_machine(image: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let (mut l, mut s) = (
        machine(image, DspSetup::Lle, &[], 0)?,
        machine(image, DspSetup::Shadow, &[], 0)?,
    );
    let (mut rl, mut rs) = (runner(), runner());
    let (el, es) = (l.machine.run(&mut rl, SAME_AT), s.machine.run(&mut rs, SAME_AT));
    c.eq("both runs reach the point", format!("{es:?}"), format!("{el:?}"))?;
    let (bl, bs) = (l.machine.save().map_err(fail)?, s.machine.save().map_err(fail)?);
    let (xl, xs) = (sections(&bl), sections(&bs));
    c.eq(
        "the same registry",
        xs.iter().map(|x| x.0.clone()).collect::<Vec<_>>(),
        xl.iter().map(|x| x.0.clone()).collect::<Vec<_>>(),
    )?;
    let differ: Vec<String> = xl
        .iter()
        .zip(&xs)
        .filter(|(a, b)| a.1 != b.1)
        .map(|(a, _)| a.0.clone())
        .collect();
    c.eq(
        &format!("every section of the shadow run the lle run's at step {SAME_AT}"),
        differ,
        Vec::<String>::new(),
    )
}

/// `BasicRunner`'s cadences, keeping the `SHADOW` lines with their steps.
struct Findings {
    inner: BasicRunner,
    lines: Vec<(u64, String)>,
}

impl Runner<AnyNode> for Findings {
    fn fire(&mut self, nodes: &mut [AnyNode], f: &mut Fire<'_>) -> Flow {
        self.inner.fire(nodes, f)
    }

    fn diag(&mut self, _: NodeId, d: &DiagEvent) {
        let text = format!("{d}");
        if text.starts_with(ngfxe_node_upp::lle::shadow::LINE_PREFIX) {
            self.lines.push((d.step, text));
        }
    }

    fn event(&mut self, e: &MachineEvent<'_>) {
        self.inner.event(e);
        self.inner.lines.clear();
    }
}

/// A `shadow` run to [`BATCH_BUDGET`] with the node's DSP-only batch `on` or off: its stop, the batch's counts
/// (batches, steps), the comparator's table, the `SHADOW` lines with their steps, the machine's sections.
type BatchRun = (
    String,
    (u64, u64),
    (Vec<Counted>, Vec<NoClass>),
    Vec<(u64, String)>,
    Vec<(String, Vec<u8>)>,
);

fn batch_run(image: &[u8], on: bool) -> Result<BatchRun, Failed> {
    let mut a = machine(image, DspSetup::Shadow, &[], 0)?;
    upp(&mut a).set_dsp_batch(on);
    let mut r = Findings {
        inner: runner(),
        lines: Vec::new(),
    };
    let stop = a.machine.run(&mut r, BATCH_BUDGET);
    let st = a.machine.stats();
    let counts = (st.dsp_batches, st.dsp_batch_steps);
    let payload = a.machine.save().map_err(fail)?;
    let n = upp(&mut a);
    let now = n.fab().ctx().now;
    let t = table(&n.fab().devs().dsp().shadow().unwrap().finished(now));
    Ok((format!("{stop:?}"), counts, t, r.lines, sections(&payload)))
}

/// The DSP-only batch under `Shadow`: the run to [`BATCH_BUDGET`] with the node's batch and without it
/// (`UppNode::set_dsp_batch`). The batch takes steps in one run and none in the other, and everything a `BatchRun`
/// holds is the same: the tap feeds the slot from the batch's runs of agent 1 as from the general step's, and the
/// predictor comes to `now` at the same device phases.
fn batch(b: Build, image: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let (on, off) = (batch_run(image, true)?, batch_run(image, false)?);
    say(&format!(
        "{}: --dsp shadow to step {BATCH_BUDGET}: the DSP-only batch on, {} batch(es) of {} step(s); off, {} of {}; {} \
         SHADOW line(s)",
        b.name,
        on.1.0,
        on.1.1,
        off.1.0,
        off.1.1,
        on.3.len()
    ));
    c.ok("the batch takes steps in the run with it", on.1.1 > 0)?;
    c.eq("and none in the run without it", off.1, (0, 0))?;
    c.eq("the same stop", &on.0, &off.0)?;
    c.eq("the comparator's classes and the records of no class", &on.2, &off.2)?;
    c.eq("every SHADOW line, at the same step", &on.3, &off.3)?;
    c.eq(
        "the same registry",
        on.4.iter().map(|x| &x.0).collect::<Vec<_>>(),
        off.4.iter().map(|x| &x.0).collect::<Vec<_>>(),
    )?;
    let differ: Vec<&String> =
        on.4.iter()
            .zip(&off.4)
            .filter(|(x, y)| x.1 != y.1)
            .map(|(x, _)| &x.0)
            .collect();
    c.eq("every section the same", differ, Vec::<&String>::new())
}

/// One run's view of the time server's request: each attempt's step with its send's result, the DSP's registration
/// (its first d2m record), the first `F2/03` the DSP took and the first `F2/04` it posted.
struct Calibration {
    attempts: Vec<(u64, i32)>,
    registration: Option<u64>,
    request: Option<u64>,
    answer: Option<u64>,
}

fn calibration_run(image: &[u8], dsp: DspSetup, (builder, sent): (u32, u32)) -> Result<Calibration, Failed> {
    let mode = if matches!(dsp, DspSetup::Hle) {
        Mode::Hle
    } else {
        Mode::Lle
    };
    let mut a = machine(image, dsp, &[builder, sent], 8)?;
    upp(&mut a).record_mdi_transcript(&Header { mode, firmware: 0 });
    let mut r = runner();
    let (_, bytes) = run_to(&mut a, &mut r, CALIBRATION_BUDGET, |t| t.starts_with("WATCH"));
    let (_, t): (_, Transcript) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let first = |dir: Dir, res: u8, msg: Option<u8>| {
        t.records()
            .find(|x| {
                let e = x.as_entry();
                x.dir == dir && e.resource() == res && msg.is_none_or(|m| e.msg_id() == m)
            })
            .map(|x| x.at)
    };
    let mut attempts = Vec::new();
    let mut open: Option<u64> = None;
    for l in &r.lines {
        let Some((pc, step, r0)) = watch_hit(&l.text) else {
            continue;
        };
        if pc == builder {
            open = Some(step);
        } else if pc == sent
            && let Some(s) = open.take()
        {
            attempts.push((s, r0.cast_signed()));
        }
    }
    Ok(Calibration {
        attempts,
        registration: t.records().find(|x| x.dir == Dir::D2m).map(|x| x.at),
        request: first(Dir::M2d, res::DSP_CTRL, Some(ctrl::CAL_REQ)),
        answer: first(Dir::D2m, res::DSP_CTRL, Some(ctrl::CAL_RESP)),
    })
}

/// The routing table's entry for device `0x7C` (the DSP) when the machine of `dsp` reaches `step`.
fn route_at(image: &[u8], dsp: DspSetup, routing: u32, step: u64) -> Result<u8, Failed> {
    let mut a = machine(image, dsp, &[], 0)?;
    let mut r = runner();
    let _ = a.machine.run(&mut r, step);
    let mut b = [0u8];
    upp(&mut a)
        .fab()
        .peek(routing + (0x7C >> 2), &mut b)
        .then_some(b[0])
        .ok_or_else(|| fail("the routing table is not readable"))
}

fn opt(v: Option<u64>) -> String {
    v.map_or_else(|| "-".to_owned(), |x| x.to_string())
}

/// The calibration pair on one build: the MCU's time server watched at its sleep-clock request (`F2/03`) under the
/// rings' gate's reading (a) and in HLE mode, at the request's builder and the PhoNet send's result (`cm_send`). Under
/// reading (a) the first request comes before the DSP's registration and the send refuses it (−6); in HLE mode, whose
/// model registers at the rings ready, it is delivered (0) and taken. The addresses per build were found from 04.08's
/// code (the builder `0x01375732`, `cm_send` `0x01359190`) \[D: the same instruction sequence in each build\].
fn calibration(b: Build, image: &[u8], c: &mut Checks) -> Result<(), Failed> {
    let (a, h) = (
        calibration_run(image, DspSetup::Lle, b.calibration)?,
        calibration_run(image, DspSetup::Hle, b.calibration)?,
    );
    for (name, x) in [("reading (a)", &a), ("HLE mode", &h)] {
        say(&format!(
            "{}: {name}: the time server's F2/03 attempts (step, cm_send's result) {:?}; the DSP's first record @{}; \
             F2/03 taken @{}; F2/04 posted @{}",
            b.name,
            x.attempts,
            opt(x.registration),
            opt(x.request),
            opt(x.answer)
        ));
    }
    let (Some(&(first, sent)), Some(reg)) = (a.attempts.first(), a.registration) else {
        return Err(fail("under reading (a): no attempt or no registration"));
    };
    let (ra, rh) = (
        route_at(image, DspSetup::Lle, b.routing, first)?,
        route_at(
            image,
            DspSetup::Hle,
            b.routing,
            h.attempts.first().map_or(first, |x| x.0),
        )?,
    );
    say(&format!(
        "{}: the route to device 0x7C at the first request: 0x{ra:02X} under reading (a), 0x{rh:02X} in HLE mode",
        b.name
    ));
    c.eq("under reading (a) no route to the DSP at the first request", ra, 0)?;
    c.eq(
        "in HLE mode the route installed by the announcement (the MDI's medium 0x12)",
        rh,
        0x12,
    )?;
    c.ok(
        "under reading (a) the first request comes before the registration",
        first < reg,
    )?;
    c.eq("... and the PhoNet send refuses it", sent, -6)?;
    let retried = a.attempts.iter().skip(1).any(|&(s, r)| s > reg && r == 0);
    c.eq(
        "a request taken only where the time server asks again after the registration (06.34)",
        a.request.is_some(),
        retried,
    )?;
    c.eq(
        "in HLE mode its first request is delivered",
        h.attempts.first().map(|x| x.1),
        Some(0),
    )?;
    c.ok("... and the model takes it", h.request.is_some())
}

fn main() {
    let mut trials = Vec::new();
    for b in builds() {
        let mut add = |name: String, ignored: bool, body: fn(Build, &[u8], &mut Checks) -> Result<(), Failed>| {
            trials.push(trial::on_die(&name, b.name, ignored, move |c| {
                let image = read_image(b.name)?;
                body(b, &image, c)
            }));
        };
        if b.default.is_some() {
            add(
                format!(
                    "lle_shadow {}: the HLE predicts beside the Lead3; the table as pinned; the machine LLE mode's",
                    b.name
                ),
                false,
                |b, image, c| {
                    let bytes = shadow(b.name, image, b.default.unwrap(), true, c)?;
                    controls(&bytes, c)?;
                    same_machine(image, c)
                },
            );
        }
        add(
            format!("lle_shadow six {}: as far as the build goes (--ignored)", b.name),
            true,
            |b, image, c| shadow(b.name, image, b.far, false, c).map(drop),
        );
        add(
            format!(
                "lle_shadow calibration {}: the time server's F2/03 against the registration (--ignored)",
                b.name
            ),
            true,
            calibration,
        );
        add(
            format!(
                "lle_shadow batch {}: the DSP-only batch changes nothing Shadow sees (--ignored)",
                b.name
            ),
            true,
            batch,
        );
    }
    trial::run_within_jobs(trials);
}
