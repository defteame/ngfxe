// SPDX-License-Identifier: MPL-2.0

//! The PDUs against OMA-MMS-ENC and the phones' measured forms; the MMSC's store and forward.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_transcode::image::{self, Image};

use super::{
    ECHO_DELAY_S, EXPIRY_S, INBOX_MAX, MESSAGE_MAX, Mmsc, PARTS_MAX, PICTURE, PUSH_MAX, REPORT_DELAY_S, SECTION,
    location, tid_of,
};
use crate::gate::{Req, Resp};
use ngfxe_media::mms::{self as pdu, Envelope, Part, status, ty};

fn text_part(s: &str) -> Part {
    Part {
        content_type: String::from("text/plain; charset=utf-8"),
        name: String::from("text.txt"),
        content_id: String::new(),
        data: s.as_bytes().to_vec(),
    }
}

/// A picture of `w` × `h`: a sky and a sun.
fn picture(w: u32, h: u32) -> Image {
    let mut img = Image::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let sun =
                (x as i64 - i64::from(w) * 3 / 4).pow(2) + (y as i64 - i64::from(h) / 4).pow(2) < i64::from(h * h / 36);
            img.px[(y * w + x) as usize] = if sun {
                [255, 220, 90, 255]
            } else {
                [40, 90, (200 - y * 100 / h) as u8, 255]
            };
        }
    }
    img
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let (idx, pal, t) = image::quantize(&picture(w, h), 64);
    image::png::encode(w, h, &idx, &pal, t)
}

fn post(body: Vec<u8>) -> Req {
    Req {
        method: String::from("POST"),
        url: String::from("http://mms.operator/"),
        headers: Vec::new(),
        content_type: String::from(pdu::MEDIA),
        body,
    }
}

fn get(url: &str) -> Req {
    Req {
        method: String::from("GET"),
        url: String::from(url),
        ..Req::default()
    }
}

/// The MMSC's `m-notification-ind` (ENC §6.2) equals octets typed from the field encodings (§7.2): type, transaction,
/// version 1.0, `From` (value length, address-present token, typed address), subject, class Personal, size (long
/// integer), relative expiry, content location.
#[test]
fn a_notification_is_written_as_the_specification_says() {
    let n = pdu::notification("mms7", "+15551234", "Hi", 1207, EXPIRY_S, "http://mms.operator/m/7");
    let mut want = alloc::vec![0x8C, 0x82, 0x98];
    want.extend_from_slice(b"mms7\0");
    want.extend_from_slice(&[0x8D, 0x90, 0x89, 0x15, 0x80]);
    want.extend_from_slice(b"+15551234/TYPE=PLMN\0");
    want.push(0x96);
    want.extend_from_slice(b"Hi\0");
    want.extend_from_slice(&[
        0x8A, 0x80, 0x8E, 0x02, 0x04, 0xB7, 0x88, 0x05, 0x81, 0x03, 0x09, 0x3A, 0x80, 0x83,
    ]);
    want.extend_from_slice(b"http://mms.operator/m/7\0");
    assert_eq!(n, want);
    let p = pdu::read(&n, PARTS_MAX).unwrap();
    assert_eq!(
        (
            p.kind,
            p.tid.as_str(),
            p.version,
            p.from.as_str(),
            p.subject.as_str(),
            p.size
        ),
        (ty::NOTIFICATION_IND, "mms7", pdu::VERSION_1_0, "+15551234", "Hi", 1207)
    );
    assert_eq!(p.location, "http://mms.operator/m/7");
}

/// An `m-delivery-ind` equals octets typed from WAP-209 (§6.5's fields, §7.2's encodings, §7.3's numbers): type, version
/// 1.0, `Message-ID`, `To`, `Date` (a long integer) and `X-Mms-Status`, retrieved or rejected.
#[test]
fn a_delivery_report_is_written_as_the_specification_says() {
    for (s, octet) in [(status::RETRIEVED, 0x81), (status::REJECTED, 0x82)] {
        let n = pdu::delivery("7@mms.operator", "+15551234", 1_790_000_000, s);
        let mut want = alloc::vec![0x8C, 0x86, 0x8D, 0x90, 0x8B];
        want.extend_from_slice(b"7@mms.operator\0");
        want.push(0x97);
        want.extend_from_slice(b"+15551234/TYPE=PLMN\0");
        want.extend_from_slice(&[0x85, 0x04, 0x6A, 0xB1, 0x3B, 0x80, 0x95, octet]);
        assert_eq!(n, want);
        assert_eq!(pdu::kind(&n), Some(ty::DELIVERY_IND));
        let p = pdu::read(&n, PARTS_MAX).unwrap();
        assert_eq!(
            (p.kind, p.to.as_slice(), p.date, p.status),
            (ty::DELIVERY_IND, &[String::from("+15551234")][..], 1_790_000_000, octet)
        );
    }
}

