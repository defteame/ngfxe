// SPDX-License-Identifier: MPL-2.0

//! A two-node phone through the session, on the synthetic test program (no firmware byte in git) under the identity
//! block the 9500's modem image has. Told nothing but the image, the session makes the phone's machine with both nodes;
//! the application engine, whose DiskOnChip the image is not, finds nothing to start from and stays in reset. Its
//! snapshot is taken up by another session of the same image, and so is one from before its board gained a fact. As a
//! die, the image needs the DiskOnChip's file beside it. Where no build records an image, its mailbox is laid out as its
//! own MCU's descriptor names it. (Feature `upp-omap1`.)

use ngfxe_catalogue::corrections::digests_before;
use ngfxe_emu_core::Node as _;
use ngfxe_emu_core::surface::{PhoneIo, ReportAsk};
use ngfxe_emu_proto::api::{BlobKind, Command, Event, ReplayEntry, ReplayRecord};
use ngfxe_emu_proto::common::{HostPath, MediaSlot, PlugAction, PlugAt, PoseId, RtcState};
use ngfxe_emu_proto::options::{DspChoice, Fitted, ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::Scene;
use ngfxe_emu_proto::{decode_replay, encode_replay_header, encode_replay_record};
use ngfxe_emu_session::dsp::{self, DspRequest};
use ngfxe_emu_session::open::media::media_beside;
use ngfxe_emu_session::open::program_asks;
use ngfxe_emu_session::{GuestDuration, InputError, OpenError, Session, SessionInputs, TakenBy, XlatSlot, XlatStore};
use ngfxe_emu_state::d4sn::{File, HEADER_BYTES};
use ngfxe_emu_testkit::synthetic;

/// The identity block of the modem's image: its version, its date, its designator.
const IDENTITY: &[u8] = b"V 4.55.01\n06-10-2005\nRA-2\n(c) Nokia.\0";

/// The same of the 7710's.
const IDENTITY_7710: &[u8] = b"V2.300\n08-06-05\nRM-12\n7710\n(c) Nokia.\0";

/// The synthetic program with the 9500's identity block after it.
fn image() -> Vec<u8> {
    image_of(IDENTITY)
}

/// The synthetic program with `identity` after it.
fn image_of(identity: &[u8]) -> Vec<u8> {
    let mut image = synthetic::synthetic_image();
    image.resize(image.len().next_multiple_of(4), 0xFF);
    image.extend_from_slice(identity);
    image
}

/// `ngfxe run IMAGE`, interactive, the modem's DSP running its own code, with the snapshot `restore` (its bytes).
fn open(restore: Option<Vec<u8>>) -> Session {
    open_with(restore, SessionInputs::default()).unwrap_or_else(|e| panic!("{:?}", e.lines))
}

/// The same with the inputs `more` beside the image and the snapshot.
fn open_with(restore: Option<Vec<u8>>, more: SessionInputs) -> Result<Session, OpenError> {
    let (o, inputs) = asked(restore, more);
    Session::open(o, inputs)
}

/// What both openings are given.
fn asked(restore: Option<Vec<u8>>, more: SessionInputs) -> (SessionOptions, SessionInputs) {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("modem.img"))));
    o.run.interactive = true;
    o.machine.dsp = DspChoice::Lle;
    let mut inputs = SessionInputs {
        image: Some(Ok(image())),
        ..more
    };
    if let Some(bytes) = restore {
        o.snapshots.restore = Some(HostPath(String::from("before.snap")));
        inputs.restore = Some(Ok(bytes));
    }
    (o, inputs)
}

/// The lines a session printed since the last drain.
fn said(s: &mut Session) -> Vec<String> {
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    ev.into_iter()
        .filter_map(|e| match e {
            Event::Diagnostic(d) => Some(d.line.text),
            _ => None,
        })
        .collect()
}

