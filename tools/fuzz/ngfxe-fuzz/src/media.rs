// SPDX-License-Identifier: MPL-2.0

//! A phone's flash image (`ngfxe_fw_media`), its files as the apps follow and save them (`ngfxe_app_files`), and a file by
//! itself (`ngfxe_media`): what it is, whether it is whole and how long it plays, over any bytes, name and store type; and the names it is
//! saved under. The names' properties hold whatever the phone called it: never empty, never a device's, never hidden or
//! refused characters, never an ending but its kind's or one that names data, short enough for every file system, the same
//! when saved again, and in a batch never the same path twice.

use ngfxe_app_files::{Batch, Chosen, Head, Next, Reader, ZipOut};
use ngfxe_app_proto::protocol::{FileGroup, FilesState};
use ngfxe_fw_media::{DriveNode, MAX_DEPTH, MAX_ENTRIES, Mark, Media, PrebuiltSet, Rom};
use ngfxe_media::kind::extension_of;
use ngfxe_media::midlet::{About, ICON_MAX};
use ngfxe_media::names::{self, Class, Taken};
use ngfxe_media::personal::{When, ical};
use ngfxe_media::{Hint, Kind, Limits, length_ms, sniff, whole};
use ngfxe_testkit::synth::phone;

use crate::{pick, split_nul};

/// The harness: the selector's low bit picks the bytes or the names.
pub fn media(data: &[u8]) {
    let (sel, rest) = pick(data);
    let (name, bytes) = split_nul(rest);
    let name = String::from_utf8_lossy(name);
    if sel & 1 == 0 {
        let store_type = (sel & 2 == 2).then_some(0x0002_0000 | u32::from(sel >> 2));
        let found = sniff(
            bytes,
            Hint {
                name: &name,
                store_type,
            },
        );
        let _ = whole(bytes, found.kind);
        let _ = whole(bytes, kind(sel));
        let _ = length_ms(bytes, kind(sel));
        let name = ngfxe_media::symbian::app_name(bytes);
        assert!(name.is_none_or(|n| !n.trim().is_empty() && !n.contains(char::is_control)));
        java_app(bytes, rest.get(..rest.len() - bytes.len()).unwrap_or_default());
        return;
    }
    let saved = names::host_file_name(&name, kind(sel));
    safe(&saved);
    assert_eq!(names::host_file_name(&saved, kind(sel)), saved, "saved again as itself");
    let ext = extension_of(&saved).filter(|e| !e.contains(char::is_whitespace));
    let own = |e: &str| kind(sel).extensions().iter().any(|k| k.eq_ignore_ascii_case(e));
    assert!(
        ext.is_none_or(|e| own(e) || kind(sel) == Kind::Unknown && names::only_data(e)),
        "{saved:?} ends in what is not its own"
    );
    let path = names::zip_path(name.split('/'), &name, kind(sel));
    path.split('/').for_each(safe);
    let _ = names::display_name(&name);
    // the same path twice, and each of the name's pieces as a file beside its folders
    let mut taken = Taken::default();
    let mut seen = std::collections::BTreeSet::new();
    for p in name.split('/').map(names::folder_name).chain([path.clone(), path]) {
        let free = taken.free(&p);
        free.split('/').for_each(safe);
        assert!(seen.insert(free.to_lowercase()), "{free:?} twice");
    }
}

/// `jar` as a Java app's, with the descriptor `jad` and without: no more unpacked than is allowed, the icon a PNG no larger
/// than an icon is.
fn java_app(jar: &[u8], jad: &[u8]) {
    const MOST: usize = 100_000;
    for jad in [None, Some(jad)] {
        let mut left = MOST;
        let a = About::read(Some(jar), jad, &mut left);
        let icon = a.icon.as_ref().map_or(0, |i| i.png.len());
        assert!(
            left <= MOST && icon <= ICON_MAX.min(MOST - left),
            "{icon} bytes of an icon"
        );
        assert!(a.icon.is_none_or(|i| i.png.starts_with(b"\x89PNG")));
        let lines = [a.name, a.vendor, a.version];
        assert!(lines.iter().flatten().all(|l| !l.trim().is_empty()), "{lines:?}");
    }
}

