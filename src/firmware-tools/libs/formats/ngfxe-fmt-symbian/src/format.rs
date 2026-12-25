// SPDX-License-Identifier: MPL-2.0

//! The registry handlers: `symbian.rom.eka1`, `symbian.rom.eka2`, `symbian.ext-rom.eka1`, `symbian.ext-rom.eka2`,
//! `symbian.rofs`, `symbian.rofx`. Each opens a node whose bytes start with its header (a BB5 partition's image through
//! `ngfxe-fmt-phoenix`'s `@part:<name>` view, or a flat dump) and lists the tree as entries; a file's bytes are a
//! window of the node when they lie inside it, else it is listed and unreadable (a core file an extension refers to, a
//! file in a demand-paged ROM's compressed part: a gap of the outcome).
//!
//! The tree's version files (`…/versions/sw.txt`, `model.txt`, `lang.txt`: UTF-16LE, `symbian.version-txt`;
//! `Resource/Versions/` in S60 5th edition, `System/Versions/` in S60 2nd edition) are read into [`Summary::versions`]:
//! the image's own software version, product type and model. They spell a line break as the two characters `\n`;
//! `sw.txt` holds the identity block `V <version>\n<date>\n<type designator>\n…` that `ngfxe_fw_mcu::ident` reads under
//! `Rule::Bb5`. A resource file's name says its language ([`resource_language`]), and [`Summary::languages`] lists
//! those of the files that lie in the image.
//!
//! **Placed ROMs.** A core ROM is one run from its node's start, its virtual address `iRomBase` at offset 0, unless a
//! [`Layout`] rule (the formats of [`crate::formats_with`]) places it in pieces: the rule reads the node's first bytes
//! and its length and returns where each piece of the ROM's virtual space lies in the node ([`RomLayout`]), and an
//! extension ROM it holds. A WD2 core's flash space is such a node (its boot memory map lays die 1 after die 0 from
//! virtual `0x50000000`; `ngfxe-fw-facade`'s rule reads it with `ngfxe-fw-mcu`, which no format crate may). Then the
//! directories are walked through the pieces, a file across two pieces is assembled from both, and a file whose bytes
//! the node does not hold (a hole of a sparse flash space: a variant's flash holds no core) is listed and unreadable;
//! where the rule finds an extension ROM inside the node, `symbian.ext-rom.eka1` claims the node above the core ROM's
//! format, starting at the extension (its candidate's `at`), and lists its tree, which names the core's files too.

#![cfg_attr(
    target_arch = "wasm32",
    expect(
        clippy::arc_with_non_send_sync,
        reason = "one pointer type on both targets; browser handles are !Send"
    )
)]

use alloc::borrow::ToOwned;
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_bytes::{Concat, Extent, ReadAt, Unreadable, Window};
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, OddByte, PartRef, utf16_lossy};
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit};
use ngfxe_fw_core::read;
use ngfxe_fw_core::{Endian, Error, FormatId, Gap, OpCtx, Outcome, Source};

use crate::rofs::{self, RofsHeader};
use crate::rom::{ExtRomHeader, Kernel, RomHeader};
use crate::romdir::{self, VMem};

/// `symbian.rom.eka1`.
pub const ROM_EKA1: FormatId = FormatId::new("symbian.rom.eka1");
/// `symbian.rom.eka2`.
pub const ROM_EKA2: FormatId = FormatId::new("symbian.rom.eka2");
/// `symbian.ext-rom.eka1`.
pub const EXT_ROM_EKA1: FormatId = FormatId::new("symbian.ext-rom.eka1");
/// `symbian.ext-rom.eka2`.
pub const EXT_ROM_EKA2: FormatId = FormatId::new("symbian.ext-rom.eka2");
/// `symbian.rofs`.
pub const ROFS: FormatId = FormatId::new("symbian.rofs");
/// `symbian.rofx`.
pub const ROFX: FormatId = FormatId::new("symbian.rofx");

