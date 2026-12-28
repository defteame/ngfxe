// SPDX-License-Identifier: MPL-2.0

//! A two-node phone through the session with its application engine absent, on the synthetic test program (no firmware
//! byte in git) under the identity block the 9500's modem image has: told nothing but the image, the session makes the
//! phone's machine, says what it runs without, offers no display and the modem's own DSP slot, and its snapshot is
//! taken up by another session of the same image. No build records the image, so its mailbox is laid out as its own
//! MCU's descriptor names it. (Feature `upp-omap1`.)

use ngfxe_emu_proto::api::Event;
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::open::program_asks;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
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

#[test]
fn the_modem_s_image_starts_its_phone_without_the_application_engine() {
    let board = ngfxe_catalogue::CATALOGUE.board("ra2-r1").expect("registered");
    let ape = board.node("ape").expect("the board's");
    let card = ngfxe_catalogue::card::board_card(board.id).expect("its card");
    let mut s = open(None);
    let lines = said(&mut s);
    for want in [
        format!(
            "machine   board ra2-r1 + silicon {} + companion {}  (the firmware's pairing)",
            card.silicon_id, card.companion_id
        ),
        format!(
            "absent    node ape ({}): this machine runs without it, and nothing answers in its place",
            ape.silicon.id
        ),
        String::from("panel     none: no display on this node"),
    ] {
        assert!(lines.contains(&want), "no line {want:?}: {lines:#?}");
    }
    let _ = s.run(GuestDuration::Steps(200_000));
    assert!(s.steps() >= 200_000, "stopped at {}", s.steps());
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

#[test]
fn its_mailbox_is_laid_out_as_its_own_mcu_names_it() {
    let r = ngfxe_catalogue::CATALOGUE.resolve_board("ra2-r1").expect("registered");
    assert!(r.build.is_none(), "no build records it");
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
