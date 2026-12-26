// SPDX-License-Identifier: MPL-2.0

//! A snapshot of a phone made without its Pop-Port's accessory line, on the synthetic test program (no firmware byte
//! in git). The apps make every phone whose Pop-Port takes identified accessories with the line and nothing on it
//! (`--fit pop-port=empty`); a snapshot of a phone made without the line has another options identity and lacks the
//! line's section, and those of what comes with the line. A session with the line restores it under the identity it was
//! taken under, says so in its `restored` line, and makes the line with nothing on it. A snapshot taken after that has
//! these sections and the session's identity, and restores like any snapshot of the phone. A snapshot of another phone
//! is still refused.
//!
//! The same of the SIM card: the apps make every phone with the full one (`--sim full`), and one made with the plain card
//! restores onto it.

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{Fitted, ImageSource, SessionOptions};
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// `ngfxe run synthetic.img --board rm37`, interactive, with `fitted` and the snapshot `restore` (its bytes).
fn options(fitted: &[Fitted], restore: Option<&[u8]>) -> (SessionOptions, SessionInputs) {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.board.fitted = fitted.to_vec();
    o.run.interactive = true;
    let mut inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    if let Some(bytes) = restore {
        o.snapshots.restore = Some(HostPath(String::from("before.snap")));
        inputs.restore = Some(Ok(bytes.to_vec()));
    }
    (o, inputs)
}

/// The session's snapshot now, and the lines it printed since the last drain.
fn snapshot(s: &mut Session) -> (Vec<u8>, Vec<String>) {
    s.command(Command::SaveSnapshot);
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let mut bytes = None;
    let mut lines = Vec::new();
    for e in ev {
        match e {
            Event::Snapshot(t) => bytes = Some(t.bytes),
            Event::Diagnostic(d) => lines.push(d.line.text),
            _ => {}
        }
    }
    (bytes.expect("a snapshot"), lines)
}

/// The names of a snapshot's sections.
fn sections(file: &[u8]) -> Vec<String> {
    let info = ngfxe_emu_state::d4sn::read_header(file, "snap").expect("a snapshot");
    let (_, payload) = ngfxe_emu_state::d4sn::open(file, &info.id, "snap").expect("a snapshot");
    ngfxe_emu_state::Framing::new(payload)
        .map(|f| f.expect("a section").name_lossy())
        .collect()
}

/// The lines a session printed as it opened.
fn opened(s: &mut Session) -> Vec<String> {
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
fn a_snapshot_of_a_phone_made_without_the_line_restores_onto_one_with_it() {
    let line = [Fitted::new("pop-port", "empty")];
    // the phone made without the line, saved
    let (o, i) = options(&[], None);
    let mut before = Session::open(o, i).expect("the synthetic program opens");
    let _ = before.run(GuestDuration::Steps(2_000));
    let at = before.steps();
    let (old, _) = snapshot(&mut before);
    // with the line: restored, with a line saying so, at the step it was saved at
    let (o, i) = options(&line, Some(&old));
    let mut s = Session::open(o, i).expect("the snapshot restores onto the phone with its line");
    let said = opened(&mut s);
    assert!(
        said.iter().any(|l| l
            == "restored  before.snap: taken on this phone made without its Pop-Port's accessory line: restored with \
                the line, nothing on it"),
        "{said:#?}"
    );
    assert_eq!(s.steps(), at);
    assert_eq!(
        s.attached().iter().find(|(c, _)| *c == "pop-port").map(|(_, a)| *a),
        Some(None)
    );
    let _ = s.run(GuestDuration::Steps(1_000));
    let later = s.steps();
    // a snapshot taken now has the line's section and those of what comes with it on this board, the headset's
    // amplifier and the radio's second side, and restores like any of the phone's
    let (new, _) = snapshot(&mut s);
    let (before, after) = (sections(&old), sections(&new));
    let mut added: Vec<&String> = after.iter().filter(|n| !before.contains(n)).collect();
    added.sort();
    assert_eq!(
        added,
        ["accline", "audio.side", "lm4855"],
        "what the snapshot made without the line lacked"
    );
    assert!(before.iter().all(|n| after.contains(n)));
    let (o, i) = options(&line, Some(&new));
    let mut again = Session::open(o, i).expect("a snapshot of the phone with its line restores");
    assert!(
        !opened(&mut again).iter().any(|l| l.contains("taken on this phone")),
        "nothing to say of a snapshot of the phone as it is"
    );
    assert_eq!(again.steps(), later);
    // a snapshot of another phone (another SIM) is refused
    let (mut o, i) = options(&[], None);
    o.sim.spec = String::from("none");
    let mut other = Session::open(o, i).expect("the synthetic program opens");
    let _ = other.run(GuestDuration::Steps(2_000));
    let (theirs, _) = snapshot(&mut other);
    let (o, i) = options(&line, Some(&theirs));
    assert!(Session::open(o, i).is_err(), "another phone's snapshot");
}

#[test]
fn a_snapshot_of_a_phone_made_with_the_plain_card_restores_onto_one_with_the_full_card() {
    let line = [Fitted::new("pop-port", "empty")];
    let with = |fitted: &[Fitted], sim: &str, restore: Option<&[u8]>| {
        let (mut o, i) = options(fitted, restore);
        o.sim.spec = String::from(sim);
        Session::open(o, i)
    };
    let sim = "restored  before.snap: taken on this phone made with the plain SIM card: restored with the full one, what \
               was on it kept";
    let port = "restored  before.snap: taken on this phone made without its Pop-Port's accessory line: restored with \
                the line, nothing on it";
    // the plain card, with a PIN or without, in a phone with the line, and in one from before it
    for (plain, full, fitted) in [
        ("mini", "full", &line[..]),
        ("pin:2580", "full:2580", &line[..]),
        ("mini", "full", &[][..]),
    ] {
        let mut before = with(fitted, plain, None).expect("the synthetic program opens");
        let _ = before.run(GuestDuration::Steps(2_000));
        let (at, card) = (before.steps(), before.sim_card().expect("a card"));
        let (old, _) = snapshot(&mut before);
        let mut s = with(&line, full, Some(&old)).expect("the snapshot restores onto the phone with the full card");
        let said = opened(&mut s);
        assert_eq!(said.iter().filter(|l| *l == sim).count(), 1, "{said:#?}");
        assert_eq!(said.iter().any(|l| l == port), fitted.is_empty(), "{said:#?}");
        assert_eq!(s.steps(), at);
        // the full card now, which holds more than the plain one
        assert!(s.sim_card().expect("a card").len() > card.len());
        let _ = s.run(GuestDuration::Steps(1_000));
        let later = s.steps();
        let (new, _) = snapshot(&mut s);
        let mut again = with(&line, full, Some(&new)).expect("a snapshot of the phone with the full card restores");
        assert!(!opened(&mut again).iter().any(|l| l.contains("taken on this phone")));
        assert_eq!(again.steps(), later);
        assert!(
            with(&line, plain, Some(&new)).is_err(),
            "the plain card is not made of the full one"
        );
        // another PIN, or no card, is another phone
        for other in ["full:9999", "none"] {
            assert!(with(&line, other, Some(&old)).is_err(), "{other}");
        }
    }
}
