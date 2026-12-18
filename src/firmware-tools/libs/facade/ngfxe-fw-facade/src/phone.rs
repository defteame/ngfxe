// SPDX-License-Identifier: MPL-2.0

//! A phone's flash image: its stores as views of its node, and the tables of its files and records.
//!
//! - The formats: [`DCT4_NOR`], a DCT-4 phone's whole NOR image, whose views are `@fm` (the FileManager's files),
//!   `@cnt` (the bytes of the FAT volume in a sector store), `@pmm` (the permanent memory's live records, named
//!   `<id>/<sub>` and a piece `<id>/<sub>.<n>`), `@window` (the language or content pack) and `@mcu` (a NOR as read off
//!   the chip, its MCU in the stored form, is [`crate::nor`]'s, and its view `@die` is such an image); [`NAND`], a phone's NAND with its volume at `@cnt`; and [`FAT`], a
//!   FAT volume's files. What the flash still holds of what is no more has views of its own, where there is any:
//!   `@fm:all` and `@cnt:all` (the files with the deleted ones and the older copies), `@pmm:history` and `@cnt:history` (the records
//!   and the sectors no longer live, by their address).
//! - [`Flash`]: a phone of one memory or two, as the tables read it. A NAND is one phone with the NOR of its name.
//! - [`tables`]: every file of every store with its facts and its node's path, the records and the pages they are in, every
//!   file in one zip.
//! - [`structure`]: what each byte of an image is.
//! - [`compare`](mod@compare): two images held against each other.
//!
//! Everything in `@fm`, `@cnt` and `@pmm` is a person's, so its class is unit data.

pub mod compare;
mod flash;
pub mod structure;
pub mod tables;

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use ngfxe_bytes::{Memory, Source, Window};
use ngfxe_fmt_cnt::nand::Kept;
use ngfxe_fmt_fat::{Limits, Volume};
use ngfxe_fmt_pm::store::{FRAG_SIMPLE, Fate, RecordRow, dead};
use ngfxe_fmt_pm::{Space, scan};
use ngfxe_fw_core::entry::{Entry, EntryOrigin, EntrySource, Name, PartRef};
use ngfxe_fw_core::format::{Candidate, Container, Format, Probe, ProbeFit, ViewContent, ViewDesc};
use ngfxe_fw_core::read::read_all;
use ngfxe_fw_core::{Error, FacetKind, FacetSet, FormatId, OpCtx, Privacy};
use ngfxe_fw_mcu::header::McuHeader;
use ngfxe_fw_media::{EntryId, History, Layout, MAX_DEPTH, MAX_ENTRIES, Media, Piece, Store};
use ngfxe_fw_vfs::path::{render_entry, render_view};

pub use compare::{Side, compare};
pub use flash::{Flash, NAND_ENDING};
pub use structure::Image;
pub use tables::{archive, files, records};

/// A DCT-4 phone's whole NOR image.
pub const DCT4_NOR: FormatId = FormatId::new(ngfxe_fw_proto::phone::DCT4_NOR);
/// A phone's NAND.
pub const NAND: FormatId = FormatId::new(ngfxe_fw_proto::phone::NAND);
/// A FAT volume with 12- or 16-bit tables.
pub const FAT: FormatId = FormatId::new("phone.fat");

/// The FileManager's view.
pub const FM: &str = "fm";
/// The sector store's volume's view.
pub const CNT: &str = "cnt";
/// The permanent memory's view.
pub const PMM: &str = "pmm";

/// The argument of the files' view that lists the deleted files and the older copies too.
const ALL: &str = "all";
/// The argument of a store's view that lists what is no longer live in it.
const HISTORY: &str = "history";

/// The largest NAND read: the 6230's is 8.25 MiB with its spare bytes.
const NAND_MAX: u64 = 64 << 20;
/// The largest FAT volume read.
const VOLUME_MAX: u64 = 64 << 20;