/// An `m-send-req` in the 6220's form reads into its recipients and parts (\[C:run\]; built from the measured form, not
/// captured: 1.0, `From` the insert-address token, no delivery report, one typed `To`, `multipart.related` of type
/// `application/smil` with `start`; each part with a general-form content type, charset and name, `Content-ID`,
/// `Content-Location`, `Content-Disposition`).
#[test]
fn a_phones_send_request_reads() {
    let mut b = alloc::vec![0x8C, 0x80, 0x98];
    b.extend_from_slice(b"Tx01\0");
    b.extend_from_slice(&[0x8D, 0x90, 0x89, 0x01, 0x81, 0x86, 0x81, 0x97]);
    b.extend_from_slice(b"5550100/TYPE=PLMN\0");
    // Content-Type: a value length, multipart.related, type=application/smil, start=<s1>
    let mut ct = alloc::vec![0xB3, 0x89];
    ct.extend_from_slice(b"application/smil\0");
    ct.push(0x8A);
    ct.extend_from_slice(b"<s1>\0");
    b.push(0x84);
    b.push(ct.len() as u8);
    b.extend(ct);
    // two entries: SMIL (charset utf-8, name), picture (image/jpeg by number, name)
    let smil = b"<smil><body/></smil>";
    let mut h1 = alloc::vec![];
    let mut t1 = alloc::vec![];
    t1.extend_from_slice(b"application/smil\0");
    t1.extend_from_slice(&[0x81, 0xEA, 0x85]);
    t1.extend_from_slice(b"p.smil\0");
    h1.push(t1.len() as u8);
    h1.extend(t1);
    h1.extend_from_slice(&[0xC0, 0x22]);
    h1.extend_from_slice(b"<s1>\0");
    h1.push(0x8E);
    h1.extend_from_slice(b"p.smil\0");
    h1.extend_from_slice(&[0xAE, 0x09, 0x81, 0x86]);
    h1.extend_from_slice(b"p.smil\0");
    let jpeg = [0xFF, 0xD8, 0xFF, 0xD9];
    let mut h2 = alloc::vec![];
    let mut t2 = alloc::vec![0x9E, 0x85];
    t2.extend_from_slice(b"Sky.jpg\0");
    h2.push(t2.len() as u8);
    h2.extend(t2);
    h2.push(0x8E);
    h2.extend_from_slice(b"Sky.jpg\0");
    b.push(0x02);
    for (h, d) in [(&h1, &smil[..]), (&h2, &jpeg[..])] {
        b.push(h.len() as u8);
        b.push(d.len() as u8);
        b.extend_from_slice(h);
        b.extend_from_slice(d);
    }
    let p = pdu::read(&b, PARTS_MAX).unwrap();
    assert_eq!((p.kind, p.tid.as_str(), p.from.as_str()), (ty::SEND_REQ, "Tx01", ""));
    assert_eq!(p.to, ["5550100"]);
    assert_eq!(p.content_type, "application/vnd.wap.multipart.related");
    assert_eq!(p.parts.len(), 2);
    assert_eq!(
        (
            p.parts[0].content_type.as_str(),
            p.parts[0].name.as_str(),
            p.parts[0].content_id.as_str()
        ),
        ("application/smil; charset=utf-8", "p.smil", "s1")
    );
    assert_eq!(p.parts[0].data, smil);
    assert_eq!(
        (p.parts[1].media(), p.parts[1].name.as_str()),
        (String::from("image/jpeg"), "Sky.jpg")
    );
    assert_eq!(p.parts[1].data, jpeg);
    // truncated anywhere: no panic
    for n in 0..b.len() {
        let _ = pdu::read(&b[..n], PARTS_MAX);
    }
}

