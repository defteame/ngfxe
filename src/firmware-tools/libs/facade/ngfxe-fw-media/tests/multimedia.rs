// SPDX-License-Identifier: MPL-2.0

//! A made Series 60 phone's multimedia messages, put together from its files.

use ngfxe_fw_media::{Kept, Media, Multimedia, Refusal};
use ngfxe_testkit::synth::lffs::Drive;
use ngfxe_testkit::synth::series60::{self, INBOX, SENT, mailbox};
use ngfxe_testkit::synth::wd2;

const PICTURE: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF\xFF\xD9";
const LAYOUT: &[u8] = b"<smil><body><par><img src=\"cid:p1\"/><text src=\"cid:p2\"/></par></body></smil>";
const CAME: series60::Multimedia<'_> = series60::Multimedia {
    folder: INBOX,
    from: "5550100",
    to: &[],
    cc: &[],
    subject: "\u{41C}\u{43E}\u{440}\u{435}",
    sent: 1_102_500_000,
    seconds: 60,
    parts: &[
        ("mms.smil", "application/smil", "layout", 106, LAYOUT),
        ("sea.jpg", "image/jpeg", "p1", 0, PICTURE),
        ("words.txt", "text/plain", "p2", 106, "The sea \u{20AC}".as_bytes()),
    ],
};
const WENT: series60::Multimedia<'_> = series60::Multimedia {
    folder: SENT,
    from: "",
    to: &["5550123", "Berg Anna<5550177>"],
    cc: &["5550188"],
    subject: "",
    sent: 0,
    seconds: 90,
    parts: &[("Hi.txt", "text/plain", "", 106, b"Hi")],
};

fn read(files: &[(String, Vec<u8>)]) -> Result<Kept<Multimedia>, Refusal> {
    let mut d = Drive::new(8);
    for (path, file) in files {
        d.file_at(path, file);
    }
    d.list();
    Media::open(&wd2::phone(&wd2::core(7), &[], &d.bytes))
        .unwrap()
        .multimedia()
}

#[test]
fn a_message_is_put_together_from_its_files() {
    let kept = read(&mailbox(&[], 2, &[CAME, WENT])).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (2, 0));
    let came = &kept.records[0];
    assert_eq!((came.folder.as_str(), came.files.len()), ("Inbox", 7));
    // the phone's clock when it came, a minute after nine
    let time = came.file.time.unwrap();
    assert_eq!((time.hour, time.minute), (9, 1));
    let pdu = &came.pdu;
    assert_eq!((pdu.from.as_str(), pdu.subject.as_str()), (CAME.from, CAME.subject));
    assert_eq!((pdu.date, pdu.to.len(), pdu.cc.len()), (1_102_500_000, 0, 0));
    let parts: Vec<(&str, &str, &str)> = pdu
        .parts
        .iter()
        .map(|p| (p.name.as_str(), p.content_type.as_str(), p.content_id.as_str()))
        .collect();
    assert_eq!(
        parts,
        [
            ("mms.smil", "application/smil", "layout"),
            ("sea.jpg", "image/jpeg", "p1"),
            ("words.txt", "text/plain; charset=utf-8", "p2"),
        ]
    );
    assert_eq!(pdu.parts[1].data, PICTURE);
    assert_eq!(pdu.parts[2].text().as_deref(), Some("The sea \u{20AC}"));
    let went = &kept.records[1];
    assert_eq!((went.folder.as_str(), went.pdu.from.as_str()), ("Sent", ""));
    assert_eq!(
        (&went.pdu.to[..], &went.pdu.cc[..]),
        (
            &["5550123", "5550177"].map(str::to_owned)[..],
            &["5550188".to_owned()][..]
        )
    );
    assert_eq!((went.pdu.date, went.pdu.parts[0].data.as_slice()), (0, &b"Hi"[..]));
}

/// The 7610 leaves the time of a part it sends unset: the part is there, and no entry of the index is lost for it.
#[test]
fn a_part_with_no_time_is_there() {
    let sent = series60::Multimedia {
        parts: &[
            ("Hi.txt", "text/plain", "p1", 106, b"Hi"),
            ("pres.smil", "application/smil", "layout", 106, LAYOUT),
        ],
        ..WENT
    };
    let mut d = Drive::new(8);
    for (path, file) in mailbox(&[], 2, &[sent]) {
        d.file_at(&path, &file);
    }
    d.list();
    let image = wd2::phone(&wd2::core(7), &[], &d.bytes);
    let m = Media::open(&image).unwrap();
    let kept = m.multimedia().unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 0));
    let went = &kept.records[0];
    let names: Vec<&str> = went.pdu.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!((names.as_slice(), went.files.len()), (&["Hi.txt", "pres.smil"][..], 5));
    // the message has its own time
    assert_eq!(went.file.time.map(|t| (t.hour, t.minute)), Some((9, 1)));
    assert_eq!(m.messages().unwrap().lost, 0);
}

/// A message has the time of day the phone's clock showed, wherever the phone is: one of the late evening is that day's.
#[test]
fn a_message_has_the_time_the_phone_shows() {
    // 23:30, by the phone's own clock
    let evening = series60::Multimedia {
        seconds: 14 * 3600 + 1800,
        ..CAME
    };
    for minutes in [0, 120, 330, -300] {
        let mut files = mailbox(&[], 1, &[evening, WENT]);
        files.push((
            "System/Bootdata/LocaleData.D01".to_owned(),
            series60::locale(minutes, false),
        ));
        let kept = read(&files).unwrap();
        let shown = kept.records.iter().map(|m| {
            let t = m.file.time.unwrap();
            (t.day, t.hour, t.minute)
        });
        assert_eq!(shown.collect::<Vec<_>>(), [(1, 23, 30), (1, 9, 1)], "{minutes}");
    }
}

/// A part whose file is gone, or one that says something else of it: the message is counted, the other stays.
#[test]
fn a_message_that_is_not_whole_is_counted() {
    let whole = mailbox(&[], 1, &[CAME, WENT]);
    let of = |name: &str| whole.iter().position(|(path, _)| path.ends_with(name)).unwrap();
    let mut files = whole.clone();
    files.remove(of("_F/sea.jpg"));
    let kept = read(&files).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 1));
    let mut files = whole.clone();
    files[of("00100101")].1[20] ^= 1;
    let kept = read(&files).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (1, 1));
    // one in a folder the phone deleted it to is in no list
    let deleted = series60::Multimedia {
        folder: series60::DELETED,
        ..CAME
    };
    let kept = read(&mailbox(&[], 1, &[deleted])).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (0, 0));
}

#[test]
fn a_phone_with_no_messages_has_none() {
    let kept = read(&[]).unwrap();
    assert_eq!((kept.records.len(), kept.lost), (0, 0));
    let broken = [("System/Mail/Index".to_owned(), b"the phone's own".to_vec())];
    assert_eq!(read(&broken).err(), Some(Refusal::NoList));
}
