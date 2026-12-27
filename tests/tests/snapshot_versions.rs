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
//! A section a snapshot may lack (`SectionDecl::or_absent`): the same phone, idle, saved without the subscriber's
//! services and restored with them (`--net services=on`), goes on as without them, and they are a new network's. A
//! snapshot with `net.services` 1, whose held message had fewer kinds in the same octet, goes on as one with its own.
//!
//! Firmware trials of the default tier, a loud skip without the die; each run is `ngfxe run` in a new process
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

/// `snap` with the version of `section` written as `version`: the four bytes before its payload's length.
fn with_version(snap: &[u8], section: &str, version: u32) -> Result<Vec<u8>, Failed> {
    let f = File::parse(snap, "a run's snapshot").map_err(|e| fail(e.why))?;
    let s = f
        .section(section)
        .ok_or_else(|| fail(format!("the snapshot has no section {section}")))?;
    let at = usize::try_from(s.start).map_err(fail)? - 12;
    let mut out = snap.to_vec();
    out[at..at + 4].copy_from_slice(&version.to_le_bytes());
    let check = File::parse(&out, "the rewritten snapshot").map_err(|e| fail(e.why))?;
    if check.section(section).map(|s| s.version) != Some(version) {
        return Err(fail(format!("{section}'s version was not written as {version}")));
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
            Some(v) => with_version(&at, SECTION, v)?,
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
    std::fs::write(&p, with_version(&at, SECTION, BEFORE - 1)?).map_err(fail)?;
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

/// The idle phone's snapshot, and how far both runs from it go on.
const IDLE: u64 = 780_000_000;
const ON: u64 = 52_000_000;
/// The sections a snapshot may lack: the subscriber's services, and the position requests beside them.
const SERVICES: [&str; 2] = ["net.services", "net.position"];

/// A run of the die for `steps` with `more`; its last snapshot.
fn saved(die: &Path, w: &Path, tag: &str, steps: u64, more: &[&str], c: &mut Checks) -> Result<Vec<u8>, Failed> {
    let snap = w.join(format!("{tag}.snap"));
    let mut a: Vec<String> = ["run", "--dsp", "lle", "--flash"].map(str::to_owned).into();
    a.extend([die.display().to_string(), "--steps".to_owned(), steps.to_string()]);
    a.extend(["--snapshot-out".to_owned(), snap.display().to_string()]);
    a.extend(more.iter().map(|x| (*x).to_owned()));
    let (code, _) = run(&a, &w.join(format!("{tag}.log")))?;
    c.eq(&format!("the run {tag}: its exit"), code, 0)?;
    std::fs::read(&snap).map_err(fail)
}

/// Each section of the snapshot `bytes` with its version and payload, in order.
fn sections(bytes: &[u8]) -> Result<Vec<(String, u32, Vec<u8>)>, Failed> {
    let f = File::parse(bytes, "a run's snapshot").map_err(|e| fail(e.why))?;
    Ok((f.sections.iter())
        .map(|s| (s.name.clone(), s.version, f.payload(s).to_vec()))
        .collect())
}

fn without_services(die: &Path, c: &mut Checks) -> Result<(), Failed> {
    let work = TempDir::new("trial-snapshot-services").map_err(Failed::from)?;
    let w = work.path();
    const WITH: [&str; 2] = ["--net", "services=on"];
    let idle = saved(die, w, "idle", IDLE, &[], c)?;
    let lacks = sections(&idle)?.iter().all(|s| !SERVICES.contains(&s.0.as_str()));
    c.ok("the snapshot of a run without them has no section of theirs", lacks)?;
    let from = w.join("idle.snap").display().to_string();
    let from = ["--snapshot-in", from.as_str()];
    let without = sections(&saved(die, w, "without", ON, &from, c)?)?;
    let mut with = sections(&saved(die, w, "with", ON, &[&from[..], &WITH].concat(), c)?)?;
    let mut services = Vec::new();
    for name in SERVICES {
        let at = (with.iter().position(|s| s.0 == name))
            .ok_or_else(|| fail(format!("the run with them saved no section {name}")))?;
        services.push(with.remove(at));
    }
    let names = |v: &[(String, u32, Vec<u8>)]| v.iter().map(|s| (s.0.clone(), s.1)).collect::<Vec<_>>();
    c.eq("the other sections", names(&with), names(&without))?;
    for (a, b) in with.iter().zip(&without) {
        c.ok(&format!("{} as without them", a.0), a.2 == b.2)?;
    }
    let new = sections(&saved(die, w, "new", 1_000_000, &WITH, c)?)?;
    for s in &services {
        c.ok(&format!("{} is a new network's", s.0), new.contains(s))?;
    }
    // the services' version before their own, whose bytes they read
    let new = w.join("new.snap");
    let earlier = w.join("earlier.snap");
    let bytes = std::fs::read(&new).map_err(fail)?;
    std::fs::write(&earlier, with_version(&bytes, SERVICES[0], 1)?).map_err(fail)?;
    let mut ends = Vec::new();
    for (tag, from) in [("on", &new), ("on-earlier", &earlier)] {
        let from = from.display().to_string();
        let args = [&["--snapshot-in", from.as_str()][..], &WITH].concat();
        ends.push(saved(die, w, tag, 1_000_000, &args, c)?);
    }
    c.ok(
        &format!("a snapshot with {} 1 goes on as with their own", SERVICES[0]),
        ends[0] == ends[1],
    )?;
    work.finish(Ok(()))
}

fn main() {
    cli_runs::serve();
    let name = format!("snapshot versions: {SECTION} {BEFORE} read as its own on {BUILD} in a call");
    let t = trial::on_die(&name, BUILD, false, |c| {
        let die = ngfxe_tests::die(BUILD).ok_or_else(|| fail("the die vanished"))?;
        trial(&die, c)
    });
    let name = format!(
        "snapshot versions: one without {} restores with it on {BUILD}, idle",
        SERVICES[0]
    );
    let s = trial::on_die(&name, BUILD, false, |c| {
        let die = ngfxe_tests::die(BUILD).ok_or_else(|| fail("the die vanished"))?;
        without_services(&die, c)
    });
    trial::run_within_jobs(vec![t, s]);
}