/// `m-retrieve-conf` and `m-send-req` read back; SMIL makes the body `multipart.related`, else `multipart.mixed`.
#[test]
fn what_is_written_reads_back() {
    let parts = alloc::vec![
        Part {
            content_type: String::from("application/smil; charset=utf-8"),
            name: String::from("mms.smil"),
            content_id: String::from("smil"),
            data: b"<smil/>".to_vec(),
        },
        Part {
            content_type: String::from("image/gif"),
            name: String::from("a.gif"),
            content_id: String::from("p1"),
            data: alloc::vec![0x47, 0x49, 0x46],
        },
        text_part("Hello \u{e9}t\u{e9}"),
    ];
    let to = [String::from("5550100")];
    let r = pdu::retrieve_conf(
        &Envelope {
            tid: "mms3",
            message_id: "3@mms.operator",
            date: 1_790_000_000,
            from: "+15551234",
            to: &to,
            subject: "Gr\u{fc}\u{df}e",
        },
        &parts,
    );
    let p = pdu::read(&r, PARTS_MAX).unwrap();
    assert_eq!(
        (p.kind, p.from.as_str(), p.subject.as_str()),
        (ty::RETRIEVE_CONF, "+15551234", "Gr\u{fc}\u{df}e")
    );
    assert_eq!(p.content_type, "application/vnd.wap.multipart.related");
    assert_eq!(p.parts, parts);
    let s = pdu::send_req("T9", &to, "", &parts[1..]);
    let q = pdu::read(&s, PARTS_MAX).unwrap();
    assert_eq!(
        (q.kind, q.content_type.as_str()),
        (ty::SEND_REQ, "application/vnd.wap.multipart.mixed")
    );
    assert_eq!(q.parts, parts[1..]);
}

/// A message for the phone is notified once with its `m-retrieve-conf`'s size, its picture fitted and SMIL added;
/// the GET returns it and Retrieved drops it.
#[test]
fn a_message_for_the_phone_is_notified_fetched_and_retrieved() {
    let mut m = Mmsc {
        clock: 1_790_000_000,
        ..Mmsc::default()
    };
    let photo = Part {
        content_type: String::from("image/png"),
        name: String::from("photo.png"),
        content_id: String::new(),
        data: png(320, 240),
    };
    let id = m
        .deliver("+15551234", "Hello", alloc::vec![photo, text_part("A picture")])
        .unwrap();
    assert_eq!(id, 1);
    let pushes = m.take_pushes(4, true);
    assert_eq!(pushes.len(), 1);
    let n = pdu::read(&pushes[0], PARTS_MAX).unwrap();
    assert_eq!(
        (n.kind, n.location.as_str()),
        (ty::NOTIFICATION_IND, location(1).as_str())
    );
    let a: Resp = m.serve(&get(&location(1)));
    assert_eq!((a.status, a.content_type.as_str()), (200, pdu::MEDIA));
    assert_eq!(a.body.len() as u32, n.size, "the notification's size is the message's");
    let r = pdu::read(&a.body, PARTS_MAX).unwrap();
    assert_eq!(r.parts.len(), 3, "the SMIL, the picture, the text");
    assert_eq!(r.parts[0].media(), pdu::SMIL);
    let smil = String::from_utf8(r.parts[0].data.clone()).unwrap();
    assert!(smil.contains("cid:p1") && smil.contains("cid:p2"), "{smil}");
    let pic = &r.parts[1];
    let (_, w, h) = image::sniff(&pic.data).unwrap();
    assert!(
        w <= PICTURE.max_w && h <= PICTURE.max_h && pic.data.len() <= PICTURE.max_bytes,
        "{w}x{h}"
    );
    assert!(pic.name.starts_with("photo."), "{}", pic.name);
    assert_eq!(m.inbox[0].fetched, 1);
    m.serve(&post(pdu::notifyresp(&n.tid, status::RETRIEVED)));
    assert!(m.inbox.is_empty());
    assert_eq!((m.n_in, m.n_fetched, m.n_retrieved), (1, 1, 1));
    // a message the phone refuses is dropped and counted; one it defers stays
    let id = m.deliver("+15551234", "", alloc::vec![text_part("2")]).unwrap();
    m.serve(&post(pdu::notifyresp(&alloc::format!("mms{id}"), status::DEFERRED)));
    assert_eq!(m.inbox.len(), 1);
    let octets = m.inbox[0].msg.octets() as u32;
    assert!(
        m.take_refused().is_empty(),
        "neither a message taken nor one deferred is a refusal"
    );
    m.serve(&post(pdu::notifyresp(&alloc::format!("mms{id}"), status::REJECTED)));
    assert!(m.inbox.is_empty());
    assert_eq!(m.n_rejected, 1);
    let told = m.take_refused();
    assert_eq!(told.len(), 1);
    assert_eq!((told[0].id, told[0].octets, told[0].unknown), (id, octets, false));
    assert!(m.take_refused().is_empty(), "each is told once");
    // one it does not know is refused too; one that ran out is not
    for (s, told) in [(status::UNRECOGNISED, 1), (status::EXPIRED, 0)] {
        let id = m.deliver("+15551234", "", alloc::vec![text_part("3")]).unwrap();
        m.serve(&post(pdu::notifyresp(&alloc::format!("mms{id}"), s)));
        assert_eq!(
            m.take_refused().iter().filter(|r| r.id == id && r.unknown).count(),
            told
        );
    }
    // no such message
    assert_eq!(m.serve(&get("http://mms.operator/m/99")).status, 404);
}