/// A multimedia message (`ngfxe_media::mms`): its headers and parts, and the parts of its parts, within the counts asked
/// for. The parts hold no more than the message does; taken apart, no more than once each level; in the layout's order,
/// the same ones.
pub fn mms(data: &[u8]) {
    use ngfxe_media::mms;
    const MOST: usize = 40;
    let Some(p) = mms::read(data, MOST) else { return };
    let held: usize = p.parts.iter().map(|p| p.data.len()).sum();
    assert!(p.parts.len() <= MOST && held <= data.len());
    let leaves = mms::leaves(&p.parts, MOST);
    let held: usize = leaves.iter().map(|p| p.data.len()).sum();
    assert!(leaves.len() <= MOST && held <= data.len());
    for part in &leaves {
        let _ = (sniff(&part.data, Hint::name(&part.name)), part.text());
    }
    let n = leaves.len();
    assert_eq!(mms::in_order(leaves).len(), n);
}

/// An e-mail (`ngfxe_media::mail`): read from the input, its parts no more than asked for, and written as a mail of its
/// own in whole lines, which reads back to the same mail however often.
pub fn mail(data: &[u8]) {
    use ngfxe_media::mail::{self, PARTS_MAX};
    let m = mail::read(data);
    assert!(m.parts.len() <= PARTS_MAX, "{} parts", m.parts.len());
    let written = mail::write(&m, "1@operator", 1_790_000_000);
    assert!(
        written
            .split(|b| *b == b'\n')
            .all(|l| l.is_empty() || l.ends_with(b"\r"))
    );
    let once = mail::read(&written);
    assert_eq!(once, mail::read(&mail::write(&once, "1@operator", 1_790_000_000)));
}

/// A picture's decoders (`ngfxe_media_image`), the kind by the selector: within the limits whatever the file says,
/// every frame the picture's size, and a GIF's first frame alone the same as its animation's.
pub fn frames(data: &[u8]) {
    let limits = Limits {
        frame_pixels: 1 << 16,
        file_bytes: 1 << 21,
        frames: 64,
    };
    let (sel, bytes) = pick(data);
    let kind = ngfxe_media_image::KINDS[usize::from(sel) % ngfxe_media_image::KINDS.len()];
    let Some(Ok(p)) = ngfxe_media_image::picture(kind, bytes, &limits) else {
        return;
    };
    let count = u32::try_from(p.frames.len()).unwrap_or(u32::MAX);
    assert!(count > 0 && limits.file(p.width, p.height, count), "{count} frames");
    for f in &p.frames {
        assert_eq!((f.image.w, f.image.h), (p.width, p.height));
        assert_eq!(f.image.px.len() as u64, u64::from(p.width) * u64::from(p.height));
    }
    if kind == Kind::Gif
        && let Ok(first) = ngfxe_media_image::gif::decode(bytes, limits.frame_pixels)
        && !p.frames[0].image.px.is_empty()
    {
        // a control extension without a transparent index ends the one before it for a viewer, not for a still
        let cleared = |a: &[u8; 4], b: &[u8; 4]| a == b || a[3] == 0 || b[3] == 0;
        assert!(first.px.iter().zip(&p.frames[0].image.px).all(|(a, b)| cleared(a, b)));
    }
}

/// The kind a selector's high bits name.
fn kind(sel: u8) -> Kind {
    Kind::ALL[usize::from(sel >> 1) % Kind::ALL.len()]
}

/// What every name written holds to.
pub(crate) fn safe(name: &str) {
    assert!(!name.is_empty() && name != "." && name != "..", "{name:?}");
    assert!(name.chars().all(|c| names::class(c) == Class::Plain), "{name:?}");
    assert!(!names::reserved(name), "{name:?} is a device's");
    assert!(!name.ends_with(['.', ' ']) && !name.starts_with(' '), "{name:?}");
    // a number a batch adds is a few characters past the longest name
    assert!(
        name.encode_utf16().count() <= 132 && name.len() <= 212,
        "{name:?} is too long"
    );
}

