// SPDX-License-Identifier: MPL-2.0

//! A mail given to a phone, on the synthetic test program (no firmware byte in git): a session whose network has the
//! mail service takes it and logs it whole; one without the service drops it, says why, and logs nothing, so no log
//! holds a mail without the option. The same for a mailbox that a host kept, in a session whose host keeps it.

use ngfxe_emu_proto::api::{Command, Event, ReplayEntry};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{ImageSource, Internet, SessionOptions};
use ngfxe_emu_proto::payload::{KeptMail, Mailbox, MmsPart};
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// What a session does with commands: those it logs, the lines it prints, and what it tells of the mailbox.
#[derive(Default)]
struct Did {
    logged: Vec<Command>,
    lines: Vec<String>,
    mailbox: Vec<Mailbox>,
}

/// What a session with the operator's internet, with its mail service or without and with a host that keeps the mailbox
/// or not, does with `commands`.
fn given(service: bool, keeps: bool, commands: Vec<Command>) -> Did {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.run.interactive = true;
    let cell = &mut o.net.cell;
    (cell.on, cell.gprs, cell.internet, cell.mail) = (true, true, Internet::Operator, service);
    cell.mailbox = keeps;
    let inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    let mut s = Session::open(o, inputs).expect("the synthetic program opens");
    s.drain_events(&mut Vec::new());
    let mut did = Did::default();
    for c in commands {
        s.command(c);
        let mut events = Vec::new();
        s.drain_events(&mut events);
        for e in events {
            match e {
                Event::Replay(r) => {
                    if let ReplayEntry::Command(c) = r.entry {
                        did.logged.push(c);
                    }
                }
                Event::Mailbox(m) => did.mailbox.push(m),
                e => did.lines.extend(e.lines().iter().map(|l| l.text.clone())),
            }
        }
    }
    did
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
    assert_eq!(given(true, false, vec![mail()]).logged, [mail()]);
    let Did { logged, lines, .. } = given(false, false, vec![mail()]);
    assert_eq!(logged, []);
    assert!(
        lines
            .iter()
            .any(|l| l.contains("the mail for the phone was not taken") && l.contains("mail=on")),
        "{lines:?}"
    );
}

/// The mailbox put back is logged whole and told without its texts, which the host has; without the option (or the
/// service) it is dropped with a line and in no log, so that every log that has one names the option.
#[test]
fn a_kept_mailbox_is_put_back_only_where_the_session_says_so() {
    let kept = Mailbox {
        next: 900_000_000,
        mails: vec![KeptMail {
            number: 899_999_999,
            flags: 65,
            date: 1_798_211_531,
            message: Some(b"Subject: Lunch\r\n\r\nAt noon?\r\n".to_vec()),
        }],
    };
    let back = Command::MailboxBack(kept.clone());
    let did = given(true, true, vec![back.clone()]);
    assert_eq!(did.logged, std::slice::from_ref(&back));
    let mut told = kept;
    told.mails[0].message = None;
    assert_eq!(did.mailbox, [told]);
    for (service, keeps) in [(true, false), (false, true)] {
        let did = given(service, keeps, vec![back.clone()]);
        assert_eq!((did.logged, did.mailbox), (Vec::new(), Vec::new()));
        assert!(
            did.lines
                .iter()
                .any(|l| l.contains("the phone's mailbox was not put back")),
            "{:?}",
            did.lines
        );
    }
    // once a mail has come it is too late
    let did = given(true, true, vec![mail(), back]);
    assert_eq!(did.logged, [mail()]);
    assert!(
        did.lines.iter().any(|l| l.contains("the mailbox is in use")),
        "{:?}",
        did.lines
    );
}
