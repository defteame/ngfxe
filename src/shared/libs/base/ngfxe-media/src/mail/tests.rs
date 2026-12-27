// SPDX-License-Identifier: MPL-2.0

use alloc::string::ToString;
use alloc::vec;

use super::*;

fn text(s: &str) -> Part {
    Part {
        content_type: "text/plain; charset=utf-8".to_owned(),
        data: s.as_bytes().to_vec(),
        ..Part::default()
    }
}

fn file(name: &str, media: &str, data: &[u8]) -> Part {
    Part {
        content_type: media.to_owned(),
        name: name.to_owned(),
        content_id: String::new(),
        data: data.to_vec(),
    }
}

fn mail(parts: Vec<Part>) -> Mail {
    Mail {
        from: "Ann Other <ann@example.org>".to_owned(),
        to: vec!["phone@operator".to_owned()],
        cc: vec![],
        subject: "Lunch".to_owned(),
        parts,
    }
}

/// Worked dates: the clock's first second, a leap day, a century that is no leap year and one that is.
#[test]
fn dates() {
    // 1 January 2000 is 10 957 days after 1970, 25 December 2026 is 20 812
    const Y2K: u64 = 10_957 * 86_400;
    assert_eq!(date(0), "Thu, 1 Jan 1970 00:00:00 +0000");
    assert_eq!(date(Y2K), "Sat, 1 Jan 2000 00:00:00 +0000");
    assert_eq!(date(Y2K + 59 * 86_400 + 3_661), "Tue, 29 Feb 2000 01:01:01 +0000");
    assert_eq!(date(20_812 * 86_400 + 51_131), "Fri, 25 Dec 2026 14:12:11 +0000");
    assert_eq!(internal_date(20_812 * 86_400 + 51_131), "25-Dec-2026 14:12:11 +0000");
    assert_eq!(internal_date(Y2K), " 1-Jan-2000 00:00:00 +0000");
    // 1 March 2200 follows 28 February
    assert_eq!(date(Y2K + 73_107 * 86_400), "Fri, 28 Feb 2200 00:00:00 +0000");
    assert_eq!(date(Y2K + 73_108 * 86_400), "Sat, 1 Mar 2200 00:00:00 +0000");
    // 400 years on, the same day of the week
    assert_eq!(date(Y2K + 146_097 * 86_400), "Sat, 1 Jan 2400 00:00:00 +0000");
}

/// A plain text goes as it is, byte for byte.
#[test]
fn a_plain_text() {
    let raw = write(&mail(vec![text("Hello\nAt one?")]), "7@mail.operator", 0);
    let want = "Date: Thu, 1 Jan 1970 00:00:00 +0000\r\nMessage-ID: <7@mail.operator>\r\n\
                From: \"Ann Other\" <ann@example.org>\r\nTo: phone@operator\r\nSubject: Lunch\r\nMIME-Version: 1.0\r\n\
                Content-Type: text/plain; charset=us-ascii\r\nContent-Transfer-Encoding: 7bit\r\n\r\n\
                Hello\r\nAt one?\r\n";
    assert_eq!(core::str::from_utf8(&raw).unwrap(), want);
}