/// A phone's sector store (`ngfxe_fmt_cnt`): the input as its first block and, past 2 KiB, as slots of a second; and as a
/// NAND. The volume is no larger than the store, and each sector in it is its live copy.
pub fn cnt(data: &[u8]) {
    use ngfxe_fmt_cnt::{BLOCK, SECTOR, Store, nand};
    if let Some(s) = nand::Store::read(data) {
        let volume = s.volume();
        assert!(volume.len() <= data.len());
        for (v, sector) in volume.chunks(SECTOR).zip(0..) {
            let page = s.page(sector).map(|p| &data[p.start..p.start + SECTOR]);
            assert_eq!(v, page.unwrap_or(&[0xFF; SECTOR]));
        }
    }
    let mut area = data.to_vec();
    area.resize(2 * BLOCK, 0xFF);
    area.copy_within(..4, BLOCK);
    area.copy_within(2048..4096, BLOCK + 8);
    let Some(s) = Store::read(&area) else { return };
    let volume = s.volume();
    assert!(volume.len() <= area.len());
    for slot in s.live() {
        let at = slot.sector as usize * SECTOR;
        if let Some(v) = volume.get(at..).and_then(|v| v.get(..SECTOR)) {
            assert_eq!(Some(v), s.bytes(slot));
        }
    }
    for slot in s.dead() {
        assert!(slot.range().end <= area.len() && s.bytes(&slot).is_some());
    }
}

/// A FAT volume (`ngfxe_fmt_fat`): every file within the limits a phone's volume is read with, none giving more than its
/// size, and all of their places together no more than the volume.
pub fn fat(data: &[u8]) {
    use ngfxe_fmt_fat::{Limits, Volume};
    let Ok(v) = Volume::open(data) else { return };
    let limits = Limits {
        entries: MAX_ENTRIES + 1,
        depth: MAX_DEPTH,
    };
    let files = v.files(&limits);
    assert!(files.len() <= limits.entries);
    // a last cluster cut short counts as a whole one
    let held: usize = files.iter().flat_map(|f| &f.runs).map(ExactSizeIterator::len).sum();
    assert!(held <= 2 * data.len(), "{held} bytes of places in {}", data.len());
    for f in &files {
        let n = v.read(f).len();
        assert!(f.folder.len() <= limits.depth);
        assert!(f.is_folder() || n <= f.size as usize && (f.short || n == f.size as usize));
    }
    let _ = v.label();
}

/// The image's bytes up to the permanent memory's 64 KiB pages: what [`phone_media`]'s input replaces.
pub const PAGES: usize = (phone::PAGES_BASE - 0x0100_0000) as usize;

/// A phone's flash image whose permanent memory is the input's, or, after a first byte with its low bit set, whose
/// sector store is: hostile pages or blocks, as many as it fills, under a real firmware's tables; after a first byte 2, a
/// Series 60 phone's image whose ROM the input edits; after a first byte 3, one with a database or a message that is the
/// input; after a first byte 4, the images a phone with a DiskOnChip starts from, which the input edits. Every file is
/// listed, read and placed; the files, their folders and the bytes they give are within what the image holds.
pub fn phone_media(data: &[u8]) {
    let (sel, rest) = pick(data);
    if sel == 2 {
        return series60(rest);
    }
    if sel == 3 {
        lists(rest);
        return;
    }
    if sel == 4 {
        return starts_from(rest);
    }
    if sel & 1 == 1 {
        const SECTORS: usize = (phone::SECTORS_BASE - 0x0100_0000) as usize;
        return image(SECTORS, rest);
    }
    image(PAGES, rest);
    // the input as a set's text
    let _ = PrebuiltSet::from_tsv(&String::from_utf8_lossy(rest));
}