/// The formats here.
#[must_use]
pub fn formats() -> Vec<Box<dyn Format>> {
    vec![Box::new(Dct4Nor), Box::new(PhoneNand), Box::new(FatVolume)]
}

/// What a reader refused a node of `format` for.
fn unread(format: FormatId, why: &dyn std::fmt::Display) -> Error {
    Error::Unsupported {
        format: Some(format),
        what: why.to_string().into(),
        missing_feature: None,
    }
}

/// Where an entry's bytes are.
#[derive(Clone)]
enum Bytes {
    /// Its own, put together from these places of the container's.
    Own(Source, Vec<(PartRef, Range<u64>, u64)>),
    /// A run of the container's.
    At(Range<u64>),
}

/// A listing of files: a store's view, a volume.
struct Listing {
    src: Source,
    entries: Vec<Entry>,
    bytes: Vec<Option<Bytes>>,
}

impl Listing {
    fn new(src: &Source) -> Listing {
        Listing {
            src: src.clone(),
            entries: Vec::new(),
            bytes: Vec::new(),
        }
    }

    fn folder(&mut self, path: &str) {
        self.entries.push(Entry::dir(Name::utf8(path)));
        self.bytes.push(None);
    }

    fn file(&mut self, path: &str, len: u64, bytes: Option<Bytes>) {
        self.entries.push(Entry {
            privacy: Privacy::UnitData,
            ..Entry::file(Name::utf8(path), len)
        });
        self.bytes.push(bytes);
    }
}

impl Container for Listing {
    fn entries(&self) -> &[Entry] {
        &self.entries
    }

    fn open_entry(&self, i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        let bytes = self.bytes.get(i).and_then(Option::as_ref).ok_or(Error::NotFound)?;
        Ok(match bytes {
            Bytes::Own(src, parts) => (
                EntrySource::Bytes(Arc::clone(src)),
                EntryOrigin::Assembled { parts: parts.clone() },
            ),
            Bytes::At(r) => {
                let w = Window::new(Arc::clone(&self.src), r.start, r.end.saturating_sub(r.start))?;
                (EntrySource::Bytes(Arc::new(w)), EntryOrigin::Window { offset: r.start })
            }
        })
    }
}

/// A container shared by its view's node and the one that opened it.
struct Shared(Arc<Listing>);

impl Container for Shared {
    fn entries(&self) -> &[Entry] {
        self.0.entries()
    }

    fn open_entry(&self, i: usize, ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        self.0.open_entry(i, ctx)
    }
}

/// `name` as one step of a node's path: a step has no separator and is never empty.
fn step(name: &str) -> String {
    match name {
        "" | "." | ".." => String::from("_"),
        _ => name.replace(['/', '\\'], "_"),
    }
}

/// The paths of a listing's files and folders, each its own: a name a second file has is told by its id.
#[derive(Default)]
struct Steps {
    folders: BTreeSet<String>,
    files: BTreeSet<String>,
}

impl Steps {
    fn folder(&mut self, folder: &[String], name: &str) -> String {
        let mut path = String::new();
        for f in folder.iter().map(String::as_str).chain([name]) {
            if !path.is_empty() {
                path.push('/');
            }
            path.push_str(&step(f));
            self.folders.insert(path.clone());
        }
        path
    }

    fn file(&mut self, folder: &[String], name: &str, id: impl std::fmt::Display) -> String {
        let mut path = String::new();
        for f in folder {
            path.push_str(&step(f));
            path.push('/');
        }
        path.push_str(&step(name));
        if self.folders.contains(&path) || self.files.contains(&path) {
            path.push_str(&format!(" ({id})"));
        }
        self.files.insert(path.clone());
        path
    }
}

