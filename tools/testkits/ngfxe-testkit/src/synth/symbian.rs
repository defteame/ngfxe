// SPDX-License-Identifier: MPL-2.0

//! Symbian images, laid out as the EPL `e32rom.h` and `rofs.h` declare them, measured on the BB5 corpus (an EKA2
//! core, an EKA1 core, ROFS and ROFx images):
//!
//! - a core ROM: a `TRomHeader` (an ARM branch first; `iRomBase` `+0x8C`, `iRomSize` `+0x90`, the root directory
//!   list `+0x94`, the primary and secondary files `+0xA0`/`+0xA4`; EKA2's `iRomHeaderSize` 0x200 at `+0xC0` and its
//!   time at `+0x80`, EKA1's time at `+0x84`), the root directory list `{u32 count, {u32 hardware variant, u32
//!   address}*}`, `TRomDir {u32 size, TRomEntry*}` and `TRomEntry {u32 size, u32 address, u8 attributes, u8 name
//!   length, UTF-16 name, padding to 4}`; the tree alone, laid anywhere in an image ([`lay_tree`]);
//! - an EKA1 extension ROM ([`ext_rom_eka1`]): the S60 2nd edition SDK's `TExtensionRomHeader`, its root directory list
//!   at its base + `0x80`;
//! - a ROFS or ROFx image: a `TRofsHeader` (0x30), `TRofsDir {u16 size, u8 pad, u8 first entry offset, u32 file
//!   block address, u32 file block size, subdirectory entries}` and `TRofsEntry {u16 size, u8 uids[16], u8 name
//!   offset, u8 attributes, u32 file size, u32 file address, u8 extra attributes, u8 name length, UTF-16 name}`; a
//!   ROFx's addresses count from the core ROFS's start (the extension at the core's `iMaxImageSize`).
//!
//! The version files are UTF-16 with a byte-order mark and spell a line break as the two characters `\n`
//! ([`version_text`]). Every byte here is synthetic.

use std::collections::BTreeMap;

/// A directory of the tree being laid out.
#[derive(Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: Vec<(String, Vec<u8>)>,
}

impl Dir {
    fn of(files: &[(&str, &[u8])]) -> Dir {
        let mut root = Dir::default();
        for (path, data) in files {
            let mut d = &mut root;
            let parts: Vec<&str> = path.split('/').collect();
            for p in &parts[..parts.len() - 1] {
                d = d.dirs.entry((*p).to_owned()).or_default();
            }
            d.files.push((parts[parts.len() - 1].to_owned(), data.to_vec()));
        }
        root
    }
}

fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// A version file's text: a byte-order mark, UTF-16LE, each line break spelled `\n`.
#[must_use]
pub fn version_text(lines: &[&str]) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    out.extend(utf16(&lines.join("\\n")));
    out
}

// ---- the core ROM ---------------------------------------------------------------------------------------------------

fn rom_entry_len(name: &str) -> usize {
    (10 + 2 * name.encode_utf16().count() + 3) & !3
}

/// Lays out `d` at `at`: returns the next free offset; `dirs` gets each directory's offset in walk order.
fn rom_layout(d: &Dir, at: usize, dirs: &mut Vec<usize>) -> usize {
    dirs.push(at);
    let size: usize = d.dirs.keys().map(|n| rom_entry_len(n)).sum::<usize>()
        + d.files.iter().map(|(n, _)| rom_entry_len(n)).sum::<usize>();
    let mut next = at + 4 + size;
    for sub in d.dirs.values() {
        next = rom_layout(sub, next, dirs);
    }
    next
}

fn rom_entry(out: &mut Vec<u8>, size: u32, address: u32, att: u8, name: &str) {
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&address.to_le_bytes());
    out.push(att);
    out.push(name.encode_utf16().count() as u8);
    out.extend(utf16(name));
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