/// The Series 60 phone's image whose ROM [`phone_media`]'s input edits.
pub(crate) fn series60_image() -> &'static [u8] {
    use ngfxe_testkit::synth::wd2;
    static IMAGE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    IMAGE.get_or_init(|| {
        let files: [(&str, &[u8]); 3] = [
            ("Nokia/Sounds/a.mid", b"MThd"),
            ("Nokia/Sounds/b/c.amr", b"#!AMR\n"),
            ("System/Libs/d.dll", b"a library"),
        ];
        wd2::phone(&wd2::core(7), &files, &crate::seeds::small_drive())
    })
}

/// The files of a Series 60 phone that [`lists`] can replace, by the input's first byte: its contacts, log, calendar and
/// notes, then those of a text message and of a multimedia message, each beside the message's others as the phone writes
/// them.
fn listed(kind: usize) -> (usize, Vec<(String, Vec<u8>)>) {
    use crate::seeds::{a_multimedia_message, a_text};
    const ALONE: [&str; 4] = ["Contacts.cdb", "Logdbu.dat", "Calendar", "Notepad.dat"];
    let (text, multimedia) = (a_text(), a_multimedia_message());
    let kind = kind % (ALONE.len() + text.len() + multimedia.len());
    if let Some(name) = ALONE.get(kind) {
        return (0, vec![(format!("System/Data/{name}"), Vec::new())]);
    }
    match kind - ALONE.len() {
        n if n < text.len() => (n, text),
        n => (n - text.len(), multimedia),
    }
}

/// A Series 60 phone one of whose files is the input's, which of them its first byte says. No more is read than the file
/// has bytes. Gives how many records were read.
fn lists(data: &[u8]) -> usize {
    use ngfxe_testkit::synth::{lffs::Drive, wd2};
    static ROM: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let (kind, file) = pick(data);
    let file = &file[..file.len().min(0x1_0000)];
    let (which, mut files) = listed(kind.into());
    files[which].1 = file.to_vec();
    let mut d = Drive::new(4);
    for (path, bytes) in &files {
        d.file_at(path, bytes);
    }
    d.list();
    let rom = ROM.get_or_init(|| wd2::phone(&wd2::core(7), &[], &[]));
    let image = [rom.as_slice(), &d.bytes].concat();
    let m = Media::open(&image).expect("a drive that reads");
    let bytes: usize = files.iter().map(|(_, b)| b.len()).sum();
    let mut read = m.contacts().map_or(0, |k| k.records.len());
    read += m.calls().map_or(0, |k| k.records.len());
    read += m.messages().map_or(0, |k| k.records.len());
    if let Ok((c, _)) = m.calendar() {
        read += c.events.len() + c.todos.len() + c.notes.len();
        // what is read can be written
        let made = When::new(2026, 1, 1, 0, 0, 0).expect("a day");
        assert!(ical::write(&c, made).ends_with("END:VCALENDAR\r\n"));
    }
    if let Ok(k) = m.multimedia() {
        read += k.records.len();
        let parts = k.records.iter().flat_map(|m| &m.pdu.parts);
        assert!(parts.map(|p| p.data.len()).sum::<usize>() <= image.len());
    }
    assert!(read <= bytes, "{read} records of {bytes} bytes");
    read
}

