// SPDX-License-Identifier: MPL-2.0

//! The `.ngfxe-skin` zip pinned: the bytes [`write`] packs (each archive's length and FNV-1a-64, as first run), and
//! what [`read`] takes and refuses, in its words — one fault an archive, then a few together, where the first one met
//! is the one said.

use ngfxe_digest::fnv::fnv1a64_of;
use ngfxe_skin::zip::{read, write};

/// Text that deflates.
fn text() -> Vec<u8> {
    b"{\"schema\": \"ngfxe.skin/4\"}\n".repeat(40)
}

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

/// A package's files, and the length and FNV-1a-64 of the archive they pack to.
type Pin<'a> = (&'a [(&'a str, &'a [u8])], usize, u64);

#[test]
fn a_package_packs_to_the_bytes_it_always_has() {
    let (t, n) = (text(), noise(4096));
    let cases: [Pin; 4] = [
        (&[], 22, 0xb94f_a920_61e9_536f),
        (&[("skin.json", &t), ("front.jpg", &n)], 1175, 0x0877_55c1_47b8_06b2),
        (&[("empty", b""), ("a/b/c.txt", b"c")], 203, 0x807c_cfa7_31f5_61fc),
        (&[("dir/ünï.txt", &t[..100])], 171, 0x09a1_6481_1e5a_16dd),
    ];
    for (files, len, fnv) in cases {
        let z = write(files).unwrap();
        let names: Vec<&str> = files.iter().map(|f| f.0).collect();
        assert_eq!((z.len(), fnv1a64_of(&z)), (len, fnv), "{names:?}");
    }
}

/// One stored member, `a.bin`: its local header at 0, its data at 35, its directory entry at 99, the end record at
/// 150.
fn one() -> Vec<u8> {
    let z = write(&[("a.bin", &noise(64))]).unwrap();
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
        "a.bin is encrypted: a skin's files are not".into(),
    );
    add(
        "ZIP64",
        &|z| set32(z, C + 20, u32::MAX),
        "a.bin is a ZIP64 member: a skin is far smaller".into(),
    );
    add(
        "too large",
        &|z| set32(z, C + 24, (256 << 20) + 1),
        "its files hold more than 256 MiB: more than a skin may".into(),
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
    // the faults together: the first one met is said -- a member's data before its method, the first member's data
    // before the second's directory entry, encryption before ZIP64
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
        "a.bin is encrypted: a skin's files are not".into(),
    );
    // a directory entry cut short: its signature, then the end record
    let mut short = b"PK\x01\x02".to_vec();
    short.extend_from_slice(&[0; 6]);
    short.extend_from_slice(b"PK\x05\x06");
    short.extend_from_slice(&[0, 0, 0, 0, 1, 0, 1, 0]);
    short.extend_from_slice(&[0; 10]);
    cases.push(("a short directory entry", short, bad("a short directory entry")));
    // two members: the first's data damaged, the second encrypted
    let mut two = write(&[("a.bin", &noise(64)), ("b.bin", &noise(64))]).unwrap();
    two[35] ^= 1;
    let c2 = 2 * 99 + 46 + 5;
    set16(&mut two, c2 + 8, 1);
    cases.push(("the first member's data first", two, damaged));
    for (what, z, want) in cases {
        assert_eq!(read(&z).unwrap_err(), want, "{what}");
    }
}

#[test]
fn what_an_operating_systems_zip_holds_is_taken() {
    // bytes after the end record, a backslash, a name twice, a folder (encrypted or not) left out, a name not UTF-8
    let mut z = write(&[
        ("dir\\b.txt", b"x"),
        ("a", b"1"),
        ("a", b"2"),
        ("dir/", b""),
        ("e\\", b""),
    ])
    .unwrap();
    z.extend_from_slice(b"trailing");
    let folder = z.windows(4).rposition(|w| w == b"dir/").unwrap();
    // the folder's directory entry: its flags 46 bytes before its name
    set16(&mut z, folder - 46 + 8, 1);
    let back = read(&z).unwrap();
    let names: Vec<&str> = back.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["dir/b.txt", "a", "a"]);
    assert_eq!(back[2].1, b"2");
    let mut z = write(&[("ab", b"x")]).unwrap();
    let at = z.windows(2).rposition(|w| w == b"ab").unwrap();
    z[at] = 0xFF;
    assert_eq!(read(&z).unwrap()[0].0, "\u{FFFD}b");
}