/// The kinds of image this crate opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageKind {
    /// A core ROM.
    Rom(Kernel),
    /// An extension ROM.
    ExtRom(Kernel),
    /// `ROFS` (`false`) or `ROFx` (`true`).
    Rofs(bool),
}

impl ImageKind {
    /// Every kind, in registration order.
    pub const ALL: [ImageKind; 6] = [
        ImageKind::Rom(Kernel::Eka2),
        ImageKind::Rom(Kernel::Eka1),
        ImageKind::ExtRom(Kernel::Eka2),
        ImageKind::ExtRom(Kernel::Eka1),
        ImageKind::Rofs(false),
        ImageKind::Rofs(true),
    ];

    /// The format id.
    #[must_use]
    pub const fn format_id(self) -> FormatId {
        match self {
            ImageKind::Rom(Kernel::Eka1) => ROM_EKA1,
            ImageKind::Rom(Kernel::Eka2) => ROM_EKA2,
            ImageKind::ExtRom(Kernel::Eka1) => EXT_ROM_EKA1,
            ImageKind::ExtRom(Kernel::Eka2) => EXT_ROM_EKA2,
            ImageKind::Rofs(false) => ROFS,
            ImageKind::Rofs(true) => ROFX,
        }
    }

    /// The kind the first bytes `head` start, if any.
    #[must_use]
    pub fn of(head: &[u8]) -> Option<ImageKind> {
        if let Some(h) = RofsHeader::parse(head) {
            return Some(ImageKind::Rofs(h.extension));
        }
        if let Some(h) = RomHeader::parse(head) {
            return Some(ImageKind::Rom(h.kernel));
        }
        ExtRomHeader::parse(head).map(|h| ImageKind::ExtRom(h.kernel))
    }
}

/// The most entries listed.
const ENTRIES_MAX: usize = 200_000;

/// The bytes a [`Layout`] rule reads of a node: as many as a probe sees (the VFS's probe window).
pub const LAYOUT_HEAD: usize = 0x1_0000;

/// A piece of a ROM's virtual space and where it lies in its node: `len` bytes from virtual address `virt` read the
/// node from offset `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Piece {
    /// The piece's first virtual address.
    pub virt: u32,
    /// Where it lies in the node.
    pub at: u64,
    /// Its length.
    pub len: u64,
}

/// Where a node's ROMs lie in it, as a [`Layout`] rule reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RomLayout {
    /// The core ROM's virtual space from its `iRomBase`, in virtual order, each piece inside the node.
    pub rom: Vec<Piece>,
    /// An extension ROM the node holds, in virtual order: its header at the first piece's start; empty for none.
    pub extension: Vec<Piece>,
}

/// A rule that reads where a node's ROM lies from the node's first bytes (`head`: at most [`LAYOUT_HEAD`]) and its
/// length; `None` where it does not apply (the ROM is one run from the node's start, read as every image is read
/// without a rule).
pub type Layout = fn(head: &[u8], len: u64) -> Option<RomLayout>;

/// Where a listed file's bytes are.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Place {
    /// Outside the node (a core's file an extension names, a paged part, a hole of a placed ROM's node).
    Outside,
    /// One run of the node from this offset.
    At(u64),
    /// Runs of the node `(offset, length)`, in the file's order: a file across two pieces of a placed ROM.
    Parts(Vec<(u64, u64)>),
}

/// One listed file or directory, and where its bytes are.
#[derive(Clone, Debug)]
struct Item {
    path: String,
    dir: bool,
    size: u32,
    /// Where its bytes lie in the node.
    place: Place,
}

impl Item {
    /// Its bytes, read from `bytes` (the node's), when they lie in them.
    fn bytes(&self, bytes: &[u8], max: usize) -> Option<Vec<u8>> {
        let size = usize::try_from(self.size).ok()?.min(max);
        let runs: Vec<(u64, u64)> = match &self.place {
            Place::Outside => return None,
            Place::At(at) => alloc::vec![(*at, u64::from(self.size))],
            Place::Parts(p) => p.clone(),
        };
        let mut out = Vec::with_capacity(size);
        for (at, len) in runs {
            let a = usize::try_from(at).ok()?;
            let n = usize::try_from(len).ok()?.min(size.saturating_sub(out.len()));
            out.extend_from_slice(bytes.get(a..a.checked_add(n)?)?);
            if out.len() >= size {
                break;
            }
        }
        Some(out)
    }
}

