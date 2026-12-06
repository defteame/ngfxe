// SPDX-License-Identifier: MPL-2.0

//! `--dsp` through the session, on the synthetic test program (no firmware byte in git): each mode's machine and
//! snapshots, restores across modes, and the MDI transcript.

use ngfxe_emu_testkit::synthetic;

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::{ExitKind, OpenStage};
use ngfxe_emu_session::{GuestDuration, MACHINE_BEHAVIOUR, OpenError, Session, SessionInputs, mode_identities};
use ngfxe_emu_state::d4sn;
use ngfxe_emu_state::registry::Framing;

/// `ngfxe run synthetic.img --board rm37 --dsp MODE`, interactive (a machine that takes snapshots).
fn options(dsp: DspChoice) -> SessionOptions {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.machine.dsp = dsp;
    o.outputs.quiet = true;
    o.run.interactive = true;
    o
}

fn open(dsp: DspChoice, restore: Option<&[u8]>) -> Result<Session, OpenError> {
    open_with(dsp, restore, None, false)
}

/// [`open`] with `--dsp replay:FILE`'s bytes (`script`) and the frontend writing the MDI transcript (`transcript`).
fn open_with(
    dsp: DspChoice,
    restore: Option<&[u8]>,
    script: Option<Vec<u8>>,
    transcript: bool,
) -> Result<Session, OpenError> {
    let mut o = options(dsp);
    let mut inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        dsp_script: script.map(|s| Box::new(Ok(s))),
        ..SessionInputs::default()
    };
    if let Some(b) = restore {
        o.snapshots.restore = Some(HostPath(String::from("s.snap")));
        inputs.restore = Some(Ok(b.to_vec()));
    }
    let mut s = Session::open(o, inputs)?;
    if transcript {
        s.record_mdi_transcript();
    }
    Ok(s)
}

/// A session of `dsp` run `steps` steps, then its snapshot.
fn snapshot_after(dsp: DspChoice, steps: u64) -> Vec<u8> {
    let mut s = open(dsp, None).expect("the synthetic program opens");
    let _ = s.run(GuestDuration::Steps(steps));
    s.command(Command::SaveSnapshot);
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    ev.into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) => Some(t.bytes),
            _ => None,
        })
        .expect("a snapshot")
}

/// Each section's name and payload.
fn sections(file: &[u8]) -> Vec<(String, Vec<u8>)> {
    let payload = &file[d4sn::HEADER_BYTES..];
    Framing::new(payload)
        .map(|f| {
            let f = f.expect("a well-framed registry");
            (f.name_lossy(), payload[f.range].to_vec())
        })
        .collect()
}

/// `replay:FILE` without its file, or with one the transcript's reader refuses, is refused before anything is read,
/// naming the file and why.
#[test]
fn a_mode_this_build_does_not_run_is_refused_by_name() {
    let replay = || DspChoice::Replay(HostPath(String::from("t.mdit")));
    for (dsp, script, said) in [
        (replay(), None, "--dsp replay:t.mdit: cannot open t.mdit"),
        (
            replay(),
            Some(b"MDIX".to_vec()),
            "--dsp replay:t.mdit: not an MDI transcript (no MDIT magic)",
        ),
    ] {
        let e = open_with(dsp, None, script, false).err().expect("refused");
        assert_eq!((e.stage, e.exit), (OpenStage::Dsp, ExitKind::Usage));
        assert!(e.printed.is_empty(), "nothing read, nothing printed");
        assert_eq!(e.lines[0], said);
    }
}

/// LLE mode opens on the node's fabric: a version-3 machine whose identity folds `lle`, with the Lead3's and LLE mode's
/// sections and no `dsp`. The synthetic program never starts the DSP, so it stays held and the MCU runs as with nothing
/// behind the MDI (the MCU sections equal).
#[test]
fn lle_mode_opens_on_the_one_fabric() {
    let lle = snapshot_after(DspChoice::Lle, 250_000);
    let null = snapshot_after(DspChoice::Null, 250_000);
    assert_eq!(d4sn::version_of(&lle), Some(3));
    let (l, n) = (sections(&lle), sections(&null));
    let names = |v: &[(String, Vec<u8>)]| v.iter().map(|s| s.0.clone()).collect::<Vec<_>>();
    let ln = names(&l);
    assert!(!ln.contains(&String::from("dsp")));
    for s in [
        "lead3",
        "lead3.agent",
        "lead3.space",
        "lead3.io",
        "upp.ctsi.dsp",
        "upp.dspmif.lle",
        "upp.rhea",
        "mdi.sm",
        "mdi.irq",
    ] {
        assert!(ln.iter().any(|x| x == s), "{s} in {ln:?}");
    }
    // the MCU ran as it runs with nothing behind the MDI: its registers, the UIF's, the CTSI's
    for s in ["cpu", "upp.uif", "upp.ctsi"] {
        let a = l.iter().find(|x| x.0 == s).unwrap_or_else(|| panic!("{s} in {ln:?}"));
        let b = n
            .iter()
            .find(|x| x.0 == s)
            .unwrap_or_else(|| panic!("{s} in null mode"));
        assert_eq!(a.1, b.1, "{s}");
    }
    let (il, in_) = (
        d4sn::read_header(&lle, "l").unwrap().id,
        d4sn::read_header(&null, "n").unwrap().id,
    );
    assert_ne!(il.options, in_.options, "the mode folded into the options identity");
}

