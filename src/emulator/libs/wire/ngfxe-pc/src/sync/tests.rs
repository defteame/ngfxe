// SPDX-License-Identifier: MPL-2.0

//! A whole synchronisation with a phone that has one contact of its own, over OBEX packets smaller than its messages;
//! a phone that takes none now, one that ends it, what a phone's answer about its version says, and what the log gets.

use alloc::string::{String, ToString as _};
use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

use ngfxe_syncml::message::{self, Message};
use ngfxe_syncml::tag::{self, Tag};
use ngfxe_syncml::wbxml::Writer;

use super::*;
use crate::io::{Io, Task};
use crate::job::{JobId, Outcome, Transport, Update};
use crate::obex::{self, Value};
use crate::virtual_pc::line;

const ANN: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Ann\r\nTEL:100\r\nEND:VCARD\r\n";
const BOB: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Bob\r\nTEL:200\r\nEND:VCARD\r\n";
/// The phone's OBEX packets: shorter than its messages and the service's.
const MAX: u16 = 128;

/// What the phone does with the first message.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Way {
    Takes,
    /// It refuses it so many times.
    Refuses(usize),
    /// It ends the session after its first message.
    Ends,
    /// It leaves the session after its first message: it refuses the answer to it.
    Leaves,
    /// It takes that one, and has no message more.
    Dumb,
    /// Its cable is pulled out as the PC's own entries come.
    Cut,
    /// Its OBEX is another service's.
    Inbox,
    /// It takes that one, and doesn't say how many more contacts it has room for.
    Mute,
}

/// The phone's synchronisation service, itself the link.
struct Phone {
    io: Io,
    way: Way,
    /// The PC's message so far.
    put: Vec<u8>,
    /// Its own that waits, and how many it has written.
    get: Vec<u8>,
    said: u32,
    /// Its contacts, by their contents.
    contacts: Vec<Vec<u8>>,
    /// The CONNECT's Target, and the requests' kinds in order.
    target: Vec<u8>,
    asked: Vec<u8>,
}

fn place(w: &mut Writer, t: Tag, uri: &str) {
    w.open(t);
    w.text(tag::LOC_URI, uri);
    w.close();
}

impl Phone {
    /// Its next message: `body` between the header and the end.
    fn write(&mut self, session: &str, body: impl FnOnce(&mut Writer)) {
        self.said += 1;
        let mut w = Writer::new(tag::SYNCML_11, "");
        w.open(tag::SYNC_ML);
        w.open(tag::SYNC_HDR);
        w.text(tag::VER_DTD, "1.1");
        w.text(tag::VER_PROTO, "SyncML/1.1");
        w.text(tag::SESSION_ID, session);
        w.text(tag::MSG_ID, &self.said.to_string());
        place(&mut w, tag::TARGET, "the PC");
        place(&mut w, tag::SOURCE, "a phone");
        w.close();
        w.open(tag::SYNC_BODY);
        body(&mut w);
        w.empty(tag::FINAL);
        w.close();
        w.close();
        self.get = w.finish();
    }