/// The node runs the virtual range `[addr, addr + size)` reads through `windows`, `(offset, length)` in order;
/// `None` when a byte of it lies in no window. An empty file is placed at its address, which may be a window's end.
fn runs_of(windows: &[Piece], addr: u32, size: u32) -> Option<Vec<(u64, u64)>> {
    let mut at = u64::from(addr);
    let end = at.checked_add(u64::from(size))?;
    if size == 0 {
        let w = windows.iter().find(|w| {
            let v = u64::from(w.virt);
            v <= at && at <= v.saturating_add(w.len)
        })?;
        return Some(alloc::vec![(w.at.checked_add(at.checked_sub(u64::from(w.virt))?)?, 0)]);
    }
    let mut out: Vec<(u64, u64)> = Vec::new();
    while at < end {
        let w = windows.iter().find(|w| {
            let v = u64::from(w.virt);
            v <= at && at < v.saturating_add(w.len)
        })?;
        let v = u64::from(w.virt);
        let n = end.min(v.saturating_add(w.len)).checked_sub(at)?;
        let off = w.at.checked_add(at.checked_sub(v)?)?;
        match out.last_mut() {
            Some(last) if last.0.saturating_add(last.1) == off => last.1 = last.1.saturating_add(n),
            _ => out.push((off, n)),
        }
        at = at.checked_add(n)?;
    }
    Some(out)
}

/// Whether the node holds every byte of `runs`: no run reaches a hole of `src` (a sparse flash space's).
fn held(src: &dyn ReadAt, runs: &[(u64, u64)]) -> bool {
    runs.iter().all(|&(at, len)| {
        let end = at.saturating_add(len);
        let mut o = at;
        while o < end {
            match src.extent_at(o) {
                Extent::Data { end: e } if e > o => o = e,
                _ => return false,
            }
        }
        true
    })
}

/// The pieces' windows over `bytes`, each clipped to them.
fn windows<'a>(pieces: &[Piece], bytes: &'a [u8]) -> VMem<'a> {
    VMem {
        windows: pieces
            .iter()
            .filter_map(|p| {
                let a = usize::try_from(p.at).ok()?;
                let n = usize::try_from(p.len).ok()?;
                let b = bytes.get(a..)?;
                Some(romdir::Window {
                    base: p.virt,
                    bytes: b.get(..n.min(b.len()))?,
                })
            })
            .collect(),
    }
}

/// A listed image: the items, the gaps.
struct ImageContainer {
    src: Source,
    kind: ImageKind,
    items: Vec<Item>,
    entries: Vec<Entry>,
    gaps: Vec<Gap>,
}

impl core::fmt::Debug for ImageContainer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ImageContainer")
            .field("kind", &self.kind)
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}

/// A listing's summary for callers that do not go through the registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// The kind.
    pub kind: ImageKind,
    /// Files listed.
    pub files: usize,
    /// Directories listed.
    pub dirs: usize,
    /// Files whose bytes lie in the image.
    pub readable: usize,
    /// Why the walk stopped early, when it did.
    pub stop: Option<String>,
    /// The version files' text (`sw.txt`, `model.txt`, `lang.txt`), when present and readable.
    pub versions: Vec<(String, String)>,
    /// The languages of its resource files ([`resource_language`]), ascending: of an extension ROM every file its tree
    /// names, of any other image those whose bytes lie in it.
    pub languages: Vec<u16>,
}

fn utf16le_text(b: &[u8]) -> String {
    let b = b.strip_prefix(&[0xFF, 0xFE]).unwrap_or(b);
    utf16_lossy(b, Endian::Little, OddByte::Drop)
        // the files spell a line break as the two characters `\n`
        .replace("\\n", "\n")
}