/// Texts in every form come back as they were, and no line of a message is long or bare.
#[test]
fn what_is_written_is_read() {
    let long = "a word and ".repeat(40);
    let texts = [
        "",
        "one",
        "Grüße, ça va? = 100 %",
        "Привіт, як справи? 😀",
        "ends in a space \nnext\n",
        ".\n.dot\n--=_ngfxe_part\n--=_ngfxe_part--",
        long.as_str(),
    ];
    let every: Vec<u8> = (0..=255).cycle().take(1_000).collect();
    for t in texts {
        for files in 0..3usize {
            let mut parts = vec![text(t)];
            for f in 0..files {
                parts.push(file(
                    ["Фото 1.jpg", "a \"b\".mid"][f],
                    "image/jpeg",
                    &every[..999 * f + 1],
                ));
            }
            let mut m = mail(parts);
            m.subject = t.replace('\n', " ").trim().to_string();
            m.cc = vec!["\"Müller, Jörg\" <j@example.org>".to_owned(), "x@y".to_owned()];
            let raw = write(&m, "1@mail.operator", 5);
            for line in raw.split_inclusive(|&b| b == b'\n') {
                assert!(line.ends_with(b"\r\n") && line.len() <= 1_000, "{line:?}");
            }
            let back = read(&raw);
            let subject: String = m.subject.split_whitespace().collect::<Vec<_>>().join(" ");
            assert_eq!(back.subject.split_whitespace().collect::<Vec<_>>().join(" "), subject);
            assert_eq!(back.from, m.from);
            assert_eq!(back.to, m.to);
            assert_eq!(back.cc, ["Müller, Jörg <j@example.org>", "x@y"]);
            assert_eq!(back.parts.len(), files + 1, "{}", String::from_utf8_lossy(&raw));
            let end = if files == 0 && !t.ends_with('\n') { "\n" } else { "" };
            let read_text = core::str::from_utf8(&back.parts[0].data).unwrap().replace("\r\n", "\n");
            assert_eq!(read_text, format!("{t}{end}"));
            for (a, b) in m.parts.iter().zip(&back.parts).skip(1) {
                assert_eq!((&a.name, &a.content_type, &a.data), (&b.name, &b.content_type, &b.data));
            }
        }
    }
}

/// No value given from outside starts a field of its own.
#[test]
fn a_value_ends_no_line() {
    let mut m = mail(vec![file("x\r\nBcc: a@b", "image/jpeg\r\nX: y", b"1")]);
    m.subject = "a\r\nBcc: z@z".to_owned();
    m.from = "e\r\n <e@e>\r\nTo: q@q".to_owned();
    let raw = write(&m, "1@x\r\nY: z", 0);
    let (head, _) = fields(&raw, 0);
    let names: Vec<&str> = head.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Date",
            "Message-ID",
            "From",
            "To",
            "Subject",
            "MIME-Version",
            "Content-Type"
        ]
    );
    let e = entity(&raw);
    assert_eq!(e.parts[0].media, "application/octet-stream");
    assert_eq!(e.parts[0].name().unwrap(), "x Bcc: a@b");
}

/// RFC 2046 §5.1.1's message: a preamble and an epilogue that are no parts, a part without a head, a part's last line
/// with and without its end.
#[test]
fn the_rfcs_multipart() {
    let raw = b"From: Nathaniel Borenstein <nsb@bellcore.com>\r\nTo: Ned Freed <ned@innosoft.com>\r\n\
        Subject: Sample message\r\nMIME-Version: 1.0\r\nContent-type: multipart/mixed;\r\n boundary=\"simple boundary\"\r\n\r\n\
        This is the preamble.\r\n\r\n--simple boundary\r\n\r\nImplicitly typed.\r\nIt does NOT end with a linebreak.\r\n\
        --simple boundary  \r\nContent-type: text/plain; charset=us-ascii\r\n\r\nExplicitly typed.\r\nIt DOES end with a linebreak.\r\n\
        \r\n--simple boundary--\r\n\r\nThis is the epilogue.\r\n";
    let e = entity(raw);
    assert_eq!((e.media.as_str(), e.parts.len()), ("multipart/mixed", 2));
    assert_eq!(
        e.parts[0].data(raw),
        b"Implicitly typed.\r\nIt does NOT end with a linebreak."
    );
    assert_eq!(
        e.parts[1].data(raw),
        b"Explicitly typed.\r\nIt DOES end with a linebreak.\r\n"
    );
    assert_eq!(e.parts[1].params, [("charset".to_owned(), "us-ascii".to_owned())]);
    let m = read(raw);
    assert_eq!(m.from, "Nathaniel Borenstein <nsb@bellcore.com>");
}

/// A message in a message, and one deeper than the bound.
#[test]
fn messages_in_messages() {
    let raw = b"Content-Type: message/rfc822\r\n\r\nSubject: in\r\nContent-Type: image/gif; name=a.gif\r\n\
        Content-Transfer-Encoding: BASE64\r\n\r\nR0lG\r\nODlh\r\n";
    let e = entity(raw);
    assert_eq!(e.parts.len(), 1);
    assert_eq!(
        (e.parts[0].media.as_str(), e.parts[0].name().unwrap().as_str()),
        ("image/gif", "a.gif")
    );
    assert_eq!(e.parts[0].data(raw), b"GIF89a");
    let deep = "Content-Type: message/rfc822\r\n\r\n".repeat(40);
    let (mut e, mut n) = (&entity(deep.as_bytes()), 0);
    while let Some(p) = e.parts.first() {
        (e, n) = (p, n + 1);
    }
    assert_eq!(n, DEPTH_MAX);
}