/// A Series 60 phone's image, the bytes of its ROM changed as `edits` say (where, then a byte), read whole: the maps its
/// boot code reads by and the ROM's tree of files are the image's word.
fn series60(edits: &[u8]) {
    use ngfxe_testkit::synth::wd2;
    let mut image = series60_image().to_vec();
    for edit in edits.chunks_exact(4) {
        let at = u32::from_le_bytes([edit[0], edit[1], edit[2], 0]) as usize;
        image[at % (2 * wd2::DIE0 as usize)] = edit[3];
    }
    let rom = Rom::of(&image);
    nodes(rom.nodes(), &image);
    assert!(rom.nodes().iter().all(|n| rom.node(n.id) == Some(n)));
    let Ok(m) = Media::open_with(&image, &rom) else { return };
    let drive = m.nodes();
    nodes(&drive, &image);
    let persons = drive.iter().chain(rom.nodes()).filter(|n| n.persons).count();
    assert_eq!(persons, m.entries().len() + m.folders().len());
    let mut bytes = 0;
    for e in m.entries() {
        let b = m.read(e.id).expect("a listed file's bytes");
        assert_eq!(b.len() as u64, e.size);
        assert_eq!(b.len(), m.pieces(e.id).iter().map(|p| p.range.len()).sum::<usize>());
        assert!(m.extents(e.id).iter().all(|r| r.end <= image.len()));
        bytes += b.len();
    }
    assert!(bytes <= 2 * image.len(), "{bytes} bytes of files in {}", image.len());
}

/// The images a phone with a DiskOnChip starts from, the bytes of its two ROFS images changed as `edits` say (where, in
/// which, then a byte), and after the last of them one of the volume they lie in, read whole.
fn starts_from(edits: &[u8]) {
    use ngfxe_testkit::synth::images::{Images, ROFS, ROFX};
    static IMAGES: std::sync::OnceLock<Images> = std::sync::OnceLock::new();
    let made = IMAGES.get_or_init(|| {
        Images::of(
            &[("System/Libs/a.dll", b"a library")],
            &[("System/Apps/b/b.rsc", b"words")],
            &[("System/Data/c.mid", b"MThd"), ("Documents/d", b"text")],
            &[("System/Data/e.rsc", b"more words")],
        )
    });
    let mut images = made.clone();
    let place = |e: &[u8]| usize::from(u16::from_le_bytes([e[0], e[1]]));
    let edits = edits.chunks_exact(4);
    let last = edits.remainder();
    for e in edits {
        let image = images.get(if e[2] & 1 == 0 { ROFS } else { ROFX });
        let n = image.len();
        image[place(e) % n] = e[3];
    }
    let mut volume = images.volume();
    if let [_, _, byte] = last {
        let n = volume.len();
        volume[place(last) % n] = *byte;
    }
    let rom = Rom::of_images(volume.clone());
    let mut held = 0;
    for n in rom.nodes() {
        assert!(n.folder.len() <= MAX_DEPTH && !(n.is_folder && n.size > 0));
        // the core ROM's are listed though it may not unpack
        let bytes = rom.bytes(n, &[]).map(|b| b.len());
        assert!(bytes.is_none_or(|b| b == n.size as usize), "{}", n.path());
        assert!(bytes.is_none() || !n.marks.has(Mark::NoData));
        held += bytes.unwrap_or(0);
    }
    // the two ROMs unpack to a few times what they are packed
    assert!(held <= 0x10_0000, "{held} bytes of files in {}", volume.len());
}

/// What holds of the files and folders of either drive of a Series 60 phone's `image`: a file has all of its bytes or says
/// that it has none, and all together have no more than the image.
fn nodes(nodes: &[DriveNode], image: &[u8]) {
    let mut held = 0;
    for n in nodes {
        assert!(n.folder.len() <= MAX_DEPTH && !(n.is_folder && n.size > 0));
        let there = !n.is_folder && !n.marks.has(Mark::NoData);
        let bytes = n.bytes(image).map(|b| b.len());
        assert_eq!(bytes, there.then_some(n.size as usize), "{}", n.path());
        held += bytes.unwrap_or(0);
    }
    assert!(held <= image.len(), "{held} bytes of files in {}", image.len());
}

