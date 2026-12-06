// SPDX-License-Identifier: MPL-2.0

//! The LLE machine's STI trace, determinism and liveness on the tested builds' dies, on `lle_machine`'s machine
//! (`Rig::lle`):
//!
//! - `lle_runs sti` (default tier): the DSP's writes of STI's registers and what the machine's STI decoder
//!   (`ngfxe_ip_upp::sti::trace`) read of them, from power-on past the MCU's first band scan, recorded, not required.
//!   Family A's DSP writes a pair at each band scan's start, family B's none; when the DSP emits a message, the decoder
//!   must read a well-formed one. Then the decoder's negative control, with words written as the DSP writes them
//!   (`dsp_write`): a word with no address and an address with no word are counted malformed, never read as a message,
//!   and a well-formed message is read as one;
//! - `lle_runs determinism` (long tier, ~1.7 G steps a build): two runs to 400 M steps (or to the DSP's stop, if
//!   `lle_machine`'s pins put one first) byte-identical; the first run saved at three points (the DSP's boot, its
//!   dialogue or search, late in the run), each save restored into a fresh machine that goes on to the same end, byte
//!   for byte, and each save's round trip exact; every snapshot D4SN version 3. The same on Linux is not run here;
//! - `lle_runs liveness` (long tier, 5.2 G steps a build): 200 guest seconds with no reset (`0x09` or any other), no
//!   DSP stop, the phone powered at every checkpoint, and a `PN_ALIVE` probe (resource `0xDA`) from the MCU answered by
//!   the DSP's d2m record on the same resource. Watchdog starvations are printed, not checked (`lle_soak` checks them).
//!   A build whose MCU sends no probe in the 200 s has the probe clause open, pinned as measured in its row
//!   ([`LleRuns::probe`]) with its reason; no build has one open.
//!
//! The long trials record the STI trace too. `c55x_replay.rs`'s `replay machine` replays this machine's DSP on the
//! reference. The trials print counts, steps, addresses and hashes; the dies are read at run time, never kept.

#![allow(clippy::print_stderr)]

use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_tests::dsp_trace;

use dsp_trace::machine;
use ngfxe_assembly::{Assembled, BasicRunner};
use ngfxe_cpu_c55x::C55xBus;
use ngfxe_emu_core::{Node, Origin};
use ngfxe_emu_machine::RunStop;
use ngfxe_emu_state::d4sn;
use ngfxe_ip_upp::lle::port_of;
use ngfxe_ip_upp::sti::trace::StiDecoder;
use ngfxe_ip_upp::sti::{self, STI_BASE, STI_NREGS, STIDOAR, STIDODR};
use ngfxe_mdi as mdi;
use ngfxe_mdi::mdit::{self, Header, Mode};
use ngfxe_mdi::msg::res;
use ngfxe_mdi::transcript::Dir;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::builds::upp::{LleRuns, Probe};
use ngfxe_tests::fail;
use ngfxe_tests::read_image;
use ngfxe_tests::rig::{runner, snapshot, upp};
use ngfxe_tests::sha16;
use ngfxe_tests::soak::S200;

/// A build with where its runs go (`ngfxe_tests::builds::upp::LleRuns`).
type Build = ngfxe_tests::With<LleRuns>;

/// The tested LLE builds on which these runs were measured.
fn builds() -> Vec<Build> {
    ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .having(|f| f.lle_runs.as_ref())
}

/// Determinism's budget: 15.4 s of phone time.
const BUDGET: u64 = 400_000_000;
/// Liveness's budget, 200 guest seconds: the 28.2 s silent window and three 56.4 s probe periods.
const LIVENESS_BUDGET: u64 = S200;
/// Steps between checkpoints of a run.
const CHUNK: u64 = 10_000_000;
/// The D4SN version of every machine but the HLE composition's (`MemoryMap::Hle`).
const D4SN_V3: u32 = 3;

/// Runs `a` from step `from` in chunks to `to` or the machine's stop.
fn run_to(a: &mut Assembled, r: &mut BasicRunner, from: u64, to: u64) -> RunStop {
    let mut at = from;
    loop {
        at = (at + CHUNK).min(to);
        let s = a.machine.run(r, at);
        if !matches!(s, RunStop::Reached) || at >= to {
            return s;
        }
    }
}

