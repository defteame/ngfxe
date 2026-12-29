// SPDX-License-Identifier: MPL-2.0

//! A two-node phone through the session, on the synthetic test program (no firmware byte in git) under the identity
//! block the 9500's modem image has. Told nothing but the image, the session makes the phone's machine with both nodes;
//! the application engine, whose DiskOnChip the image is not, finds nothing to start from and stays in reset. Its
//! snapshot is taken up by another session of the same image. As a die, the image needs the DiskOnChip's file beside it.
//! Where no build records an image, its mailbox is laid out as its own MCU's descriptor names it. (Feature `upp-omap1`.)

use ngfxe_emu_proto::api::{BlobKind, Command, Event, ReplayEntry};
use ngfxe_emu_proto::common::{HostPath, MediaSlot, PoseId};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::dsp::{self, DspRequest};
use ngfxe_emu_session::open::media::media_beside;
use ngfxe_emu_session::open::program_asks;
use ngfxe_emu_session::{GuestDuration, InputError, Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// The identity block of the modem's image: its version, its date, its designator.
const IDENTITY: &[u8] = b"V 4.55.01\n06-10-2005\nRA-2\n(c) Nokia.\0";

/// The synthetic program with the 9500's identity block after it.
fn image() -> Vec<u8> {
    let mut image = synthetic::synthetic_image();
    image.resize(image.len().next_multiple_of(4), 0xFF);
    image.extend_from_slice(IDENTITY);
    image
}

/// `ngfxe run IMAGE`, interactive, the modem's DSP running its own code, with the snapshot `restore` (its bytes).
fn open(restore: Option<Vec<u8>>) -> Session {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("modem.img"))));
    o.run.interactive = true;
    o.machine.dsp = DspChoice::Lle;
    let mut inputs = SessionInputs {
        image: Some(Ok(image())),
        ..SessionInputs::default()
    };
    if let Some(bytes) = restore {
        o.snapshots.restore = Some(HostPath(String::from("before.snap")));
        inputs.restore = Some(Ok(bytes));
    }
    Session::open(o, inputs).unwrap_or_else(|e| panic!("{:?}", e.lines))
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

/// The phone starts with its lid open. Brought in another position, the lid moves at the next step and the replay log
/// has it there; a snapshot brings the lid back as it stood; a position the phone does not have changes nothing.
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
    assert_eq!((ids, s.pose()), (vec!["open", "closed"], Some(0)));
    assert_eq!(s.light_seen(), Some(0), "no software lights a display");
    let _ = s.run(GuestDuration::Steps(1_000));
    let _ = heard(&mut s);

    let at = s.steps() + 1;
    s.command(to("closed"));
    assert_eq!(s.pose(), Some(0), "nothing moves before the next step");
    let _ = s.run(GuestDuration::Steps(10));
    assert_eq!(s.pose(), Some(1));
    assert_eq!(heard(&mut s), (vec![(at, to("closed"))], vec![]));

    s.command(to("folded"));
    let _ = s.run(GuestDuration::Steps(10));
    let (log, refused) = heard(&mut s);
    assert_eq!((log, s.pose()), (vec![], Some(1)));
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
    assert_eq!(again.pose(), Some(1), "closed when it was saved");
    again.command(to("open"));
    let _ = again.run(GuestDuration::Steps(10));
    assert_eq!((again.pose(), shot(&mut again)), (Some(0), vec![(0, 640, 200)]));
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
