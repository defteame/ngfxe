// SPDX-License-Identifier: MPL-2.0

//! The translators carried between sessions of one process, on the tested LLE builds' dies: a session runs the start of
//! the boot, waits for its makings (`Session::xlat_settle`) and gives up its translators (`Session::take_xlat_caches`);
//! a second session alike takes them (`SessionInputs::xlat_caches`) and runs to the same step as a third with none. The
//! two end on the same snapshot, the second ran blocks it did not make, and the MCU's asleep share reads once a guest
//! second has run.
//!
//! A store of the boot's blocks the same way: written by one session, its bytes taken by a new one (`stored`).
//!
//! An absent die is a loud skip (`NGFXE_CACHE/dies`, default `%LOCALAPPDATA%\ngfxe\dies`).

use std::time::{Duration, Instant};

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::payload::SnapshotCause;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs, XlatSlot, XlatStore};
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_tests::{fail, read_image};

/// The steps the first session runs: the boot's first three guest seconds.
const FIRST: u64 = 78_000_000;
/// The steps the compared sessions run from power-on: the boot's first four guest seconds.
const STEPS: u64 = 104_000_000;
/// The wait for the first session's makings.
const SETTLE: Duration = Duration::from_secs(10);
/// The build the trial's stores are written and taken by.
const BUILD: &str = "ngfxe-tests xlat_carry";

/// `ngfxe run DIE --dsp lle --quiet` as a session, with `xlat` (carried translators).
fn open(build: &str, image: &[u8], xlat: XlatSlot) -> Result<Session, Failed> {
    open_with(
        build,
        SessionInputs {
            image: Some(Ok(image.to_vec())),
            xlat_caches: xlat,
            ..SessionInputs::default()
        },
    )
}

/// `ngfxe run DIE --dsp lle --quiet` as a session with `inputs`.
fn open_with(build: &str, inputs: SessionInputs) -> Result<Session, Failed> {
    let args = ["ngfxe run", "final.nor", "--dsp", "lle", "--quiet"];
    let o = ngfxe_args::native::parse_run(args.iter().map(|s| (*s).to_owned()))
        .map_err(|e| fail(format!("{build}: ngfxe run refuses its flags: {e}")))?;
    Session::open(o, inputs).map_err(|e| fail(format!("{build}: the session does not open: {:?}", e.lines)))
}

/// Runs `s` to step `until`.
fn run_to(s: &mut Session, until: u64) {
    while s.steps() < until {
        let _ = s.run(GuestDuration::Steps((until - s.steps()).min(1_000_000)));
    }
}

/// The session's snapshot now, its SHA-256.
fn snapshot(s: &mut Session) -> Result<String, Failed> {
    s.command(Command::SaveSnapshot);
    let mut events = Vec::new();
    s.drain_events(&mut events);
    events
        .into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) if t.cause == SnapshotCause::Command => {
                Some(ngfxe_digest::sha256_hex(&t.bytes).to_string())
            }
            _ => None,
        })
        .ok_or_else(|| fail("no snapshot"))
}

/// The lines `s` printed so far (its opening's among them).
fn lines(s: &mut Session) -> Vec<String> {
    let mut events = Vec::new();
    s.drain_events(&mut events);
    events
        .into_iter()
        .filter_map(|e| match e {
            Event::Diagnostic(d) => Some(d.line.text),
            _ => None,
        })
        .collect()
}

/// The MCU translator's report of `s`'s node.
fn mcu_report(s: &Session) -> String {
    s.assembled()
        .machine
        .nodes()
        .first()
        .and_then(ngfxe_assembly::AnyNode::upp)
        .and_then(ngfxe_node_upp::UppNode::mcu_xlat_report)
        .unwrap_or_default()
}