/// The machine's step.
fn steps(a: &mut Assembled) -> u64 {
    upp(a).fab().ctx().steps
}

/// The machine's STI side as the DSP left it: its register accesses by offset (reads, writes) and the decoder.
fn sti(a: &mut Assembled) -> Result<([u64; STI_NREGS as usize], [u64; STI_NREGS as usize], StiDecoder), Failed> {
    let l = upp(a)
        .fab()
        .devs()
        .resetpath()
        .sti
        .lle
        .as_deref()
        .ok_or_else(|| fail("STI has no DSP side in LLE mode"))?;
    Ok((l.n_rd, l.n_wr, l.dec.clone()))
}

/// The STI trace's record: what the DSP did to STI and what the decoder read, printed; the decoder's clause checked (a
/// message read if the DSP emitted one).
fn sti_record(build: &str, what: &str, a: &mut Assembled, c: &mut Checks) -> Result<StiDecoder, Failed> {
    let (rd, wr, dec) = sti(a)?;
    let at = steps(a);
    let (reads, writes): (u64, u64) = (rd.iter().sum(), wr.iter().sum());
    let (oar, odr) = ((STIDOAR >> 1) as usize, (STIDODR >> 1) as usize);
    eprintln!(
        "{build} {what}: to step {at} the DSP read STI's registers {reads} time(s) and wrote them {writes} time(s) \
         (by offset, reads {rd:?}, writes {wr:?}; STIDOAR {} write(s), STIDODR {}); the decoder: {} well-formed \
         message(s), {} empty, {} orphan word(s), {} truncated{}",
        wr[oar],
        wr[odr],
        dec.well_formed,
        dec.empty,
        dec.orphans,
        dec.truncated,
        if dec.open { " (one open)" } else { "" }
    );
    // whether the DSP emits a trace is recorded, not required
    if wr[oar] != 0 && wr[odr] != 0 {
        c.ok(
            "the DSP emitted a trace: the decoder read a well-formed message",
            dec.any() || (dec.open && dec.n != 0),
        )?;
    }
    Ok(dec)
}

/// A word written as the DSP writes it: its master, its I/O space, the RHEA dual view (`o = 2p`).
fn dsp_write(a: &mut Assembled, mcu: u32, v: u16) -> Result<(), Failed> {
    let port = port_of(mcu).ok_or_else(|| fail(format!("no DSP port for 0x{mcu:08X}")))?;
    C55xBus::io_write(upp(a).fab_mut(), port, v, Origin::default()).map_err(|e| fail(format!("{e:?}")))
}

/// `lle_runs sti`: the record from power-on to `sti_to`, then the decoder's negative control.
fn sti_trial(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let mut a = machine(&image).map_err(fail)?;
    let mut r = runner();
    let stop = run_to(&mut a, &mut r, 0, b.sti_to);
    c.eq("the run reaches its budget", format!("{stop:?}"), "Reached".to_owned())?;
    c.ok(
        "past the DSP's boot and the device sync: the first RX window open",
        upp(&mut a).fab().devs().lle().is_some_and(|l| l.mfi.rx.windows != 0),
    )?;
    let before = sti_record(b.name, "lle_runs sti", &mut a, c)?;
    // the negative control: an orphan word, an address with no word, then a well-formed message of two words
    let (oar, odr) = (STI_BASE + STIDOAR, STI_BASE + STIDODR);
    if !before.open {
        dsp_write(&mut a, odr, 0x0A5A)?;
    }
    dsp_write(&mut a, oar, 0x0101)?;
    dsp_write(&mut a, oar, 0x0202)?;
    dsp_write(&mut a, odr, 0x1111)?;
    dsp_write(&mut a, odr, 0x2222)?;
    {
        let f = upp(&mut a).fab_mut();
        let (d, cx) = f.devs_and_ctx_mut();
        d.resetpath_mut().sti.flush_trace(&mut cx.fx);
    }
    let (_, _, after) = sti(&mut a)?;
    let d = |x: u64, y: u64| x - y;
    eprintln!(
        "{}: the negative control on the machine's path -- {} orphan(s), {} empty, {} well-formed message(s) more",
        b.name,
        d(after.orphans, before.orphans),
        d(after.empty, before.empty),
        d(after.well_formed, before.well_formed)
    );
    c.eq(
        "a word with no address: an orphan, malformed",
        d(after.orphans, before.orphans),
        u64::from(!before.open),
    )?;
    c.eq(
        "an address with no word: empty, malformed",
        d(after.empty, before.empty),
        1,
    )?;
    c.eq(
        "the well-formed message read as one (and nothing malformed read as one)",
        d(after.well_formed, before.well_formed),
        1 + u64::from(before.open),
    )?;
    c.ok("the decoder reads a well-formed message", after.any())?;
    // the lines the machine printed for them (the decoder's first STI_PRINTED closings)
    let mut lines = Vec::new();
    upp(&mut a).take_diags(&mut lines);
    let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
    if after.well_formed + after.empty + after.orphans <= sti::STI_PRINTED {
        c.ok(
            "its closing printed: the message's address and words",
            text.iter().any(|l| l.contains("STI  dsp trace 0x0202 [2] 1111 2222")),
        )?;
    }
    Ok(())
}

