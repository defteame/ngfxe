// SPDX-License-Identifier: MPL-2.0

//! The operator's Sync service through the proxy, against a scripted handset: a contact each way, the network and the
//! service saved and loaded between two messages, and the operator's site at its name without the service.

#[path = "support/handset.rs"]
mod handset;

use handset::{MS, ask_proxy, net_with, read_answer, split};
use ngfxe_emu_core::sync::{SyncEntry, SyncReport, SyncStage, SyncStore};
use ngfxe_ipnet::sync::{self, CALENDAR, CONTACTS, NOTES, URL};
use ngfxe_ipnet::{Network, Services};
use ngfxe_syncml::message::{self, Message};
use ngfxe_syncml::tag::{self, Tag};
use ngfxe_syncml::wbxml::Writer;

const ANN: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Ann\r\nTEL;CELL:100\r\nEND:VCARD\r\n";
const BOB: &[u8] = b"BEGIN:VCARD\r\nVERSION:2.1\r\nN:Bob\r\nTEL;CELL:200\r\nEND:VCARD\r\n";

fn net(sync: bool) -> Network {
    let mut n = net_with(Services {
        sync,
        ..Services::default()
    });
    n.set_output(false, true);
    n
}

fn contact(card: &[u8]) -> SyncEntry {
    SyncEntry {
        content_type: String::from("text/x-vcard"),
        data: card.to_vec(),
    }
}

/// What the service has to tell the host.
fn report(n: &mut Network) -> SyncReport {
    n.sync_mut().unwrap().take_report().expect("something to tell")
}

fn place(w: &mut Writer, t: Tag, uri: &str) {
    w.open(t);
    w.text(tag::LOC_URI, uri);
    w.close();
}

/// A phone's message number `number` with `body`, the last of its package.
fn said(number: u32, body: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let mut w = Writer::new(tag::SYNCML_11, "");
    w.open(tag::SYNC_ML);
    w.open(tag::SYNC_HDR);
    w.text(tag::VER_DTD, "1.1");
    w.text(tag::VER_PROTO, "SyncML/1.1");
    w.text(tag::SESSION_ID, "1");
    w.text(tag::MSG_ID, &number.to_string());
    place(&mut w, tag::TARGET, URL);
    place(&mut w, tag::SOURCE, "a phone");
    w.close();
    w.open(tag::SYNC_BODY);
    body(&mut w);
    w.empty(tag::FINAL);
    w.close();
    w.close();
    w.finish()
}

/// The phone's alert to synchronise the store `uri` with its changes.
fn alert(w: &mut Writer, uri: &str) {
    w.open(tag::ALERT);
    w.text(tag::CMD_ID, "1");
    w.text(tag::DATA, "200");
    w.open(tag::ITEM);
    place(w, tag::TARGET, uri);
    place(w, tag::SOURCE, "C:Contacts.cdb");
    w.open(tag::META);
    w.open(tag::ANCHOR);
    w.text(tag::NEXT, "1");
    w.close();
    w.close();
    w.close();
    w.close();
}

/// Posts `body` on a connection of its own from `sport`; the answer's head and body.
fn post(n: &mut Network, sport: u16, body: &[u8]) -> (String, Vec<u8>) {
    let mut r = format!(
        "POST {URL} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/vnd.syncml+wbxml\r\nContent-Length: {}\r\n\r\n",
        sync::HOST,
        body.len()
    )
    .into_bytes();
    r.extend_from_slice(body);
    let next = ask_proxy(n, sport, &r);
    split(&read_answer(n, sport, r.len(), next, 2 * MS))
}

fn read(answer: &(String, Vec<u8>)) -> Message {
    let head = &answer.0;
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert!(
        head.contains("Content-Type: application/vnd.syncml+wbxml\r\n"),
        "{head}"
    );
    message::read(&answer.1).expect("a SyncML message")
}

