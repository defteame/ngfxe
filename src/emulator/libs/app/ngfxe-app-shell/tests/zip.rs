// SPDX-License-Identifier: MPL-2.0

//! *Export phone instance*'s zip pinned: the bytes [`Zip`] writes (each archive's length and FNV-1a-64, as first run),
//! and what an import's [`read`] takes and refuses, in its words (one fault an archive, then a few together, where the
//! first met is the one reported), and the member paths it takes, normalised, or refuses.

use ngfxe_app_shell::zip::{Zip, read};
use ngfxe_digest::fnv::fnv1a64_of;

/// Bytes that do not deflate.
fn noise(n: u32) -> Vec<u8> {
    (0..n).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect()
}

fn set16(z: &mut [u8], at: usize, v: u16) {
    z[at..at + 2].copy_from_slice(&v.to_le_bytes());
}

fn set32(z: &mut [u8], at: usize, v: u32) {
    z[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn zip(files: &[(&str, &[u8], u64)]) -> Vec<u8> {
    let mut z = Zip::new();
    for (name, bytes, unix) in files {
        z.add(name, bytes, *unix).unwrap();
    }
    z.finish().unwrap()
}

/// An archive's files (each stamped), and its length and FNV-1a-64.
type Pin<'a> = (&'a [(&'a str, &'a [u8], u64)], usize, u64);

#[test]
fn an_export_writes_the_bytes_it_always_has() {
    let cases: [Pin; 3] = [
        (&[], 22, 0xb94f_a920_61e9_536f),
        (
            &[
                ("p/media/upp.nor", &[0xFF; 100], 1_790_000_000),
                ("p/rtc.txt", b"seconds=5\n", 1_790_000_000),
            ],
            332,
            0xc490_2141_7a07_d699,
        ),
        (
            &[("old.txt", b"before 1980", 0), ("ünï/b", b"", 4_102_444_800)],
            213,
            0xd7c7_a566_3cfc_80bd,
        ),
    ];
    for (files, len, fnv) in cases {
        let z = zip(files);
        let names: Vec<&str> = files.iter().map(|f| f.0).collect();
        assert_eq!((z.len(), fnv1a64_of(&z)), (len, fnv), "{names:?}");
    }
}

/// One stored member, `a.bin`: its local header at 0, its data at 35, its directory entry at 99, the end record at
/// 150.
fn one() -> Vec<u8> {
    let z = zip(&[("a.bin", &noise(64), 0)]);
    assert_eq!(z.len(), 172);
    z
}

const C: usize = 99;
const E: usize = 150;

#[test]
fn each_fault_is_refused_in_its_words() {
    let bad = |what: &str| format!("not a readable zip archive: {what}");
    let damaged = "a.bin is damaged: its size or CRC-32 is not the archive's record of it".to_owned();
    let mut cases: Vec<(&str, Vec<u8>, String)> = vec![
        ("no end record", b"PK nothing".to_vec(), bad("no end record")),
        (
            "a short end record",
            [&b"PK\x05\x06"[..], &[0; 8]].concat(),
            bad("a short end record"),
        ),
    ];
    let mut add = |what: &'static str, f: &dyn Fn(&mut Vec<u8>), want: String| {
        let mut z = one();
        f(&mut z);
        cases.push((what, z, want));
    };
    add(
        "the directory elsewhere",
        &|z| set32(z, E + 16, 0),
        bad("a broken central directory"),
    );
    add(
        "a name past the end",
        &|z| set16(z, C + 28, 0xFFFF),
        bad("a short name"),
    );
    add(
        "encrypted",
        &|z| set16(z, C + 8, 1 << 11 | 1),
        "a.bin is encrypted".into(),
    );
    add(
        "ZIP64",
        &|z| set32(z, C + 20, u32::MAX),
        "a.bin is a ZIP64 member: past 4 GiB".into(),
    );
    add(
        "too large",
        &|z| set32(z, C + 24, (2 << 30) + 1),
        "its files hold more than 2 GiB".into(),
    );
    add(
        "no local header",
        &|z| set32(z, 0, 0),
        bad("a member's local header is missing"),
    );
    add(
        "a local header cut short",
        &|z| {
            z.extend_from_slice(b"PK\x03\x04");
            set16(z, E + 20, 4);
            set32(z, C + 42, 172);
        },
        bad("a short local header"),
    );
    add(
        "past the end",
        &|z| set32(z, C + 20, 1 << 30),
        bad("a member runs past the end"),
    );
    add(
        "another method",
        &|z| set16(z, C + 10, 12),
        "a.bin is compressed by method 12: stored and deflated members only".into(),
    );
    add(
        "not deflated",
        &|z| set16(z, C + 10, 8),
        "a.bin does not inflate: Failed".into(),
    );
    add("a byte changed", &|z| z[35] ^= 0x55, damaged.clone());
    add("another size", &|z| set32(z, C + 24, 63), damaged.clone());
    // the faults together: the first met is reported: a member's data before its method, the first member's data before
    // the second's directory entry, encryption before ZIP64, the path before encryption
    add(
        "past the end, of another method",
        &|z| {
            set16(z, C + 10, 12);
            set32(z, C + 20, 1 << 30);
        },
        bad("a member runs past the end"),
    );
    add(
        "encrypted and ZIP64",
        &|z| {
            set16(z, C + 8, 1);
            set32(z, C + 24, u32::MAX);
        },
        "a.bin is encrypted".into(),
    );
    add(
        "a path that climbs, encrypted",
        &|z| {
            z[C + 46..C + 49].copy_from_slice(b"../");
            set16(z, C + 8, 1);
        },
        "../in: a path that leaves the archive's folder".into(),
    );
    // a directory entry cut short: its signature, then the end record
    let mut short = b"PK\x01\x02".to_vec();
    short.extend_from_slice(&[0; 6]);
    short.extend_from_slice(b"PK\x05\x06");
    short.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
    short.extend_from_slice(&[0; 10]);
    cases.push(("a short directory entry", short, bad("a short directory entry")));
    // two members: the first's data damaged, the second encrypted
    let mut two = zip(&[("a.bin", &noise(64), 0), ("b.bin", &noise(64), 0)]);
    two[35] ^= 1;
    let c2 = 2 * 99 + 46 + 5;
    set16(&mut two, c2 + 8, 1);
    cases.push(("the first member's data first", two, damaged));
    for (what, z, want) in cases {
        assert_eq!(read(&z).unwrap_err(), want, "{what}");
    }
}

#[test]
fn a_member_path_is_normalised_or_refused() {
    for raw in ["../p/x", "a/../b", "/x", "C:/x", "a:b", "a\u{1}b", ".", "./", "a/./.."] {
        let z = zip(&[(raw, b"x", 0)]);
        let want = format!("{raw}: a path that leaves the archive's folder");
        // a name ending in a slash is a folder, left out
        if raw.ends_with('/') {
            assert_eq!(read(&z).unwrap(), [], "{raw:?}");
        } else {
            assert_eq!(read(&z).unwrap_err(), want, "{raw:?}");
        }
    }
    let z = zip(&[
        ("./a//b", b"1", 0),
        ("a\\c", b"2", 0),
        ("d/", b"", 0),
        ("e\\", b"", 0),
        ("a//b", b"3", 0),
    ]);
    let mut with_tail = z.clone();
    with_tail.extend_from_slice(b"trailing");
    for z in [z, with_tail] {
        let back = read(&z).unwrap();
        let names: Vec<&str> = back.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["a/b", "a/c", "a/b"]);
    }
}