/// The path of each file and folder of `store` in `media` under its view, the folders first: as the view's container
/// names them, and as the table of files gives their nodes. With `history`, its files after the live ones.
fn steps(media: &Media<'_>, store: Store, history: Option<&History<'_>>) -> (Vec<String>, BTreeMap<u32, String>) {
    let mut steps = Steps::default();
    let folders = media
        .folders()
        .iter()
        .filter(|f| f.store == store && !(f.folder.is_empty() && f.name.is_empty()))
        .map(|f| steps.folder(&f.folder, &f.name))
        .collect();
    let files = media
        .entries()
        .iter()
        .chain(history.map(History::entries).unwrap_or_default())
        .filter(|e| e.store == store)
        .map(|e| (e.id.0, steps.file(&e.folder, &e.name, e.id)))
        .collect();
    (folders, files)
}

/// `r` as offsets of a source.
fn span(r: &Range<usize>) -> Range<u64> {
    r.start as u64..r.end as u64
}

/// The FileManager's files in `media`, read from `src`; with `history`, its files too.
fn file_manager(src: &Source, media: &Media<'_>, history: Option<&History<'_>>) -> Listing {
    let mut out = Listing::new(src);
    let (folders, files) = steps(media, Store::FileManager, history);
    for f in &folders {
        out.folder(f);
    }
    let own = |bytes: Vec<u8>, pieces: &[Piece]| {
        let part = |p: &Piece| (PartRef::SelfSource, span(&p.range), p.at);
        Bytes::Own(Memory::source(bytes), pieces.iter().map(part).collect())
    };
    for e in media.entries() {
        let Some(path) = files.get(&e.id.0) else { continue };
        let bytes = media.read(e.id).ok().map(|b| own(b.into_owned(), &media.pieces(e.id)));
        out.file(path, e.size, bytes);
    }
    if let Some(h) = history {
        for e in h.entries() {
            let Some(path) = files.get(&e.id.0) else { continue };
            let bytes = h.read(e.id).map(|b| own(b.to_vec(), h.pieces(e.id)));
            out.file(path, e.size, bytes);
        }
    }
    out
}

/// The files of the volume in `media`, read from `src`, with those that are no more: none where it has none.
fn volume_all(src: &Source, media: &Media<'_>, history: &History<'_>) -> Listing {
    let mut out = Listing::new(src);
    if !history.entries().iter().any(|e| e.store == Store::Fat) {
        return out;
    }
    let (folders, files) = steps(media, Store::Fat, Some(history));
    for f in &folders {
        out.folder(f);
    }
    let own = |bytes: Vec<u8>, pieces: &[Piece]| {
        let part = |p: &Piece| (PartRef::SelfSource, span(&p.range), p.at);
        Bytes::Own(Memory::source(bytes), pieces.iter().map(part).collect())
    };
    for e in media.entries().iter().filter(|e| e.store == Store::Fat) {
        let Some(path) = files.get(&e.id.0) else { continue };
        let bytes = media.read(e.id).ok().map(|b| own(b.into_owned(), &media.pieces(e.id)));
        out.file(path, e.size, bytes);
    }
    for e in history.entries().iter().filter(|e| e.store == Store::Fat) {
        let Some(path) = files.get(&e.id.0) else { continue };
        let bytes = history.read(e.id).map(|b| own(b.to_vec(), history.pieces(e.id)));
        out.file(path, e.size, bytes);
    }
    out
}

/// A record's reference: `158/73`, a piece's `158/73.2`.
fn record_name(id: u16, sub: u16, fraglink: u8) -> String {
    if fraglink == FRAG_SIMPLE {
        format!("{id}/{sub}")
    } else {
        format!("{id}/{sub}.{fraglink}")
    }
}

/// A flash address, as the nodes of what is no longer live are named.
fn address_name(addr: u32) -> String {
    format!("0x{addr:08X}")
}

/// The data of `r` in an image whose first byte is at `base`.
fn payload(r: &RecordRow, base: u32) -> Range<u64> {
    let at = u64::from(r.payload_addr().saturating_sub(base));
    at..at.saturating_add(u64::from(r.len))
}

