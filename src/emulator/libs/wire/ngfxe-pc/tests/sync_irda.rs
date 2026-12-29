// SPDX-License-Identifier: MPL-2.0

//! [`Job::Sync`] over infrared against scripted phones that say no: one whose synchronisation service takes nothing
//! now, and one that has an inbox alone. The sessions themselves are `src/sync/tests.rs`'s, the same for every link.

#[path = "support/served.rs"]
mod served;
#[path = "support/updates.rs"]
mod updates;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use ngfxe_pc::job::JobError;
use ngfxe_pc::obex::{self, Value};
use ngfxe_pc::sync::{self, Synced};
use ngfxe_pc::{Job, Outcome, Pc, Transport};
use updates::finished;

/// Synchronises contacts with a phone that takes the CONNECT, gives it the number `id`, and refuses every PUT: how it
/// ended, and the phone's requests.
fn synchronise(id: Option<u32>) -> (Result<Outcome, JobError>, Vec<u8>) {
    let asked = Rc::new(RefCell::new(Vec::new()));
    let mut pc = Pc::new(Transport::Irda, Duration::ZERO, 5);
    let job = pc
        .push(Job::Sync {
            on: Transport::Irda,
            service: Box::default(),
            stores: vec![String::from("contacts")],
            names: Box::default(),
            versioned: true,
            obex_max: 0x400,
            timeout: Duration::from_secs(30),
        })
        .expect("a job for infrared");
    let seen = Rc::clone(&asked);
    let ups = served::run(&mut pc, false, move |pkt| {
        seen.borrow_mut().push(pkt[0]);
        match pkt[0] {
            obex::CONNECT => {
                let h = obex::headers(&pkt[7..]);
                assert_eq!(
                    h.fields.get(&obex::HI_TARGET),
                    Some(&Value::Bytes(sync::TARGET.to_vec()))
                );
                let mut b = vec![0x10, 0x00, 0x04, 0x00];
                b.extend(id.iter().flat_map(|n| obex::connection_id(*n)));
                obex::packet(obex::SUCCESS, &b)
            }
            obex::DISCONNECT => obex::packet(obex::SUCCESS, &[]),
            _ => obex::packet(0xC3, &[]),
        }
    });
    let r = finished(&ups, job).clone();
    let asked = asked.borrow().clone();
    (r, asked)
}

/// Each offer has an OBEX session of its own on the one link, and after the last the phone is let go.
#[test]
fn a_phone_that_takes_nothing_now_is_asked_again_and_let_go() {
    let (r, asked) = synchronise(Some(1));
    assert_eq!(r, Ok(Outcome::Synced(Synced::NotNow)));
    assert_eq!(asked, [obex::CONNECT, obex::PUT, obex::DISCONNECT].repeat(8));
}

/// An inbox takes the CONNECT whatever it names, and gives it no number: nothing is put into it.
#[test]
fn an_inbox_alone_does_not_synchronise() {
    let (r, asked) = synchronise(None);
    assert!(
        matches!(&r, Err(JobError::Irda(e)) if e.to_string().contains("does not synchronise")),
        "{r:?}"
    );
    assert_eq!(asked, [obex::CONNECT, obex::DISCONNECT]);
}
