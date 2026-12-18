// SPDX-License-Identifier: MPL-2.0

//! What a flash image's bytes are: its software, the language pack's chunks, the sector store's blocks and sectors, the
//! permanent memory's pages and records, and the fields of a file's object; and a NAND's units and pages, their sectors and
//! their spare bytes. Each run is named from the outermost thing in, and by its file where it is one's. The runs are of the
//! phone's [`Flash`]: its NAND's after its NOR's.

use std::collections::BTreeMap;
use std::ops::Range;

use ngfxe_fmt_cnt::nand::{self, Kept};
use ngfxe_fmt_cnt::{Slot, Store as Sectors};
use ngfxe_fmt_pm::filemanager::{REC_OBJ, decode_object};
use ngfxe_fmt_pm::scan;
use ngfxe_fmt_pm::store::{FRAG_MASTER, Fate, PAGE_HDR, PageRow, REC_HDR, RecordRow, dead, page_state_name};
use ngfxe_fmt_ppm::Ppm;
use ngfxe_fw_core::Error;
use ngfxe_fw_media::{Entry, Layout, Piece};
use ngfxe_fw_proto::ByteRange;
use ngfxe_fw_proto::phone::{HexSpan, SpanFile, SpanKind};

use super::flash::Flash;
use super::{record_name, span};

/// The most runs one answer names.
const MAX_SPANS: usize = 4096;

/// A flash image read once, for the tables and the structure asked of it.
#[derive(Debug)]
pub struct Image {
    /// Its memories.
    pub flash: Flash,
    /// Where its parts are.
    pub layout: Layout,
    /// The permanent memory's pages, by address.
    pub pages: Vec<PageRow>,
    /// Every record of them, live or not, by address.
    pub rows: Vec<RecordRow>,
    /// The sector store's copies, each with whether it is live, by place in the image.
    slots: Vec<(Slot, bool)>,
    /// The NAND's units, their places the image's.
    units: Vec<nand::Block>,
    /// The language pack's chunks: each one's range, its header's length and its tag.
    chunks: Vec<(Range<usize>, usize, String)>,
    /// The file whose bytes start at a place of the image, and the file's offset there.
    files: BTreeMap<usize, (String, u64)>,
}

/// The object's fields: where each starts in its record, and its name.
const FIELDS: [(u32, &str); 9] = [
    (0x00, "Name"),
    (0xC8, "Time"),
    (0xD0, "Size"),
    (0xD4, "Data record"),
    (0xD8, "Type"),
    (0xDC, "Folder it is in"),
    (0xE0, "Attributes"),
    (0xE4, "Flags"),
    (0xE8, "What the folder holds"),
];

/// A chunk's header: its length, tag, id and checksum.
const CHUNK_HEADER: usize = 0x14;

/// What became of a record, in a word.
pub(super) const fn fate_words(f: Fate) -> &'static str {
    match f {
        Fate::Reserved => "set aside",
        Fate::Unfinished => "not finished",
        Fate::Live => "live",
        Fate::Superseded => "older copy",
        Fate::Deleted => "deleted on the phone",
    }
}

/// The runs that meet a range, as they are found.
struct Spans {
    want: Range<u64>,
    out: Vec<HexSpan>,
}

impl Spans {
    fn add(&mut self, range: Range<u64>, kind: SpanKind, words: &[String], file: Option<SpanFile>) {
        let met = range.start < self.want.end && range.end > self.want.start && range.start < range.end;
        if met && self.out.len() < MAX_SPANS {
            self.out.push(HexSpan {
                range: ByteRange::new(range.start, range.end),
                kind,
                words: words.to_vec(),
                file,
            });
        }
    }

    fn meets(&self, range: &Range<u64>) -> bool {
        range.start < self.want.end && range.end > self.want.start
    }
}