    /// The PC's message `m`: the phone's next, if there is one.
    fn hear(&mut self, m: &Message) {
        let session = m.header.session.clone();
        match self.said {
            0 => {
                let alert = m
                    .commands
                    .iter()
                    .find(|c| c.tag == tag::ALERT)
                    .expect("what is asked for");
                assert_eq!(
                    (alert.data.as_str(), alert.items[0].source.as_str()),
                    ("206", "contacts")
                );
                self.write(&session, |w| {
                    w.open(tag::ALERT);
                    w.text(tag::CMD_ID, "1");
                    w.text(tag::DATA, "201");
                    w.open(tag::ITEM);
                    place(w, tag::TARGET, "contacts");
                    place(w, tag::SOURCE, "/telecom/pb.vcf");
                    w.open(tag::META);
                    w.open(tag::ANCHOR);
                    w.text(tag::LAST, "0");
                    w.text(tag::NEXT, "1");
                    w.close();
                    w.close();
                    w.close();
                    w.close();
                });
            }
            1 if self.way == Way::Ends => self.write(&session, |w| {
                w.open(tag::ALERT);
                w.text(tag::CMD_ID, "1");
                w.text(tag::DATA, "223");
                w.close();
            }),
            1 => {
                let (own, says) = (self.contacts[0].clone(), self.way != Way::Mute);
                self.write(&session, |w| {
                    w.open(tag::SYNC);
                    w.text(tag::CMD_ID, "1");
                    place(w, tag::TARGET, "contacts");
                    place(w, tag::SOURCE, "/telecom/pb.vcf");
                    if says {
                        // of 500: the one it names is all it has
                        w.open(tag::META);
                        w.open(tag::MEM);
                        w.text(tag::FREE_ID, "499");
                        w.close();
                        w.close();
                    }
                    w.open(tag::REPLACE);
                    w.text(tag::CMD_ID, "2");
                    w.open(tag::ITEM);
                    place(w, tag::SOURCE, "7");
                    w.open(tag::META);
                    w.text(tag::TYPE, "text/x-vcard");
                    w.close();
                    w.opaque(tag::DATA, &own);
                    w.close();
                    w.close();
                    w.close();
                });
            }
            2 => {
                let theirs = m
                    .commands
                    .iter()
                    .filter(|c| c.tag == tag::SYNC)
                    .flat_map(|c| &c.commands);
                let new: Vec<(String, Vec<u8>)> = theirs.map(|c| (c.id.clone(), c.items[0].data.clone())).collect();
                let about = m.header.id.clone();
                self.write(&session, |w| {
                    for (k, (id, _)) in new.iter().enumerate() {
                        w.open(tag::STATUS);
                        w.text(tag::CMD_ID, &(k + 1).to_string());
                        w.text(tag::MSG_REF, &about);
                        w.text(tag::CMD_REF, id);
                        w.text(tag::DATA, "201");
                        w.close();
                    }
                });
                self.contacts.extend(new.into_iter().map(|(_, d)| d));
            }
            _ => {}
        }
    }

    /// The answer to one request.
    fn answer(&mut self, pkt: &[u8]) -> Vec<u8> {
        self.asked.push(pkt[0]);
        let h = obex::headers(&pkt[if pkt[0] == obex::CONNECT { 7 } else { 3 }..]);
        match pkt[0] {
            obex::CONNECT => {
                if let Some(Value::Bytes(t)) = h.fields.get(&obex::HI_TARGET) {
                    self.target.clone_from(t);
                }
                let [m, l] = MAX.to_be_bytes();
                let mut b = vec![0x10, 0, m, l];
                if self.way != Way::Inbox {
                    b.extend(obex::connection_id(5));
                }
                obex::packet(obex::SUCCESS, &b)
            }
            obex::PUT if self.way == Way::Leaves && self.said == 1 => obex::packet(FORBIDDEN, &[]),
            obex::GET if self.way == Way::Dumb && self.said == 2 => obex::packet(0xC4, &[]),
            obex::PUT if matches!(self.way, Way::Refuses(n) if n > 0) => {
                self.way = match self.way {
                    Way::Refuses(n) => Way::Refuses(n - 1),
                    w => w,
                };
                obex::packet(FORBIDDEN, &[])
            }
            obex::PUT | obex::PUT_FINAL => {
                self.put.extend(h.body.unwrap_or_default());
                if pkt[0] == obex::PUT {
                    return obex::packet(obex::CONTINUE, &[]);
                }
                let m = message::read(&core::mem::take(&mut self.put)).expect("a message");
                self.hear(&m);
                obex::packet(obex::SUCCESS, &[])
            }
            obex::GET => {
                let n = self.get.len().min(usize::from(MAX) - 6);
                let part: Vec<u8> = self.get.drain(..n).collect();
                if self.get.is_empty() {
                    obex::packet(obex::SUCCESS, &obex::bytes(obex::HI_END_OF_BODY, &part))
                } else {
                    obex::packet(obex::CONTINUE, &obex::bytes(obex::HI_BODY, &part))
                }
            }
            _ => obex::packet(obex::SUCCESS, &[]),
        }
    }
}

