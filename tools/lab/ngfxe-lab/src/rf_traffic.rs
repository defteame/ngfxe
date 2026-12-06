// SPDX-License-Identifier: MPL-2.0

//! The RF front end's register traffic on the tested LLE builds' dies, a **measurement**: what the DSP's code (and the
//! MCU's, where it reaches the same wires) writes and reads on the way to the RF die and the UEM. Run by hand:
//! `cargo run --release -p ngfxe-lab -- rf-traffic [FILTER]`.
//!
//! The machine is the trials' rig's (`--dsp lle --net off --wdt-permissive`, the MCU's unmodified boot, agent 1 unheld
//! behind the rings' gate), run with the DR4T trace open by the rig `rf`, which keeps every access the DSP makes to
//! **SCU** (the RF bus's master), **MFI** (its SIO-A link to the companion — DBUS —, its FSM programs, its TX side) and
//! **the CTSI's timing strobes** (the TX window, the GenIO strobes, the PA bias, the MFI's clocks, `CTSITASTR`, the RX
//! window and `CTSISCSBFTCR`, the serial unit's burst compare) and its RX/TX control, and every access either master
//! makes to PUP's GenIO registers (the RF die's reset is a GenIO line). It prints, per build, public only: each
//! register's reads and writes by master, the steps of the first and last, the shapes of the values written (how many
//! distinct, the bits ever set, the bits always set — never a value); each serial unit's transfers by register,
//! direction and length with their data's shape; and the GenIO lines the writes move. **What the runs show is the
//! measurement's finding: printed, not asserted.**
//!
//! `NGFXE_RF_BUDGET_A` and `NGFXE_RF_BUDGET_B` (steps) narrow each run; the lab's `NGFXE_LAB_BUILDS` (a comma list)
//! names the builds in place of the tested LLE builds.
//! `NGFXE_RF_DUMP`, a directory **outside the tree**, receives each build's kept records (`<build>.tsv`: step, master,
//! pc, address, block, register, direction, value) for a reader's own analysis — they carry values the firmware
//! computes and loads: never commit them.
//!
//! **With the network on** (the transmit side): `NGFXE_RF_NET` = `none` or `upp8m` runs
//! the ladder's machine instead (`Rig::on_air`: the default cell, the DSP's timing with no wait states or LLE mode's
//! own), so the runs reach the access request and the DSP's access procedure (`IDLE_RA` at 129.7 M steps on family B,
//! 141.9 M and 154.2 M on family A with no wait states). The kept blocks include CODER, RxM and the `0x06011000` block
//! too, which the receive path at the noise floor never reaches; the MDI dialogue's message ids are printed beside the
//! registers (the access request `F0/0C`, the DSP's `RA_INFO`).

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Write as _;

use ngfxe_bts::AirConfig;
use ngfxe_ip_upp::pup;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_node_upp::lle::one_fabric::DspTiming;
use ngfxe_node_upp::masters::DSP;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, say};
use ngfxe_tests::builds::upp::ProgramFamily;
use ngfxe_tests::fail;
use ngfxe_tests::knob;
use ngfxe_tests::read_image;
use ngfxe_tests::rf::{Kept, UNITS, classify, run_traced, transfers};
use ngfxe_tests::rig::{self, Keeping, Rig, upp};

/// Family A's budget: its search, its first band scan (answered at 115.7 M on 04.08) and one whole pass of its second
/// (PCS1900, to 125.9 M on 04.08, 129.6 M on 06.34).
const BUDGET_A: u64 = 130_000_000;
/// Family B's budget: its first band scans (the first RX window at 11.6 M steps).
const BUDGET_B: u64 = 60_000_000;

/// A register's accesses and the shape of the values written: `[reads, writes]` by master (the MCU's, the DSP's), the
/// first and last step, the distinct values written, the bits ever set and always set.
#[derive(Default, Debug)]
struct Shape {
    counts: [[u64; 2]; 2],
    first: Option<u64>,
    last: u64,
    values: BTreeMap<u32, u64>,
    or: u32,
    and: Option<u32>,
    pcs: BTreeMap<u32, u64>,
}

impl Shape {
    fn add(&mut self, k: &Kept) {
        let m = usize::from(k.master == DSP.0);
        self.counts[m][usize::from(k.write)] += 1;
        self.first.get_or_insert(k.step);
        self.last = k.step;
        *self.pcs.entry(k.pc).or_default() += 1;
        if k.write {
            *self.values.entry(k.value & 0xFFFF).or_default() += 1;
            self.or |= k.value & 0xFFFF;
            self.and = Some(self.and.map_or(k.value & 0xFFFF, |a| a & k.value));
        }
    }
}

