// SPDX-License-Identifier: MPL-2.0

//! A volume made and read back by the reader, at the sizes' edges and with the names and lists that are refused.

use ngfxe_fmt_fat::{Dos, File, Format, Limits, MakeError, New, SECTOR, Volume, make, room};

const LIMITS: Limits = Limits {
    entries: 10_000,
    depth: 8,
};
const AT: Dos = Dos {
    year: 2004,
    mdhms: [3, 15, 12, 30, 58],
};
/// A 32 MB card's sectors without the 32 before a partition.
const CARD: u32 = 62_688;

fn format(sectors: u32) -> Format<'static> {
    Format {
        sectors,
        before: 32,
        serial: 0x1234_5678,
        label: "Card",
        time: AT,
    }
}

fn path(p: &str) -> (Vec<String>, &str) {
    let mut parts: Vec<&str> = p.split('/').collect();
    let name = parts.pop().unwrap();
    (parts.into_iter().map(str::to_owned).collect(), name)
}

/// A volume of `files`, each by its path; one without bytes is a folder.
fn made(sectors: u32, files: &[(&str, Option<&[u8]>)]) -> Result<Vec<u8>, MakeError> {
    let paths: Vec<_> = files.iter().map(|(p, d)| (path(p), *d)).collect();
    let new: Vec<New<'_>> = paths
        .iter()
        .map(|((folder, name), data)| New {
            folder,
            name,
            data: *data,
            time: Some(AT),
        })
        .collect();
    let mut out = vec![0u8; sectors as usize * SECTOR];
    make(&format(sectors), &new, &mut |n, s| {
        let at = n as usize * SECTOR;
        out[at..at + SECTOR].copy_from_slice(s);
    })?;
    Ok(out)
}

/// Why the files do not go on a card; not the volume, whose bytes a failed check would print.
fn refused(files: &[(&str, Option<&[u8]>)]) -> Option<MakeError> {
    made(CARD, files).err()
}

fn full_path(f: &File) -> String {
    let mut p = f.folder.join("/");
    if !p.is_empty() {
        p.push('/');
    }
    p + &f.name
}

fn listed(v: &Volume<'_>) -> Vec<(String, Option<Vec<u8>>)> {
    let mut out: Vec<_> = v
        .files(&LIMITS)
        .iter()
        .map(|f| {
            assert!(!f.short);
            assert_eq!(f.time, Some(AT));
            (full_path(f), (!f.is_folder()).then(|| v.read(f)))
        })
        .collect();
    out.sort();
    out
}

#[test]
fn files_folders_and_long_names_read_back() {
    let long: Vec<u8> = (0..70_001u32).map(|n| (n % 251) as u8).collect();
    let files: [(&str, Option<&[u8]>); 10] = [
        ("README.TXT", Some(b"short as it is")),
        ("Images/Image001.jpg", Some(&long)),
        ("Images/A picture with a long name.jpg", Some(b"one")),
        ("Images/A picture with another long name.jpg", Some(b"two")),
        ("Images/APICTU~1.JPG", Some(b"takes the first made-up name")),
        ("Music files/S\u{f8}rlandet \u{2013} \u{1f3b5}.mid", Some(b"three")),
        ("Music files/empty.mid", Some(b"")),
        ("Deep/er/and/deeper.txt", Some(b"four")),
        ("Empty folder", None),
        ("Images", None),
    ];
    let image = made(CARD, &files).unwrap();
    let v = Volume::open(&image).unwrap();
    assert_eq!(v.label(), "Card");
    let mut want: Vec<(String, Option<Vec<u8>>)> = files
        .iter()
        .map(|(p, d)| ((*p).to_owned(), d.map(<[u8]>::to_vec)))
        .chain(["Music files", "Deep", "Deep/er", "Deep/er/and"].map(|p| (p.to_owned(), None)))
        .collect();
    want.sort();
    assert_eq!(listed(&v), want);
}

#[test]
fn a_folder_larger_than_a_cluster_and_a_full_volume_read_back() {
    let names: Vec<String> = (0..300)
        .map(|n| format!("Pictures/Holiday picture number {n}.jpg"))
        .collect();
    let files: Vec<(&str, Option<&[u8]>)> = names.iter().map(|n| (n.as_str(), Some(n.as_bytes()))).collect();
    let image = made(CARD, &files).unwrap();
    assert_eq!(listed(&Volume::open(&image).unwrap()).len(), 301);
    // one file of all the room there is, and one byte more
    let all = usize::try_from(room(CARD).unwrap()).unwrap();
    let data = vec![0x5A; all + 1];
    let image = made(CARD, &[("all.bin", Some(&data[..all]))]).unwrap();
    assert_eq!(listed(&Volume::open(&image).unwrap())[0].1.as_ref().unwrap().len(), all);
    assert_eq!(
        refused(&[("all.bin", Some(&data))]),
        Some(MakeError::Full {
            need: all as u64 + 2048,
            room: all as u64
        })
    );
}

#[test]
fn every_size_is_a_fat16_volume_or_refused() {
    for sectors in [
        8401, 8500, 32_680, 32_681, CARD, 65_535, 65_536, 262_144, 262_145, 524_288, 2_097_152,
    ] {
        let Some(r) = room(sectors) else {
            // the clusters of the smallest sizes are too few
            assert!(sectors < 8600, "{sectors}");
            continue;
        };
        let mut boot = None;
        let mut last = 0;
        make(&format(sectors), &[], &mut |n, s| {
            if n == 0 {
                boot = Some(*s);
            }
            last = last.max(n);
        })
        .unwrap();
        assert!(last < sectors);
        let boot = boot.unwrap();
        let v = Volume::open(&boot).unwrap();
        assert_eq!(v.files(&LIMITS), []);
        assert!(r < u64::from(sectors) * SECTOR as u64, "{sectors}: {r}");
        assert_eq!(&boot[54..59], b"FAT16");
    }
    assert_eq!(made(4000, &[]).unwrap_err(), MakeError::Size(4000));
    assert_eq!(room(u32::MAX), None);
}

#[test]
fn what_no_volume_holds_is_refused() {
    let one: &[u8] = b"1";
    for bad in ["a:b", "what?", "dot.", "space ", "tab\t", ""] {
        assert_eq!(
            refused(&[(bad, Some(one))]),
            Some(MakeError::Name(bad.to_owned())),
            "{bad:?}"
        );
    }
    let name = "n".repeat(256);
    assert_eq!(refused(&[(&name, Some(one))]), Some(MakeError::Name(name.clone())));
    assert!(made(CARD, &[(&name[1..], Some(one))]).is_ok());
    for (a, b) in [
        ("Same.txt", "same.TXT"),
        ("Same.txt/in", "Same.txt"),
        ("Same.txt", "same.txt/in"),
    ] {
        let files: [(&str, Option<&[u8]>); 2] = [(a, Some(one)), (b, Some(one))];
        assert!(matches!(refused(&files), Some(MakeError::Twice(_))), "{a} and {b}");
    }
    let names: Vec<String> = (0..513).map(|n| format!("F{n}")).collect();
    let files: Vec<(&str, Option<&[u8]>)> = names.iter().map(|n| (n.as_str(), Some(one))).collect();
    assert_eq!(refused(&files), Some(MakeError::Top));
    assert!(made(CARD, &files[..512]).is_ok());
}