/// A notification the phone may have lost goes once more when it is due, the same transaction, so the phone knows it
/// for the same message; one that waits already isn't doubled, and one the phone has asked for doesn't go. A save
/// between the two loads.
#[test]
fn a_notification_goes_again_when_asked_to() {
    let mut m = Mmsc {
        clock: 1_790_000_000,
        ..Mmsc::default()
    };
    m.deliver("+15551234", "Hello", alloc::vec![text_part("a")]).unwrap();
    m.deliver("+15551234", "Hello", alloc::vec![text_part("b")]).unwrap();
    let first = m.take_pushes(4, true);
    m.take_notes();
    // the first short message of a long one has only its beginning
    m.again(&first[1][..40], 50);
    m.again(&first[1][..40], 60);
    m.again(b"no notification", 50);
    assert_eq!(m.pushes.len(), 1);
    let saved = ngfxe_emu_state::save(SECTION.name, &mut m).unwrap();
    let mut t = Mmsc::default();
    ngfxe_emu_state::load(SECTION.name, &mut t, &saved).unwrap();
    for m in [&mut m, &mut t] {
        m.clock = 1_790_000_049;
        assert!(m.take_pushes(4, true).is_empty());
        m.clock += 1;
        assert_eq!(m.take_pushes(4, true), first[1..]);
        m.clock += 3_600;
        assert!(m.take_pushes(4, true).is_empty(), "once");
        assert!(m.take_notes().is_empty());
        m.serve(&get(&location(2)));
        m.again(&first[1], 50);
        assert!(m.pushes.is_empty(), "the phone has it");
    }
}

/// The phone's answer ends it: a fetch, a refusal, and Deferred, which leaves the message where it is. Another
/// message's goes.
#[test]
fn an_answered_notification_goes_no_more() {
    let of = |s: u8| post(pdu::notifyresp("mms1", s));
    for (r, left) in [
        (get(&location(1)), 2),
        (of(status::DEFERRED), 2),
        (of(status::REJECTED), 1),
        (of(status::RETRIEVED), 1),
    ] {
        let mut m = Mmsc::default();
        m.deliver("+1", "", alloc::vec![text_part("x")]).unwrap();
        m.deliver("+1", "", alloc::vec![text_part("y")]).unwrap();
        for n in m.take_pushes(4, true) {
            m.again(&n, 50);
        }
        m.serve(&r);
        assert_eq!((m.inbox.len(), m.pushes.len()), (left, 1), "{}", r.method);
        assert!(m.pushes[0].names(2));
    }
}

/// The names the phone gets at a start with `clock`, given for the run or not: the notification's transaction and
/// address, the message, and the answer to one the phone sends.
fn names(clock: u64, clock_given: bool) -> (String, String, Vec<u8>, Vec<u8>) {
    let mut m = Mmsc {
        clock,
        clock_given,
        ..Mmsc::default()
    };
    // the host and the log count from 1 either way
    assert_eq!(m.deliver("+1", "", alloc::vec![text_part("x")]), Ok(1));
    let n = pdu::read(&m.take_pushes(1, true)[0], PARTS_MAX).unwrap();
    let r = m.serve(&get(&n.location));
    assert_eq!(r.what, "MMS message 1");
    let c = m.serve(&post(pdu::send_req("T", &[String::from("1")], "", &[text_part("b")])));
    assert_eq!(m.take_sent()[0].id, 2);
    m.serve(&post(pdu::notifyresp(&n.tid, status::RETRIEVED)));
    assert!(m.inbox.is_empty());
    let notes = m.take_notes().join("\n");
    for l in [
        "message 1 for the phone",
        "fetched message 1 (",
        "sent message 2 to 1",
        "message 1 retrieved",
    ] {
        assert!(notes.contains(l), "{l}: {notes}");
    }
    (n.tid, n.location, r.body, c.body)
}

/// With a clock given no number comes at two starts of the phone, in none of its names; without one each start counts
/// from 1, as every recorded run does.
#[test]
fn a_messages_number_is_not_given_again_after_another_start() {
    let has = |r: &[u8], id: &str| r.windows(id.len()).any(|w| w == id.as_bytes());
    for (clock, first) in [(1_790_000_000, 843_315_200u32), (1_790_000_060, 843_315_260)] {
        let (tid, at, message, conf) = names(clock, true);
        assert_eq!((tid, at), (tid_of(first), location(first)));
        assert!(has(&message, &alloc::format!("{first}@mms.operator\0")));
        assert!(has(&conf, &alloc::format!("{}@mms.operator\0", first + 1)));
        let (tid, at, message, conf) = names(clock, false);
        assert_eq!((tid.as_str(), at.as_str()), ("mms1", "http://mms.operator/m/1"));
        assert!(has(&message, "1@mms.operator\0"));
        assert!(has(&conf, "2@mms.operator\0"));
    }
}