/// RFC 2047 §8's words, and what is none.
#[test]
fn encoded_words() {
    for (from, want) in [
        ("=?ISO-8859-1?Q?a?=", "a"),
        ("=?ISO-8859-1?Q?a?= b", "a b"),
        ("=?ISO-8859-1?Q?a?= =?ISO-8859-1?Q?b?=", "ab"),
        ("=?ISO-8859-1?Q?a_b?=", "a b"),
        ("=?ISO-8859-1?Q?a?= =?ISO-8859-2?Q?_b?=", "a b"),
        (
            "=?ISO-8859-1?Q?Patrik_F=E4ltstr=F6m?= <paf@nada.kth.se>",
            "Patrik Fältström <paf@nada.kth.se>",
        ),
        (
            "=?ISO-8859-1?B?SWYgeW91IGNhbiByZWFkIHRoaXMgeW8=?=",
            "If you can read this yo",
        ),
        ("=?utf-8*en?q?=C3=A9?=", "é"),
        ("a =? b", "a =? b"),
        ("=?x?Q?a", "=?x?Q?a"),
        ("=?x?Z?a?=", "=?x?Z?a?="),
    ] {
        assert_eq!(decode_words(from), want, "{from}");
    }
}

/// Address lists: names bare, quoted and encoded, a comment, a group.
#[test]
fn address_lists() {
    let got: Vec<(String, String)> =
        addresses("a@b, \"X, Y\" <x@y>, (note) c@d (more), Team: e@f, g@h;, =?utf-8?Q?=C3=89?= <e@e>, <>, lone")
            .into_iter()
            .map(|a| (a.name.clone(), a.addr()))
            .collect();
    let want = [
        ("", "a@b"),
        ("X, Y", "x@y"),
        ("", "c@d"),
        ("", "e@f"),
        ("", "g@h"),
        ("É", "e@e"),
        ("", "lone"),
    ];
    assert_eq!(got, want.map(|(a, b)| (a.to_owned(), b.to_owned())));
}

/// What `raw` reads as after it was written once: written again, it reads the same.
fn settled(raw: &[u8]) -> Mail {
    let once = read(&write(&read(raw), "1@operator", 0));
    assert_eq!(read(&write(&once, "1@operator", 0)), once);
    once
}

/// An address full of characters of control, as a fuzzer made it: it is written without the space after its first `@`
/// and without the lone ones at its end.
#[test]
fn an_address_of_control_characters() {
    let raw = b"From: \"B, C\" <b@\x95.org>\r\nTo: phone@oprt/a\xff\xff\xff\xff\xff\xff\xff\x02ve; bouot<b@\
        \x15\x15\x15\x15\x15\x15\x15\x15\x15b\0\0\0\0\0\0\0\0`\0\0\0\0\0\0nam:@\0@\
        \0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\r\nSubjeb:0 ?eo-Version: 1.0\r\n\
        Conten--\r\xa5--dX@e.org\r\nMIME-Version: 0.0\r\nConten--e64\r\n\r\nR0lGO\rDlh\r\n--x--\r\n";
    assert_eq!(raw.len(), 219);
    let m = settled(raw);
    assert_eq!(m.from, "B, C <b@.org>");
    assert_eq!(m.to, ["phone@oprt/aÿÿÿÿÿÿÿ ve", "bouot <b@b ` nam:>"]);
}