/// `Shadow`'s machine is LLE mode's (the same registry, every section after `machine` equal) and its identity folds
/// `shadow`. A load into it is refused, even of its own snapshot, naming why.
#[test]
fn shadow_mode_is_lle_modes_machine_and_takes_no_snapshot_in() {
    let lle = snapshot_after(DspChoice::Lle, 250_000);
    let shadow = snapshot_after(DspChoice::Shadow, 250_000);
    assert_eq!(d4sn::version_of(&shadow), Some(3));
    let (l, s) = (sections(&lle), sections(&shadow));
    let names = |v: &[(String, Vec<u8>)]| v.iter().map(|s| s.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(&s), names(&l), "the registry");
    for (a, b) in l.iter().zip(&s).skip(1) {
        assert_eq!(a.1, b.1, "{}", a.0);
    }
    let (il, is) = (
        d4sn::read_header(&lle, "l").unwrap().id,
        d4sn::read_header(&shadow, "s").unwrap().id,
    );
    assert_ne!(il.options, is.options, "the mode folded into the options identity");
    for file in [&shadow, &lle] {
        let e = open(DspChoice::Shadow, Some(file)).err().expect("refused");
        assert_eq!(e.stage, OpenStage::Restore);
        assert!(
            e.lines[0].contains("--dsp shadow cannot restore a snapshot"),
            "{}",
            e.lines[0]
        );
    }
    // nor does it load into an LLE session: the identity folds the mode; refused naming --dsp
    let e = open(DspChoice::Lle, Some(&shadow)).err().expect("refused");
    assert!(e.lines[0].contains("--dsp shadow"), "{}", e.lines[0]);
}

/// The MDI transcript as a session output: when asked, HLE mode writes it, its header naming the mode and the
/// firmware; a replay of it opens (`--dsp replay:FILE`) with its blob in the replay header.
#[test]
fn the_transcript_is_a_session_output_and_a_replay_reads_it() {
    let mut s = open_with(DspChoice::Hle, None, None, true).expect("opens");
    let _ = s.run(GuestDuration::Steps(100_000));
    let mut file = Vec::new();
    let _ = s.drain_mdi_transcript(&mut file);
    assert!(file.len() >= 16, "the header");
    assert_eq!(&file[..4], b"MDIT");
    assert_eq!(file[6], 0, "written in HLE mode");
    assert_eq!(file[8..16], s.assembled().id.firmware.to_le_bytes());
    let replay = open_with(
        DspChoice::Replay(HostPath(String::from("t.mdit"))),
        None,
        Some(file),
        false,
    )
    .expect("a replay of it opens");
    assert!(
        replay
            .replay_header()
            .blobs
            .iter()
            .any(|(k, _)| *k == ngfxe_emu_proto::api::BlobKind::DspScript)
    );
    // nothing asked, nothing written
    let mut none = open(DspChoice::Hle, None).unwrap();
    let mut out = Vec::new();
    assert_eq!(none.drain_mdi_transcript(&mut out), 0);
    assert!(out.is_empty());
}

