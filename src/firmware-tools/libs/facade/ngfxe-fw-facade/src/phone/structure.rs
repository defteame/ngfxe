// SPDX-License-Identifier: MPL-2.0

//! What a flash image's bytes are: its software, the language pack's chunks, the sector store's blocks and sectors, the
//! permanent memory's pages and records, and the fields of a file's object. Each run is named from the outermost thing in,
//! and by its file where it is one's.

use std::collections::BTreeMap;
use std::ops::Range;

use ngfxe_fmt_cnt::{Slot, Store as Sectors};
use ngfxe_fmt_pm::filemanager::{REC_OBJ, decode_object};
use ngfxe_fmt_pm::store::{FRAG_MASTER, Fate, PAGE_HDR, PageRow, REC_HDR, RecordRow, dead, page_state_name};
use ngfxe_fmt_pm::{Space, scan};
use ngfxe_fmt_ppm::Ppm;
use ngfxe_fw_core::Error;
use ngfxe_fw_mcu::DCT4_LINK_BASE;
use ngfxe_fw_media::{Entry, Layout, Media, Piece};
use ngfxe_fw_proto::ByteRange;
use ngfxe_fw_proto::phone::{HexSpan, SpanFile, SpanKind};

use super::{DCT4_NOR, record_name, span, unread};

/// The most runs one answer names.
const MAX_SPANS: usize = 4096;

/// A flash image read once, for the tables and the structure asked of it.
#[derive(Debug)]
pub struct Image {
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Where its parts are.
    pub layout: Layout,
    /// The permanent memory's pages, by address.
    pub pages: Vec<PageRow>,
    /// Every record of them, live or not, by address.
    pub rows: Vec<RecordRow>,
    /// The sector store's copies, each with whether it is live, by place in the image.
    slots: Vec<(Slot, bool)>,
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

/// `addr` as an offset of the image.
fn offset(addr: u32) -> u64 {
    u64::from(addr.saturating_sub(DCT4_LINK_BASE))
}

/// `len` bytes of the image from flash address `addr`.
fn at(addr: u32, len: u32) -> Range<u64> {
    let from = offset(addr);
    from..from.saturating_add(u64::from(len))
}

impl Image {
    /// The image `bytes`.
    ///
    /// # Errors
    /// [`Error::Unsupported`] when no firmware in it names the permanent memory's pages.
    pub fn read(bytes: Vec<u8>) -> Result<Image, Error> {
        let layout = Layout::of(&bytes).map_err(|e| unread(DCT4_NOR, &e))?;
        let space = Space::flat(DCT4_LINK_BASE, &bytes);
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
        let mut files = BTreeMap::new();
        if let Ok(media) = Media::open(&bytes) {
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
        }
        Ok(Image {
            layout,
            pages,
            rows,
            slots,
            chunks,
            files,
            bytes,
        })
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
            let name = format!("Block at 0x{:08X}", block.saturating_add(DCT4_LINK_BASE as usize));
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

    fn page(&self, p: &PageRow, s: &mut Spans) {
        if !s.meets(&at(p.addr, p.sector)) {
            return;
        }
        let page = format!("Page {}", p.page);
        if p.state == 0 {
            s.add(
                at(p.addr, p.sector),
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
        s.add(at(p.addr, PAGE_HDR), SpanKind::Page, &[page.clone(), head], None);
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
            if s.meets(&at(r.addr, r.total)) {
                self.record(r, &page, s);
            }
        }
        // the last two bytes say the page is whole
        let mark = end.saturating_sub(2);
        s.add(
            offset(free)..offset(mark),
            SpanKind::Free,
            &[page.clone(), String::from("Free")],
            None,
        );
        s.add(at(mark, 2), SpanKind::Page, &[page, String::from("End mark")], None);
    }

    fn record(&self, r: &RecordRow, page: &str, s: &mut Spans) {
        let fate = r.fate();
        let name = format!("Record {}, {}", record_name(r.id, r.sub, r.fraglink), fate_words(fate));
        let inner = |what: &str| [page.to_owned(), name.clone(), what.to_owned()];
        s.add(at(r.addr, REC_HDR), SpanKind::Header, &inner("Header"), None);
        let data = at(r.payload_addr(), r.len);
        let live = fate == Fate::Live;
        let object = r.id == REC_OBJ
            && r.payload(&Space::flat(DCT4_LINK_BASE, &self.bytes))
                .and_then(|p| decode_object(r.sub, p))
                .is_some();
        if object {
            for (k, (from, what)) in FIELDS.iter().enumerate() {
                let to = FIELDS.get(k.saturating_add(1)).map_or(r.len, |(next, _)| *next);
                let kind = if live { SpanKind::Field } else { SpanKind::Dead };
                let field = at(r.payload_addr().saturating_add(*from), to.saturating_sub(*from));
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
        let pad = data.end..at(r.addr, r.total).end;
        s.add(pad, SpanKind::Pad, &inner("Left over"), None);
    }
}