impl Carrier for Phone {
    fn io(&self) -> &Io {
        &self.io
    }
    fn log(&mut self, _: &str) {}
    async fn exchange(&mut self, packet: &[u8]) -> Result<Vec<u8>, Error> {
        assert!(packet[0] == obex::CONNECT || packet.len() <= usize::from(MAX));
        if self.way == Way::Cut && self.said == 2 && matches!(packet[0], obex::PUT | obex::PUT_FINAL) {
            return Err(Error::Timeout(String::from("the cable is out")));
        }
        Ok(self.answer(packet))
    }
}

/// Bob on the PC and Ann on the phone, synchronised with a phone that goes `way`.
fn synchronise(way: Way) -> (Synced, Phone) {
    let (r, phone) = attempt(way);
    (r.expect("no error"), phone)
}

/// [`synchronise`], errors and all.
fn attempt(way: Way) -> (Result<Synced, Error>, Phone) {
    let mut pc = Box::new(Service::default());
    assert_eq!(pc.put(&[("text/x-vcard", BOB)]), Ok(1));
    session(way, vec![ANN.to_vec()], pc)
}

/// One session of `pc` with a phone that goes `way` and has `contacts`.
fn session(way: Way, contacts: Vec<Vec<u8>>, pc: Box<Service>) -> (Result<Synced, Error>, Phone) {
    let io = Io::new(Duration::ZERO);
    let mut phone = Phone {
        io: io.clone(),
        way,
        put: Vec::new(),
        get: Vec::new(),
        said: 0,
        contacts,
        target: Vec::new(),
        asked: Vec::new(),
    };
    let mut t = Task::new(async move {
        let service = service();
        let client = Client::connect(&mut phone, obex::files::target(&service), 0x2000)
            .await
            .unwrap();
        let r = run(
            &mut phone,
            client,
            pc,
            (&[String::from("contacts")], &Names::default()),
            0x2000,
        )
        .await;
        (r, phone)
    });
    for s in 0..60 {
        io.tick(Duration::from_secs(s));
        if let Some(r) = t.poll(&io) {
            return r;
        }
    }
    panic!("it waits for ever")
}

/// Both have both contacts after it, and the PC did not ask for a message once the session was over.
#[test]
fn both_have_the_same_contacts_after_it() {
    let (r, phone) = synchronise(Way::Takes);
    let Synced::Done(mut pc) = r else { panic!("{r:?}") };
    assert_eq!(phone.target, TARGET);
    assert_eq!(phone.contacts, [ANN, BOB]);
    let mut held: Vec<&[u8]> = pc.stores[0].entries.iter().map(|e| e.data.as_slice()).collect();
    held.sort_unstable();
    assert_eq!(held, [ANN, BOB]);
    let told = pc.take_told();
    assert_eq!((told.len(), told[0].added, told[0].sent, told[0].refused), (1, 1, 1, 0));
    assert_eq!(
        phone.asked[phone.asked.len() - 2..],
        [obex::PUT_FINAL, obex::DISCONNECT]
    );
}

/// A phone that doesn't say how many more contacts it has room for may have some it doesn't name. The PC's own one isn't
/// sent by itself, however often they synchronise: it is marked as one that may be there, which the app names, and goes
/// when its person asks for it.
#[test]
fn a_phone_that_does_not_say_its_room_gets_what_is_asked_for() {
    let mut pc = Box::new(Service::default());
    assert_eq!(pc.put(&[("text/x-vcard", BOB)]), Ok(1));
    let mut contacts = vec![ANN.to_vec()];
    for (asked, sent) in [(false, 0), (false, 0), (true, 1)] {
        if asked {
            pc.send_unsure();
        }
        let (r, phone) = session(Way::Mute, contacts, pc);
        let Ok(Synced::Done(after)) = r else { panic!("{r:?}") };
        (pc, contacts) = (after, phone.contacts);
        let told = pc.take_told();
        assert_eq!((told[0].sent, told[0].refused), (sent, 0), "{asked}");
        let mut held: Vec<(&[u8], bool)> = pc.stores[0].entries.iter().map(|e| (&*e.data, e.sent)).collect();
        held.sort_unstable();
        assert_eq!(held, [(ANN, false), (BOB, !asked)]);
        assert_eq!(contacts.len(), if asked { 2 } else { 1 });
    }
    assert_eq!(contacts, [ANN, BOB]);
}