fn carried(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    // a first session, its makings waited for
    let mut first = open(build, &image, XlatSlot::default())?;
    run_to(&mut first, FIRST);
    let t0 = Instant::now();
    while first.xlat_settle(20_000) > 0 && t0.elapsed() < SETTLE {}
    let caches = first
        .take_xlat_caches()
        .ok_or_else(|| fail("no translators to give up"))?;
    c.ok("the first session made blocks", caches.blocks() > 0)?;
    drop(first);
    // carried into a session alike, against one with none
    let slot = XlatSlot::of(caches);
    let mut warm = open(build, &image, slot.clone())?;
    c.ok("the slot taken", !slot.holds())?;
    let mut cold = open(build, &image, XlatSlot::default())?;
    run_to(&mut warm, STEPS);
    run_to(&mut cold, STEPS);
    c.eq("the same end", snapshot(&mut warm)?, snapshot(&mut cold)?)?;
    let r = mcu_report(&warm);
    c.ok(
        "the carried session ran blocks it was given",
        !r.contains(" 0 carried in") && !r.contains("(0 block(s) checked"),
    )?;
    c.ok(
        "the asleep share reads after a guest second",
        warm.mcu_asleep_share().is_some(),
    )?;
    Ok(())
}

/// A store kept between runs: a session keeping records (`SessionInputs::xlat_record`) runs the boot's first guest
/// seconds and gives its translators' store as bytes (`Session::xlat_store`); a new session alike takes the bytes
/// (`SessionInputs::xlat_store`) and runs to the same step as one with none. The two end on the same snapshot, and the
/// second ran blocks taken from the store, none of them changed at its check.
fn stored(build: &str, c: &mut Checks) -> Result<(), Failed> {
    let image = read_image(build)?;
    let inputs = |store: XlatStore, record: bool| SessionInputs {
        image: Some(Ok(image.clone())),
        xlat_store: store,
        xlat_record: record,
        ..SessionInputs::default()
    };
    let mut keeper = open_with(build, inputs(XlatStore::default(), true))?;
    run_to(&mut keeper, FIRST);
    let t0 = Instant::now();
    while keeper.xlat_settle(20_000) > 0 && t0.elapsed() < SETTLE {}
    let bytes = keeper.xlat_store(BUILD).ok_or_else(|| fail("no store"))?;
    drop(keeper);
    // another build's, or damaged: refused in words, the session opening cold
    for (what, b, who) in [
        ("another build's", bytes.clone(), "another build"),
        ("cut short", bytes[..bytes.len() - 9].to_vec(), BUILD),
    ] {
        let mut s = open_with(build, inputs(XlatStore::of(b, who), false))?;
        let said = lines(&mut s).join("; ");
        c.ok(
            &format!("a store {what} is refused in words: {said}"),
            said.contains("the translators' store is not taken") && said.contains("start cold"),
        )?;
    }
    c.ok(
        &format!("the store holds records ({} bytes)", bytes.len()),
        bytes.len() > 1024,
    )?;
    let mut warm = open_with(build, inputs(XlatStore::of(bytes, BUILD), false))?;
    let mut cold = open(build, &image, XlatSlot::default())?;
    run_to(&mut warm, STEPS);
    run_to(&mut cold, STEPS);
    c.eq("the same end", snapshot(&mut warm)?, snapshot(&mut cold)?)?;
    let r = mcu_report(&warm);
    c.ok(
        &format!(
            "the session ran blocks from the store, none changed: {}",
            r.lines().next().unwrap_or("")
        ),
        !r.contains(" 0 from a store") && !r.contains("(0 block(s) checked") && r.contains(", 0 changed,"),
    )?;
    Ok(())
}

fn main() {
    let builds: Vec<&'static str> = ngfxe_tests::builds()
        .trialled()
        .family("upp")
        .lle()
        .upp()
        .into_iter()
        .map(|b| b.name)
        .filter(|b| *b == "rh20-0408")
        .collect();
    let mut trials = Vec::new();
    for build in builds {
        let name =
            format!("xlat_carry {build}: the boot's translators carried into a second session end as a cold one");
        trials.push(trial::on_die(&name, build, false, move |c| carried(build, c)));
        let name =
            format!("xlat_carry {build}: a store of the boot's blocks taken by a new session ends as a cold one");
        trials.push(trial::on_die(&name, build, false, move |c| stored(build, c)));
    }
    trial::run(trials);
}