/// The modem's image alone: every node of the board is there, the DiskOnChip erased, and the run goes on past the
/// moment the modem's reset line lets the application engine go (130 ms).
#[test]
fn the_modem_s_image_starts_its_phone_with_an_empty_application_engine() {
    let board = ngfxe_catalogue::CATALOGUE.board("ra2-r1").expect("registered");
    let card = ngfxe_catalogue::card::board_card(board.id).expect("its card");
    let mut s = open(None);
    let lines = said(&mut s);
    for want in [
        format!(
            "machine   board ra2-r1 + silicon {} + companion {}  (the firmware's pairing)",
            card.silicon_id, card.companion_id
        ),
        String::from("ape.nand: laid erased (--firmware lays the NOR alone)"),
    ] {
        assert!(lines.contains(&want), "no line {want:?}: {lines:#?}");
    }
    assert!(!lines.iter().any(|l| l.starts_with("absent")), "{lines:#?}");
    let _ = s.run(GuestDuration::Steps(4_000_000));
    assert!(s.steps() >= 4_000_000, "stopped at {}", s.steps());
}

/// A snapshot taken under an earlier behaviour number the phone goes on from is continued, by a start and by a load, as
/// the same one taken today is; one from before that, or from a later number, is another version's.
#[test]
fn a_snapshot_goes_on_from_the_numbers_its_board_names() {
    let mut s = open(None);
    let _ = s.run(GuestDuration::Steps(4_000_000));
    let (now, schema) = s.schema().expect("the snapshot and its schema");
    let ours = s.behaviour();
    let at = schema
        .rows()
        .iter()
        .find(|r| r.kind == "fact" && r.note.starts_with("the machine's behaviour"))
        .map(|r| usize::try_from(r.at).expect("a file in memory"))
        .expect("the number");
    assert_eq!(now[at..at + 8], u64::from(ours).to_le_bytes());
    let end = |mut s: Session| {
        let _ = s.run(GuestDuration::Steps(100_000));
        s.schema().expect("the snapshot and its schema").0
    };
    let on = end(open(Some(now.clone())));
    let mut went_on = 0;
    for saved in ours - 3..=ours + 1 {
        let mut then = now.clone();
        then[at..at + 8].copy_from_slice(&u64::from(saved).to_le_bytes());
        if ngfxe_emu_session::goes_on_board("ra2-r1", saved) {
            assert!(end(open(Some(then.clone()))) == on, "{saved}: started from it");
            s.command(Command::LoadSnapshot(then));
            assert_eq!(s.load_taken_by(), None, "{saved}: loaded");
            // the machine is today's again: it takes and gives today's number
            assert!(
                s.schema().expect("the snapshot and its schema").0 == now,
                "{saved}: loaded"
            );
            went_on += 1;
            continue;
        }
        let by = if saved > ours { TakenBy::Later } else { TakenBy::Earlier };
        let e = open_with(Some(then.clone()), SessionInputs::default()).err();
        assert_eq!(e.and_then(|e| e.taken_by), Some(by), "{saved}: started from it");
        s.command(Command::LoadSnapshot(then));
        assert_eq!(s.load_taken_by(), Some(by), "{saved}: loaded");
    }
    assert!(went_on > 0);
}

/// A switch is the node's that has it, and a name neither has is refused with both nodes' names.
#[test]
fn each_node_has_its_speed_switches() {
    let with = |speed: &[(&str, bool)]| {
        let speed = speed.iter().map(|&(name, on)| (String::from(name), on)).collect();
        open_with(
            None,
            SessionInputs {
                speed,
                ..SessionInputs::default()
            },
        )
    };
    let mut s = with(&[("mcu-xlat", false), ("quiet-access", false), ("mpu-xlat", true)])
        .unwrap_or_else(|e| panic!("{:?}", e.lines));
    let _ = s.run(GuestDuration::Steps(4_000_000));
    let Err(e) = with(&[("no-such-switch", true)]) else {
        panic!("a switch neither node has opened a session");
    };
    let said = e.lines.join("\n");
    assert!(said.contains("mcu-xlat") && said.contains("quiet-access"), "{said}");
}