/// The version files among `items`, read from `bytes`: `(file name, text)`.
fn versions(items: &[Item], bytes: &[u8]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for it in items {
        let lower = it.path.to_ascii_lowercase();
        let Some(name) = lower
            .strip_prefix("resource/versions/")
            .or_else(|| lower.strip_prefix("system/versions/"))
        else {
            continue;
        };
        if !matches!(name, "sw.txt" | "model.txt" | "lang.txt" | "langsw.txt") || it.dir {
            continue;
        }
        let Some(b) = it.bytes(bytes, 4096) else {
            continue;
        };
        out.push((name.to_owned(), utf16le_text(&b)));
    }
    out
}

/// The language a resource file's name gives it: the number of its `.rNN` suffix (`.r01`, `.r157`), Symbian's
/// `TLanguage` code, which BAFL's nearest-language rule puts in place of `.rsc` \[R: Symbian's BAFL, EPL, facts only;
/// C:run: a WD2 variant's languages are its resources' suffixes\]. `None` for any other name (`.rsc` among them).
#[must_use]
pub fn resource_language(name: &str) -> Option<u16> {
    let leaf = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let (_, ext) = leaf.rsplit_once('.')?;
    let digits = ext.strip_prefix(['r', 'R'])?;
    if !(2..=5).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// The languages of the resource files of `items`, a `kind` image's, ascending. An extension ROM's tree names the core's
/// files too, and the phone finds them there: the 6600's packs have their English resources in the core alone
/// \[C:fw\]. Of any other image the files whose bytes lie in it.
fn languages(items: &[Item], kind: ImageKind) -> Vec<u16> {
    let of_core = matches!(kind, ImageKind::ExtRom(_));
    let mut out: Vec<u16> = items
        .iter()
        .filter(|i| !i.dir && (of_core || i.place != Place::Outside))
        .filter_map(|i| resource_language(&i.path))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Where a ROM listing reads: the pieces its virtual space lies in, and whether a layout rule placed them (then a
/// file the node does not hold is outside).
fn pieces_of(kind: ImageKind, base: u32, at: u64, len: u64, layout: Option<&RomLayout>) -> (Vec<Piece>, bool) {
    let placed = match (kind, layout) {
        (ImageKind::Rom(_), Some(l)) if !l.rom.is_empty() => Some(l.rom.clone()),
        (ImageKind::ExtRom(_), Some(l)) if l.extension.first().is_some_and(|p| p.at == at) => {
            Some(l.extension.iter().chain(&l.rom).copied().collect())
        }
        _ => None,
    };
    match placed {
        Some(p) => (p, true),
        None => (
            alloc::vec![Piece {
                virt: base,
                at,
                len: len.saturating_sub(at),
            }],
            false,
        ),
    }
}

/// Lists the image in `bytes` (the node's whole bytes), a `kind` image starting at the node's offset `at`, placed by
/// `layout` where it places it; `src`, the node, tells a placed file's bytes from a hole.
///
/// # Errors
/// `Error::Format` when the header does not parse as `kind`.
fn list(
    bytes: &[u8],
    kind: ImageKind,
    at: u64,
    layout: Option<&RomLayout>,
    src: Option<&dyn ReadAt>,
) -> Result<(Vec<Item>, Option<String>), Error> {
    let bad = |field| read::bad(kind.format_id(), at, field);
    let len = bytes.len() as u64;
    let inside = |off: u64, size: u32| {
        off.checked_add(u64::from(size))
            .is_some_and(|e| e <= len)
            .then_some(off)
    };
    let image = usize::try_from(at)
        .ok()
        .and_then(|a| bytes.get(a..))
        .unwrap_or_default();
    match kind {
        ImageKind::Rom(k) | ImageKind::ExtRom(k) => {
            let (base, root) = match kind {
                ImageKind::Rom(_) => {
                    let h = RomHeader::parse(image)
                        .filter(|h| h.kernel == k)
                        .ok_or_else(|| bad("TRomHeader"))?;
                    (h.base, h.root_list)
                }
                _ => {
                    let h = ExtRomHeader::parse(image)
                        .filter(|h| h.kernel == k)
                        .ok_or_else(|| bad("TExtensionRomHeader"))?;
                    (h.base, h.root_list)
                }
            };
            let (pieces, placed) = pieces_of(kind, base, at, len, layout);
            let l = romdir::walk(&windows(&pieces, bytes), root, ENTRIES_MAX);
            let items = l
                .entries
                .iter()
                .map(|e| {
                    let place = if e.dir {
                        Place::Outside
                    } else {
                        match runs_of(&pieces, e.address, e.size) {
                            Some(r) if placed && src.is_some_and(|s| !held(s, &r)) => Place::Outside,
                            Some(r) => match r.as_slice() {
                                [(off, _)] => Place::At(*off),
                                _ => Place::Parts(r),
                            },
                            None => Place::Outside,
                        }
                    };
                    Item {
                        path: e.path.clone(),
                        dir: e.dir,
                        size: e.size,
                        place,
                    }
                })
                .collect();
            Ok((items, l.stop.map(|s| format!("{s:?}"))))
        }
        ImageKind::Rofs(_) => {
            let h = RofsHeader::parse(bytes).ok_or_else(|| bad("TRofsHeader"))?;
            let origin = rofs::origin(&h);
            let l = rofs::listing(bytes, &h, origin, ENTRIES_MAX);
            let items = l
                .entries
                .iter()
                .map(|e| Item {
                    path: e.path.clone(),
                    dir: e.dir,
                    size: e.size,
                    place: if e.dir || e.address == u32::MAX {
                        Place::Outside
                    } else {
                        inside(u64::from(e.address), e.size).map_or(Place::Outside, Place::At)
                    },
                })
                .collect();
            Ok((items, l.stop.map(|s| format!("{s:?}"))))
        }
    }
}

/// The summary of the image in `bytes`, when this crate lists it (for callers outside the registry: the corpus trials,
/// a partition's census, a WD2 variant's extension ROM). The image is one run from `bytes`' start.
#[must_use]
pub fn summarise(bytes: &[u8]) -> Option<Summary> {
    let kind = ImageKind::of(bytes)?;
    let (items, stop) = list(bytes, kind, 0, None, None).ok()?;
    Some(Summary {
        kind,
        files: items.iter().filter(|i| !i.dir).count(),
        dirs: items.iter().filter(|i| i.dir).count(),
        readable: items.iter().filter(|i| !i.dir && i.place != Place::Outside).count(),
        stop,
        versions: versions(&items, bytes),
        languages: languages(&items, kind),
    })
}

/// The handler of one image kind, with the layout rule it places a ROM by, if any ([`crate::formats_with`]).
#[derive(Clone, Copy, Debug)]
pub struct ImageFormat(pub ImageKind, pub Option<Layout>);

impl ImageFormat {
    /// The rule's reading of a node whose first bytes are `head` and whose length is `len`.
    fn layout(&self, head: &[u8], len: u64) -> Option<RomLayout> {
        let rule = self.1?;
        match self.0 {
            ImageKind::Rom(_) | ImageKind::ExtRom(_) => rule(head.get(..LAYOUT_HEAD).unwrap_or(head), len),
            ImageKind::Rofs(_) => None,
        }
    }
}

impl Format for ImageFormat {
    fn id(&self) -> FormatId {
        self.0.format_id()
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        if ImageKind::of(p.head) == Some(self.0) {
            out.push(Candidate::new(self.id(), 80, ProbeFit::Exact).because(
                match self.0 {
                    ImageKind::Rom(_) => "a TRomHeader (the kernel by iRomHeaderSize and the root list)",
                    ImageKind::ExtRom(_) => "a TExtensionRomHeader (root list = base + 0x80)",
                    ImageKind::Rofs(_) => "a TRofsHeader",
                },
                Some(0..0x100),
            ));
            return;
        }
        // an extension ROM inside a flash space whose core ROM header leads it, where the layout rule finds one: the
        // phone's ROM drive is the extension's tree, so it is read above the core ROM's (80)
        let ImageKind::ExtRom(k) = self.0 else {
            return;
        };
        if RomHeader::parse(p.head).is_some_and(|h| h.kernel == k)
            && let Some(first) = self.layout(p.head, p.len).and_then(|l| l.extension.first().copied())
            && first.at < p.len
        {
            let mut c = Candidate::new(self.id(), 90, ProbeFit::Exact).because(
                "a core ROM's boot block that places an extension ROM in this flash space (the layout rule)",
                Some(0..p.head.len() as u64),
            );
            c.at = first.at;
            out.push(c);
        }
    }

    fn open(&self, src: &Source, c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let bytes = read::read_all(src, ctx.limits.node_bytes, "node bytes")?;
        let layout = self.layout(&bytes, bytes.len() as u64);
        let (items, stop) = list(&bytes, self.0, c.at, layout.as_ref(), Some(src.as_ref()))?;
        let mut gaps = Vec::new();
        if let Some(s) = stop {
            gaps.push(Gap {
                what: format!("the directory walk stopped: {s}").into(),
            });
        }
        let unreadable = items.iter().filter(|i| !i.dir && i.place == Place::Outside).count();
        if unreadable > 0 {
            gaps.push(Gap {
                what: format!("{unreadable} files whose bytes lie outside this image (a core, a paged part)").into(),
            });
        }
        let entries = items
            .iter()
            .map(|i| {
                if i.dir {
                    Entry::dir(Name::utf8(&i.path))
                } else {
                    Entry::file(Name::utf8(&i.path), u64::from(i.size))
                }
            })
            .collect();
        Ok(Box::new(ImageContainer {
            src: src.clone(),
            kind: self.0,
            items,
            entries,
            gaps,
        }))
    }
}

impl Container for ImageContainer {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let it = self.items.get(i).ok_or(Error::NotFound)?;
        if it.dir {
            return Err(Error::NotFound);
        }
        match &it.place {
            // a file whose bytes lie outside this image (a core's paged part, a file an extension takes from the image
            // it extends) keeps its name and length; its reads fail, and the outcome names the gap
            Place::Outside => Ok((
                EntrySource::Bytes(Arc::new(Unreadable::new(u64::from(it.size)))),
                EntryOrigin::Assembled { parts: Vec::new() },
            )),
            Place::At(at) => {
                let w: Source = Arc::new(Window::new(self.src.clone(), *at, u64::from(it.size))?);
                Ok((EntrySource::Bytes(w), EntryOrigin::Window { offset: *at }))
            }
            // a file across two pieces of a placed ROM: its runs of the node, in order
            Place::Parts(runs) => {
                let mut parts = Vec::with_capacity(runs.len());
                let mut origin = Vec::with_capacity(runs.len());
                let mut off = 0u64;
                for &(at, len) in runs {
                    let r = at..at.saturating_add(len);
                    parts.push((self.src.clone(), r.clone()));
                    origin.push((PartRef::SelfSource, r, off));
                    off = off.saturating_add(len);
                }
                let c: Source = Arc::new(Concat::new(parts)?);
                Ok((EntrySource::Bytes(c), EntryOrigin::Assembled { parts: origin }))
            }
        }
    }

    fn outcome(&self) -> Outcome {
        if self.gaps.is_empty() {
            Outcome::Supported
        } else {
            Outcome::Partial {
                missing: self.gaps.clone(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ImageKind, utf16le_text};
    use crate::rom::Kernel;

    #[test]
    fn kinds_and_version_text() {
        let mut h = alloc::vec![0u8; 0x30];
        h[..8].copy_from_slice(b"ROFx\x30\xff\x00\x02");
        assert_eq!(ImageKind::of(&h), Some(ImageKind::Rofs(true)));
        assert_eq!(ImageKind::of(&[0; 0x100]), None);
        assert_eq!(ImageKind::Rom(Kernel::Eka2).format_id().as_str(), "symbian.rom.eka2");
        let mut b = alloc::vec![0xFF, 0xFE];
        for u in "V 1.0\\n01-02-09\\nRX-1".encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(utf16le_text(&b), "V 1.0\n01-02-09\nRX-1");
    }
}
