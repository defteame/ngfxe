// SPDX-License-Identifier: MPL-2.0

//! The JAR reader pinned: each refusal's [`ZipError`] and words — one fault an archive, then a few together, where the
//! first one met is the one said: the directory checked whole before any entry is read.

use ngfxe_content::zip::{JAR, Zip, ZipError};
use ngfxe_digest::crc32;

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

/// `data` as a deflate stream of one stored block (RFC 1951 §3.2.4).
fn deflate_stored(data: &[u8]) -> Vec<u8> {
    let n = u16::try_from(data.len()).unwrap();
    let mut out = vec![1];
    out.extend_from_slice(&n.to_le_bytes());
    out.extend_from_slice(&(!n).to_le_bytes());
    out.extend_from_slice(data);
    out
}

/// A stored archive of `files`: a JAR's layout, each entry's local header, data and directory entry with no extra field.
fn build_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let stored = ngfxe_zip::Options {
        method: ngfxe_zip::Method::Stored,
        utf8: false,
    };
    ngfxe_zip::write(files, stored, ngfxe_zip::DosTime::EARLIEST).unwrap()
}

/// One stored entry, `a.bin`: its local header at 0, its data at 35, its directory entry at 99, the end record at 150.
fn one() -> Vec<u8> {
    let z = build_stored(&[("a.bin", &noise(64))]);
    assert_eq!(z.len(), 172);
    z
}

const C: usize = 99;
const E: usize = 150;

fn read(z: &[u8]) -> Result<Vec<Vec<u8>>, ZipError> {
    let zip = Zip::read(z, JAR)?;
    zip.entries().iter().map(|e| zip.read_entry(e)).collect()
}

