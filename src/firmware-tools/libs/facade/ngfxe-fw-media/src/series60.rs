// SPDX-License-Identifier: MPL-2.0

//! A Series 60 phone's files: those on its C: drive (`ngfxe-fmt-lffs`) and the tones in its ROM drive, Z:.
//!
//! The flash image is the phone's NOR dies end to end, one die a chip select. The core's boot memory map says where the CPU
//! reads the ROM, as flash addresses; a chip select is [`SELECT`] of them, and the dies are of one size, the smallest that
//! holds what the map lays in any \[C:run: the 7610's 16 MiB, the 6600's 8 MiB; the ROM's trees read whole under both\]. The
//! variant's extension ROM names every file of the drive, the core's among them, so where it is there its tree is the
//! drive's.
//!
//! What is listed is what a person has on the phone: the drive's folders but the system's own (`System`, the browser's
//! `cache`), and of `System` the installed Java apps' JARs and descriptors. The other files of the system are never given,
//! by any caller. Of the ROM, the tones the phone offers beside a person's own.

use alloc::borrow::Cow;
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::ops::Range;

use ngfxe_fmt_lffs::{Drive, Node, find};
use ngfxe_fmt_symbian::rom::{ExtRomHeader, Kernel, RomHeader};
use ngfxe_fmt_symbian::romdir::{self, VMem, Window};
use ngfxe_fw_mcu::wd2::{self, BootMap, CORE_ENTRY, EXTENSION_ENTRY};
use ngfxe_media::{Hint, Whole, sniff, whole};

use crate::entry::{Attrs, Entry, EntryId, Folder, Mark, Marks, PhoneTime, Store};
use crate::{Piece, Refusal};

/// The flash addresses of a chip select.
const SELECT: u64 = 0x0200_0000;
/// The bytes of a boot block read for its header, its maps and its digest table.
const BOOT: usize = wd2::DIGESTS_AT + 2 * wd2::ENTRY_LEN;
/// An extension ROM's bytes read for its header.
const EXTENSION_HEAD: usize = 0x80;
/// The most entries of the ROM's tree walked: a phone's has some 2,500.
const ROM_ENTRIES: usize = 0x4000;
/// The ROM's folder of tones.
const TONES: [&str; 2] = ["Nokia", "Sounds"];
/// The folder in a folder of pictures the phone keeps small ones of them in \[C:run: the 7610 and the 6600 make it in
/// `Nokia/Images` at their first start\].
const SMALL_PICTURES: &str = "_PAlbTN";

/// A tone in the ROM.
#[derive(Clone, Debug)]
struct Tone {
    id: EntryId,
    folder: Vec<String>,
    name: String,
    attrs: u8,
    /// Where its bytes are in the image, in order.
    places: Vec<Range<usize>>,
}

/// The files of a Series 60 phone's image.
#[derive(Clone, Debug)]
pub(crate) struct Series60<'a> {
    image: &'a [u8],
    drive: Drive<'a>,
    /// Where the drive is in the image.
    at: usize,
    tones: Vec<Tone>,
}

/// Whether `image` is a Series 60 phone's flash: a WD2 core's boot block heads it.
#[must_use]
pub fn is_series60(image: &[u8]) -> bool {
    let boot = image.get(..BOOT).unwrap_or_default();
    RomHeader::parse(boot).is_some_and(|h| h.kernel == Kernel::Eka1 && h.base == wd2::ROM_BASE)
        && wd2::digests(boot).is_some_and(|t| t.iter().any(|d| d.entry == CORE_ENTRY))
}

/// The ROM's virtual windows in an image, as `map` lays them: each one's first address and its place.
fn windows(map: &BootMap) -> Option<Vec<(u32, Range<usize>)>> {
    let last = u64::from(wd2::ROM_BASE).checked_add(map.rom_len())?.checked_sub(1)?;
    let pieces = map.rom_pieces(wd2::ROM_BASE, u32::try_from(last).ok()?)?;
    let of = |at: u64| Some((at.checked_div(SELECT)?, at.checked_rem(SELECT)?));
    let mut die = 1u64;
    for (_, r) in &pieces {
        die = die.max(
            of(r.end.checked_sub(1)?)?
                .1
                .checked_add(1)?
                .checked_next_power_of_two()?,
        );
    }
    let mut out: Vec<(u32, Range<usize>)> = Vec::new();
    for (virt, r) in pieces {
        let (select, off) = of(r.start)?;
        let start = usize::try_from(select.checked_mul(die)?.checked_add(off)?).ok()?;
        let end = start.checked_add(usize::try_from(r.end.checked_sub(r.start)?).ok()?)?;
        match out.last_mut() {
            // the dies follow one another in the image, and what the ROM has across two is read as one
            Some((_, prev)) if prev.end == start => prev.end = end,
            _ => out.push((virt, start..end)),
        }
    }
    Some(out)
}