impl Image {
    /// The phone's `flash`, read.
    ///
    /// # Errors
    /// [`Error::Unsupported`] when no firmware in its NOR names the permanent memory's pages, or a NAND alone holds no volume.
    pub fn read(flash: Flash) -> Result<Image, Error> {
        let media = flash.media()?;
        let layout = media.layout().clone();
        let bytes = &flash.bytes;
        let space = layout.space(bytes);
        let live = scan(&space, &layout.geometry, 0);
        let mut rows: Vec<RecordRow> = live.in_use().copied().collect();
        let mut pages = live.pages;
        pages.sort_by_key(|p| p.addr);
        rows.extend(dead(&space, &layout.geometry, 0));
        rows.sort_by_key(|r| r.addr);
        let mut slots = Vec::new();
        if let Some(area) = &layout.sectors
            && let Some(store) = bytes.get(area.clone()).and_then(Sectors::read)
        {
            let placed = |s: Slot| Slot {
                at: s.at.saturating_add(area.start),
                ..s
            };
            slots.extend(store.live().map(|s| (placed(*s), true)));
            slots.extend(store.dead().map(|s| (placed(s), false)));
            slots.sort_by_key(|(s, _)| s.at);
        }
        let mut chunks = Vec::new();
        if let Some(w) = &layout.window
            && let Some(pack) = bytes.get(w.clone()).and_then(|b| Ppm::parse(b).ok())
        {
            chunks.extend(pack.chunks.iter().map(|c| {
                let r = c.range();
                let placed = r.start.saturating_add(w.start)..r.end.saturating_add(w.start);
                (placed, CHUNK_HEADER.min(r.len()), c.tag_text())
            }));
        }
        let mut units = Vec::new();
        if let Some(area) = &layout.nand
            && let Some(store) = bytes.get(area.clone()).and_then(nand::Store::read)
        {
            units = store.blocks();
            for b in &mut units {
                b.at = b.at.saturating_add(area.start);
                for c in &mut b.copies {
                    c.at = c.at.saturating_add(area.start);
                }
            }
        }
        let mut files = BTreeMap::new();
        let mut add = |e: &Entry, pieces: &[Piece]| {
            for p in pieces {
                files.insert(p.range.start, (ngfxe_media::names::display_name(&e.name), p.at));
            }
        };
        let history = media.history();
        for e in history.entries() {
            add(e, history.pieces(e.id));
        }
        for e in media.entries() {
            add(e, &media.pieces(e.id));
        }
        drop(media);
        Ok(Image {
            layout,
            pages,
            rows,
            slots,
            units,
            chunks,
            files,
            flash,
        })
    }

    /// `addr` as an offset of the image.
    fn offset(&self, addr: u32) -> u64 {
        u64::from(addr.saturating_sub(self.layout.base))
    }

    /// `len` bytes of the image from flash address `addr`.
    fn at(&self, addr: u32, len: u32) -> Range<u64> {
        let from = self.offset(addr);
        from..from.saturating_add(u64::from(len))
    }

    /// The runs that meet `want`, a range of the image, by their start.
    #[must_use]
    pub fn structure(&self, want: Range<u64>) -> Vec<HexSpan> {
        let mut s = Spans { want, out: Vec::new() };
        s.add(
            span(&self.layout.mcu),
            SpanKind::Software,
            &["MCU software".into()],
            None,
        );
        self.pack(&mut s);
        self.sectors(&mut s);
        self.nand(&mut s);
        for p in &self.pages {
            self.page(p, &mut s);
        }
        s.out.sort_by_key(|x| (x.range.start, x.range.end));
        s.out
    }

    /// The file whose bytes start at `at` of the image.
    fn file(&self, at: u64) -> Option<SpanFile> {
        let (name, from) = self.files.get(&usize::try_from(at).ok()?)?;
        Some(SpanFile {
            name: name.clone(),
            at: *from,
        })
    }

    fn pack(&self, s: &mut Spans) {
        for (r, head, tag) in &self.chunks {
            let pack = String::from("Language pack");
            let body = r.start.saturating_add(*head);
            let chunk = format!("Chunk {tag}");
            let words = [pack.clone(), chunk.clone(), String::from("Header")];
            s.add(span(&(r.start..body)), SpanKind::Page, &words, None);
            s.add(span(&(body..r.end)), SpanKind::Software, &[pack, chunk], None);
        }
    }

    fn sectors(&self, s: &mut Spans) {
        let Some(area) = &self.layout.sectors else { return };
        if !s.meets(&span(area)) {
            return;
        }
        for block in (area.start..area.end).step_by(ngfxe_fmt_cnt::BLOCK) {
            let whole = block..block.saturating_add(ngfxe_fmt_cnt::BLOCK).min(area.end);
            if !s.meets(&span(&whole)) {
                continue;
            }
            let name = format!("Block at 0x{:08X}", block.saturating_add(self.layout.base as usize));
            let from = self.slots.partition_point(|(x, _)| x.at < block);
            let mine = self
                .slots
                .get(from..)
                .unwrap_or_default()
                .iter()
                .take_while(|(x, _)| x.at < whole.end);
            // what no slot of the block takes: its header before the first, the free slots after the last
            let mut free = block;
            for (k, (slot, live)) in mine.enumerate() {
                if k == 0 {
                    let words = [name.clone(), String::from("Header")];
                    s.add(span(&(block..slot.at)), SpanKind::Page, &words, None);
                }
                let state = if *live { "live" } else { "older copy" };
                let sector = format!("Sector {}, {state}", slot.sector);
                let data = slot.data();
                let words = [name.clone(), sector.clone(), String::from("Header")];
                s.add(span(&(slot.at..data.start)), SpanKind::Header, &words, None);
                let kind = if *live { SpanKind::Live } else { SpanKind::Dead };
                let file = self.file(data.start as u64).filter(|_| *live);
                s.add(span(&data), kind, &[name.clone(), sector, String::from("Data")], file);
                free = data.end;
            }
            s.add(
                span(&(free..whole.end)),
                SpanKind::Free,
                &[name, String::from("Free")],
                None,
            );
        }
    }