/// The records of `image` in use, whose parts are `layout`'s, read from `src`; and those no longer in use, by their address.
fn permanent_memory(src: &Source, image: &[u8], layout: &Layout) -> (Listing, Listing) {
    let space = Space::of(layout.geometry.form.order, layout.base, image);
    let (mut live, mut history) = (Listing::new(src), Listing::new(src));
    for r in scan(&space, &layout.geometry, 0).in_use() {
        let name = record_name(r.id, r.sub, r.fraglink);
        live.file(&name, u64::from(r.len), Some(Bytes::At(payload(r, layout.base))));
    }
    for r in dead(&space, &layout.geometry, 0)
        .iter()
        .filter(|r| r.fate() != Fate::Reserved)
    {
        history.file(
            &address_name(r.addr),
            u64::from(r.len),
            Some(Bytes::At(payload(r, layout.base))),
        );
    }
    (live, history)
}

/// The sectors no longer live in the sector store of `image` at `area`, by their address (the image's first byte is at
/// `base`).
fn old_sectors(src: &Source, image: &[u8], area: &Range<usize>, base: u32) -> Listing {
    let mut out = Listing::new(src);
    let store = image.get(area.clone()).and_then(ngfxe_fmt_cnt::Store::read);
    for slot in store.iter().flat_map(ngfxe_fmt_cnt::Store::dead) {
        let data = slot.data();
        let placed = data.start.saturating_add(area.start)..data.end.saturating_add(area.start);
        let addr = u32::try_from(slot.at.saturating_add(area.start)).unwrap_or(u32::MAX);
        let name = address_name(addr.saturating_add(base));
        out.file(&name, placed.len() as u64, Some(Bytes::At(span(&placed))));
    }
    out
}

/// A DCT-4 phone's whole NOR image ([`DCT4_NOR`]).
struct Dct4Nor;

/// What a view of an image gives.
enum View {
    /// A run of its bytes.
    Bytes(Range<u64>),
    /// Bytes of its own.
    Own(Source),
    /// A listing.
    Files(Arc<Listing>),
}

/// An opened image.
struct Dct4Image {
    src: Source,
    descs: Vec<ViewDesc>,
    views: Vec<View>,
}

impl Dct4Image {
    fn add(&mut self, name: &'static str, arg: Option<&'static str>, view: View) {
        let facet = match view {
            View::Files(_) => FacetKind::Tree,
            View::Bytes(_) | View::Own(_) => FacetKind::Bytes,
        };
        self.descs.push(ViewDesc {
            name,
            arg: arg.map(Into::into),
            facets: FacetSet::EMPTY.with(facet),
        });
        self.views.push(view);
    }

    /// The view of what is no more, where there is any.
    fn add_history(&mut self, name: &'static str, arg: &'static str, listing: Listing) {
        if !listing.entries.is_empty() {
            self.add(name, Some(arg), View::Files(Arc::new(listing)));
        }
    }
}