/// Writes `d`'s directory blocks and file data; `dirs` are the offsets [`rom_layout`] chose, consumed in the same
/// order; file data goes at `*data`.
fn rom_write(img: &mut Vec<u8>, base: u32, d: &Dir, dirs: &mut std::slice::Iter<'_, usize>, data: &mut usize) {
    let at = *dirs.next().expect("a laid-out directory");
    // the children's offsets: the subdirectories follow in walk order
    let mut subs: Vec<usize> = Vec::new();
    let mut probe = dirs.clone();
    for sub in d.dirs.values() {
        let o = *probe.next().expect("a laid-out subdirectory");
        subs.push(o);
        // skip the subdirectory's own descendants
        let mut n = count_dirs(sub) - 1;
        while n > 0 {
            probe.next();
            n -= 1;
        }
    }
    let mut entries = Vec::new();
    for ((name, _), o) in d.dirs.iter().zip(&subs) {
        rom_entry(&mut entries, 0, base + *o as u32, 0x10, name);
    }
    for (name, bytes) in &d.files {
        let off = *data;
        if img.len() < off + bytes.len() {
            img.resize(off + bytes.len(), 0);
        }
        img[off..off + bytes.len()].copy_from_slice(bytes);
        *data = (off + bytes.len() + 3) & !3;
        rom_entry(&mut entries, bytes.len() as u32, base + off as u32, 0x01, name);
    }
    if img.len() < at + 4 + entries.len() {
        img.resize(at + 4 + entries.len(), 0);
    }
    put(img, at, entries.len() as u32);
    img[at + 4..at + 4 + entries.len()].copy_from_slice(&entries);
    for sub in d.dirs.values() {
        rom_write(img, base, sub, dirs, data);
    }
}

fn count_dirs(d: &Dir) -> usize {
    1 + d.dirs.values().map(count_dirs).sum::<usize>()
}

/// Where [`lay_tree`] puts the first file's data for a tree of `paths` whose root directory list is at `list`: the next
/// 256-byte boundary after the directories.
#[must_use]
pub fn tree_data_start(list: usize, paths: &[&str]) -> usize {
    let files: Vec<(&str, &[u8])> = paths.iter().map(|p| (*p, &[][..])).collect();
    let mut dirs = Vec::new();
    (rom_layout(&Dir::of(&files), list + 0x10, &mut dirs) + 0xFF) & !0xFF
}

/// Lays the ROM tree of `files` (`/`-separated paths) into `img`, whose offset 0 is virtual address `base`: the root
/// directory list at `list` (one root, hardware variant `0x01000000`), the directories from `list + 0x10`, then the
/// files' data from [`tree_data_start`], each 4-aligned, a directory's files in their order before its subdirectories'
/// (by name). `img` grows with zeros as needed. Returns the offset past the last file's data.
pub fn lay_tree(img: &mut Vec<u8>, base: u32, list: usize, files: &[(&str, &[u8])]) -> usize {
    let tree = Dir::of(files);
    let mut dirs = Vec::new();
    let data_start = (rom_layout(&tree, list + 0x10, &mut dirs) + 0xFF) & !0xFF;
    if img.len() < data_start {
        img.resize(data_start, 0);
    }
    let mut data = data_start;
    rom_write(img, base, &tree, &mut dirs.iter(), &mut data);
    put(img, list, 1);
    put(img, list + 4, 0x0100_0000);
    put(img, list + 8, base + (list + 0x10) as u32);
    data
}

/// A core ROM at `base` holding `files` (`/`-separated paths): EKA2's header when `eka2`, else EKA1's.
#[must_use]
pub fn rom(eka2: bool, base: u32, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut img = Vec::new();
    let list = 0x200;
    let paths: Vec<&str> = files.iter().map(|(p, _)| *p).collect();
    let data_start = tree_data_start(list, &paths);
    let data = lay_tree(&mut img, base, list, files);
    img.resize((data + 0xFFF) & !0xFFF, 0);
    // the header
    put(&mut img, 0, 0xEA00_001E);
    for k in 1..31 {
        put(&mut img, 4 * k, 0xEB00_0000 + k as u32);
    }
    let len = img.len() as u32;
    let time: u64 = 63_400_000_000_000_000; // a Symbian TTime in 2009
    let t = if eka2 { 0x80 } else { 0x84 };
    img[t..t + 8].copy_from_slice(&time.to_le_bytes());
    put(&mut img, 0x8C, base);
    put(&mut img, 0x90, len);
    put(&mut img, 0x94, base + list as u32);
    put(&mut img, 0x98, 0xC800_0000);
    put(&mut img, 0x9C, 0xC910_0000);
    put(&mut img, 0xA0, base + data_start as u32);
    put(&mut img, 0xA4, base + data_start as u32);
    put(&mut img, 0xA8, 0x1234_5678);
    if eka2 {
        put(&mut img, 0xC0, 0x200);
        put(&mut img, 0xE8, 0x0000_0100);
    }
    img
}