/// The application engine's DSP stays on the main thread whoever asks for more: as the apps open the phone, by the
/// switch's name or a word of its tests', as a person sets it while the phone runs, and where a kept phone goes on. The
/// modem's DSP may leave it.
#[test]
fn the_engine_s_dsp_stays_on_the_main_thread() {
    /// Whether the DSPs of the modem and of the engine may run on another, by the switches the nodes were given: each
    /// by its name or with a word behind it.
    fn may_leave(s: &Session) -> [bool; 2] {
        ["two-cores", "app-two-cores"].map(|part| s.speed().iter().any(|(name, on)| *on && name.starts_with(part)))
    }
    let app = |restore, asked_for: &[&str]| {
        let speed = asked_for.iter().map(|n| (String::from(*n), true)).collect();
        let more = SessionInputs {
            speed,
            ..SessionInputs::default()
        };
        let (o, inputs) = asked(restore, more);
        Session::open_app(o, inputs).unwrap_or_else(|e| panic!("{:?}", e.lines))
    };
    assert_eq!(may_leave(&app(None, &[])), [true, false], "as the apps open it");
    for name in ["app-two-cores", "app-two-cores.turns"] {
        let mut s = app(None, &[name]);
        assert_eq!(may_leave(&s), [true, false], "{name}");
        assert!(s.set_speed(name, true));
        assert_eq!(may_leave(&s), [true, false], "{name} as it runs");
        let _ = s.run(GuestDuration::Steps(4_000_000));
        let kept = s.schema().expect("the snapshot and its schema").0;
        s.command(Command::LoadSnapshot(kept.clone()));
        assert_eq!(may_leave(&s), [true, false], "{name}, loaded");
        assert_eq!(may_leave(&app(Some(kept), &[name])), [true, false], "{name}, kept");
    }
}

/// The camera is the application engine's: whatever it is given to see, the phone opens, the engine's camera sees it, and
/// the modem's node, which has none, refuses nothing. A phone kept with a picture goes on from where it stood.
#[test]
fn the_camera_s_picture_goes_to_the_node_that_has_the_camera() {
    const GREY: [u8; 3] = [0x55, 0x55, 0x55];
    let opened = |scene: Option<&str>, kept: Option<Vec<u8>>| {
        let picture = Scene {
            name: String::from("grey.png"),
            width: 4,
            height: 3,
            rgb: GREY.repeat(4 * 3),
        };
        let more = SessionInputs {
            camera: Some(Ok(picture)),
            ..SessionInputs::default()
        };
        let (mut o, inputs) = asked(kept, more);
        o.camera.scene = scene.map(String::from);
        Session::open(o, inputs).unwrap_or_else(|e| panic!("{scene:?}: {:?}", e.lines))
    };
    // what the camera of each node sees, `None` for a node without one
    let seen = |s: Session| {
        let a = s.into_assembled();
        [0, 1].map(|n| {
            let node = &a.machine.nodes()[n];
            let mut rgb = vec![0; 8 * 6 * 3];
            (node.cameras() == 1 && node.camera_preview(0, 8, 6, &mut rgb)).then_some(rgb)
        })
    };
    let (grey, black) = (GREY.repeat(8 * 6), vec![0; 8 * 6 * 3]);
    let [modem, card] = seen(opened(None, None));
    assert!(modem.is_none());
    let card = card.expect("the engine's camera sees the test card");
    assert!(card.chunks_exact(3).any(|p| p != &card[..3]));
    assert_eq!(seen(opened(Some("pattern"), None)), [None, Some(card)]);
    assert_eq!(seen(opened(Some("grey.png"), None)), [None, Some(grey.clone())]);
    assert_eq!(
        seen(opened(Some("live"), None)),
        [None, Some(black)],
        "black until the first"
    );
    assert_eq!(seen(opened(Some("none"), None)), [None, None]);

    let mut before = opened(Some("grey.png"), None);
    let _ = before.run(GuestDuration::Steps(50_000));
    let (kept, _) = before.schema().expect("a snapshot");
    let after = opened(Some("grey.png"), Some(kept));
    assert_eq!(after.steps(), before.steps());
    assert_eq!(seen(after), [None, Some(grey)]);
}