#[test]
fn each_fault_is_refused_in_its_words() {
    use ZipError::*;
    let mut cases: Vec<(&str, Vec<u8>, ZipError, &str)> = vec![(
        "not a zip",
        b"PK nothing".to_vec(),
        NoEnd,
        "not a ZIP archive: no end of central directory",
    )];
    let mut add = |what: &'static str, f: &dyn Fn(&mut Vec<u8>), want: ZipError, words: &'static str| {
        let mut z = one();
        f(&mut z);
        cases.push((what, z, want, words));
    };
    add(
        "bytes after the end record",
        &|z| z.extend_from_slice(b"x"),
        NoEnd,
        "not a ZIP archive: no end of central directory",
    );
    add(
        "another disk",
        &|z| set16(z, E + 4, 1),
        Unsupported("an archive over several disks"),
        "a ZIP archive this reader does not take: an archive over several disks",
    );
    add(
        "entries on another disk",
        &|z| set16(z, E + 8, 2),
        Unsupported("an archive over several disks"),
        "a ZIP archive this reader does not take: an archive over several disks",
    );
    add(
        "a ZIP64 end record",
        &|z| set32(z, E + 16, u32::MAX),
        Unsupported("ZIP64"),
        "a ZIP archive this reader does not take: ZIP64",
    );
    add(
        "too many entries",
        &|z| {
            set16(z, E + 8, 4097);
            set16(z, E + 10, 4097);
        },
        TooManyEntries(4097),
        "a ZIP archive of 4097 entries, more than a JAR has",
    );
    add(
        "the directory past its end record",
        &|z| set32(z, E + 12, 52),
        Malformed("the central directory is not where the end record says"),
        "a damaged ZIP archive: the central directory is not where the end record says",
    );
    add(
        "the directory longer than its size",
        &|z| set32(z, E + 12, 50),
        Malformed("the central directory does not end where its size says"),
        "a damaged ZIP archive: the central directory does not end where its size says",
    );
    add(
        "the directory elsewhere",
        &|z| set32(z, E + 16, 0),
        Malformed("a central directory entry"),
        "a damaged ZIP archive: a central directory entry",
    );
    add(
        "a name past the end",
        &|z| set16(z, C + 28, 0xFFFF),
        Malformed("a central directory name"),
        "a damaged ZIP archive: a central directory name",
    );
    add(
        "a name not UTF-8",
        &|z| z[C + 46] = 0xFF,
        BadName("\u{FFFD}.bin".into()),
        "a ZIP entry named \"\u{FFFD}.bin\", which is not a safe relative path",
    );
    add(
        "encrypted",
        &|z| set16(z, C + 8, 1),
        Encrypted("a.bin".into()),
        "the ZIP entry \"a.bin\" is encrypted",
    );
    add(
        "another method",
        &|z| set16(z, C + 10, 12),
        Method("a.bin".into(), 12),
        "the ZIP entry \"a.bin\" is compressed with method 12, not stored or deflated",
    );
    add(
        "a ZIP64 offset",
        &|z| set32(z, C + 42, u32::MAX),
        Unsupported("ZIP64"),
        "a ZIP archive this reader does not take: ZIP64",
    );
    add(
        "an entry too large",
        &|z| set32(z, C + 24, (4 << 20) + 1),
        TooLarge("a.bin".into()),
        "the ZIP entry \"a.bin\" expands beyond the limits",
    );
    add(
        "stored with two sizes",
        &|z| set32(z, C + 24, 63),
        Malformed("a stored entry whose sizes differ"),
        "a damaged ZIP archive: a stored entry whose sizes differ",
    );
    add(
        "a bomb",
        &|z| {
            set16(z, C + 10, 8);
            set32(z, C + 24, 64_001);
        },
        TooLarge("a.bin".into()),
        "the ZIP entry \"a.bin\" expands beyond the limits",
    );
    add(
        "no local header",
        &|z| set32(z, 0, 0),
        Malformed("a local header"),
        "a damaged ZIP archive: a local header",
    );
    add(
        "past the end",
        &|z| {
            set32(z, C + 20, 1 << 20);
            set32(z, C + 24, 1 << 20);
        },
        Malformed("an entry's data runs past the archive"),
        "a damaged ZIP archive: an entry's data runs past the archive",
    );
    add(
        "not deflated",
        &|z| set16(z, C + 10, 8),
        Inflate("a.bin".into()),
        "the ZIP entry \"a.bin\" does not inflate to its size",
    );
    add(
        "a byte changed",
        &|z| z[35] ^= 0x55,
        Crc("a.bin".into()),
        "the ZIP entry \"a.bin\" fails its CRC-32",
    );
    // the faults together: the first one met is said -- encryption before the method, the method before ZIP64, the
    // whole directory before an entry's data
    add(
        "encrypted, of another method",
        &|z| {
            set16(z, C + 8, 1);
            set16(z, C + 10, 12);
        },
        Encrypted("a.bin".into()),
        "the ZIP entry \"a.bin\" is encrypted",
    );
    add(
        "another method, a ZIP64 offset",
        &|z| {
            set16(z, C + 10, 12);
            set32(z, C + 42, u32::MAX);
        },
        Method("a.bin".into(), 12),
        "the ZIP entry \"a.bin\" is compressed with method 12, not stored or deflated",
    );
    // two entries: the first's data damaged, the second encrypted
    let mut two = build_stored(&[("a.bin", &noise(64)), ("b.bin", &noise(64))]);
    two[35] ^= 1;
    set16(&mut two, 2 * 99 + 46 + 5 + 8, 1);
    cases.push((
        "the directory first",
        two,
        Encrypted("b.bin".into()),
        "the ZIP entry \"b.bin\" is encrypted",
    ));
    // five entries of 4 MiB each declared: the fifth passes 16 MiB
    let names = ["e1", "e2", "e3", "e4", "e5"];
    let files: Vec<(&str, &[u8])> = names.iter().map(|n| (*n, &b"x"[..])).collect();
    let mut five = build_stored(&files);
    let first = 5 * 33;
    for k in 0..5 {
        set32(&mut five, first + k * 48 + 20, 4 << 20);
        set32(&mut five, first + k * 48 + 24, 4 << 20);
    }
    cases.push((
        "more than 16 MiB in all",
        five,
        TooLarge("e5".into()),
        "the ZIP entry \"e5\" expands beyond the limits",
    ));
    for (what, z, want, words) in cases {
        let e = read(&z).unwrap_err();
        assert_eq!(e, want, "{what}");
        assert_eq!(e.to_string(), words, "{what}");
    }
}

#[test]
fn a_deflated_entry_reads_back_and_one_short_of_its_size_is_refused() {
    let text = b"hello, hello, hello";
    let mut z = build_stored(&[("d", &deflate_stored(text))]);
    let c = 30 + 1 + 24;
    set16(&mut z, c + 10, 8);
    set32(&mut z, c + 16, crc32(text));
    set32(&mut z, c + 24, text.len() as u32);
    assert_eq!(read(&z).unwrap(), [text.to_vec()]);
    set32(&mut z, c + 24, text.len() as u32 + 1);
    assert_eq!(read(&z).unwrap_err(), ZipError::Inflate("d".into()));
}
