// SPDX-License-Identifier: MPL-2.0

//! A section whose version was raised with the same bytes reads the version before it as its own
//! (`ngfxe_emu_core::section::Leaf::reading_from`): a snapshot written before loads, and the machine runs on from it as
//! from the same snapshot written now.
//!
//! On the 3220 (06.22, a released phone that runs the DSP's own code) in a call: run A takes a snapshot at [`AT`], 2 s
//! into the call, and runs on to [`END`]. That snapshot is then given to new processes three ways: as written (the
//! control), with `net.air`'s version written back to 3 (as 0.4.5 wrote it: its fields were not named yet, the bytes
//! the same), and with it written as 2 (which no build wrote with these bytes). The first two run on to [`END`] and end
//! in run A's snapshot byte for byte; the third is refused before any model loads, naming the section and both
//! versions.
//!
//! A firmware trial of the default tier, a loud skip without the die; each run is `ngfxe run` in a new process
//! (`cli_runs`).

use std::path::Path;

use ngfxe_emu_state::d4sn::File;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::cli_runs::{self, ngfxe};
use ngfxe_tests::fail;

/// The build: a released phone whose machine carries `net.air` (the DSP's own code and the cell's air).
const BUILD: &str = "rh37-v0622";
/// The call: rung at 30 s of the phone's time and answered (its send key) 3.8 s later.
const CALL: [&str; 4] = ["--call-in", "780M:5551234", "--keys", "880M:send"];
/// The snapshot's step, in the call, and the end of every run.
const AT: u64 = 932_000_000;
const END: u64 = 984_000_000;
/// The section and the version before its own whose bytes it reads.
const SECTION: &str = "net.air";
const BEFORE: u32 = 3;

/// `ngfxe run` with `args`; its exit code and stdout, its log kept beside the files.
fn run(args: &[String], log: &Path) -> Result<(i32, String), Failed> {
    let r = ngfxe(args, None).map_err(Failed::from)?;
    let _ = std::fs::write(log, format!("{}\n--- stderr ---\n{}", r.out, r.err));
    Ok((r.code, format!("{}\n{}", r.out, r.err)))
}

/// `snap` with the version of section [`SECTION`] written as `version`: the four bytes before its payload's length.
fn with_version(snap: &[u8], version: u32) -> Result<Vec<u8>, Failed> {
    let f = File::parse(snap, "run A's snapshot").map_err(|e| fail(e.why))?;
    let s = f
        .section(SECTION)
        .ok_or_else(|| fail(format!("run A's snapshot has no section {SECTION}")))?;
    let at = usize::try_from(s.start).map_err(fail)? - 12;
    let mut out = snap.to_vec();
    out[at..at + 4].copy_from_slice(&version.to_le_bytes());
    let check = File::parse(&out, "the rewritten snapshot").map_err(|e| fail(e.why))?;
    if check.section(SECTION).map(|s| s.version) != Some(version) {
        return Err(fail(format!("{SECTION}'s version was not written as {version}")));
    }
    Ok(out)
}

fn trial(die: &Path, c: &mut Checks) -> Result<(), Failed> {
    let work = TempDir::new("trial-snapshot-versions").map_err(Failed::from)?;
    let w = work.path();
    let s = |p: &Path| p.display().to_string();
    // every run's machine: the die, the DSP's own code, the call
    let mut base = vec![
        "run".to_owned(),
        "--flash".to_owned(),
        s(die),
        "--dsp".to_owned(),
        "lle".to_owned(),
    ];
    base.extend(CALL.iter().map(|x| (*x).to_owned()));
    let mut a = base.clone();
    a.extend([
        "--steps".to_owned(),
        END.to_string(),
        "--snapshot-at".to_owned(),
        AT.to_string(),
        "--snapshot-out".to_owned(),
        s(&w.join("a.snap")),
    ]);
    let (code, out) = run(&a, &w.join("a.log"))?;
    c.eq("run A's exit", code, 0)?;
    c.ok(
        "run A answered the call",
        out.contains("the phone answers: call active"),
    )?;
    let at = std::fs::read(w.join(format!("a-{AT}.snap"))).map_err(fail)?;
    let end = std::fs::read(w.join("a.snap")).map_err(fail)?;
    let f = File::parse(&at, "run A's snapshot").map_err(|e| fail(e.why))?;
    let own = f.section(SECTION).map(|s| s.version);
    c.ok(
        &format!("run A wrote {SECTION} at a version past {BEFORE} ({own:?})"),
        own.is_some_and(|v| v > BEFORE),
    )?;
    for (what, version) in [("as written", None), ("as 0.4.5 wrote it", Some(BEFORE))] {
        let snap = match version {
            Some(v) => with_version(&at, v)?,
            None => at.clone(),
        };
        let tag = what.replace(' ', "-").replace('.', "");
        let p = w.join(format!("{tag}.snap"));
        std::fs::write(&p, &snap).map_err(fail)?;
        let mut b = base.clone();
        b.extend([
            "--snapshot-in".to_owned(),
            s(&p),
            "--steps".to_owned(),
            (END - AT).to_string(),
            "--snapshot-out".to_owned(),
            s(&w.join(format!("{tag}-end.snap"))),
        ]);
        let (code, _) = run(&b, &w.join(format!("{tag}.log")))?;
        c.eq(&format!("the run from the snapshot {what}: its exit"), code, 0)?;
        let got = std::fs::read(w.join(format!("{tag}-end.snap"))).map_err(fail)?;
        c.ok(
            &format!("the run from the snapshot {what} ends in run A's snapshot byte for byte"),
            got == end,
        )?;
    }
    // a version it does not read: refused before any model loads, both versions named
    let p = w.join("older.snap");
    std::fs::write(&p, with_version(&at, BEFORE - 1)?).map_err(fail)?;
    let mut b = base.clone();
    b.extend(["--snapshot-in".to_owned(), s(&p), "--steps".to_owned(), "1M".to_owned()]);
    let (code, out) = run(&b, &w.join("older.log"))?;
    c.ok("the run from a version it does not read fails", code != 0)?;
    let why = format!(
        "'{SECTION}' was saved by version {} of its model; this build's is {}",
        BEFORE - 1,
        own.unwrap_or(0)
    );
    c.ok(&format!("and says so: {why}"), out.contains(&why))?;
    work.finish(Ok(()))
}

fn main() {
    cli_runs::serve();
    let name = format!("snapshot versions: {SECTION} {BEFORE} read as its own on {BUILD} in a call");
    let t = trial::on_die(&name, BUILD, false, |c| {
        let die = ngfxe_tests::die(BUILD).ok_or_else(|| fail("the die vanished"))?;
        trial(&die, c)
    });
    trial::run_within_jobs(vec![t]);
}