/// The phone's log gets what was done and how many entries there are, and nothing of what they say.
#[test]
fn the_log_has_no_entry_s_content() {
    let (r, _) = synchronise(Way::Takes);
    let done = Update::Finished {
        id: JobId(3),
        result: Ok(Outcome::Synced(r)),
    };
    assert_eq!(
        line(7, Transport::Usb, &done),
        "PC        step 7 USB job #3 done: Synced(Done { told: [Told { store: \"Contacts\", added: 1, changed: 0, \
         deleted: 0, sent: 1, refused: 0 }], entries: [2, 0, 0] })"
    );
}

/// A phone that is not at its start screen, or whose clock is not set, refuses the first message however often it is
/// offered; one that shows a note about its new cable takes it when the note is gone.
#[test]
fn the_first_message_is_offered_again() {
    let (r, phone) = synchronise(Way::Refuses(usize::MAX));
    assert_eq!(r, Synced::NotNow);
    let one = [obex::CONNECT, obex::PUT, obex::DISCONNECT];
    assert_eq!(phone.asked, one.repeat(OFFERS), "each in a session of its own");
    assert_eq!(phone.said, 0);
    assert_eq!(phone.io.take_standing(), None, "nothing went either way");
    let (r, phone) = synchronise(Way::Refuses(OFFERS - 1));
    assert!(matches!(r, Synced::Done(_)), "{r:?}");
    assert_eq!(phone.contacts, [ANN, BOB]);
    assert_eq!(phone.io.now(), PAUSE * 7, "a pause between two of them");
}

/// A phone may end it in SyncML's own way, or refuse the PC's next message, or have none more of its own.
#[test]
fn a_phone_may_end_it() {
    for way in [Way::Ends, Way::Leaves, Way::Dumb] {
        let (r, phone) = synchronise(way);
        assert_eq!(r, Synced::Ended, "{way:?}");
        assert_eq!(phone.contacts, [ANN], "{way:?}");
        assert_eq!(phone.asked.last(), Some(&obex::DISCONNECT), "{way:?}");
    }
}

/// After a session that broke off the PC still has what the phone reported, which it does not report again, and knows
/// which of its own entries were on their way.
#[test]
fn a_session_that_breaks_off_loses_nothing() {
    let (r, phone) = attempt(Way::Cut);
    assert!(matches!(r, Err(Error::Timeout(_))), "{r:?}");
    let standing = phone.io.take_standing().expect("the PC's stores");
    let step = Update::Service {
        id: JobId(3),
        service: standing.clone(),
    };
    assert_eq!(
        line(7, Transport::Usb, &step),
        "PC        step 7 USB job #3: Standing { entries: [2, 0, 0], on_the_way: 1 }"
    );
    let Standing(mut pc) = standing;
    pc.left();
    let held: Vec<(&[u8], bool)> = pc.stores[0].entries.iter().map(|e| (&*e.data, e.sent)).collect();
    assert_eq!(held, [(BOB, true), (ANN, false)]);
}

/// An inbox takes the CONNECT too, but gives it no number: nothing is sent into it.
#[test]
fn an_inbox_is_no_synchronisation_service() {
    let (r, phone) = attempt(Way::Inbox);
    assert!(
        matches!(&r, Err(Error::Protocol(w)) if w.contains("does not synchronise")),
        "{r:?}"
    );
    assert_eq!(phone.asked, [obex::CONNECT, obex::DISCONNECT]);
}

/// The answers a 6230 with 05.50 gives with and without a hardware version, and others \[C:run\].
#[test]
fn the_version_is_asked_for_and_read() {
    let with = [
        0x01, 0x43, 0x00, 0x08, 0x00, 0x01, 0x49, 0x0C, 0x00, 0x05, b'0', b'7', b'2', b'0', 0, 0, 0, 0,
    ];
    assert_eq!(has_version(&with), Some(true));
    assert_eq!(has_version(&[0x01, 0x43, 0x00, 0x08, 0x01, 0x00]), Some(false));
    let mut empty = with;
    empty[10] = 0;
    assert_eq!(has_version(&empty), Some(false), "a block with no text");
    assert_eq!(has_version(&[0x01, 0x43, 0x00, 0x0A, 0x00]), None, "another message");
    assert_eq!(has_version(&[]), None);
}