/// The app has the application engine's translator on where nothing was set, and off where that was asked; a session
/// opened outside the app has none.
#[test]
fn the_app_turns_the_application_engine_s_translator_on() {
    let translated = |s: Session| {
        let mut a = s.into_assembled();
        let mut said = Vec::new();
        a.machine.nodes_mut()[1].report(&ReportAsk::Run { top: 0 }, &mut said);
        said.iter().flat_map(|s| &s.lines).any(|l| l.starts_with("mpuxlat"))
    };
    let app = |speed: Vec<(String, bool)>| {
        let (o, inputs) = asked(
            None,
            SessionInputs {
                speed,
                ..SessionInputs::default()
            },
        );
        Session::open_app(o, inputs).unwrap_or_else(|e| panic!("{:?}", e.lines))
    };
    assert!(translated(app(Vec::new())));
    assert!(!translated(app(vec![(String::from("mpu-xlat"), false)])));
    assert!(!translated(open(None)));
}

/// An app's new phone has the clock its first start in the factory left, with which it asks for no time; the replay's
/// header tells it. Where no network gives the time it has a new chip and asks, as a phone outside the app does. A
/// clock that was kept stays as it was.
#[test]
fn the_app_gives_a_new_phone_the_clock_its_first_start_left() {
    let with = |rtc, cell, time| {
        let more = SessionInputs {
            rtc,
            ..SessionInputs::default()
        };
        let (mut o, inputs) = asked(None, more);
        (o.net.cell.on, o.net.cell.time.on) = (cell, time);
        Session::open_app(o, inputs).unwrap_or_else(|e| panic!("{:?}", e.lines))
    };
    let left = RtcState {
        seconds: 0,
        mar: 0,
        har: 30,
        cal: 0xC0,
    };
    let app = |rtc| with(rtc, true, true);
    for new in [None, Some(Ok(None))] {
        let s = app(new);
        assert_eq!(s.rtc(), left);
        assert_eq!(s.replay_header().rtc, Some(left));
    }
    let kept = RtcState {
        seconds: 86_400,
        ..left
    };
    assert_eq!(app(Some(Ok(Some(kept)))).rtc(), kept);
    for s in [with(None, false, true), with(None, true, false), open(None)] {
        assert_eq!(s.rtc(), RtcState { har: 31, ..left });
        assert_eq!(s.replay_header().rtc, None);
    }
}

/// Both phones take a USB cable, and the 7710 alone a headset that names itself: each log names what its phone takes,
/// and the 7710's holds the headset put in and pulled out.
#[test]
fn the_log_holds_a_stereo_headset_where_the_phone_takes_one() {
    let board = open(None).replay_header().options.board;
    assert_eq!((board.usb_cable, board.stereo_headset), (true, false));

    let (mut o, mut inputs) = asked(None, SessionInputs::default());
    inputs.image = Some(Ok(image_of(IDENTITY_7710)));
    o.board.fitted = vec![Fitted::new("pop-port", "empty")];
    let mut s = Session::open(o, inputs).unwrap_or_else(|e| panic!("{:?}", e.lines));
    let header = s.replay_header();
    let board = &header.options.board;
    assert_eq!((board.usb_cable, board.stereo_headset), (true, true));

    let headset = PlugAt::new("pop-port", "stereo-headset");
    for (action, there) in [(PlugAction::In, Some("stereo-headset")), (PlugAction::Out, None)] {
        s.command(Command::Plug {
            what: headset.clone(),
            action,
        });
        let _ = s.run(GuestDuration::Steps(50_000));
        assert!(
            s.attached().contains(&("pop-port", there)),
            "{action:?}: {:?}",
            s.attached()
        );
    }
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let records: Vec<ReplayRecord> = ev
        .into_iter()
        .filter_map(|e| match e {
            Event::Replay(r) => Some(r),
            _ => None,
        })
        .collect();
    let moves: Vec<PlugAction> = records
        .iter()
        .filter_map(|r| match &r.entry {
            ReplayEntry::Command(Command::Plug { what, action }) if *what == headset => Some(*action),
            _ => None,
        })
        .collect();
    assert_eq!(moves, [PlugAction::In, PlugAction::Out]);
    let mut log = encode_replay_header(&header).expect("the header");
    for r in &records {
        log.extend(encode_replay_record(r).expect("a record"));
    }
    assert_eq!(decode_replay(&log).expect("the log"), (header, records));
}