/// A save: its step and bytes.
struct Save {
    at: u64,
    bytes: Vec<u8>,
}

/// `lle_runs determinism`.
fn determinism_trial(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    // the first run: saved at the three points on its way
    let mut x = machine(&image).map_err(fail)?;
    let mut rx = runner();
    let mut saves = Vec::new();
    let mut at = 0;
    for p in b.saves {
        let s = run_to(&mut x, &mut rx, at, p);
        c.eq(
            &format!("the first run reaches save point {p}"),
            (format!("{s:?}"), steps(&mut x)),
            ("Reached".to_owned(), p),
        )?;
        let bytes = snapshot(&mut x)?;
        c.eq(
            &format!("the save at {p} is D4SN version 3"),
            d4sn::version_of(&bytes),
            Some(D4SN_V3),
        )?;
        saves.push(Save { at: p, bytes });
        at = p;
    }
    let sx = run_to(&mut x, &mut rx, at, BUDGET);
    let end = steps(&mut x);
    let idx = x.id;
    let fx = x.machine.snapshot(idx).map_err(fail)?;
    let _ = sti_record(b.name, "lle_runs determinism (the whole run)", &mut x, c)?;
    // the second run, straight
    let mut y = machine(&image).map_err(fail)?;
    let mut ry = runner();
    let sy = run_to(&mut y, &mut ry, 0, BUDGET);
    let idy = y.id;
    let fy = y.machine.snapshot(idy).map_err(fail)?;
    eprintln!(
        "{}: the run ends at step {end} ({sx:?}); the end's D4SN v{} {} bytes, sha256 {}; the second run's {}",
        b.name,
        d4sn::version_of(&fx).unwrap_or(0),
        fx.len(),
        sha16(&fx),
        sha16(&fy)
    );
    c.eq(
        "two runs end alike",
        (format!("{sy:?}"), steps(&mut y)),
        (format!("{sx:?}"), end),
    )?;
    c.eq("the end is D4SN version 3", d4sn::version_of(&fx), Some(D4SN_V3))?;
    c.ok("two runs byte-identical at the end", fx == fy)?;
    // each save: its round trip, then on to the end
    for s in &saves {
        let mut z = machine(&image).map_err(fail)?;
        let idz = z.id;
        z.machine
            .restore(&s.bytes, &idz, &format!("the save at {}", s.at))
            .map_err(|e| fail(format!("{e:?}")))?;
        let again = z.machine.snapshot(idz).map_err(fail)?;
        eprintln!(
            "{}: the save at step {}: {} bytes, sha256 {}; restored and saved again: {}",
            b.name,
            s.at,
            s.bytes.len(),
            sha16(&s.bytes),
            sha16(&again)
        );
        c.ok(&format!("the save at {}: its round trip exact", s.at), again == s.bytes)?;
        let mut rz = runner();
        let sz = run_to(&mut z, &mut rz, s.at, BUDGET);
        let fz = z.machine.snapshot(idz).map_err(fail)?;
        c.eq(
            &format!("restored at {}, the run ends alike", s.at),
            (format!("{sz:?}"), steps(&mut z)),
            (format!("{sx:?}"), end),
        )?;
        c.ok(&format!("restored at {}, byte-identical at the end", s.at), fz == fx)?;
    }
    Ok(())
}