#[test]
fn a_contact_goes_each_way_across_a_snapshot() {
    let mut n = net(true);
    assert_eq!(n.sync_mut().unwrap().take_report(), None);
    assert_eq!(n.sync_mut().unwrap().put(&[contact(BOB)], false), Ok(1));
    let r = report(&mut n);
    assert_eq!((r.stage, r.counts.len()), (SyncStage::None, 0));
    assert_eq!(r.entries, Some(vec![contact(BOB)]));
    let asked = said(1, |w| alert(w, CONTACTS));
    let a = read(&post(&mut n, 1030, &asked));
    let alert = a.commands.iter().find(|c| c.tag == tag::ALERT).expect("its alert");
    assert_eq!(alert.data, "201", "never met: everything is compared");
    let r = report(&mut n);
    assert_eq!((r.stage, r.entries), (SyncStage::Running, None));

    let (ip, stores) = (
        ngfxe_emu_state::save("net.ip", &mut n).unwrap(),
        ngfxe_emu_state::save(sync::SECTION.name, n.sync_mut().unwrap()).unwrap(),
    );
    let mut n = net(true);
    ngfxe_emu_state::load("net.ip", &mut n, &ip).unwrap_or_else(|e| panic!("load: {}", e.why));
    ngfxe_emu_state::load(sync::SECTION.name, n.sync_mut().unwrap(), &stores)
        .unwrap_or_else(|e| panic!("load: {}", e.why));
    let r = report(&mut n);
    assert_eq!(
        (r.stage, r.entries),
        (SyncStage::Running, Some(vec![contact(BOB)])),
        "what was loaded is told"
    );

    let ann = said(2, |w| {
        w.open(tag::SYNC);
        w.text(tag::CMD_ID, "1");
        place(w, tag::TARGET, CONTACTS);
        place(w, tag::SOURCE, "C:Contacts.cdb");
        w.open(tag::REPLACE);
        w.text(tag::CMD_ID, "2");
        w.open(tag::ITEM);
        place(w, tag::SOURCE, "7");
        w.open(tag::META);
        w.text(tag::TYPE, "text/x-vcard");
        w.close();
        w.opaque(tag::DATA, ANN);
        w.close();
        w.close();
        w.close();
    });
    let a = read(&post(&mut n, 1031, &ann));
    let sent = a
        .commands
        .iter()
        .find(|c| c.tag == tag::SYNC)
        .expect("the service's entries");
    assert_eq!(sent.commands[0].items[0].data, BOB);
    let r = report(&mut n);
    assert_eq!(
        (r.stage, r.counts[0].store, r.counts[0].added),
        (SyncStage::Running, SyncStore::Contacts, 1)
    );

    // the phone says no more: two minutes later the host hears that it stopped, and what the service has by then
    let mut now = n.next_due().expect("the phone is waited for");
    n.poll(now);
    let end = n.sync().unwrap().next_due(MS).expect("the phone is waited for");
    assert!(
        end > now + 100_000 * MS && end <= now + 120_000 * MS,
        "{end} from {now}"
    );
    while let Some(t) = n.next_due().filter(|t| *t < end) {
        now = now.max(t);
        n.poll(now);
        assert_eq!(n.sync_mut().unwrap().take_report(), None, "at {now}");
    }
    n.poll(end);
    let r = report(&mut n);
    assert_eq!(
        (r.stage, r.entries),
        (SyncStage::Silent, Some(vec![contact(BOB), contact(ANN)]))
    );
    assert_eq!(n.sync().unwrap().next_due(MS), None);
}