/// A snapshot from before the numbers began at the clock: its waiting message keeps its number and its notification
/// finds it, and the next message counts on from there.
#[test]
fn a_message_waiting_in_an_earlier_snapshot_is_still_found() {
    let mut m = Mmsc::default();
    m.deliver("+1", "", alloc::vec![text_part("x")]).unwrap();
    let saved = ngfxe_emu_state::save(SECTION.name, &mut m).unwrap();
    let mut t = Mmsc {
        clock: 1_790_000_000,
        clock_given: true,
        ..Mmsc::default()
    };
    ngfxe_emu_state::load(SECTION.name, &mut t, &saved).unwrap();
    let n = pdu::read(&t.take_pushes(1, true)[0], PARTS_MAX).unwrap();
    assert_eq!(
        (n.tid.as_str(), n.location.as_str()),
        ("mms1", "http://mms.operator/m/1")
    );
    assert_eq!(t.serve(&get(&n.location)).status, 200);
    t.serve(&post(pdu::notifyresp(&n.tid, status::RETRIEVED)));
    assert!(t.inbox.is_empty());
    assert_eq!(t.deliver("+1", "", alloc::vec![text_part("y")]), Ok(2));
    assert_eq!(t.inbox[0].msg.id, 2);
}

/// The SMIL of a message made of `parts`, without its layout.
fn slides_of(parts: Vec<Part>) -> String {
    let mut m = Mmsc::default();
    m.deliver("+15551234", "", parts).unwrap();
    let a = m.serve(&get(&location(1)));
    let r = pdu::read(&a.body, PARTS_MAX).unwrap();
    let smil = String::from_utf8(r.parts[0].data.clone()).unwrap();
    let head = "<smil><head><layout><root-layout width=\"122\" height=\"96\"/><region id=\"Image\" width=\"100%\" \
                height=\"67%\" left=\"0%\" top=\"0%\" fit=\"meet\"/><region id=\"Text\" width=\"100%\" height=\"33%\" \
                left=\"0%\" top=\"67%\" fit=\"scroll\"/></layout></head><body>";
    let body = smil.strip_prefix(head).and_then(|s| s.strip_suffix("</body></smil>"));
    String::from(body.unwrap_or_else(|| panic!("{smil}")))
}

/// Pictures, videos, texts and sounds each take the next slide; a slide with a video takes no sound, and one whose
/// sound or video plays longer than 8 s lasts as long as it plays.
#[test]
fn every_picture_video_and_sound_gets_its_slide() {
    let file = |media: &str, name: &str, data: Vec<u8>| Part {
        content_type: String::from(media),
        name: String::from(name),
        content_id: String::new(),
        data,
    };
    let photo = || file("image/png", "photo.png", png(40, 30));
    // `seconds` of speech at 12.2 kbit/s, 50 frames of 32 octets each
    let speech = |seconds: usize| {
        let mut b = b"#!AMR\n".to_vec();
        for _ in 0..50 * seconds {
            b.push(0x3C);
            b.extend_from_slice(&[0; 31]);
        }
        file("audio/amr", "voice.amr", b)
    };
    let clip = || {
        let mut b = b"\0\0\0\x0cftyp3gp4\0\0\0\x24moov\0\0\0\x1cmvhd".to_vec();
        b.extend_from_slice(&[0; 12]);
        b.extend_from_slice(&1_000u32.to_be_bytes());
        b.extend_from_slice(&12_500u32.to_be_bytes());
        file("video/3gpp", "clip.3gp", b)
    };
    assert_eq!(
        slides_of(alloc::vec![photo(), text_part("Hello"), speech(3)]),
        "<par dur=\"8000ms\"><img src=\"cid:p1\" region=\"Image\"/><text src=\"cid:p2\" region=\"Text\"/>\
         <audio src=\"cid:p3\"/></par>"
    );
    assert_eq!(
        slides_of(alloc::vec![file("text/x-vcard", "a.vcf", b"BEGIN:VCARD".to_vec())]),
        "<par dur=\"8000ms\"></par>"
    );
    assert_eq!(
        slides_of(alloc::vec![text_part("Listen"), speech(11)]),
        "<par dur=\"11000ms\"><text src=\"cid:p1\" region=\"Text\"/><audio src=\"cid:p2\"/></par>"
    );
    assert_eq!(
        slides_of(alloc::vec![text_part("Look"), clip(), speech(1), photo()]),
        "<par dur=\"12500ms\"><video src=\"cid:p2\" region=\"Image\"/><text src=\"cid:p1\" region=\"Text\"/></par>\
         <par dur=\"8000ms\"><img src=\"cid:p4\" region=\"Image\"/><audio src=\"cid:p3\"/></par>"
    );
}