/// An EKA1 extension ROM at `base` holding `files`, linked to a core whose `iTime` is `kernel_time` and whose
/// `iCheckSum` is `kernel_checksum`: the S60 2nd edition SDK's `TExtensionRomHeader` (`iVersion` 0, `iTime` its
/// kernel's, as a WD2 variant's is, `iRomBase`, `iRomSize` its length, the root directory list at `base + 0x80`, a
/// synthetic `iCheckSum`, `iKernelVersion` 0, `iKernelTime`, `iKernelCheckSum`), its tree from `0x80`, its length a
/// whole number of 4 KiB pages.
#[must_use]
pub fn ext_rom_eka1(base: u32, kernel_time: u64, kernel_checksum: u32, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut img = vec![0u8; 0x80];
    let data = lay_tree(&mut img, base, 0x80, files);
    img.resize((data + 0xFFF) & !0xFFF, 0);
    let len = img.len() as u32;
    img[4..12].copy_from_slice(&kernel_time.to_le_bytes());
    put(&mut img, 0x0C, base);
    put(&mut img, 0x10, len);
    put(&mut img, 0x14, base + 0x80);
    put(&mut img, 0x18, 0x5A5A_1234);
    img[0x20..0x28].copy_from_slice(&kernel_time.to_le_bytes());
    put(&mut img, 0x28, kernel_checksum);
    img
}

// ---- ROFS and ROFx --------------------------------------------------------------------------------------------------

fn rofs_entry_len(name: &str) -> usize {
    (30 + 2 * name.encode_utf16().count() + 3) & !3
}

fn rofs_entry(out: &mut Vec<u8>, att: u8, size: u32, address: u32, name: &str) {
    let len = rofs_entry_len(name);
    let start = out.len();
    out.extend_from_slice(&(len as u16).to_le_bytes());
    out.extend_from_slice(&[0x79, 0x00, 0x00, 0x10]); // a synthetic first UID
    out.extend_from_slice(&[0; 12]);
    out.push(30); // the name's offset
    out.push(att);
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&address.to_le_bytes());
    out.push(0xFF);
    out.push(name.encode_utf16().count() as u8);
    out.extend(utf16(name));
    out.resize(start + len, 0);
}

/// The directory block's and file block's sizes of `d`.
fn rofs_sizes(d: &Dir) -> (usize, usize) {
    let dir = 12 + d.dirs.keys().map(|n| rofs_entry_len(n)).sum::<usize>();
    let files = d.files.iter().map(|(n, _)| rofs_entry_len(n)).sum::<usize>();
    (dir, files)
}

