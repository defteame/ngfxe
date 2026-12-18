// SPDX-License-Identifier: MPL-2.0

//! The Rust schema writer against the recorded layout: at the 16 points of the boot that `ngfxe-ab`'s boot leg
//! snapshots (`ngfxe_parity::ab::boot_points`, 25 M to 400 M steps) on the tested builds, the rows the schema writer
//! makes (`Session::schema`) are the recorded layout's. The golden (`tests/golden/schema/boot-layout.tsv`) holds per
//! build and point the section and row counts and the first 16 hex digits of the SHA-256 of `Schema::layout`.
//!
//! At each point the schema's file is the point's `--snapshot-at` snapshot, its rows tile it (`schema::check`) and
//! every layout row is named. `NGFXE_TRIAL_RECORD` re-records the golden (a golden move names each layout it moves
//! old → new). An absent die is skipped loudly.
//!
//! The golden matched the reference implementation's schema recorder on each build's r3 die (96 point snapshots,
//! 597,329 rows); sections whose version moved since are re-recorded here. Not compared: the recorder's rows that save
//! nothing (`skip`, `unused`, `cover`), its call-site columns (`where`, `func`, `nth`), a fact's `cbytes` (8 here) and
//! the notes of naming rows.

#![allow(clippy::print_stderr)]

use std::collections::BTreeMap;

use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::payload::SnapshotCause;
use ngfxe_emu_session::{GuestDuration, RunStop, Session, SessionInputs};
use ngfxe_emu_state::d4sn;
use ngfxe_emu_state::schema;
use ngfxe_parity::ab::{BOOT_STEPS, boot_points};
use ngfxe_testkit::golden;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_tests::fail;

const GOLDEN: &str = include_str!("../golden/schema/boot-layout.tsv");
const RECORD: &str = "boot-layout.tsv";

/// The boot leg's session on `die` (`ngfxe-ab`'s `run --flash DIE --steps N --snapshot-at …`, and the built-in
/// landmark set `ngfxe run` resolves).
fn open(die: &std::path::Path, points: &[u64]) -> Result<Session, Failed> {
    let pts: Vec<String> = points.iter().map(u64::to_string).collect();
    let image = std::fs::read(die).map_err(fail)?;
    let mut args = vec![
        "ngfxe run".to_owned(),
        "--flash".to_owned(),
        die.display().to_string(),
        "--steps".to_owned(),
        (BOOT_STEPS + 1).to_string(),
        "--snapshot-at".to_owned(),
        pts.join(","),
        // the session names its point files after it and writes none: the frontend would
        "--snapshot-out".to_owned(),
        "s.snap".to_owned(),
    ];
    // a die whose MCU lays its DSP's program into the shared banks (the later DSP head, the 2300's) runs on the one
    // fabric: the stand-in's map holds no banks, and its MCU stops at its first write to them
    if ngfxe_fw_mcu::dsp::late::list_of(&image).is_some() {
        args.extend(["--dsp".to_owned(), "lle".to_owned()]);
    }
    let o = ngfxe_args::native::parse_run(args).map_err(|e| fail(format!("the boot leg's options: {e}")))?;
    let mut inputs = SessionInputs {
        image: Some(Ok(image)),
        builtin_signatures: true,
        ..SessionInputs::default()
    };
    ngfxe_tests::session::lay_beside(&o, &mut inputs);
    Session::open(o, inputs).map_err(|e| fail(format!("the session does not open: {:?}", e.lines)))
}

fn boot(build: &'static str, c: &mut Checks) -> Result<(), Failed> {
    let die = ngfxe_testkit::corpus::die_or_why(build).map_err(fail)?;
    let points = boot_points(BOOT_STEPS);
    let mut s = open(&die, &points)?;
    let want = golden::rows(GOLDEN, build, "");
    let mut taken: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    let mut schemas: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
    let mut events = Vec::new();
    let mut drain = |s: &mut Session, taken: &mut BTreeMap<u64, Vec<u8>>| {
        events.clear();
        s.drain_events(&mut events);
        for e in events.drain(..) {
            if let Event::Snapshot(t) = e
                && matches!(t.cause, SnapshotCause::Point(_))
            {
                taken.insert(t.step, t.bytes);
            }
        }
    };
    for &p in &points {
        while s.steps() < p {
            let stop = s.run(GuestDuration::Steps(p - s.steps()));
            drain(&mut s, &mut taken);
            if stop != RunStop::Budget {
                return Err(fail(format!(
                    "{build}: the boot stopped at step {}: {stop:?}",
                    s.steps()
                )));
            }
        }
        let (file, sch) = s.schema().map_err(|e| fail(format!("{build} step {p}: {e}")))?;
        let snap = d4sn::File::parse(&file, "the schema's file").map_err(|e| fail(e.why))?;
        c.eq(
            &format!("step {p}: the rows tile the file"),
            schema::check(&snap, &sch, 8),
            Vec::new(),
        )?;
        let unnamed: Vec<String> = sch
            .rows()
            .iter()
            .filter(|r| r.in_layout() && r.name.is_empty())
            .take(4)
            .map(|r| format!("{}+{} ({})", r.section, r.offset, r.kind))
            .collect();
        c.eq(&format!("step {p}: every row named"), unnamed, Vec::new())?;
        let layout = sch.layout();
        let sections = sch.sections().count();
        let rows = layout.lines().count();
        let got = format!("sections {sections} rows {rows} layout {}", ngfxe_tests::sha16(&layout));
        if golden::recording() {
            golden::record_line(RECORD, &format!("{build}\ts-{p}\t{got}")).map_err(fail)?;
        } else {
            c.eq(
                &format!("step {p}: the layout"),
                Some(&got),
                want.get(&format!("s-{p}")),
            )?;
        }
        schemas.insert(p, file);
    }
    // the point snapshots the run took: the schemas' files, byte for byte
    let _ = s.run(GuestDuration::Steps(1));
    drain(&mut s, &mut taken);
    for (p, file) in &schemas {
        c.ok(
            &format!("step {p}: the --snapshot-at snapshot is the schema's file"),
            taken.get(p) == Some(file),
        )?;
    }
    if !golden::recording() {
        c.eq("the golden's points", want.len(), points.len())?;
    }
    eprintln!(
        "schema_rows {build}: {} points, each layout the recorded one (golden), each file the --snapshot-at snapshot",
        points.len()
    );
    Ok(())
}

fn main() {
    // Keep the recorded selection. The session opens with the board's default DSP, the stand-in, so only the builds it
    // covers: the first DSP generation's (a die with the later DSP head opens on its own code, `open`)
    let trials: Vec<Trial> = ngfxe_tests::builds()
        .trialled()
        .selected()
        .first_dsp_generation()
        .ids()
        .into_iter()
        .map(|build| {
            let name = format!("schema rows: the boot's 16 points on {build}");
            trial::on_die(&name, build, false, move |c| boot(build, c))
        })
        .collect();
    trial::run_within_jobs(trials);
}