/// HLE mode writes version 2 with the HLE's `dsp` section and no `machine` section. Nothing behind the MDI writes
/// version 3: `machine` first, `dsp` gone, every other section in its place; its options identity is HLE mode's folded
/// with the mode's name.
#[test]
fn hle_mode_stays_version_2_and_null_mode_is_version_3() {
    let hle = snapshot_after(DspChoice::Hle, 250_000);
    let null = snapshot_after(DspChoice::Null, 250_000);
    assert_eq!((d4sn::version_of(&hle), d4sn::version_of(&null)), (Some(2), Some(3)));
    let (h, n) = (sections(&hle), sections(&null));
    assert!(h.iter().all(|s| s.0 != "machine"));
    assert_eq!(n[0].0, "machine");
    let at = h.iter().position(|s| s.0 == "dsp").expect("the HLE's section");
    let mut want = h.clone();
    want.remove(at);
    let names = |v: &[(String, Vec<u8>)]| v.iter().map(|s| s.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(&n[1..]), names(&want), "the HLE's section alone goes");
    // the identity list ends with the machine's behaviour
    let m = &n[0].1;
    let behaviour = u64::from_le_bytes(m[m.len() - 8..].try_into().unwrap());
    assert_eq!(behaviour, u64::from(MACHINE_BEHAVIOUR));
    // the options identity: plain in HLE mode, folded with "null" in null mode
    let (ih, in_) = (
        d4sn::read_header(&hle, "h").unwrap().id,
        d4sn::read_header(&null, "n").unwrap().id,
    );
    assert_eq!((ih.machine_config, ih.firmware), (in_.machine_config, in_.firmware));
    assert_ne!(ih.options, in_.options);
    let s = open(DspChoice::Hle, None).unwrap();
    let a = s.assembled();
    let board = ngfxe_emu_session::IdentityFacts {
        first_panel: a.facts.panels.first().copied(),
        jedec: ngfxe_emu_proto::options::JedecId {
            mfr: u32::from(a.facts.nor_jedec.mfr),
            dev: u32::from(a.facts.nor_jedec.dev),
            ext: u32::from(a.facts.nor_jedec.ext),
        },
    };
    let modes = mode_identities(&options(DspChoice::Hle), &board);
    assert_eq!((modes[0], modes[1]), (("hle", ih.options), ("null", in_.options)));
}

/// A snapshot restores into its own mode and runs on; across modes it is refused naming `--dsp`, both ways; one of
/// another machine behaviour is refused naming `MACHINE_BEHAVIOUR`.
#[test]
fn a_restore_across_modes_names_dsp() {
    let null = snapshot_after(DspChoice::Null, 250_000);
    let hle = snapshot_after(DspChoice::Hle, 250_000);
    let mut s = open(DspChoice::Null, Some(&null)).expect("its own mode restores");
    // where the snapshot was taken: a run's budget may end inside a sleep skip, which crosses it whole
    assert_eq!(s.steps(), d4sn::read_header(&null, "n").unwrap().steps);
    let _ = s.run(GuestDuration::Steps(10_000));
    let e = open(DspChoice::Hle, Some(&null)).err().expect("refused");
    assert_eq!(e.stage, OpenStage::Restore);
    assert_eq!(
        e.lines[0],
        "refusing snapshot: s.snap was taken with --dsp null; this session runs --dsp hle"
    );
    let e = open(DspChoice::Null, Some(&hle)).err().expect("refused");
    assert_eq!(
        e.lines[0],
        "refusing snapshot: s.snap was taken with --dsp hle; this session runs --dsp null"
    );
    // the same file with another machine behaviour in its identity list
    let mut other = null.clone();
    let payload = &null[d4sn::HEADER_BYTES..];
    let machine = Framing::new(payload).next().unwrap().unwrap();
    let at = d4sn::HEADER_BYTES + machine.range.end - 8;
    other[at..at + 8].copy_from_slice(&u64::from(MACHINE_BEHAVIOUR + 1).to_le_bytes());
    let e = open(DspChoice::Null, Some(&other)).err().expect("refused");
    assert!(
        e.lines[0].contains("the machine's behaviour (MACHINE_BEHAVIOUR) is"),
        "{}",
        e.lines[0]
    );
}

/// A snapshot of the previous machine behaviour (`MACHINE_BEHAVIOUR - 1`) is refused at load, by name, as after every
/// bump; replay logs still play (`saved_formats`). The number comes from the tree, so a bump changes no line here.
#[test]
fn a_snapshot_of_the_behaviour_before_is_refused_by_name() {
    let null = snapshot_after(DspChoice::Null, 250_000);
    let mut old = null.clone();
    let payload = &null[d4sn::HEADER_BYTES..];
    let machine = Framing::new(payload).next().unwrap().unwrap();
    let at = d4sn::HEADER_BYTES + machine.range.end - 8;
    let before = MACHINE_BEHAVIOUR - 1;
    old[at..at + 8].copy_from_slice(&u64::from(before).to_le_bytes());
    let e = open(DspChoice::Null, Some(&old)).err().expect("refused");
    assert_eq!(e.stage, OpenStage::Restore);
    assert_eq!(
        e.lines[0],
        format!(
            "refusing snapshot: loading machine: machine: the machine's behaviour (MACHINE_BEHAVIOUR) is {before} \
             (0x{before:X}) in the snapshot and {MACHINE_BEHAVIOUR} (0x{MACHINE_BEHAVIOUR:X}) in this machine"
        )
    );
}