/// Offsets per directory in walk order: `(dir block, file block)`.
fn rofs_layout(d: &Dir, dir_at: &mut usize, file_at: &mut usize, out: &mut Vec<(usize, usize)>) {
    let (ds, fs) = rofs_sizes(d);
    out.push((*dir_at, *file_at));
    *dir_at = (*dir_at + ds + 3) & !3;
    *file_at = (*file_at + fs + 3) & !3;
    for sub in d.dirs.values() {
        rofs_layout(sub, dir_at, file_at, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn rofs_write(
    img: &mut Vec<u8>,
    origin: u32,
    d: &Dir,
    places: &[(usize, usize)],
    k: &mut usize,
    data: &mut usize,
    outside: &[&str],
    prefix: &str,
) {
    let (dir_at, file_at) = places[*k];
    let mut idx = *k + 1;
    let mut sub_at = Vec::new();
    for sub in d.dirs.values() {
        sub_at.push(places[idx].0);
        idx += count_dirs(sub);
    }
    let mut block = Vec::new();
    for ((name, _), o) in d.dirs.iter().zip(&sub_at) {
        rofs_entry(&mut block, 0x10, 0, origin + *o as u32, name);
    }
    let mut files = Vec::new();
    for (name, bytes) in &d.files {
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if outside.contains(&path.as_str()) {
            // a file the image it extends holds: an address before this image
            rofs_entry(
                &mut files,
                0x01,
                bytes.len() as u32,
                origin.saturating_sub(0x1000),
                name,
            );
            continue;
        }
        let off = *data;
        if img.len() < off + bytes.len() {
            img.resize(off + bytes.len(), 0);
        }
        img[off..off + bytes.len()].copy_from_slice(bytes);
        *data = (off + bytes.len() + 3) & !3;
        rofs_entry(&mut files, 0x01, bytes.len() as u32, origin + off as u32, name);
    }
    let (ds, _) = rofs_sizes(d);
    let mut head = Vec::new();
    head.extend_from_slice(&(ds as u16).to_le_bytes());
    head.push(0);
    head.push(12);
    head.extend_from_slice(&(origin + file_at as u32).to_le_bytes());
    head.extend_from_slice(&(files.len() as u32).to_le_bytes());
    head.extend(block);
    if img.len() < dir_at + head.len() {
        img.resize(dir_at + head.len(), 0);
    }
    img[dir_at..dir_at + head.len()].copy_from_slice(&head);
    if img.len() < file_at + files.len() {
        img.resize(file_at + files.len(), 0);
    }
    img[file_at..file_at + files.len()].copy_from_slice(&files);
    *k += 1;
    for (name, sub) in &d.dirs {
        let p = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        rofs_write(img, origin, sub, places, k, data, outside, &p);
    }
}

/// A ROFS image (a ROFx when `origin` is non-zero: its addresses count from the core ROFS's start, the extension at
/// `origin`) holding `files`; the paths in `outside` are listed with an address before the image, as a ROFx lists
/// the files its core holds.
#[must_use]
pub fn rofs(origin: u32, files: &[(&str, &[u8])], outside: &[&str]) -> Vec<u8> {
    let tree = Dir::of(files);
    let mut places = Vec::new();
    let mut dir_at = 0x30usize;
    // the directory blocks first, then the file blocks, then the data
    let total_dirs: usize = {
        let mut probe_d = 0x30usize;
        let mut probe_f = 0usize;
        let mut v = Vec::new();
        rofs_layout(&tree, &mut probe_d, &mut probe_f, &mut v);
        probe_d
    };
    let mut file_at = (total_dirs + 0xF) & !0xF;
    let files_start = file_at;
    rofs_layout(&tree, &mut dir_at, &mut file_at, &mut places);
    let data_start = (file_at + 0xFF) & !0xFF;
    let mut img = vec![0u8; data_start];
    let mut data = data_start;
    let mut k = 0;
    rofs_write(&mut img, origin, &tree, &places, &mut k, &mut data, outside, "");
    img.resize((data + 0xFFF) & !0xFFF, 0);
    let len = img.len() as u32;
    img[0..4].copy_from_slice(if origin == 0 { b"ROFS" } else { b"ROFx" });
    img[4] = 0x30;
    img[6..8].copy_from_slice(&0x200u16.to_le_bytes());
    put(&mut img, 8, origin + 0x30);
    put(&mut img, 0x0C, (total_dirs - 0x30) as u32);
    put(&mut img, 0x10, origin + files_start as u32);
    put(&mut img, 0x14, (file_at - files_start) as u32);
    img[0x18..0x20].copy_from_slice(&63_400_000_000_000_000u64.to_le_bytes());
    img[0x20] = 1;
    img[0x21] = 0;
    img[0x22..0x24].copy_from_slice(&7u16.to_le_bytes());
    put(&mut img, 0x24, len);
    put(&mut img, 0x28, 0x0BAD_F00D);
    put(&mut img, 0x2C, len.next_power_of_two());
    img
}

#[cfg(test)]
mod tests {
    use super::{rofs, rom, version_text};

    #[test]
    fn images_carry_their_headers() {
        let sw = version_text(&["V 1.0.1", "01-01-10", "RM-000"]);
        assert_eq!(&sw[..4], &[0xFF, 0xFE, b'V', 0]);
        let r = rom(true, 0x8000_0000, &[("sys/bin/ekern.exe", &[1; 40]), ("a.txt", b"x")]);
        assert_eq!(u32::from_le_bytes(r[0x8C..0x90].try_into().unwrap()), 0x8000_0000);
        assert_eq!(u32::from_le_bytes(r[0x90..0x94].try_into().unwrap()) as usize, r.len());
        let f = rofs(0, &[("resource/versions/sw.txt", &sw)], &[]);
        assert_eq!(&f[..4], b"ROFS");
        let x = rofs(0x0100_0000, &[("a/b.txt", b"y"), ("a/c.txt", b"z")], &["a/c.txt"]);
        assert_eq!(&x[..4], b"ROFx");
    }
}
