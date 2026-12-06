// SPDX-License-Identifier: MPL-2.0

//! A snapshot of a phone made without its Pop-Port's accessory line, on the synthetic test program (no firmware byte
//! in git). The apps make every phone whose Pop-Port takes identified accessories with the line and nothing on it
//! (`--fit pop-port=empty`); a snapshot of a phone made without the line has another options identity and lacks the
//! line's section. A session with the line restores it under the identity it was taken under, says so in its
//! `restored` line, and makes the line with nothing on it. A snapshot taken after that has the line's section and the
//! session's identity, and restores like any snapshot of the phone. A snapshot of another phone is still refused.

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
    // a snapshot taken now has the line's section and restores like any of the phone's
    let (new, _) = snapshot(&mut s);
    let (before, after) = (sections(&old), sections(&new));
    assert_eq!(
        after.iter().filter(|n| !before.contains(n)).count(),
        1,
        "the line's section, which the snapshot made without it lacked: {after:?}"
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
