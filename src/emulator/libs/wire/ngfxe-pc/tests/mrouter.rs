// SPDX-License-Identifier: MPL-2.0

//! A phone's mRouter login, played through the PC's end of the line: PPP, the name server, the login on port 3004.

#[path = "support/symbian.rs"]
mod symbian;

use core::time::Duration;

use ngfxe_pc::io::Task;
use ngfxe_pc::mrouter::{Options, Service, Session};
use ngfxe_pc::{Error, Io};
use symbian::{Phone, Quirk};

const MS: Duration = Duration::from_millis(1);

/// Runs the PC's `task` against `phone` until it ends, the line's clock jumping to the next deadline when both are
/// silent.
fn run<T>(io: &Io, mut task: Task<T>, phone: &mut Phone) -> T {
    let mut now = io.now();
    for _ in 0..10_000 {
        if let Some(v) = task.poll(io) {
            return v;
        }
        let heard = io.output();
        let said = phone.hears(now, &heard);
        if said.is_empty() && heard.is_empty() {
            let due = [io.deadline(), phone.next_due()].into_iter().flatten().min();
            now = due.expect("somebody waits for something").max(now + MS);
            io.tick(now);
        } else {
            now += MS;
            io.input(now, &said);
        }
    }
    panic!("neither side comes to an end");
}

fn login(io: &Io, phone: &mut Phone) -> Result<(ngfxe_pc::mrouter::Details, Vec<String>), Error> {
    io.keep_notes(true);
    let line = io.clone();
    let task = Task::new(async move {
        let login = Session::login(line, Options { log: None, seed: 7 }, Duration::from_secs(60));
        let s = Box::pin(login).await?;
        Ok(s.details().cloned().expect("a session has its details"))
    });
    run(io, task, phone).map(|d| (d, io.take_notes()))
}

#[test]
fn a_phone_logs_in_and_says_what_it_is() {
    let io = Io::new(Duration::ZERO);
    let mut phone = Phone::new(Quirk::None);
    let (d, notes) = login(&io, &mut phone).expect("a login");
    assert_eq!(
        (&*d.name, &*d.model, &*d.system, &*d.line),
        ("My phone", "UID=0x101fxxxx", "SymbianOS", "Infrared")
    );
    let service = |name: &str, port| Service {
        name: name.into(),
        port,
    };
    assert_eq!(
        d.services,
        [
            service("ECTCPADAPTER", 3000),
            service("CONTPRO", 3002),
            service("BACKUPPRO", 3003)
        ]
    );
    // the address and the name server the PC gave
    assert_eq!((phone.address, phone.server), ([10, 65, 0, 2], [10, 65, 0, 1]));
    assert_eq!(phone.hello, Some([0x20, 0x00, 0x02, 0x00]), "four octets came back");
    // what tells one handset from another is in no line and no result
    let all = format!("{d:?}{notes:?}");
    assert!(!all.contains("secret-machine") && !all.contains("0011223344"), "{all}");
}

#[test]
fn a_name_and_a_password_are_taken_and_not_kept() {
    let io = Io::new(Duration::ZERO);
    let mut phone = Phone::new(Quirk::Password);
    let (_, notes) = login(&io, &mut phone).expect("a login");
    assert!(phone.accepted, "the phone was told that they are right");
    assert!(notes.iter().any(|n| n.contains("not kept")));
    assert!(
        !notes.iter().any(|n| n.contains("someone") || n.contains("zebra")),
        "{notes:?}"
    );
}

#[test]
fn a_lost_frame_is_made_good() {
    for lost in 0..12 {
        let io = Io::new(Duration::ZERO);
        let mut phone = Phone::new(Quirk::Loses(lost));
        let (d, _) = login(&io, &mut phone).unwrap_or_else(|e| panic!("frame {lost} lost: {e}"));
        assert_eq!(d.services.len(), 3, "frame {lost}");
    }
}

#[test]
fn a_silent_phone_is_given_up_with_how_far_it_came() {
    let io = Io::new(Duration::ZERO);
    let e = login(&io, &mut Phone::new(Quirk::Silent)).expect_err("nobody there");
    assert_eq!(e.to_string(), "the phone did not start PPP");
    let io = Io::new(Duration::ZERO);
    let e = login(&io, &mut Phone::new(Quirk::StopsAfterName)).expect_err("no login");
    assert_eq!(
        e.to_string(),
        "the phone asked for the PC's address and did not connect to it"
    );
}