/// Addresses with anything in them that a head's own marks are made of have one form from the first writing on.
#[test]
fn addresses_stay_as_they_are_written() {
    for (list, want) in [
        ("a@b.org", "a@b.org"),
        ("\"Ann Other\" <ann@example.org>", "Ann Other <ann@example.org>"),
        ("\"Ann (work)\" <ann@example.org>", "Ann (work) <ann@example.org>"),
        (
            "=?iso-8859-1?Q?M=FCller=2C_J=F6rg?= <o'neil+x@example.org>",
            "Müller, Jörg <o'neil+x@example.org>",
        ),
        (
            "+380501234567/TYPE=PLMN@mms.example.org",
            "+380501234567/TYPE=PLMN@mms.example.org",
        ),
        ("<e@[IPv6:1::2]>", "e@[IPv6:1::2]"),
        ("a@", "a"),
        ("Ann <b@c @ @>", "Ann <b@c>"),
        ("b @ c", "b@c"),
        ("\"\\\"B, C\\\"\" <b@c>", "B, C <b@c>"),
        ("\"a <b>\" <c@d>", "a <b> <c@d>"),
        ("\"\" <c@d>", "c@d"),
        ("<\"b (c)\"@d>", "b@d"),
        ("\"b,c\"@d", "b,c@d"),
        ("\"a@b,c\"@d", "a@b"),
        ("=?utf-8?Q?=3D=3Fa=3FQ=3Fg=3F=3D?= <g@h>", "=?a?Q?g?= <g@h>"),
    ] {
        assert_eq!(settled(format!("To: {list}\r\n\r\n").as_bytes()).to, [want], "{list}");
    }
    assert!(settled(b"To: <@ @>, \"\x01\", @\r\n\r\n").to.is_empty());
    // as a person types them: a name's comma without quotes, two addresses at once
    let mut m = mail(vec![]);
    m.to = vec!["Müller, Jörg <j@example.org>".to_owned(), "a@b, c@d".to_owned()];
    assert_eq!(read(&write(&m, "1@m", 0)).to, ["Müller, Jörg <j@example.org>", "a@b"]);
}

/// Parts' names and texts that a reader could take for something else come back as they were, however often.
#[test]
fn names_and_texts_stay_as_they_are_read() {
    let names = ["=?a?Q?g?=.txt", "é =?utf-8?Q?=C3=A9?=", " a\r\nb ", "\u{1}"];
    let parts = names.map(|n| file(n, "image/gif", b"GIF89a")).to_vec();
    let m = settled(&write(&mail(parts), "1@m", 0));
    let got: Vec<&str> = m.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(got, ["=?a?Q?g?=.txt", "é =?utf-8?Q?=C3=A9?=", "a b", "attachment"]);

    // octets of ISO 8859-1 that are UTF-8 too, and CRs that end no line
    let texts = ["Ã©", "a\r\r", "é\r\r\r", "a\r\r\nb"];
    let m = settled(&write(&mail(texts.map(text).to_vec()), "1@m", 0));
    let got: Vec<&[u8]> = m.parts.iter().map(|p| p.data.as_slice()).collect();
    assert_eq!(got, ["Ã©", "a", "é", "a\r\r\nb"].map(str::as_bytes));
    // a text whose name is no more than a space is the message's own
    let m = settled(b"Content-Type: text/plain; name=\" \"\r\n\r\nHello\r\n");
    assert_eq!(
        (m.parts[0].name.as_str(), m.parts[0].data.as_slice()),
        ("", &b"Hello\r\n"[..])
    );
}

/// A file's name in RFC 2231's form.
#[test]
fn a_parameter_in_its_extended_form() {
    let (v, p) = parameters("attachment; filename*=UTF-8''%D0%A4%20%3D.jpg; x=\"a;b\\\"c\"; y");
    assert_eq!(v, "attachment");
    assert_eq!(parameter(&p, "filename"), Some("Ф =.jpg"));
    assert_eq!(parameter(&p, "x"), Some("a;b\"c"));
    assert_eq!(p.len(), 2);
}

/// Every cut of a message is read without a panic, its places inside it.
#[test]
fn any_octets_are_read() {
    let raw = write(
        &mail(vec![text("Grüße"), file("é.jpg", "image/jpeg", &[7; 200])]),
        "1@m",
        0,
    );
    fn inside(e: &Entity, n: usize) {
        assert!(
            e.head.start <= e.head.end && e.head.end == e.body.start && e.body.start <= e.body.end && e.body.end <= n
        );
        e.parts.iter().for_each(|p| inside(p, n));
    }
    for n in 0..raw.len() {
        for cut in [raw.get(..n), raw.get(n..)].into_iter().flatten() {
            inside(&entity(cut), cut.len());
            let _ = read(cut);
        }
        let mut other = raw.clone();
        other[n] = b'\n';
        inside(&entity(&other), other.len());
        let _ = read(&other);
    }
}