/// Both nodes' translators go from one session to the next as one value, and their records as one store; another
/// build's is refused.
#[test]
fn both_nodes_translators_go_to_the_next_session() {
    let inputs = |caches: XlatSlot, store: XlatStore| SessionInputs {
        speed: vec![(String::from("mpu-xlat"), true)],
        xlat_record: true,
        xlat_caches: caches,
        xlat_store: store,
        ..SessionInputs::default()
    };
    let opened = |caches: &XlatSlot, store: XlatStore| {
        open_with(None, inputs(caches.clone(), store)).unwrap_or_else(|e| panic!("{:?}", e.lines))
    };
    let mut s = opened(&XlatSlot::default(), XlatStore::default());
    let _ = s.run(GuestDuration::Steps(4_000_000));
    while s.xlat_settle(1_000_000) != 0 {}
    assert_eq!(s.xlat_queued(), 0);
    let store = s.xlat_store("a build").expect("its translators' store");
    let slot = XlatSlot::of(s.take_xlat_caches().expect("its translators"));
    for (build, taken) in [("a build", true), ("another", false)] {
        let mut s = opened(&slot, XlatStore::of(store.clone(), build));
        assert!(!slot.holds(), "the machine took them");
        let lines = said(&mut s);
        let line = lines.iter().find(|l| l.starts_with("store"));
        let line = line.unwrap_or_else(|| panic!("no line on the store: {lines:#?}"));
        assert_eq!(line.contains("the translators' store taken"), taken, "{line}");
        let _ = s.run(GuestDuration::Steps(1_000_000));
    }
}

/// As a die the image is the modem's NOR, and the board's other media lie beside it: the DiskOnChip's file, without
/// which the phone is not opened, and a memory card's, which it may be without.
#[test]
fn a_die_needs_the_application_engine_s_medium_beside_it() {
    let mut die = image();
    die.resize(4 << 20, 0xFF);
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Flash(HostPath(String::from("d/final.nor"))));
    o.run.interactive = true;
    o.machine.dsp = DspChoice::Lle;
    let mut inputs = SessionInputs {
        image: Some(Ok(die)),
        ..SessionInputs::default()
    };
    let beside: Vec<(String, String)> = media_beside(&o, &inputs)
        .into_iter()
        .map(|(slot, path)| (slot.0, path))
        .collect();
    let want = [
        ("sim", "d/final.sim"),
        ("ape.nand", "d/final.nand"),
        ("ape.mmc", "d/final.mmc"),
    ];
    assert_eq!(beside, want.map(|(s, p)| (String::from(s), String::from(p))));

    let nand = MediaSlot(String::from("ape.nand"));
    inputs.media = vec![(nand.clone(), Err(InputError::missing(BlobKind::Image, "d/final.nand")))];
    let refused = |inputs: SessionInputs| match Session::open(o.clone(), inputs) {
        Ok(_) => panic!("opened"),
        Err(e) => e.lines.join("\n"),
    };
    let said = refused(inputs.clone());
    assert!(
        said.contains("ape.nand: no final.nand beside final.nor; a die's other medium is never laid erased unasked"),
        "{said}"
    );
    inputs.media = vec![(nand.clone(), Ok(vec![0xFF; 528]))];
    let said = refused(inputs.clone());
    assert!(said.contains("528 bytes, where the chip holds"), "{said}");

    // erased as asked, the engine has nothing to start from, and the phone opens
    inputs.media.clear();
    inputs.erased = vec![nand];
    Session::open(o.clone(), inputs).unwrap_or_else(|e| panic!("{:?}", e.lines));
}

