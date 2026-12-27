// SPDX-License-Identifier: MPL-2.0

//! What a snapshot this session cannot go on from was taken by, on the synthetic test program (no firmware byte in git):
//! another version of ngfxe or this phone's other `--dsp` mode, by which the apps offer a phone made from its memory
//! (`OpenError::taken_by`, [`Session::load_taken_by`]). A start from a snapshot (`--snapshot-in`) and a load into the
//! running phone go by one rule, so each case here is asked of both:
//!
//! - Whichever section another version wrote in another form tells it. The sections are the snapshot's own, none is named
//!   here, so a model added later is covered. An HLE mode snapshot is told apart so alone: it holds no behaviour number.
//! - One taken on this phone made before, with the plain SIM card, goes on; in the other mode it is that mode's.

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::OpenStage;
use ngfxe_emu_session::{GuestDuration, OpenError, Session, SessionInputs, TakenBy};
use ngfxe_emu_state::d4sn::{File, Section};
use ngfxe_emu_testkit::synthetic;

/// The SIM card the apps make every phone with, and the one they made it with up to 0.4.6.
const FULL: &str = "full";
const PLAIN: &str = "mini";

/// `ngfxe run synthetic.img --board rm37 --dsp MODE --sim SIM`, interactive, quiet, with the snapshot `restore` (its
/// bytes).
fn open(dsp: &DspChoice, sim: &str, restore: Option<&[u8]>) -> Result<Session, OpenError> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.machine.dsp = dsp.clone();
    o.sim.spec = String::from(sim);
    o.outputs.quiet = true;
    o.run.interactive = true;
    let mut inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    if let Some(b) = restore {
        o.snapshots.restore = Some(HostPath(String::from("s.snap")));
        inputs.restore = Some(Ok(b.to_vec()));
    }
    Session::open(o, inputs)
}

/// Such a phone, 250,000 steps on.
fn running(dsp: &DspChoice, sim: &str) -> Session {
    let mut s = open(dsp, sim, None).expect("the synthetic program opens");
    let _ = s.run(GuestDuration::Steps(250_000));
    s
}

fn events(s: &mut Session) -> Vec<Event> {
    let mut events = Vec::new();
    s.drain_events(&mut events);
    events
}

/// The machine of `s` now, as its snapshot file.
fn snapshot(s: &mut Session) -> Vec<u8> {
    s.command(Command::SaveSnapshot);
    let taken = events(s).into_iter().find_map(|e| match e {
        Event::Snapshot(t) => Some(t.bytes),
        _ => None,
    });
    taken.expect("a snapshot")
}

/// What `s` printed since it was last asked.
fn said(s: &mut Session) -> String {
    let mut out = String::new();
    for e in events(s) {
        for l in e.lines() {
            out.push_str(&l.text);
            out.push('\n');
        }
    }
    out
}

/// `file` refused by a start from it and by a load into the running phone `s`, each in words that hold `why` and by `by`.
fn refused(s: &mut Session, dsp: &DspChoice, file: Vec<u8>, why: &str, by: TakenBy) {
    let e = open(dsp, FULL, Some(&file))
        .err()
        .unwrap_or_else(|| panic!("{why}: it opens"));
    assert!(e.lines.iter().any(|l| l.contains(why)), "{why}: {:?}", e.lines);
    assert_eq!((e.stage, e.taken_by), (OpenStage::Restore, Some(by)), "{why}");
    let _ = events(s);
    s.command(Command::LoadSnapshot(file));
    assert_eq!(s.load_taken_by(), Some(by), "{why}, loaded into the running phone");
    let said = said(s);
    assert!(said.contains(why), "{why}: {said}");
}

/// `file` with the section `s` of it in the form `version`: the four bytes before its payload's length.
fn in_form(file: &[u8], s: &Section, version: u32) -> Vec<u8> {
    let at = usize::try_from(s.start).expect("a file in memory") - 12;
    let mut out = file.to_vec();
    out[at..at + 4].copy_from_slice(&version.to_le_bytes());
    let written = File::parse(&out, "the rewritten snapshot").expect("a snapshot");
    assert_eq!(written.section(&s.name).map(|w| w.version), Some(version), "{}", s.name);
    out
}

#[test]
fn whichever_section_has_another_form_the_snapshot_is_another_versions() {
    for dsp in [DspChoice::Hle, DspChoice::Lle] {
        let mut s = running(&dsp, FULL);
        let file = snapshot(&mut s);
        let sections = File::parse(&file, "the snapshot").expect("a snapshot").sections;
        assert!(sections.len() > 30, "{} sections", sections.len());
        for section in &sections {
            // no model writes form 0, and none has written the one after its own yet
            for (version, by) in [(0, TakenBy::Earlier), (section.version + 1, TakenBy::Later)] {
                let why = format!("'{}' was saved by version {version} of its model", section.name);
                refused(&mut s, &dsp, in_form(&file, section, version), &why, by);
            }
        }
        // the phone is as it was after all of them, and takes the snapshot as it was written
        assert!(snapshot(&mut s) == file, "{dsp:?}: the machine after the refusals");
        s.command(Command::LoadSnapshot(file));
        assert_eq!(s.load_taken_by(), None);
        assert!(events(&mut s).iter().any(|e| matches!(e, Event::Restored { .. })));
    }
}

#[test]
fn one_of_this_phone_made_before_goes_on_from_a_start_and_from_a_load() {
    let words = "taken on this phone made with the plain SIM card: restored with the full one";
    for dsp in [DspChoice::Hle, DspChoice::Lle] {
        let mut before = running(&dsp, PLAIN);
        let (file, at) = (snapshot(&mut before), before.steps());
        let mut started = open(&dsp, FULL, Some(&file)).unwrap_or_else(|e| panic!("{dsp:?}: {:?}", e.lines));
        let mut loaded = running(&dsp, FULL);
        let _ = loaded.run(GuestDuration::Steps(1_000));
        let _ = events(&mut loaded);
        loaded.command(Command::LoadSnapshot(file));
        let said = said(&mut loaded);
        assert!(said.contains(words), "{dsp:?}: {said}");
        assert_eq!((started.steps(), loaded.steps()), (at, at), "{dsp:?}");
        // the same phone either way, the session's own by its options, and it runs on alike
        assert!(snapshot(&mut started) == snapshot(&mut loaded), "{dsp:?}");
        for s in [&mut started, &mut loaded] {
            let _ = s.run(GuestDuration::Steps(2_000));
        }
        let on = snapshot(&mut loaded);
        assert!(snapshot(&mut started) == on, "{dsp:?}: 2,000 steps on");
        assert!(open(&dsp, FULL, Some(&on)).is_ok(), "{dsp:?}: today's snapshot of it");
    }
}

#[test]
fn one_of_the_other_dsp_mode_is_told_so_whenever_this_phone_was_made() {
    for (its, mine) in [(DspChoice::Hle, DspChoice::Lle), (DspChoice::Lle, DspChoice::Hle)] {
        let mut s = running(&mine, FULL);
        let why = format!(
            "was taken with --dsp {}; this session runs --dsp {}",
            its.name(),
            mine.name()
        );
        for sim in [FULL, PLAIN] {
            let file = snapshot(&mut running(&its, sim));
            refused(&mut s, &mine, file.clone(), &why, TakenBy::Mode(its.name()));
            // another version's is that first: it would not go on in its own mode either
            let sections = File::parse(&file, "the snapshot").expect("a snapshot").sections;
            let core = sections.iter().find(|s| s.name == "cpu").expect("the core's section");
            refused(&mut s, &mine, in_form(&file, core, 0), &why, TakenBy::Earlier);
        }
    }
}