impl Format for Dct4Nor {
    fn id(&self) -> FormatId {
        DCT4_NOR
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        // a NOR as read, its MCU in the stored form, is `crate::nor`'s: its view `@die` is the image
        let chip = crate::nor::is_chip(p.len) && !crate::nor::is_stored(p.head, p.len);
        if chip && McuHeader::parse(p.head).is_some_and(|h| h.has_peak() || h.entry_word >> 24 == 0xEA) {
            let head = Some(0..McuHeader::LEN as u64);
            out.push(
                Candidate::new(self.id(), 90, ProbeFit::Exact)
                    .because("a DCT-4 MCU's header at the start of a whole chip", head),
            );
        } else if chip && Layout::little_endian(p.head) {
            out.push(Candidate::new(self.id(), 90, ProbeFit::Exact).because(
                "a little-endian MCU's header at the start of a whole chip",
                Some(0..0x200),
            ));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let image = read_all(src, ctx.limits.node_bytes.min(crate::nor::CHIPS.end), "flash image")?;
        let layout = Layout::find(&image).map_err(|e| unread(self.id(), &e))?;
        let mut out = Dct4Image {
            src: Arc::clone(src),
            descs: Vec::new(),
            views: Vec::new(),
        };
        // an image that claims more files than a phone holds still shows its other parts
        if let Ok(media) = Media::open(&image) {
            out.add(FM, None, View::Files(Arc::new(file_manager(src, &media, None))));
            let history = media.history();
            if history.entries().iter().any(|e| e.store == Store::FileManager) {
                out.add_history(FM, ALL, file_manager(src, &media, Some(&history)));
            }
            if let Some(v) = media.volume() {
                out.add(CNT, None, View::Own(Memory::source(v.to_vec())));
                out.add_history(CNT, ALL, volume_all(src, &media, &history));
            }
        }
        if let Some(area) = &layout.sectors {
            out.add_history(CNT, HISTORY, old_sectors(src, &image, area, layout.base));
        }
        let (live, history) = permanent_memory(src, &image, &layout);
        out.add(PMM, None, View::Files(Arc::new(live)));
        out.add_history(PMM, HISTORY, history);
        if let Some(w) = &layout.window {
            out.add("window", None, View::Bytes(span(w)));
        }
        out.add("mcu", None, View::Bytes(span(&layout.mcu)));
        Ok(Box::new(out))
    }
}

impl Container for Dct4Image {
    fn entries(&self) -> &[Entry] {
        &[]
    }

    fn open_entry(&self, _i: usize, _ctx: &OpCtx<'_>) -> Result<(EntrySource, EntryOrigin), Error> {
        Err(Error::NotFound)
    }

    fn views(&self) -> &[ViewDesc] {
        &self.descs
    }

    fn open_view(&self, i: usize, _arg: Option<&str>, _ctx: &OpCtx<'_>) -> Result<ViewContent, Error> {
        let none = EntryOrigin::Assembled { parts: Vec::new() };
        Ok(match self.views.get(i).ok_or(Error::NotFound)? {
            View::Bytes(r) => {
                let w = Window::new(Arc::clone(&self.src), r.start, r.end.saturating_sub(r.start))?;
                ViewContent {
                    source: Some(EntrySource::Bytes(Arc::new(w))),
                    origin: EntryOrigin::Window { offset: r.start },
                    container: None,
                }
            }
            View::Own(src) => ViewContent {
                source: Some(EntrySource::Bytes(Arc::clone(src))),
                origin: none,
                container: None,
            },
            View::Files(l) => ViewContent {
                source: None,
                origin: none,
                container: Some(Box::new(Shared(Arc::clone(l)))),
            },
        })
    }
}

/// A phone's NAND ([`NAND`]).
struct PhoneNand;

/// The copies of the NAND's sectors that are no longer live, by their place.
fn old_pages(src: &Source, nand: &[u8]) -> Listing {
    let mut out = Listing::new(src);
    let store = ngfxe_fmt_cnt::nand::Store::read(nand);
    for block in store.iter().flat_map(ngfxe_fmt_cnt::nand::Store::blocks) {
        for c in block.copies.iter().filter(|c| c.kept != Kept::Live) {
            let place = c.data();
            out.file(
                &address_name(u32::try_from(c.at).unwrap_or(u32::MAX)),
                place.len() as u64,
                Some(Bytes::At(span(&place))),
            );
        }
    }
    out
}

impl Format for PhoneNand {
    fn id(&self) -> FormatId {
        NAND
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        let block = ngfxe_fmt_cnt::nand::BLOCK;
        let whole = p.len.is_multiple_of(block as u64) && p.len <= NAND_MAX;
        // a unit's header at the start of one of its first blocks (the first is the bad blocks' or erased)
        let unit = p.head.chunks(block).any(|b| b.starts_with(b"SSR200"));
        if whole && unit {
            out.push(Candidate::new(self.id(), 85, ProbeFit::Exact).because("a sector store's unit in a NAND", None));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let nand = read_all(src, ctx.limits.node_bytes.min(NAND_MAX), "NAND")?;
        let media = Media::open_nand(&nand).map_err(|e| unread(self.id(), &e))?;
        let mut out = Dct4Image {
            src: Arc::clone(src),
            descs: Vec::new(),
            views: Vec::new(),
        };
        if let Some(v) = media.volume() {
            out.add(CNT, None, View::Own(Memory::source(v.to_vec())));
        }
        out.add_history(CNT, ALL, volume_all(src, &media, &media.history()));
        out.add_history(CNT, HISTORY, old_pages(src, &nand));
        Ok(Box::new(out))
    }
}

/// A FAT volume ([`FAT`]).
struct FatVolume;

impl Format for FatVolume {
    fn id(&self) -> FormatId {
        FAT
    }