/// A sent message is kept for the host and confirmed; with the echo on it comes back from its recipient after
/// `ECHO_DELAY_S`, its parts unchanged.
#[test]
fn a_message_the_phone_sends_is_kept_and_echoed() {
    let mut m = Mmsc::default();
    let parts = alloc::vec![
        Part {
            content_type: String::from("image/jpeg"),
            name: String::from("Sky.jpg"),
            content_id: String::from("x1"),
            data: alloc::vec![0xFF, 0xD8, 0xFF, 0xD9],
        },
        text_part("Hi"),
    ];
    let to = [String::from("5550100")];
    let a = m.serve(&post(pdu::send_req("T1", &to, "S", &parts)));
    let c = pdu::read(&a.body, PARTS_MAX).unwrap();
    assert_eq!((c.kind, c.tid.as_str()), (ty::SEND_CONF, "T1"));
    assert!(m.pushes.is_empty(), "no echo: nothing for the phone");
    let sent = m.take_sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(
        (sent[0].id, sent[0].to.as_slice(), sent[0].subject.as_str()),
        (1, &to[..], "S")
    );
    assert_eq!(sent[0].parts, parts);
    assert!(m.take_sent().is_empty(), "each once");
    m.echo = true;
    m.serve(&post(pdu::send_req("T2", &to, "S", &parts)));
    assert_eq!((m.inbox.len(), m.pushes.len()), (1, 1));
    // its notification waits ECHO_DELAY_S, then goes
    assert!(m.take_pushes(4, true).is_empty(), "the echo's notification waits");
    m.clock += ECHO_DELAY_S - 1;
    assert!(m.take_pushes(4, true).is_empty());
    m.clock += 1;
    assert_eq!(m.take_pushes(4, true).len(), 1, "then it goes");
    let w = &m.inbox[0].msg;
    assert_eq!(w.from, "5550100");
    let own = |ps: &[Part]| -> Vec<(String, String, Vec<u8>)> {
        ps.iter()
            .map(|p| (p.content_type.clone(), p.name.clone(), p.data.clone()))
            .collect()
    };
    assert_eq!(
        own(&w.parts[1..]),
        own(&parts),
        "the phone's own parts, behind the SMIL made for them"
    );
}

/// The phone's message `tid` to `to`; with `asks`, its `X-Mms-Delivery-Report` (Yes 0x80, No 0x81) after `From`.
fn sent_by_the_phone(tid: &str, to: &[&str], asks: Option<u8>) -> Req {
    let to: Vec<String> = to.iter().map(|t| String::from(*t)).collect();
    let mut b = pdu::send_req(tid, &to, "S", &[text_part("Hi")]);
    if let Some(v) = asks {
        let from = b.windows(3).position(|w| w == [0x89, 0x01, 0x81]).unwrap() + 3;
        b.splice(from..from, [0x86, v]);
    }
    post(b)
}

/// The phone gets a delivery report from each recipient with a number, by the `Message-ID` its confirmation gave, once
/// that is there; none from an e-mail address, and none where it didn't ask. A waiting one is kept with the MMSC.
#[test]
fn each_recipient_with_a_number_sends_the_report_the_phone_asks_for() {
    let mut m = Mmsc {
        clock: 1_790_000_000,
        clock_given: true,
        ..Mmsc::default()
    };
    for asks in [None, Some(0x81)] {
        m.serve(&sent_by_the_phone("T1", &["5550100"], asks));
        assert!(m.pushes.is_empty(), "none asked for");
    }
    let to = ["5550123", "someone@mail.example", "+15550124"];
    let a = m.serve(&sent_by_the_phone("T2", &to, Some(0x80)));
    let conf = String::from_utf8_lossy(&a.body).into_owned();
    m.clock += REPORT_DELAY_S - 1;
    assert!(m.take_pushes(8, true).is_empty(), "the confirmation first");
    let saved = ngfxe_emu_state::save(SECTION.name, &mut m.clone()).unwrap();
    let mut twin = Mmsc::default();
    ngfxe_emu_state::load(SECTION.name, &mut twin, &saved).unwrap();
    twin.clock = m.clock;
    for mut m in [m, twin] {
        m.clock += 1;
        let reports = m.take_pushes(8, true);
        assert_eq!(reports.len(), 2, "one from each number");
        for (r, to) in reports.iter().zip(["5550123", "+15550124"]) {
            let p = pdu::read(r, PARTS_MAX).unwrap();
            assert_eq!((p.kind, p.status), (ty::DELIVERY_IND, status::RETRIEVED));
            assert_eq!((p.to.as_slice(), p.date), (&[String::from(to)][..], 1_790_000_000));
            // the `Message-ID` is the third field, after the type and the version
            let id = r[5..].split(|c| *c == 0).next().unwrap();
            let id = core::str::from_utf8(id).unwrap();
            assert!(id.ends_with("@mms.operator") && conf.contains(id), "{id}");
        }
        assert!(m.pushes.is_empty() && m.inbox.is_empty(), "each once");
    }
}