/// Both DSPs run their own code. A session's choice is the modem's DSP's; the application engine's takes no other.
#[test]
fn a_dsp_choice_is_the_modem_s_dsp_s() {
    let r = ngfxe_catalogue::CATALOGUE.resolve_board("ra2-r1").expect("registered");
    let edge = dsp::resolve(&DspRequest::Default, &r).expect("its defaults");
    assert_eq!(edge.choice, DspChoice::Lle);
    let paths: Vec<(&str, bool)> = edge.info.iter().map(|i| (i.path.as_str(), i.step)).collect();
    assert_eq!(paths, [("cmt.dsp", true), ("ape.dsp", false)]);
    let one = DspRequest::PerSlot(vec![(String::from("cmt.dsp"), DspChoice::Null)]);
    let edge = dsp::resolve(&one, &r).expect("the modem's alone");
    assert_eq!(edge.choice, DspChoice::Null);
    assert_eq!(edge.slots[1], (String::from("ape.dsp"), DspChoice::Lle));
    let why = dsp::resolve(&DspRequest::All(DspChoice::Null), &r).expect_err("not the engine's");
    assert!(
        why.starts_with("slot ape.dsp: this DSP runs its own code alone"),
        "{why}"
    );
}

#[test]
fn its_snapshot_is_taken_up_by_another_session() {
    let mut whole = open(None);
    let _ = whole.run(GuestDuration::Steps(50_000));
    let (at, _) = whole.schema().expect("a snapshot");
    let mut again = open(Some(at));
    assert_eq!(again.steps(), whole.steps());
    for s in [&mut whole, &mut again] {
        let _ = s.run(GuestDuration::Steps(50_000));
    }
    let (a, b) = (
        whole.schema().expect("a snapshot").0,
        again.schema().expect("a snapshot").0,
    );
    assert!(a == b, "the run taken up ends elsewhere");
}

/// The snapshot `bytes` with the configuration hash `config` wherever it has today's.
fn kept_under(bytes: &[u8], config: u64) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let today: [u8; 8] = out[8..16].try_into().unwrap();
    let mut at = 0;
    while let Some(n) = out[at..].windows(8).position(|w| w == today) {
        out[at + n..at + n + 8].copy_from_slice(&config.to_le_bytes());
        at += n + 8;
    }
    out
}

/// A phone kept under each digest its board had before it gained a fact goes on from where it stood; under another
/// configuration's hash it is refused.
#[test]
fn a_phone_kept_before_its_board_gained_a_fact_is_taken_up() {
    let board = ngfxe_catalogue::CATALOGUE.board("ra2-r1").expect("registered");
    let mut today = open(None);
    let _ = today.run(GuestDuration::Steps(50_000));
    let (at, _) = today.schema().expect("a snapshot");
    let _ = today.run(GuestDuration::Steps(50_000));
    let (later, _) = today.schema().expect("a snapshot");
    let hashes: Vec<u64> = digests_before(board.id).map(|d| d.config_hash_before(board)).collect();
    assert!(!hashes.is_empty());
    for hash in hashes {
        let mut then = open(Some(kept_under(&at, hash)));
        assert_eq!(then.steps() + 50_000, today.steps());
        let _ = then.run(GuestDuration::Steps(50_000));
        let (ours, _) = then.schema().expect("a snapshot");
        assert!(ours == later, "the run taken up ends elsewhere");
        assert!(
            open_with(Some(kept_under(&at, hash ^ 1)), SessionInputs::default()).is_err(),
            "another configuration's"
        );
    }
}