/// `lle_runs liveness`.
fn liveness_trial(b: Build, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(b.name)?;
    let mut a = machine(&image).map_err(fail)?;
    upp(&mut a).record_mdi_transcript(&Header {
        mode: Mode::Lle,
        firmware: 0,
    });
    let mut r = runner();
    let mut bytes = Vec::new();
    let mut unpowered = 0u64;
    let mut at = 0;
    // the STI trace over the 200 s: the checkpoints between which the DSP wrote STI's address or data register
    let (oar, odr) = ((STIDOAR >> 1) as usize, (STIDODR >> 1) as usize);
    let mut sti_seen = (0u64, 0u64);
    let mut sti_windows: Vec<(u64, u64, u64, u64)> = Vec::new();
    let stop = loop {
        let from = at;
        at = (at + CHUNK).min(LIVENESS_BUDGET);
        let s = a.machine.run(&mut r, at);
        let (_, wr, _) = sti(&mut a)?;
        if (wr[oar], wr[odr]) != sti_seen {
            sti_windows.push((from, at, wr[oar] - sti_seen.0, wr[odr] - sti_seen.1));
            sti_seen = (wr[oar], wr[odr]);
        }
        let n = upp(&mut a);
        let _ = n.drain_mdi_transcript(|x| bytes.extend_from_slice(x));
        if !n.fab().power().on {
            unpowered += 1;
        }
        if !matches!(s, RunStop::Reached) || at >= LIVENESS_BUDGET {
            break s;
        }
    };
    let steps = steps(&mut a);
    let n = upp(&mut a);
    let starved = n.fab().devs().uem().n_wd_starvations;
    let dsp_stop = n.lle().and_then(|l| l.last_stop.clone());
    let reset = r
        .lines
        .iter()
        .map(|l| l.text.as_str())
        .find(|t| t.starts_with("RESET"))
        .map(str::to_owned);
    let (_, t) = mdit::decode(&bytes).map_err(|e| fail(format!("{e:?}")))?;
    let alive = |dir: Dir| {
        t.records()
            .filter(|x| x.dir == dir && x.as_entry().resource() == res::PN_ALIVE)
            .map(|x| x.at)
            .collect::<Vec<u64>>()
    };
    let (probes, answers) = (alive(Dir::M2d), alive(Dir::D2m));
    let answered = probes.iter().filter(|p| answers.iter().any(|a| a > *p)).count();
    // the PN_ALIVE records' headers, never the payload
    let headers: Vec<String> = t
        .records()
        .filter(|x| x.as_entry().resource() == res::PN_ALIVE)
        .map(|x| {
            let e = x.as_entry();
            format!(
                "{} @{} {:02X}/{:02X} {} byte(s)",
                x.dir.name(),
                x.at,
                e.resource(),
                e.msg_id(),
                x.bytes.len()
            )
        })
        .collect();
    eprintln!("{} lle_runs liveness: the PN_ALIVE records {headers:?}", b.name);
    // the records each way by resource, and the rings' cursors at the end
    let by_resource = |dir: Dir| {
        let mut m: std::collections::BTreeMap<u8, u64> = std::collections::BTreeMap::new();
        for x in t.records().filter(|x| x.dir == dir) {
            *m.entry(x.as_entry().resource()).or_default() += 1;
        }
        m.iter()
            .map(|(r, n)| format!("{r:02X}x{n}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let ram = n.fab().stores().bytes(n.fab().ids().mdi);
    let cursor = |addr| mdi::rd16(ram, mdi::MACHINE_MASK, addr);
    eprintln!(
        "{} lle_runs liveness: the records by resource -- m2d (taken by the DSP): {}; d2m (posted): {}; the cursors at the \
         end: m2d head {} tail {}, d2m head {} tail {}",
        b.name,
        by_resource(Dir::M2d),
        by_resource(Dir::D2m),
        cursor(mdi::M2D_HEAD),
        cursor(mdi::M2D_TAIL),
        cursor(mdi::D2M_HEAD),
        cursor(mdi::D2M_TAIL),
    );
    eprintln!(
        "{} lle_runs liveness: to step {steps} ({stop:?}){}{}; PN_ALIVE probes (m2d) {} at {:?}, the DSP's (d2m) {} at {:?}, \
         {answered} probe(s) answered; the watchdog's starvations {starved}; unpowered at {unpowered} checkpoint(s)",
        b.name,
        reset.as_deref().map_or_else(String::new, |x| format!(": {x}")),
        dsp_stop
            .as_deref()
            .map_or_else(String::new, |x| format!("; the DSP stopped: {x}")),
        probes.len(),
        &probes[..probes.len().min(4)],
        answers.len(),
        &answers[..answers.len().min(4)],
    );
    // the STI trace over the 200 s: the record and its clause, the windows the DSP wrote STI in with the MDI's records
    // there, and the machine's lines for the messages (address and word count)
    let _ = sti_record(b.name, "lle_runs liveness (the 200 s)", &mut a, c)?;
    for (from, to, n_oar, n_odr) in &sti_windows {
        let mdi: Vec<String> = t
            .records()
            .filter(|x| x.at >= *from && x.at < *to)
            .take(12)
            .map(|x| {
                let e = x.as_entry();
                format!("{} {:02X}/{:02X}@{}", x.dir.name(), e.resource(), e.msg_id(), x.at)
            })
            .collect();
        eprintln!(
            "{} lle_runs liveness: STI written between steps {from} and {to}: STIDOAR {n_oar}, STIDODR {n_odr}; the MDI's \
             records there {mdi:?}",
            b.name
        );
    }
    let mut diags = Vec::new();
    upp(&mut a).take_diags(&mut diags);
    let sti_lines: Vec<String> = r
        .lines
        .iter()
        .map(|l| l.text.clone())
        .chain(diags.iter().map(ToString::to_string))
        .filter(|l| l.starts_with("STI"))
        .map(|l| match l.find(']') {
            Some(i) => l[..=i].to_owned(),
            None => l,
        })
        .collect();
    eprintln!(
        "{} lle_runs liveness: the machine's STI lines (address [words]) {sti_lines:?}",
        b.name
    );
    c.eq("no reset in 200 guest seconds", reset, None)?;
    c.eq("no DSP stop", dsp_stop, None)?;
    c.eq(
        "the run reaches 200 guest seconds",
        (format!("{stop:?}"), steps),
        ("Reached".to_owned(), LIVENESS_BUDGET),
    )?;
    c.eq("powered throughout", unpowered, 0)?;
    match b.probe {
        Probe::Answered => c.ok("a PN_ALIVE probe answered by the DSP's code", answered > 0),
        Probe::Open(why) => {
            // the open clause, pinned as measured: what keeps the MCU from probing, counted
            let midi = t
                .records()
                .filter(|x| x.dir == Dir::M2d && x.as_entry().resource() == res::DSP_MIDI)
                .count();
            eprintln!(
                "{} lle_runs liveness: the probe clause is open, pinned: {why}; the MIDI player's m2d records (E9) {midi}",
                b.name
            );
            c.eq(
                "the open clause as pinned: no PN_ALIVE probe in 200 s (a probe moves the pin)",
                probes.len(),
                0,
            )
        }
    }
}

/// A trial of a build.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sti,
    Determinism,
    Liveness,
}

fn main() {
    let mut trials = Vec::new();
    for b in builds() {
        for (kind, what) in [
            (
                Kind::Sti,
                "lle_runs sti: the DSP's STI trace from power-on past the first band scan, recorded; the decoder's negative \
                 control on the machine's path",
            ),
            (
                Kind::Determinism,
                "lle_runs determinism: two runs to 400 M steps or the DSP's stop byte-identical; three saves go on \
                 identically; the round trip exact",
            ),
            (
                Kind::Liveness,
                "lle_runs liveness: 200 guest seconds, no reset, a PN_ALIVE answered by the DSP (or the build's open clause)",
            ),
        ] {
            let name = format!("{what} {}", b.name);
            trials.push(trial::on_die(&name, b.name, kind != Kind::Sti, move |c| {
                match kind {
                    Kind::Sti => sti_trial(b, c)?,
                    Kind::Determinism => determinism_trial(b, c)?,
                    Kind::Liveness => liveness_trial(b, c)?,
                }
                Ok(())
            }));
        }
    }
    trial::run_within_jobs(trials);
}
