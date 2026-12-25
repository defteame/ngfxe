// SPDX-License-Identifier: MPL-2.0

//! A mail given to a phone, on the synthetic test program (no firmware byte in git): a session whose network has the
//! mail service takes it and logs it whole; one without the service drops it, says why, and logs nothing, so no log
//! holds a mail without the option.

use ngfxe_emu_proto::api::{Command, Event, ReplayEntry};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, Internet, SessionOptions};
use ngfxe_emu_proto::payload::MmsPart;
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// What a session with the operator's internet, and with its mail service or without, does with a mail: the commands
/// it logs and the lines it prints.
fn given(service: bool) -> (Vec<Command>, Vec<String>) {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.run.interactive = true;
    let cell = &mut o.net.cell;
    (cell.on, cell.gprs, cell.internet, cell.mail) = (true, true, Internet::Operator, service);
    let inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).expect("the synthetic program opens");
    s.drain_events(&mut Vec::new());
    s.command(mail());
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let (mut logged, mut lines) = (Vec::new(), Vec::new());
    for e in events {
        match e {
            Event::Replay(r) => {
                if let ReplayEntry::Command(c) = r.entry {
                    logged.push(c);
                }
            }
            e => lines.extend(e.lines().iter().map(|l| l.text.clone())),
        }
    }
    (logged, lines)
}

fn mail() -> Command {
    Command::MailIn {
        from: String::from("iris@example.com"),
        subject: String::from("Lunch"),
        parts: vec![MmsPart {
            content_type: String::from("text/plain; charset=utf-8"),
            name: String::from("text.txt"),
            data: b"At noon?".to_vec(),
        }],
    }
}

#[test]
fn a_mail_is_logged_only_where_the_service_took_it() {
    assert_eq!(given(true).0, [mail()]);
    let (logged, lines) = given(false);
    assert_eq!(logged, []);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("the mail for the phone was not taken") && l.contains("mail=on")),
        "{lines:?}"
    );
}
