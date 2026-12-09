// SPDX-License-Identifier: MPL-2.0

//! The reader on both forms and both name rules, and the writer: what each takes and refuses, the order a refusal is
//! met in, and the bytes written.

use ngfxe_zip::{
    DosTime, Error, Form, Limits, Method, Names, Options, Rules, StreamWriter, WriteError, Writer, Zip, members, write,
};

const STORED: Options = Options {
    method: Method::Stored,
    utf8: true,
};
const SMALLEST: Options = Options {
    method: Method::DeflateIfSmaller,
    utf8: true,
};

fn as_is(raw: &str) -> Option<String> {
    Some(raw.to_owned())
}

const STRICT: Rules = Rules {
    limits: Limits {
        entries: 8,
        entry: 1 << 20,
        total: 2 << 20,
        ratio: 100,
    },
    names: Names::Strict,
    form: Form::Exact,
};
const LOOSE: Rules = Rules {
    limits: Limits::total(1 << 20),
    names: Names::Lossy(as_is),
    form: Form::Loose,
};

/// Bytes that do not deflate.
fn noise(n: u32) -> Vec<u8> {
    let mut x = 0x9E37_79B9u32;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn set16(z: &mut [u8], at: usize, v: u16) {
    z[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn set32(z: &mut [u8], at: usize, v: u32) {
    z[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn all(z: &[u8], rules: &Rules) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let zip = Zip::read(z, rules)?;
    zip.entries()
        .iter()
        .filter(|e| !e.is_dir())
        .map(|e| Ok((e.name.clone(), zip.read_entry(e)?)))
        .collect()
}

#[test]
fn both_methods_round_trip_on_both_forms() {
    let text = b"the same line, again and again\n".repeat(30);
    let n = noise(500);
    let z = write(
        &[("a/text", &text), ("b/noise", &n), ("dir/", b"")],
        SMALLEST,
        DosTime::EARLIEST,
    )
    .unwrap();
    let want = vec![("a/text".to_owned(), text.clone()), ("b/noise".to_owned(), n.clone())];
    for rules in [STRICT, LOOSE] {
        assert_eq!(members(&z, &rules).unwrap(), want);
        assert_eq!(all(&z, &rules).unwrap(), want);
    }
    let zip = Zip::read(&z, &STRICT).unwrap();
    let methods: Vec<u16> = zip.entries().iter().map(|e| e.method).collect();
    assert_eq!(methods, [8, 0, 0], "the text deflated, the noise and the folder stored");
    assert!(zip.entry("dir/").is_some_and(|e| e.is_dir()));
    // the loose names leave the folder out of the directory
    assert_eq!(Zip::read(&z, &LOOSE).unwrap().entries().len(), 2);
}

#[test]
fn the_writer_stamps_flags_and_keeps_its_order() {
    let at = DosTime {
        time: 0x6000,
        date: 0x5B3A,
    };
    let mut w = Writer::new(false);
    w.add("x", b"abc", at).unwrap();
    let z = w.finish().unwrap();
    assert_eq!(&z[..4], b"PK\x03\x04");
    assert_eq!(
        &z[6..14],
        &[0, 0, 0, 0, 0, 0x60, 0x3A, 0x5B],
        "no flag, stored, the stamp"
    );
    assert_eq!(
        u32::from_le_bytes(z[14..18].try_into().unwrap()),
        0x3524_41C2,
        "CRC-32 of `abc`"
    );
    let z = write(&[("x", b"abc")], STORED, DosTime::EARLIEST).unwrap();
    assert_eq!(&z[6..14], &[0, 8, 0, 0, 0, 0, 0x21, 0], "UTF-8, stored, 1980-01-01");
    // the same files write the same bytes
    assert_eq!(z, write(&[("x", b"abc")], STORED, DosTime::EARLIEST).unwrap());
    // a member's method is its call's: `add_smallest` deflates as `write` does
    let text = b"abcabcabc".repeat(20);
    let mut w = Writer::new(true);
    w.add_smallest("t", &text, DosTime::EARLIEST).unwrap();
    w.add("t2", &text, DosTime::EARLIEST).unwrap();
    let z = w.finish().unwrap();
    let methods: Vec<u16> = Zip::read(&z, &STRICT)
        .unwrap()
        .entries()
        .iter()
        .map(|e| e.method)
        .collect();
    assert_eq!(methods, [8, 0]);
    let one = write(&[("t", &text)], SMALLEST, DosTime::EARLIEST).unwrap();
    let first = one.len() - 22 - (46 + 1);
    assert_eq!(z[..first], one[..first], "the first member's local header and data");
    let names = ["c", "a", "b"];
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, &b""[..])).collect();
    let back = members(&write(&files, STORED, DosTime::EARLIEST).unwrap(), &LOOSE).unwrap();
    assert_eq!(back.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), names);
    let many: Vec<(&str, &[u8])> = (0..65_536).map(|_| ("f", &b""[..])).collect();
    assert_eq!(write(&many, STORED, DosTime::EARLIEST), Err(WriteError::TooManyFiles));
    let long = "n".repeat(65_536);
    assert_eq!(
        Writer::new(true).add(&long, b"", DosTime::EARLIEST),
        Err(WriteError::NameTooLong(long.clone()))
    );
}

#[test]
fn an_archive_given_out_is_the_one_written_whole() {
    let at = DosTime { time: 3, date: 0x21 };
    let files: [(&str, Vec<u8>); 3] = [
        ("a/one.bin", noise(700)),
        ("empty", Vec::new()),
        ("\u{E9}.txt", b"hello".to_vec()),
    ];
    let mut whole = Writer::new(true);
    let mut stream = StreamWriter::new(true);
    let mut given = Vec::new();
    for (n, b) in &files {
        whole.add(n, b, at).unwrap();
        given.extend(stream.file(n, b, at).unwrap());
        given.extend_from_slice(b);
    }
    given.extend(stream.finish().unwrap());
    assert_eq!(given, whole.finish().unwrap());

    // in parts, the sizes after the data: the same files read back, on both forms
    let mut stream = StreamWriter::new(true);
    let mut given = Vec::new();
    for (n, b) in &files {
        let mut part = stream.begin(n, at).unwrap();
        given.extend_from_slice(part.header());
        for piece in b.chunks(300) {
            part.add(piece).unwrap();
            given.extend_from_slice(piece);
        }
        given.extend(part.end());
    }
    given.extend(stream.finish().unwrap());
    let want: Vec<(String, Vec<u8>)> = files.iter().map(|(n, b)| ((*n).to_owned(), b.clone())).collect();
    assert_eq!(all(&given, &STRICT).unwrap(), want);
    assert_eq!(all(&given, &LOOSE).unwrap(), want);

    let mut stream = StreamWriter::new(true);
    let long = "n".repeat(0x1_0000);
    assert!(matches!(
        stream.begin(&long, at).err(),
        Some(WriteError::NameTooLong(_))
    ));
    assert!(matches!(stream.file(&long, b"", at), Err(WriteError::NameTooLong(_))));
    assert_eq!(stream.finish().unwrap().len(), 22, "nothing was added");
}

#[test]
fn the_exact_form_holds_the_end_record_and_the_directory_to_their_word() {
    let z = write(&[("a", b"1")], STORED, DosTime::EARLIEST).unwrap();
    let e = z.len() - 22;
    let mut tail = z.clone();
    tail.extend_from_slice(b"x");
    assert_eq!(all(&tail, &STRICT), Err(Error::NoEnd));
    assert!(
        all(&tail, &LOOSE).is_ok(),
        "the loose form takes bytes after the end record"
    );
    let mut disks = z.clone();
    set16(&mut disks, e + 4, 1);
    assert_eq!(all(&disks, &STRICT), Err(Error::Disks));
    assert!(all(&disks, &LOOSE).is_ok());
    let mut size = z.clone();
    set32(&mut size, e + 12, 46);
    assert_eq!(all(&size, &STRICT), Err(Error::DirectorySize));
    assert!(all(&size, &LOOSE).is_ok());
    let mut stored = z.clone();
    set32(&mut stored, 1 + 30 + 1 + 20, 0);
    assert_eq!(all(&stored, &STRICT), Err(Error::StoredSizes("a".into())));
    assert_eq!(all(&stored, &LOOSE), Err(Error::Size("a".into())));
    assert_eq!(all(b"PK\x05\x06", &STRICT), Err(Error::NoEnd));
    assert_eq!(all(b"PK\x05\x06\0\0\0\0\0\0\0\0", &LOOSE), Err(Error::ShortEnd));
}

#[test]
fn a_method_is_checked_in_the_directory_or_when_its_entry_is_read() {
    let mut z = write(&[("a", &noise(16))], STORED, DosTime::EARLIEST).unwrap();
    let c = 30 + 1 + 16;
    set16(&mut z, c + 10, 12);
    set32(&mut z, c + 20, 1 << 20);
    set32(&mut z, c + 24, 1 << 20);
    assert_eq!(Zip::read(&z, &STRICT), Err(Error::Method("a".into(), 12)));
    // loose: the directory takes it; its data, past the end, is met before its method
    assert_eq!(members(&z, &LOOSE), Err(Error::PastEnd));
}

#[test]
fn the_names_are_held_strictly_or_taken_through_a_rule() {
    for bad in ["../x", "a/../../x", "/etc/x", "\\x", "C:x", "a\\b", "", "a\u{0}b"] {
        let z = write(&[(bad, b"x")], STORED, DosTime::EARLIEST).unwrap();
        assert_eq!(Zip::read(&z, &STRICT), Err(Error::BadName(bad.into())), "{bad:?}");
    }
    let twice = write(&[("x", b"1"), ("x", b"2")], STORED, DosTime::EARLIEST).unwrap();
    assert_eq!(Zip::read(&twice, &STRICT), Err(Error::Duplicate("x".into())));
    assert_eq!(members(&twice, &LOOSE).unwrap().len(), 2);
    fn flat(raw: &str) -> Option<String> {
        (!raw.contains("..")).then(|| raw.replace('\\', "/"))
    }
    let rules = Rules {
        names: Names::Lossy(flat),
        ..LOOSE
    };
    let z = write(
        &[("a\\b", b"1"), ("d\\", b""), ("../c", b"2")],
        STORED,
        DosTime::EARLIEST,
    )
    .unwrap();
    assert_eq!(members(&z, &rules), Err(Error::BadName("../c".into())));
    let z = write(&[("a\\b", b"1"), ("d\\", b"")], STORED, DosTime::EARLIEST).unwrap();
    assert_eq!(members(&z, &rules).unwrap(), [("a/b".to_owned(), b"1".to_vec())]);
}

#[test]
fn the_limits_are_met_before_anything_is_inflated() {
    // a deflated entry claiming 1 GiB from a few bytes
    let mut z = write(&[("big", &b"0".repeat(100))], SMALLEST, DosTime::EARLIEST).unwrap();
    let c = z.len() - 22 - (46 + 3);
    set32(&mut z, c + 24, 1 << 30);
    assert_eq!(Zip::read(&z, &STRICT), Err(Error::EntrySize("big".into())));
    let wide = Rules {
        limits: Limits {
            entry: u32::MAX - 1,
            ..STRICT.limits
        },
        ..STRICT
    };
    assert_eq!(Zip::read(&z, &wide), Err(Error::Ratio("big".into())));
    assert_eq!(members(&z, &LOOSE), Err(Error::Total("big".into())));
    let nine: Vec<(&str, &[u8])> = ["1", "2", "3", "4", "5", "6", "7", "8", "9"]
        .iter()
        .map(|n| (*n, &b""[..]))
        .collect();
    let z = write(&nine, STORED, DosTime::EARLIEST).unwrap();
    assert_eq!(Zip::read(&z, &STRICT), Err(Error::TooManyEntries(9)));
}

#[test]
fn damage_is_refused_and_truncations_never_panic() {
    let z = write(
        &[("t", &b"hello, hello, hello".repeat(9)), ("n", &noise(64))],
        SMALLEST,
        DosTime::EARLIEST,
    )
    .unwrap();
    let mut crc = z.clone();
    let n = crc.len() - 22 - 2 * 47 - 64;
    crc[n] ^= 1;
    assert_eq!(members(&crc, &LOOSE), Err(Error::Crc("n".into())));
    let mut deflated = z.clone();
    deflated[30 + 1] ^= 0xFF;
    assert!(matches!(
        members(&deflated, &LOOSE),
        Err(Error::Inflate(..) | Error::Size(_) | Error::Crc(_))
    ));
    for len in 0..z.len() {
        for rules in [STRICT, LOOSE] {
            let _ = members(&z[..len], &rules);
            if let Ok(zip) = Zip::read(&z[..len], &rules) {
                for e in zip.entries() {
                    let _ = zip.read_entry(e);
                }
            }
        }
    }
}

#[test]
fn the_words_are_a_readers_of_any_archive() {
    assert_eq!(Error::NoEnd.to_string(), "not a readable zip archive: no end record");
    assert_eq!(
        Error::Crc("a".into()).to_string(),
        "a is damaged: its size or CRC-32 is not the archive's record of it"
    );
    assert_eq!(WriteError::DirectoryTooLarge.to_string(), "the directory passed 4 GiB");
}