/// A phone that is off gets its notification at the service centre and its delivery report later: that waits with the
/// MMSC, then as long as the phone may lose it, also in one loaded meanwhile.
#[test]
fn a_report_waits_for_a_phone_that_is_off() {
    let mut m = Mmsc {
        clock: 1_790_000_000,
        ..Mmsc::default()
    };
    m.serve(&sent_by_the_phone("T1", &["5550123"], Some(0x80)));
    m.deliver("5550123", "Hi", alloc::vec![text_part("Hello")]).unwrap();
    m.clock += 3_600;
    let off = m.take_pushes(8, false);
    assert_eq!(
        (off.len(), pdu::kind(&off[0])),
        (1, Some(ty::NOTIFICATION_IND)),
        "the notification alone"
    );
    m.hold_reports(60);
    let saved = ngfxe_emu_state::save(SECTION.name, &mut m).unwrap();
    let mut twin = Mmsc::default();
    ngfxe_emu_state::load(SECTION.name, &mut twin, &saved).unwrap();
    for mut x in [m.clone(), twin] {
        x.clock = m.clock + 59;
        assert!(x.take_pushes(8, true).is_empty());
        x.clock += 1;
        let on = x.take_pushes(8, true);
        assert_eq!((on.len(), pdu::kind(&on[0])), (1, Some(ty::DELIVERY_IND)));
        x.clock += 3_600;
        assert!(x.take_pushes(8, true).is_empty(), "once");
    }
}

/// Where the notification queue has no room, a report is left out and said, and the message is taken all the same.
#[test]
fn a_report_past_the_queue_is_said() {
    let mut m = Mmsc::default();
    let to: Vec<String> = (0..5).map(|i| alloc::format!("555012{i}")).collect();
    let to: Vec<&str> = to.iter().map(String::as_str).collect();
    m.serve(&sent_by_the_phone("T1", &to, Some(0x80)));
    m.take_notes();
    let a = m.serve(&sent_by_the_phone("T2", &to, Some(0x80)));
    assert_eq!(pdu::kind(&a.body), Some(ty::SEND_CONF));
    assert_eq!((m.sent.len(), m.pushes.len()), (2, PUSH_MAX));
    let left_out = |l: &String| l.contains("no delivery report on message 2") && l.contains("full");
    assert_eq!(m.take_notes().iter().filter(|l| left_out(l)).count(), 2);
    // a message for the phone goes before a report, and is refused only where all that waits is of messages
    for i in 0..INBOX_MAX {
        assert!(
            m.deliver("5550123", "Hi", alloc::vec![text_part("Hello")]).is_ok(),
            "{i}"
        );
        assert_eq!(m.pushes.len(), PUSH_MAX);
    }
    assert!(m.pushes.iter().all(|p| pdu::kind(&p.pdu) == Some(ty::NOTIFICATION_IND)));
    assert!(m.deliver("5550123", "Hi", alloc::vec![text_part("Hello")]).is_err());
}

/// A part's charset reads back by name: windows-1251 (MIBenum 2251) survives the send and the echo.
#[test]
fn a_parts_charset_reads_back_by_its_name() {
    let text = Part {
        content_type: String::from("text/plain; charset=windows-1251"),
        name: String::from("text.txt"),
        content_id: String::new(),
        data: alloc::vec![0xCF, 0xF0, 0xE8],
    };
    let to = [String::from("5550100")];
    let one = core::slice::from_ref(&text);
    let s = pdu::send_req("T1", &to, "", one);
    assert_eq!(pdu::read(&s, PARTS_MAX).unwrap().parts, one);
    let mut m = Mmsc {
        echo: true,
        ..Mmsc::default()
    };
    m.serve(&post(s));
    assert_eq!(m.take_sent()[0].parts, one, "what the host is given");
    m.clock += ECHO_DELAY_S;
    assert_eq!(m.take_pushes(4, true).len(), 1);
    let id = m.inbox[0].msg.id;
    let r = pdu::read(&m.serve(&get(&location(id))).body, PARTS_MAX).unwrap();
    let echoed = r.parts.last().unwrap();
    assert_eq!(
        (echoed.content_type.as_str(), echoed.data.as_slice()),
        (text.content_type.as_str(), text.data.as_slice()),
        "the echo, behind the SMIL made for it"
    );
}