/// The phone's image with `data` at offset `at`, read whole.
fn image(at: usize, data: &[u8]) {
    static MCU: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let mcu = MCU.get_or_init(phone::mcu);
    let held = data.len().next_multiple_of(phone::PAGE as usize);
    let mut die = vec![0xFF; at + held];
    die[..mcu.len()].copy_from_slice(mcu);
    die[at..at + data.len()].copy_from_slice(data);
    let Ok(mut m) = Media::open(&die) else { return };
    assert!(m.entries().len() + m.folders().len() <= MAX_ENTRIES);
    let mut bytes = 0;
    for e in m.entries() {
        assert!(e.folder.len() <= MAX_DEPTH);
        if let Ok(b) = m.read(e.id) {
            assert_eq!(b.len() as u64, e.size);
            bytes += b.len();
        }
        for r in m.extents(e.id) {
            assert!(r.start >= at && r.end <= die.len());
        }
        let _ = (e.log_label(), e.path());
    }
    assert!(bytes <= held, "{bytes} bytes of files in {held} bytes of flash");
    // what is no more, within the same bounds
    let h = m.history();
    assert!(h.entries().len() <= 2 * MAX_ENTRIES);
    let mut bytes = 0;
    for e in h.entries() {
        assert!(e.folder.len() <= MAX_DEPTH);
        let pieces: usize = h.pieces(e.id).iter().map(|p| p.range.len()).sum();
        assert_eq!((pieces, pieces as u64), (h.read(e.id).map_or(0, <[u8]>::len), e.size));
        bytes += pieces;
    }
    assert!(bytes <= held, "{bytes} bytes of deleted files in {held} bytes of flash");
    let set = PrebuiltSet::of(&m);
    assert_eq!(PrebuiltSet::from_tsv(&set.to_tsv()), Some(set.clone()));
    m.mark(&set);
    let _ = (m.integrity().to_string(), m.window());
}

/// A Series 60 phone's drive (`ngfxe_fmt_lffs`): the input as the drive's own bytes, or, after a first byte with its low bit
/// set, as edits of a whole drive (where, then a byte), what they touch signed again, so they reach past the checksums. A
/// drive that reads has its files' bytes once each, and all of them.
pub fn lffs(data: &[u8]) {
    use ngfxe_testkit::synth::lffs::{BLOCK, ENTRY, sign, sign_block};
    static DRIVE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let (sel, rest) = pick(data);
    if sel & 1 == 0 {
        return drive(rest);
    }
    let mut b = DRIVE.get_or_init(crate::seeds::small_drive).clone();
    for edit in rest.chunks_exact(4) {
        let at = u32::from_le_bytes([edit[0], edit[1], edit[2], 0]) as usize % b.len();
        b[at] = edit[3];
        let (block, off) = (at / BLOCK * BLOCK, at % BLOCK);
        if off < 0x30 {
            sign_block(&mut b, block);
        } else if off < 0x30 + 511 * ENTRY {
            sign(&mut b, block + 0x14 + (off - 0x14) / ENTRY * ENTRY);
        }
    }
    drive(&b);
}

/// The drive in `area`, read whole.
fn drive(area: &[u8]) {
    use ngfxe_fmt_lffs::{Drive, MAX_DEPTH, MAX_FILES, find};
    assert!(find(area).is_none_or(|r| r.end <= area.len()));
    let d = match Drive::open(area) {
        Ok(d) => d,
        Err(e) => return assert!(!e.to_string().is_empty()),
    };
    assert!(d.nodes().len() <= MAX_FILES);
    let mut held = 0;
    for n in d.nodes() {
        assert!(n.folder.len() <= MAX_DEPTH);
        let pieces: usize = d.pieces(n.number).iter().map(|(_, r)| r.len()).sum();
        assert_eq!(pieces, n.size as usize);
        if !n.is_folder {
            assert_eq!(d.read(n.number).map(|b| b.len()), Some(pieces));
        }
        assert!(d.extents(n.number).iter().all(|r| r.end <= area.len()));
        held += pieces;
    }
    assert!(held <= area.len(), "{held} bytes of files in {}", area.len());
}