    /// A NAND's blocks: a unit's header and its pages, each a sector's bytes and its spare ones.
    fn nand(&self, s: &mut Spans) {
        let Some(area) = &self.layout.nand else { return };
        if !s.meets(&span(area)) {
            return;
        }
        let units: BTreeMap<usize, &nand::Block> = self.units.iter().map(|b| (b.at, b)).collect();
        for (k, block) in (area.start..area.end).step_by(nand::BLOCK).enumerate() {
            let whole = block..block.saturating_add(nand::BLOCK).min(area.end);
            if !s.meets(&span(&whole)) {
                continue;
            }
            let Some(unit) = units.get(&block) else {
                s.add(span(&whole), SpanKind::Free, &[format!("NAND block {k}")], None);
                continue;
            };
            let name = format!(
                "NAND block {k}, unit {}{}",
                unit.unit,
                if unit.given_up { ", written anew elsewhere" } else { "" }
            );
            let header = block..block.saturating_add(nand::PAGE);
            s.add(
                span(&header),
                SpanKind::Page,
                &[name.clone(), String::from("The unit's header")],
                None,
            );
            let mut free = header.end;
            for c in &unit.copies {
                let state = match c.kept {
                    Kept::Live => "live",
                    Kept::Older => "older copy",
                    Kept::GivenUp => "given up",
                    Kept::Writing => "being written",
                };
                let sector = format!("Sector {}, {state}", c.sector);
                let data = c.data();
                let kind = if c.kept == Kept::Live {
                    SpanKind::Live
                } else {
                    SpanKind::Dead
                };
                let file = self.file(data.start as u64).filter(|_| c.kept == Kept::Live);
                s.add(
                    span(&data),
                    kind,
                    &[name.clone(), sector.clone(), String::from("Data")],
                    file,
                );
                let spare = data.end..c.at.saturating_add(nand::PAGE);
                s.add(
                    span(&spare),
                    SpanKind::Header,
                    &[name.clone(), sector, String::from("Spare bytes")],
                    None,
                );
                free = spare.end;
            }
            s.add(
                span(&(free..whole.end)),
                SpanKind::Free,
                &[name, String::from("Free")],
                None,
            );
        }
    }

    fn page(&self, p: &PageRow, s: &mut Spans) {
        if !s.meets(&self.at(p.addr, p.sector)) {
            return;
        }
        let page = format!("Page {}", p.page);
        if p.state == 0 {
            s.add(
                self.at(p.addr, p.sector),
                SpanKind::Free,
                &[page, String::from("Erased")],
                None,
            );
            return;
        }
        let head = format!(
            "Header: {}, generation {}, at 0x{:08X}",
            page_state_name(p.state),
            p.generation,
            p.addr
        );
        s.add(self.at(p.addr, PAGE_HDR), SpanKind::Page, &[page.clone(), head], None);
        let from = self.rows.partition_point(|r| r.addr < p.addr);
        let end = p.addr.saturating_add(p.sector);
        let mut free = p.addr.saturating_add(PAGE_HDR);
        for r in self
            .rows
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|r| r.addr < end)
        {
            free = r.addr.saturating_add(r.total);
            if s.meets(&self.at(r.addr, r.total)) {
                self.record(r, &page, s);
            }
        }
        // the last two bytes say the page is whole
        let mark = end.saturating_sub(2);
        s.add(
            self.offset(free)..self.offset(mark),
            SpanKind::Free,
            &[page.clone(), String::from("Free")],
            None,
        );
        s.add(
            self.at(mark, 2),
            SpanKind::Page,
            &[page, String::from("End mark")],
            None,
        );
    }

    fn record(&self, r: &RecordRow, page: &str, s: &mut Spans) {
        let fate = r.fate();
        let name = format!("Record {}, {}", record_name(r.id, r.sub, r.fraglink), fate_words(fate));
        let inner = |what: &str| [page.to_owned(), name.clone(), what.to_owned()];
        s.add(self.at(r.addr, REC_HDR), SpanKind::Header, &inner("Header"), None);
        let data = self.at(r.payload_addr(), r.len);
        let live = fate == Fate::Live;
        let object = r.id == REC_OBJ
            && r.payload(&self.layout.space(&self.flash.bytes))
                .and_then(|p| decode_object(r.sub, p, self.layout.geometry.form.order))
                .is_some();
        if object {
            for (k, (from, what)) in FIELDS.iter().enumerate() {
                let to = FIELDS.get(k.saturating_add(1)).map_or(r.len, |(next, _)| *next);
                let kind = if live { SpanKind::Field } else { SpanKind::Dead };
                let field = self.at(r.payload_addr().saturating_add(*from), to.saturating_sub(*from));
                s.add(field, kind, &inner(what), None);
            }
        } else {
            let what = if r.fraglink == FRAG_MASTER {
                "Where its pieces are"
            } else {
                "Data"
            };
            let kind = if live { SpanKind::Live } else { SpanKind::Dead };
            s.add(data.clone(), kind, &inner(what), self.file(data.start));
        }
        let pad = data.end..self.at(r.addr, r.total).end;
        s.add(pad, SpanKind::Pad, &inner("Left over"), None);
    }
}