/// A register's transfers on a unit: the count, the first and last step, the data's shape (distinct values, bits ever
/// set, bits always set) — never a value.
#[derive(Default, Debug)]
struct Traffic {
    n: u64,
    first: u64,
    last: u64,
    values: BTreeMap<u32, u64>,
    or: u32,
    and: Option<u32>,
    answered: u64,
}

/// The GenIO lines a PUP write moves: the set and clear registers' bits, by bank (`pup`'s layout), as `set`/`clear`
/// lines — public (pin numbers).
fn genio_lines(k: &Kept) -> Option<(bool, Vec<u32>)> {
    let off = (k.addr & !1) - pup::BASE;
    let (bank, set) = match off {
        pup::PSR1 => (0, true),
        pup::PCR1 => (0, false),
        pup::PSR2 => (1, true),
        pup::PCR2 => (1, false),
        pup::PSR3 => (2, true),
        pup::PCR3 => (2, false),
        _ => return None,
    };
    let v = k.value & 0xFFFF;
    Some((
        set,
        (0..16).filter(|b| v & (1 << b) != 0).map(|b| bank * 16 + b).collect(),
    ))
}

fn one_run(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    // family A's budget or family B's, by the build's DSP program (the trials' build table)
    let family_a = ngfxe_tests::builds()
        .get(build)
        .and_then(|b| b.upp())
        .is_some_and(|f| f.program == Some(ProgramFamily::A));
    let budget = if family_a {
        knob::budget("NGFXE_RF_BUDGET_A", BUDGET_A)
    } else {
        knob::budget("NGFXE_RF_BUDGET_B", BUDGET_B)
    };
    let mut a = match std::env::var("NGFXE_RF_NET").ok().as_deref() {
        None | Some("") => Rig {
            transcript: true,
            ..Rig::lle()
        }
        .machine(&image)?,
        Some("none") => Rig::on_air(AirConfig::default(), DspTiming::NONE).machine(&image)?,
        Some("upp8m") => Rig::on_air(AirConfig::default(), DspTiming::UPP8M).machine(&image)?,
        Some(o) => return Err(fail(format!("NGFXE_RF_NET: {o}? (none or upp8m)"))),
    };
    let mut r = Keeping::default();
    let t = run_traced(&mut a, &mut r, budget);
    let (stop, kept) = (t.stop, t.kept);
    let steps = upp(&mut a).fab().ctx().steps;
    // the private dump, outside the tree, for a reader's own analysis
    if let Some(dir) = std::env::var_os("NGFXE_RF_DUMP").filter(|v| !v.is_empty()) {
        let path = std::path::Path::new(&dir).join(format!("{build}.tsv"));
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path).map_err(fail)?);
        for k in &kept {
            let (blk, name) = classify(k.addr).unwrap_or(("?", String::new()));
            writeln!(
                f,
                "{}\t{}\t{:06X}\t{:08X}\t{blk}\t{name}\t{}\t{:04X}",
                k.step,
                k.master,
                k.pc,
                k.addr,
                if k.write { "w" } else { "r" },
                k.value & 0xFFFF
            )
            .map_err(fail)?;
        }
    }
    let mut out = format!(
        "{build}: {} DR4T record(s), {} kept; the run ended at step {steps} ({stop:?})",
        t.records,
        kept.len()
    );
    // per register, in block and offset order
    let mut shapes: BTreeMap<(u32, &'static str, String), Shape> = BTreeMap::new();
    for k in &kept {
        let (blk, name) = classify(k.addr).unwrap();
        shapes.entry((k.addr & !1, blk, name)).or_default().add(k);
    }
    let _ = write!(
        out,
        "\n  by register (reads/writes by the MCU, by the DSP; first..last step; values written: distinct, bits ever \
         set, bits always set; access sites):"
    );
    for ((addr, blk, name), s) in &shapes {
        let _ = write!(
            out,
            "\n    {blk:<4} {name:<14} 0x{addr:08X}  mcu r{} w{}  dsp r{} w{}  steps {}..{}",
            s.counts[0][0],
            s.counts[0][1],
            s.counts[1][0],
            s.counts[1][1],
            s.first.unwrap_or(0),
            s.last
        );
        if !s.values.is_empty() {
            let _ = write!(
                out,
                "  values: {} distinct, ever 0x{:04X}, always 0x{:04X}",
                s.values.len(),
                s.or,
                s.and.unwrap_or(0)
            );
        }
        let _ = write!(out, "  sites {}", s.pcs.len());
    }
    // the transfers, per unit: by register (the address register's bits 5-1), direction (bit 0) and length
    for u in &UNITS {
        let t = transfers(&kept, u);
        let (mut ar_or, mut ar_and) = (0u16, 0xFFFFu16);
        let mut by: BTreeMap<(u16, bool, u8), Traffic> = BTreeMap::new();
        for x in &t {
            ar_or |= x.ar & !0x3F;
            ar_and &= x.ar & !0x3F;
            let e = by.entry((u16::from(x.addr() >> 1), x.read(), x.bits())).or_default();
            if e.n == 0 {
                e.first = x.step;
            }
            e.n += 1;
            e.last = x.step;
            let d = if x.read() { x.answer.unwrap_or(0) } else { x.data };
            *e.values.entry(d).or_default() += 1;
            e.or |= d;
            e.and = Some(e.and.map_or(d, |a| a & d));
            e.answered += u64::from(x.answer.is_some());
        }
        let _ = write!(
            out,
            "\n  {}: {} transfer(s); the address register's bits above the address: ever 0x{ar_or:04X}, always \
             0x{:04X} (register, direction, bits: count, steps, the data's shape)",
            u.name,
            t.len(),
            if t.is_empty() { 0 } else { ar_and }
        );
        for ((reg, read, bits), e) in &by {
            let _ = write!(
                out,
                "\n    reg {reg:2} {} {bits:2} bit(s): x{:<5} steps {}..{}  data: {} distinct, ever 0x{:06X}, always \
                 0x{:06X}{}",
                if *read { "read " } else { "write" },
                e.n,
                e.first,
                e.last,
                e.values.len(),
                e.or,
                e.and.unwrap_or(0),
                if *read {
                    format!(", {} answered", e.answered)
                } else {
                    String::new()
                }
            );
        }
    }
    // the GenIO lines the writes move, by master
    let mut lines: BTreeMap<(u8, bool, u32), (u64, u64)> = BTreeMap::new();
    for k in kept
        .iter()
        .filter(|k| k.write && classify(k.addr).is_some_and(|(b, _)| b == "PUP"))
    {
        if let Some((set, pins)) = genio_lines(k) {
            for p in pins {
                let e = lines.entry((k.master, set, p)).or_insert((0, k.step));
                e.0 += 1;
            }
        }
    }
    let _ = write!(out, "\n  GenIO writes (master, set/clear, line: count, first step):");
    for ((m, set, p), (n, first)) in &lines {
        let _ = write!(
            out,
            " {} {} {p}: {n} @{first};",
            if *m == DSP.0 { "dsp" } else { "mcu" },
            if *set { "set" } else { "clr" }
        );
    }
    // the MDI dialogue beside it: per direction, resource and message id, the count and the first and last step — the
    // access request (`F0/0C`) and the DSP's `RA_INFO` (`3C/84`) among them
    let mut bytes = Vec::new();
    let _ = upp(&mut a).drain_mdi_transcript(|b| bytes.extend_from_slice(b));
    if let Ok((_, tr)) = ngfxe_mdi::mdit::decode(&bytes) {
        let mut ids: BTreeMap<(u8, u8, u8), (u64, u64, u64)> = BTreeMap::new();
        for r in tr.records() {
            let e = r.as_entry();
            let d = u8::from(r.dir == ngfxe_mdi::transcript::Dir::D2m);
            let x = ids.entry((d, e.resource(), e.msg_id())).or_insert((0, r.at, r.at));
            x.0 += 1;
            x.2 = r.at;
        }
        let _ = write!(
            out,
            "\n  the MDI dialogue (direction, resource/id: count, first..last step):"
        );
        for ((d, res, id), (n, first, last)) in &ids {
            let _ = write!(
                out,
                "\n    {} {res:02X}/{id:02X}: x{n} {first}..{last}",
                if *d == 1 { "d2m" } else { "m2d" }
            );
        }
    }
    say(&out);
    c.ok(
        "the trace kept the DSP's accesses",
        kept.iter().any(|k| k.master == DSP.0),
    )?;
    Ok(())
}

pub(crate) fn trials() -> Vec<Trial> {
    let mut trials = Vec::new();
    for build in crate::builds(rig::builds()) {
        let name = format!("rf-traffic {build}: the RF front end's register traffic (a measurement)");
        let b = build.clone();
        trials.push(trial::on_die(&name, &build, false, move |c| one_run(&b, c)));
    }
    trials
}