/// Where the bytes at `address` are in the image, `len` of them, through `windows`.
fn places(windows: &[(u32, Range<usize>)], address: u32, len: u32) -> Option<Vec<Range<usize>>> {
    let (mut from, mut left) = (u64::from(address), len as usize);
    let mut out = Vec::new();
    while left > 0 {
        let (at, room) = windows.iter().find_map(|(virt, r)| {
            let off = usize::try_from(from.checked_sub(u64::from(*virt))?).ok()?;
            let at = r.start.checked_add(off)?;
            (at < r.end).then(|| (at, r.end.saturating_sub(at)))
        })?;
        let n = room.min(left);
        out.push(at..at.checked_add(n)?);
        left = left.saturating_sub(n);
        from = from.checked_add(n as u64)?;
    }
    Some(out)
}

/// The tones of `image`'s ROM drive.
fn tones(image: &[u8]) -> Vec<Tone> {
    let boot = image.get(..BOOT).unwrap_or_default();
    let digests = wd2::digests(boot).unwrap_or_default();
    wd2::boot_maps(boot)
        .iter()
        .filter_map(windows)
        .find_map(|w| {
            let vm = VMem {
                windows: w
                    .iter()
                    .filter_map(|(base, r)| {
                        let bytes = image.get(r.clone())?;
                        Some(Window { base: *base, bytes })
                    })
                    .collect(),
            };
            let extension = digests
                .iter()
                .find(|d| d.entry == EXTENSION_ENTRY)
                .and_then(|d| ExtRomHeader::parse(vm.read(d.first, EXTENSION_HEAD)?).filter(|h| h.base == d.first))
                .map(|h| h.root_list);
            let root = extension.or_else(|| RomHeader::parse(boot).map(|h| h.root_list))?;
            let tree = romdir::walk(&vm, root, ROM_ENTRIES);
            let mut found = Vec::new();
            // no two files have the same bytes, so all together they are no more than the image
            let mut left = image.len();
            for t in tree.files().filter_map(|f| tone(image.len(), &w, f)) {
                left = left.checked_sub(t.places.iter().map(ExactSizeIterator::len).sum())?;
                found.push(t);
            }
            (!found.is_empty()).then_some(found)
        })
        .unwrap_or_default()
}

/// The file `f` of the ROM, where it is a tone whose bytes the image has.
fn tone(len: usize, windows: &[(u32, Range<usize>)], f: &romdir::RomEntry) -> Option<Tone> {
    let mut folder: Vec<String> = f.path.split('/').map(String::from).collect();
    let name = folder.pop()?;
    let tones = folder
        .iter()
        .zip(TONES)
        .filter(|(f, t)| f.eq_ignore_ascii_case(t))
        .count();
    let places = places(windows, f.address, f.size)?;
    let there = tones == TONES.len() && !places.is_empty() && places.iter().all(|r| r.end <= len);
    there.then_some(Tone {
        id: EntryId(f.address),
        folder,
        name,
        attrs: f.att,
        places,
    })
}

/// Whether what is called `name` in `folder` of a Series 60 phone's memory, or of its card, is a person's to see, a folder
/// with `is_folder`: not in the system's folder, or an installed Java app's part, and none of the small pictures the phone
/// makes of the others for its list of them.
#[must_use]
pub fn is_persons(folder: &[String], name: &str, is_folder: bool) -> bool {
    let top = folder.first().map_or(name, String::as_str);
    if top.eq_ignore_ascii_case("System") {
        let app = matches!(folder, [_, m, _] if m.eq_ignore_ascii_case("MIDlets"));
        let part = name
            .rsplit_once('.')
            .is_some_and(|(_, e)| ["jar", "jad"].iter().any(|k| e.eq_ignore_ascii_case(k)));
        return app && part && !is_folder;
    }
    let mut path = folder.iter().map(String::as_str).chain([name]);
    !path.any(|f| f.eq_ignore_ascii_case(SMALL_PICTURES))
}

/// Whether the drive's `node` is a person's to see. The browser's own folder is on the drive alone.
fn listed(node: &Node) -> bool {
    let top = node.folder.first().unwrap_or(&node.name);
    !top.eq_ignore_ascii_case("cache") && is_persons(&node.folder, &node.name, node.is_folder)
}

impl<'a> Series60<'a> {
    /// The files of `image`, [`is_series60`]'s.
    ///
    /// # Errors
    /// [`Refusal::NoDrive`] where the phone has not made its C: yet, [`Refusal::Drive`] where it does not read whole.
    pub(crate) fn read(image: &'a [u8]) -> Result<Series60<'a>, Refusal> {
        let at = find(image).ok_or(Refusal::NoDrive)?;
        let drive = Drive::open(image.get(at.clone()).unwrap_or_default()).map_err(Refusal::Drive)?;
        Ok(Series60 {
            image,
            drive,
            at: at.start,
            tones: tones(image),
        })
    }

    /// The drive's nodes that are listed.
    fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.drive.nodes().iter().filter(|n| listed(n))
    }