/// A DiskOnChip's volumes (`ngfxe_card::volumes`): the input as the chip's file, or, after a first byte with its low
/// bit set, as edits of a chip of two floors with a small drive, eight bytes each: a cell, its first bytes and what
/// stands beside it, or a word of a floor's table. A volume has no more units than its chip, any part of it reads as
/// the same bytes, and the drive is whole units.
pub fn volumes(data: &[u8]) {
    use ngfxe_card::disk::Disk;
    use ngfxe_card::volumes::{IN_USE, ROWS, UNITS};
    static CHIP: std::sync::OnceLock<Disk> = std::sync::OnceLock::new();
    let (sel, rest) = pick(data);
    if sel & 1 == 0 {
        return match Disk::open(rest) {
            Ok(disk) => chip(&disk),
            Err(e) => assert!(!e.to_string().is_empty()),
        };
    }
    let mut disk = CHIP.get_or_init(crate::seeds::small_chip).clone();
    for edit in rest.chunks_exact(8) {
        let [u0, u1, n, sector, w @ ..] = edit else { continue };
        let u = u32::from(u16::from_le_bytes([*u0, *u1]));
        if n & 0x80 == 0 {
            let beside = [&[*sector, IN_USE][..], w].concat();
            crate::seeds::cell(&mut disk, u % (2 * UNITS), usize::from(*n), &[*sector; 4], &beside);
            continue;
        }
        let at = ROWS[usize::from(n & 1)] + usize::from(*sector) % 8 * 4;
        let table = crate::seeds::TABLE_AT + (u % 2) * UNITS;
        let block = disk.block_mut(2 * table).expect("a block of the chip");
        block[at..at + 4].copy_from_slice(w);
    }
    chip(&disk);
}

/// The volumes of `disk`, read whole where they are small.
fn chip(disk: &ngfxe_card::disk::Disk) {
    use ngfxe_card::volumes::{self, SECTOR, UNIT};
    /// The units a volume is read whole up to.
    const SMALL: u32 = 8;
    let mut small = true;
    for v in volumes::volumes(disk) {
        assert!(v.units() <= disk.blocks() / 2);
        let last = v.units().saturating_sub(1);
        let end = v.read(last as usize * UNIT, UNIT);
        assert_eq!(v.unit(last as u16), end, "the last unit read by itself");
        if v.units() > SMALL {
            small = false;
            continue;
        }
        let bytes = v.bytes();
        assert_eq!(bytes.len(), v.units() as usize * UNIT);
        let part = v.read(SECTOR - 1, SECTOR + 2);
        assert!(bytes.is_empty() || bytes[SECTOR - 1..].starts_with(&part));
    }
    if small {
        let drive = volumes::drive(disk);
        assert!(drive.len().is_multiple_of(UNIT));
        let _ = Media::open(&drive).map(|m| m.entries().len());
    }
}

/// How the zip is read back.
const READ: ngfxe_zip::Rules = ngfxe_zip::Rules {
    limits: ngfxe_zip::Limits::total(64 << 20),
    names: ngfxe_zip::Names::Strict,
    form: ngfxe_zip::Form::Exact,
};

/// Every kind an export takes.
const GROUPS: [FileGroup; 8] = [
    FileGroup::Photos,
    FileGroup::Pictures,
    FileGroup::Sounds,
    FileGroup::Music,
    FileGroup::Apps,
    FileGroup::Themes,
    FileGroup::Messages,
    FileGroup::Other,
];