    fn probe(&self, p: &Probe<'_>, out: &mut Vec<Candidate>) {
        // a boot sector: a jump, the marks at its end, and what it says of the volume agreeing with itself
        let jump = matches!(p.head.first(), Some(0xEB | 0xE9));
        if jump && p.head.get(0x1FE..0x200) == Some(&[0x55, 0xAA]) && Volume::open(p.head).is_ok() {
            out.push(Candidate::new(self.id(), 85, ProbeFit::Exact).because("a FAT boot sector", Some(0..0x200)));
        }
    }

    fn open(&self, src: &Source, _c: &Candidate, ctx: &OpCtx<'_>) -> Result<Box<dyn Container>, Error> {
        let bytes = read_all(src, ctx.limits.node_bytes.min(VOLUME_MAX), "FAT volume")?;
        let volume = Volume::open(&bytes).map_err(|e| unread(self.id(), &e))?;
        let limits = Limits {
            entries: MAX_ENTRIES,
            depth: MAX_DEPTH,
        };
        let mut found = volume.files(&limits);
        found.sort_by(|a, b| (&a.folder, &a.name, a.at).cmp(&(&b.folder, &b.name, b.at)));
        let mut out = Listing::new(src);
        let mut steps = Steps::default();
        for f in found.iter().filter(|f| f.is_folder()) {
            out.folder(&steps.folder(&f.folder, &f.name));
        }
        // files linked to one another's clusters give no more bytes than the volume has
        let mut left = bytes.len() as u64;
        for f in found.iter().filter(|f| !f.is_folder()) {
            let path = steps.file(&f.folder, &f.name, EntryId::in_volume(f.at));
            let taken = left.checked_sub(u64::from(f.size));
            left = taken.unwrap_or(left);
            let data = taken.map(|_| {
                let bytes = volume.read(f);
                let len = bytes.len() as u64;
                let mut at = 0u64;
                let parts = f
                    .runs
                    .iter()
                    .map(|r| {
                        let part = (PartRef::SelfSource, span(r), at);
                        at = at.saturating_add(r.len() as u64);
                        part
                    })
                    .collect();
                (len, Bytes::Own(Memory::source(bytes), parts))
            });
            let (len, data) = data.unzip();
            out.file(&path, len.unwrap_or(0), data);
        }
        Ok(Box::new(out))
    }
}

/// The node of the view `name` of the image at `image`, with its argument.
#[must_use]
pub fn view_path(image: &str, name: &str, arg: Option<&str>) -> String {
    format!("{image}!/{}", render_view(name, arg))
}

/// The file at `path` (a container's) under `base`.
fn node_path(base: &str, path: &str) -> String {
    let steps: Vec<String> = path.split('/').map(|s| render_entry(&Name::utf8(s), 1)).collect();
    format!("{base}/{}", steps.join("/"))
}