/// The MMSC's refusals, and 400 for a body that is not a PDU.
#[test]
fn the_bounds_refuse_in_words() {
    let mut m = Mmsc::default();
    assert!(m.deliver("+1", "", Vec::new()).is_err());
    let big = Part {
        content_type: String::from("audio/amr"),
        name: String::new(),
        content_id: String::new(),
        data: alloc::vec![0; MESSAGE_MAX],
    };
    assert!(m.deliver("+1", "", alloc::vec![big]).unwrap_err().contains("octets"));
    let long = String::from_utf8(alloc::vec![b'x'; 300]).unwrap();
    assert!(m.deliver(&long, "", alloc::vec![text_part("x")]).is_err());
    let junk = Part {
        content_type: String::from("image/png"),
        name: String::from("junk.png"),
        content_id: String::new(),
        data: alloc::vec![1, 2, 3],
    };
    assert!(m.deliver("+1", "", alloc::vec![junk]).unwrap_err().contains("junk.png"));
    for i in 0..INBOX_MAX {
        m.deliver("+1", "", alloc::vec![text_part("x")]).unwrap();
        let _ = m.take_pushes(1, true);
        if i == 0 {
            m.serve(&get(&location(1)));
        }
    }
    // full: the fetched message makes room once
    m.deliver("+1", "", alloc::vec![text_part("x")]).unwrap();
    let _ = m.take_pushes(1, true);
    assert!(
        m.deliver("+1", "", alloc::vec![text_part("x")])
            .unwrap_err()
            .contains("holds")
    );
    assert_eq!(m.serve(&post(alloc::vec![1, 2, 3])).status, 400);
}

/// A binary PPM (the scenario's picture) becomes a 160 × 120 JPEG within `PICTURE`.
#[test]
fn a_ppm_picture_is_fitted() {
    let img = picture(320, 240);
    let mut ppm = Vec::from(&b"P6\n# a comment\n320 240\n255\n"[..]);
    for p in &img.px {
        ppm.extend_from_slice(&p[..3]);
    }
    let mut m = Mmsc::default();
    let part = Part {
        content_type: String::from("image/x-portable-pixmap"),
        name: String::from("scene.ppm"),
        content_id: String::new(),
        data: ppm,
    };
    m.deliver("+1", "", alloc::vec![part]).unwrap();
    let p = &m.inbox[0].msg.parts[1];
    assert_eq!((p.content_type.as_str(), p.name.as_str()), ("image/jpeg", "scene.jpg"));
    let (f, w, h) = image::sniff(&p.data).unwrap();
    assert_eq!((f, w, h), (image::Format::Jpeg, 160, 120));
    assert!(p.data.len() <= PICTURE.max_bytes);
}

/// The section saves and loads to the same bytes; a count past its bound fails to load.
#[test]
fn the_section_saves_and_loads() {
    let mut m = Mmsc {
        echo: true,
        clock: 1_790_000_000,
        ..Mmsc::default()
    };
    m.deliver("+15551234", "S", alloc::vec![text_part("a")]).unwrap();
    m.serve(&post(pdu::send_req("T", &[String::from("1")], "", &[text_part("b")])));
    assert!(!m.inbox.is_empty() && !m.sent.is_empty() && !m.pushes.is_empty());
    let a = ngfxe_emu_state::save(SECTION.name, &mut m).unwrap();
    let mut t = Mmsc::default();
    ngfxe_emu_state::load(SECTION.name, &mut t, &a).unwrap();
    assert_eq!(
        (&t.inbox, &t.sent, &t.pushes, t.echo, t.next_id, t.n_in, t.n_sent),
        (&m.inbox, &m.sent, &m.pushes, m.echo, m.next_id, m.n_in, m.n_sent)
    );
    assert_eq!(ngfxe_emu_state::save(SECTION.name, &mut t).unwrap(), a);
    // the inbox count (the third field) past its bound
    let mut bad = a.clone();
    bad[5..9].copy_from_slice(&(INBOX_MAX as u32 + 1).to_le_bytes());
    assert!(ngfxe_emu_state::load(SECTION.name, &mut Mmsc::default(), &bad).is_err());
}