/// The snapshot `bytes` without the sections of the parts the application engine gained after its phones could be kept,
/// those of its node a snapshot may lack: each a `u16` name length, the name, a `u32` version, a `u64` length and the
/// payload, counted in the registry's head and in the header's payload length.
fn without_later_parts(bytes: &[u8]) -> Vec<u8> {
    let phone = open(None).into_assembled();
    let sections = phone.machine.nodes()[1].sections();
    let of = |s: &ngfxe_emu_core::SectionDecl| s.optional.then(|| format!("ape.{}", s.name));
    let names: Vec<String> = sections.iter().filter_map(of).collect();
    assert_eq!(names.len(), 9, "{names:?}");
    let mut out = bytes.to_vec();
    for name in &names {
        let f = File::parse(&out, "a snapshot").expect("it frames");
        let s = f.section(name).unwrap_or_else(|| panic!("no section {name}"));
        let from = usize::try_from(s.start).unwrap() - (2 + name.len() + 4 + 8);
        let end = usize::try_from(s.start + s.length).unwrap();
        out.drain(from..end);
        let head = &mut out[HEADER_BYTES..HEADER_BYTES + 4];
        let count = u32::from_le_bytes(head.try_into().unwrap());
        head.copy_from_slice(&(count - 1).to_le_bytes());
        let payload = (out.len() - HEADER_BYTES) as u64;
        out[56..64].copy_from_slice(&payload.to_le_bytes());
    }
    out
}

/// A phone kept before the application engine had its Bluetooth, its infrared and its USB goes on from where it stood.
/// Neither phone has used what the engine gained, so the two are the same.
#[test]
fn a_phone_kept_before_the_engine_s_later_parts_is_taken_up() {
    let board = ngfxe_catalogue::CATALOGUE.board("ra2-r1").expect("registered");
    let first = digests_before(board.id).next().expect("its entry");
    let mut today = open(None);
    let _ = today.run(GuestDuration::Steps(50_000));
    let (at, _) = today.schema().expect("a snapshot");
    let mut then = open(Some(kept_under(
        &without_later_parts(&at),
        first.config_hash_before(board),
    )));
    assert_eq!(then.steps(), today.steps());
    for s in [&mut today, &mut then] {
        let _ = s.run(GuestDuration::Steps(50_000));
    }
    let (a, b) = (
        today.schema().expect("a snapshot").0,
        then.schema().expect("a snapshot").0,
    );
    assert!(a == b, "the run taken up ends elsewhere");
}

/// The id of the position the phone is in.
fn lid(s: &Session) -> Option<&'static str> {
    s.poses().get(s.pose()?).map(|p| p.id)
}