/// A synchronisation cancelled on the phone: it closes its connection with no word to the service.
#[test]
fn a_phone_that_hangs_up_has_stopped_until_it_speaks_again() {
    let mut n = net(true);
    n.phone_left();
    assert_eq!(n.sync_mut().unwrap().take_report(), None, "nothing to stop");
    let asked = |number| said(number, |w| alert(w, CONTACTS));
    let _ = read(&post(&mut n, 1030, &asked(1)));
    assert_eq!(report(&mut n).stage, SyncStage::Running);
    let _ = n.take_notes();
    n.phone_left();
    let r = report(&mut n);
    assert_eq!((r.stage, r.entries), (SyncStage::Ended, Some(vec![])));
    assert_eq!(
        n.take_notes(),
        ["the operator's Sync service: the phone closed its connection in the middle of its synchronisation"]
    );
    assert_eq!(n.sync().unwrap().next_due(MS), None);
    n.phone_left();
    assert_eq!(n.sync_mut().unwrap().take_report(), None, "told once");

    let stores = ngfxe_emu_state::save(sync::SECTION.name, n.sync_mut().unwrap()).unwrap();
    let mut n = net(true);
    ngfxe_emu_state::load(sync::SECTION.name, n.sync_mut().unwrap(), &stores)
        .unwrap_or_else(|e| panic!("load: {}", e.why));
    assert_eq!(report(&mut n).stage, SyncStage::Ended, "saved with the service");

    let _ = read(&post(&mut n, 1031, &asked(2)));
    assert_eq!(report(&mut n).stage, SyncStage::Running, "it goes on after all");
}

#[test]
fn a_note_is_kept_beside_the_contacts() {
    let mut n = net(true);
    let note = SyncEntry {
        content_type: String::from("text/plain"),
        data: b"Milk, bread".to_vec(),
    };
    let s = n.sync_mut().unwrap();
    assert_eq!(s.put(&[note.clone(), contact(BOB)], false), Ok(2));
    assert_eq!(
        s.entries(NOTES).collect::<Vec<_>>(),
        [("text/plain", &b"Milk, bread"[..])]
    );
    assert_eq!((s.entries(CONTACTS).count(), s.entries(CALENDAR).count()), (1, 0));
    assert_eq!(s.put(std::slice::from_ref(&note), false), Ok(0), "it has it");
    let r = report(&mut n);
    assert_eq!((r.stage, r.entries), (SyncStage::None, Some(vec![contact(BOB), note])));
    let picture = SyncEntry {
        content_type: String::from("image/jpeg"),
        data: vec![0xFF, 0xD8],
    };
    let why = n.sync_mut().unwrap().put(&[picture], false).unwrap_err();
    assert!(why.contains("plain texts"), "{why}");
}

/// A contact went to the phone and the phone left: it is named once the service waits no more, and goes again only when
/// asked to.
#[test]
fn what_may_be_at_the_phone_is_named() {
    let mut n = net(true);
    assert_eq!(n.sync_mut().unwrap().put(&[contact(ANN), contact(BOB)], false), Ok(2));
    let _ = read(&post(&mut n, 1030, &said(1, |w| alert(w, CONTACTS))));
    let nothing = said(2, |w| {
        w.open(tag::SYNC);
        w.text(tag::CMD_ID, "1");
        place(w, tag::TARGET, CONTACTS);
        place(w, tag::SOURCE, "C:Contacts.cdb");
        w.close();
    });
    let a = read(&post(&mut n, 1031, &nothing));
    let sync = a.commands.iter().find(|c| c.tag == tag::SYNC).expect("its entries");
    assert_eq!(sync.commands.len(), 2);
    assert_eq!(n.sync_mut().unwrap().put(&[], true), Ok(0));
    let r = report(&mut n);
    assert_eq!((r.stage, r.unsure), (SyncStage::Running, vec![]), "on their way");
    n.phone_left();
    let r = report(&mut n);
    assert_eq!((r.stage, r.unsure), (SyncStage::Ended, vec![0, 1]));
    assert_eq!(n.sync_mut().unwrap().put(&[], true), Ok(0));
    assert!(report(&mut n).unsure.is_empty());
}