/// A phone's files as the apps follow them (`ngfxe_app_files`): its flash with the input's first half as its permanent
/// memory, then its second half laid over it as a block that changed, of a phone that runs or not. Whatever was listed is
/// exported as a zip, which reads back with every path safe and once, and a file that is being written is never in it.
pub fn files_followed(data: &[u8]) {
    const BLOCK: usize = ngfxe_app_files::reader::BLOCK;
    static MCU: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let (sel, rest) = pick(data);
    let (first, later) = rest.split_at(rest.len() / 2);
    let mcu = MCU.get_or_init(phone::mcu);
    let held = first.len().next_multiple_of(BLOCK).max(BLOCK);
    let mut die = vec![0xFF; PAGES + held];
    die[..mcu.len()].copy_from_slice(mcu);
    die[PAGES..PAGES + first.len()].copy_from_slice(first);
    let (running, followed) = (sel & 1 == 1, sel & 2 == 2);
    let mut r = Reader::new("");
    let head = Head {
        whole: true,
        running,
        followed,
        ..Head::default()
    };
    r.flash(head.clone(), die.clone());
    if sel & 4 == 4 {
        r.prebuilt(&String::from_utf8_lossy(later));
    }
    let mut block = die[PAGES..PAGES + BLOCK].to_vec();
    let n = later.len().min(BLOCK);
    block[..n].copy_from_slice(&later[..n]);
    let at = (PAGES / BLOCK) as u32;
    let us = u64::from(sel >> 3) * 1_000_000;
    let changed = Head {
        whole: false,
        blocks: vec![at],
        changed: vec![(at, us)],
        guest_us: us,
        ..head
    };
    r.flash(changed, block);
    // a block past the flash is refused in words
    let mut lost = Reader::new("");
    lost.flash(
        Head {
            blocks: vec![u32::MAX],
            ..Head::default()
        },
        later.to_vec(),
    );
    assert!(lost.state() == FilesState::Failed && lost.error().is_some());
    exported(&r);
}

/// Everything `r` lists exported as a zip, and read back.
fn exported(r: &Reader) {
    let view = r.view();
    assert_eq!(view.files.len(), r.rows().len());
    // the Java apps: each of their files in one of them, and the icons there are
    let of_apps: Vec<&String> = view.apps.iter().flat_map(|a| &a.files).collect();
    let own: std::collections::BTreeSet<&String> = of_apps.iter().copied().collect();
    let grouped = view.files.iter().filter(|f| f.group == FileGroup::Apps);
    assert_eq!((own.len(), grouped.clone().count()), (of_apps.len(), of_apps.len()));
    assert!(grouped.clone().all(|f| own.contains(&f.view.id)));
    for i in view.apps.iter().filter_map(|a| a.icon.as_ref()) {
        assert!(r.bytes(&i.id, None).is_ok_and(|(b, _)| b.len() as u64 == i.size));
    }
    let chosen = Chosen {
        groups: GROUPS.to_vec(),
        prebuilt: true,
        drives: true,
        personal: None,
    };
    let mut b = Batch::export(r, "", &chosen, &ngfxe_app_files::About::default());
    safe(&b.name);
    let (mut zip, mut out, mut files) = (ZipOut::new(), Vec::new(), 0);
    loop {
        let (path, bytes, time) = match b.next(r) {
            Next::File(i, d) => {
                assert!(r.held(&i.id).is_some_and(|h| h.settled), "taken before it is whole");
                (i.path, d.to_vec(), i.time)
            }
            Next::Made(m) => (m.path, m.bytes, None),
            Next::Waiting => {
                b.give_up(r);
                continue;
            }
            Next::Done => break,
        };
        path.split('/').for_each(safe);
        out.extend(zip.file(&path, &bytes, time.as_ref()).expect("within a zip"));
        out.extend(bytes);
        files += 1;
    }
    out.extend(zip.finish().expect("within a zip"));
    let read = ngfxe_zip::members(&out, &READ).expect("its own zip");
    let names: std::collections::BTreeSet<String> = read.iter().map(|(n, _)| n.to_lowercase()).collect();
    assert_eq!((read.len(), names.len()), (files, files), "each path once");
}

#[cfg(test)]
mod tests {
    use super::{listed, lists};

    /// Every reader of a Series 60 phone's databases and messages is reached: each seed gives what it holds.
    #[test]
    fn each_series_60_seed_is_read() {
        let seeds = crate::seeds::phone_media();
        let read: Vec<usize> = seeds.iter().filter(|s| s[0] == 3).map(|s| lists(&s[1..])).collect();
        assert_eq!(read, [2, 3, 3, 2, 2, 2, 1, 1, 1, 1]);
        let (first, again) = (listed(0), listed(read.len()));
        assert_eq!(first.1[0].0, again.1[0].0, "a seed for each file");
    }
}