    pub(crate) fn len(&self) -> usize {
        self.nodes().count().saturating_add(self.tones.len())
    }

    /// `r` of the drive as a range of the image.
    fn placed(&self, r: &Range<usize>) -> Range<usize> {
        self.at.saturating_add(r.start)..self.at.saturating_add(r.end)
    }

    /// Where the drive is: the ROM never changes.
    pub(crate) fn span(&self) -> Range<usize> {
        self.placed(&(0..self.drive.blocks().saturating_mul(ngfxe_fmt_lffs::BLOCK)))
    }

    pub(crate) fn space(&self) -> (u64, u64) {
        self.drive.space()
    }

    pub(crate) fn unfinished(&self) -> bool {
        self.drive.unfinished()
    }

    pub(crate) fn damaged(&self) -> bool {
        self.drive.damaged()
    }

    fn tone(&self, id: EntryId) -> Option<&Tone> {
        self.tones.iter().find(|t| t.id == id)
    }

    pub(crate) fn read_data(&self, id: EntryId) -> Option<Cow<'a, [u8]>> {
        if let Some(number) = id.number() {
            return self.drive.read(number).map(Cow::Owned);
        }
        let of = |r: &Range<usize>| self.image.get(r.clone());
        match self.tone(id)?.places.as_slice() {
            [one] => of(one).map(Cow::Borrowed),
            all => all
                .iter()
                .map(of)
                .collect::<Option<Vec<_>>>()
                .map(|p| Cow::Owned(p.concat())),
        }
    }

    pub(crate) fn extents(&self, id: EntryId) -> Vec<Range<usize>> {
        match id.number() {
            Some(n) => self.drive.extents(n).iter().map(|r| self.placed(r)).collect(),
            None => self.tone(id).map(|t| t.places.clone()).unwrap_or_default(),
        }
    }

    pub(crate) fn pieces(&self, id: EntryId) -> Vec<Piece> {
        if let Some(n) = id.number() {
            let piece = |(at, r): (u64, Range<usize>)| Piece {
                range: self.placed(&r),
                at,
            };
            return self.drive.pieces(n).into_iter().map(piece).collect();
        }
        let mut at = 0u64;
        let places = self.tone(id).map(|t| t.places.clone()).unwrap_or_default();
        places
            .into_iter()
            .map(|range| {
                let piece = Piece { at, range };
                at = at.saturating_add(piece.range.len() as u64);
                piece
            })
            .collect()
    }

    /// The listed files and folders.
    pub(crate) fn entries(&self) -> (Vec<Entry>, Vec<Folder>) {
        let (mut files, mut folders) = (Vec::new(), Vec::new());
        for n in self.nodes() {
            let id = EntryId::in_drive(n.number);
            let time = PhoneTime::of_symbian(n.time);
            let attrs = Attrs::Symbian(n.attrs.to_le_bytes()[0]);
            if n.is_folder {
                folders.push(Folder {
                    id,
                    store: Store::Drive,
                    folder: n.folder.clone(),
                    name: n.name.clone(),
                    time,
                    attrs,
                });
                continue;
            }
            let bytes = self.read_data(id).unwrap_or_default();
            let kind = sniff(&bytes, Hint::name(&n.name));
            let mut marks = Marks::default();
            if n.writing || whole(&bytes, kind.kind) == Whole::No {
                marks.add(Mark::CutShort);
            }
            files.push(Entry {
                id,
                store: Store::Drive,
                folder: n.folder.clone(),
                name: n.name.clone(),
                size: bytes.len() as u64,
                recorded_size: Some(n.size),
                time,
                kind,
                store_type: None,
                attrs,
                marks,
                crc16: ngfxe_digest::crc::fman16(&bytes),
            });
        }
        for t in &self.tones {
            let bytes = self.read_data(t.id).unwrap_or_default();
            let mut marks = Marks::default();
            marks.add(Mark::Prebuilt);
            files.push(Entry {
                id: t.id,
                store: Store::Rom,
                folder: t.folder.clone(),
                name: t.name.to_string(),
                size: bytes.len() as u64,
                recorded_size: u32::try_from(bytes.len()).ok(),
                time: None,
                kind: sniff(&bytes, Hint::name(&t.name)),
                store_type: None,
                attrs: Attrs::Symbian(t.attrs),
                marks,
                crc16: ngfxe_digest::crc::fman16(&bytes),
            });
        }
        (files, folders)
    }
}