/// The phone is made with its lid open. Brought in another position, the lid moves at the next step and the replay log
/// has it there by its name; a snapshot brings the lid back as it stood, open or closed, whatever place in the list its
/// position has; a position the phone does not have changes nothing.
#[test]
fn its_lid_is_opened_and_closed() {
    let to = |id: &str| Command::Pose(PoseId(String::from(id)));
    let heard = |s: &mut Session| -> (Vec<(u64, Command)>, Vec<String>) {
        let mut ev = Vec::new();
        s.drain_events(&mut ev);
        let (mut log, mut refused) = (Vec::new(), Vec::new());
        for e in ev {
            match e {
                Event::Replay(r) => {
                    if let ReplayEntry::Command(c) = r.entry {
                        log.push((r.step, c));
                    }
                }
                Event::Diagnostic(d) if d.line.text.starts_with("session: ") => refused.push(d.line.text),
                _ => {}
            }
        }
        (log, refused)
    };
    let mut s = open(None);
    let ids: Vec<&str> = s.poses().iter().map(|p| p.id).collect();
    assert_eq!((ids, lid(&s)), (vec!["closed", "open"], Some("open")));
    assert_eq!(s.light_seen(), Some(0), "no software lights a display");
    let _ = s.run(GuestDuration::Steps(1_000));
    let _ = heard(&mut s);

    let at = s.steps() + 1;
    s.command(to("closed"));
    assert_eq!(lid(&s), Some("open"), "nothing moves before the next step");
    let _ = s.run(GuestDuration::Steps(10));
    assert_eq!(lid(&s), Some("closed"));
    assert_eq!(heard(&mut s), (vec![(at, to("closed"))], vec![]));

    s.command(to("folded"));
    let _ = s.run(GuestDuration::Steps(10));
    let (log, refused) = heard(&mut s);
    assert_eq!((log, lid(&s)), (vec![], Some("closed")));
    assert!(
        matches!(&refused[..], [line] if line.contains("a position the phone does not have")),
        "{refused:?}"
    );

    // a screenshot is of the display that is seen: closed, the cover's
    let shot = |s: &mut Session| -> Vec<(u8, u16, u16)> {
        s.command(Command::Screenshot);
        let mut ev = Vec::new();
        s.drain_events(&mut ev);
        ev.into_iter()
            .filter_map(|e| match e {
                Event::Screenshot(shot) => Some((shot.display.0, shot.width, shot.height)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(shot(&mut s), [(1, 130, 130)]);

    let (at, _) = s.schema().expect("a snapshot");
    let mut again = open(Some(at));
    assert_eq!(lid(&again), Some("closed"), "closed when it was saved");
    again.command(to("open"));
    let _ = again.run(GuestDuration::Steps(10));
    assert_eq!((lid(&again), shot(&mut again)), (Some("open"), vec![(0, 640, 200)]));
    let (at, _) = again.schema().expect("a snapshot");
    let mut again = open(Some(at));
    assert_eq!(lid(&again), Some("open"), "open when it was saved");
    assert_eq!(shot(&mut again), [(0, 640, 200)]);
}

/// The session hands out a picture of each display: the wide inner one first, then the cover's, both dark before any
/// software drew on them.
#[test]
fn it_hands_out_a_picture_of_each_display() {
    let mut s = open(None);
    let _ = s.run(GuestDuration::Steps(1_000));
    let shown: Vec<(u8, u16, u16)> = s.frames().iter().map(|f| (f.display.0, f.width, f.height)).collect();
    assert_eq!(shown, [(0, 640, 200), (1, 130, 130)]);
    for f in s.frames() {
        assert_eq!(f.rgb.len(), usize::from(f.width) * usize::from(f.height) * 3);
        assert!(f.rgb.iter().all(|b| *b == 0), "display {}", f.display.0);
    }
}

#[test]
fn its_mailbox_is_laid_out_as_its_own_mcu_names_it() {
    let r = ngfxe_catalogue::CATALOGUE.resolve_board("ra2-r1").expect("registered");
    assert!(r.build.is_none(), "by its board alone, no build records it");
    let asks = |die: &[u8]| program_asks(&r, true, Some(die)).mailbox;
    assert_eq!(asks(&image()), None, "no descriptor: the node's first layout");
    // the later layout's cells, where the MCU's descriptor has them
    let cells: [u32; 15] = [0, 0, 0x1F4, 0x5DC, 0x5DE, 0x5E0, 0x5E2, 0, 0, 0, 0, 0, 0, 0x844, 0x846];
    let mut named = image();
    named.resize(named.len().next_multiple_of(4), 0xFF);
    named.extend(cells.iter().flat_map(|c| (0x0500_0000 + c).to_be_bytes()));
    assert_eq!(
        asks(&named),
        Some(ngfxe_desc::MailboxLayout {
            m2d_slots: 250,
            d2m_slots: 500,
            cursors: 0x5DC,
            frame_counter: 0x844,
            window: 0x9E4,
        })
    );
}