/// What the phone refuses is told with the end of the synchronisation.
#[test]
fn what_the_phone_refused_is_named() {
    let mut n = net(true);
    assert_eq!(n.sync_mut().unwrap().put(&[contact(ANN), contact(BOB)], false), Ok(2));
    let _ = read(&post(&mut n, 1030, &said(1, |w| alert(w, CONTACTS))));
    let nothing = said(2, |w| {
        w.open(tag::SYNC);
        w.text(tag::CMD_ID, "1");
        place(w, tag::TARGET, CONTACTS);
        place(w, tag::SOURCE, "C:Contacts.cdb");
        w.close();
    });
    let a = read(&post(&mut n, 1031, &nothing));
    let sync = a.commands.iter().find(|c| c.tag == tag::SYNC).expect("its entries");
    let answers = said(3, |w| {
        for (c, code) in sync.commands.iter().zip(["201", "420"]) {
            w.open(tag::STATUS);
            w.text(tag::CMD_ID, &c.id);
            w.text(tag::MSG_REF, &a.header.id);
            w.text(tag::CMD_REF, &c.id);
            w.text(tag::DATA, code);
            w.close();
        }
    });
    let _ = report(&mut n);
    post(&mut n, 1032, &answers);
    let r = report(&mut n);
    assert_eq!((r.stage, r.refused), (SyncStage::Done, vec![contact(BOB)]));
}

/// A computer has the service for a while and brings it back: the host hears what changed, and nothing where nothing
/// did.
#[test]
fn the_service_goes_and_comes_back() {
    let mut n = net(true);
    let s = n.sync_mut().unwrap();
    assert_eq!(s.put(&[contact(BOB)], false), Ok(1));
    report(&mut n);
    let s = n.sync_mut().unwrap();
    let mut away = s.service.clone();
    assert_eq!(s.put_back(&away.octets()), Ok(()));
    assert_eq!(s.take_report(), None, "as it was");
    assert_eq!(away.put(&[("text/x-vcard", ANN)]), Ok(1));
    let octets = away.octets();
    assert_eq!(s.put_back(&octets), Ok(()));
    assert_eq!(s.service, away);
    assert_eq!(report(&mut n).entries, Some(vec![contact(BOB), contact(ANN)]));

    let s = n.sync_mut().unwrap();
    for (what, bad) in [("nothing", vec![]), ("cut short", octets[..octets.len() - 1].to_vec())] {
        assert!(s.put_back(&bad).is_err(), "{what}");
        assert_eq!(s.service, away, "{what}");
        assert_eq!(s.take_report(), None, "{what}");
    }
}

#[test]
fn what_is_no_message_is_refused_and_noted() {
    let mut n = net(true);
    let (head, _) = post(&mut n, 1032, b"hello");
    assert!(head.starts_with("HTTP/1.1 400 "), "{head}");
    let notes = n.take_notes();
    assert!(notes.iter().any(|l| l.contains("no SyncML 1.1 message")), "{notes:?}");
}

#[test]
fn without_the_service_its_name_is_the_operators_site() {
    let mut n = net(false);
    let (head, _) = post(&mut n, 1033, b"hello");
    assert!(
        head.contains("Content-Type: application/vnd.wap.xhtml+xml\r\n"),
        "{head}"
    );
}

/// A phone whose own Sync program is not to use the service is turned away before its message is read: nothing begins,
/// and what is kept for it stays as it is.
#[test]
fn a_phone_turned_away_begins_nothing() {
    let mut n = net(true);
    let s = n.sync_mut().unwrap();
    s.by_pc = true;
    assert_eq!(s.put(&[contact(ANN)], false), Ok(1));
    let kept = s.service.clone();
    let _ = report(&mut n);
    let (head, _) = post(&mut n, 1030, &said(1, |w| alert(w, CONTACTS)));
    assert!(head.starts_with("HTTP/1.1 403"), "{head}");
    let s = n.sync_mut().unwrap();
    assert_eq!((s.stage(), s.take_report()), (SyncStage::None, None));
    assert_eq!(s.service, kept);
}
