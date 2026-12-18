// SPDX-License-Identifier: MPL-2.0

//! The PMM store as the phone holds it: pages and records over a flat image, walked and validated (the reference PMM
//! reader's view). Big-endian, or little-endian on the images that are ([`Space::of`]); erased is `0xFF`.
//!
//! ```text
//! page   := u16 F0F0 ‖ u16 0002 ‖ u16 FFFF ‖ u16 STATUS ‖ u32 generation ‖ records ‖ erased tail ‖ u16 F0F0 @ end − 2
//! record := u16 STATUS ‖ u16 id ‖ u16 sub ‖ u8 fraglink ‖ u8 FF ‖ u32 len ‖ u32 total ‖ payload (odd pad FF)
//! STATUS  : eight 2-bit fields cleared one at a time (AND-clear); the state is the highest field reading 00
//! ```
//!
//! A record is written again in this order \[C:run: the five phones' flash at every change of their first 11 s, and a 6220's
//! as it keeps a photo\]: the old copy becomes `FC30`; the new one's header is laid, `FFFC` then `FFF0`, and its payload
//! written, some 2 ms for a file's object; it becomes `FF30`; the old one becomes `CC30`. So in between no copy is live, and
//! the one being replaced is the record ([`Scan::in_use`]): a file whose object it is, or a whole folder's, would be gone
//! for that long. A page is cleaned by writing each record still live in it anew in another page, the old copy marked
//! `F330` and live all the while; both are until the old page is erased \[C:run: a 6220 going on with a clean-up\].
//!
//! [`scan`] walks every mapped page of a device the way the reference PMM reader does and reports the same findings
//! with the same codes and words (`E-MAGIC`, `E-VERSION`, `E-ENDMARK`, `E-PSTATE`, `E-GEN`, `E-RSTATE`, `E-RID`,
//! `E-RIDDIR`, `E-TOTAL`, `E-OVERRUN`, `E-CAT`, `E-DUP`, `E-QUOTA`, `E-SCAN` and the warnings `W-SUBIDX`, `W-TAIL`,
//! `W-NOSPARE`, `W-RESERVE`), so the two readings can be held line for line where the reference reader runs. Two rules
//! differ from it. A live record's id is checked against this build's own directory maximum, where the reference
//! reader keeps 04.08's validator bound 303 and so flags RH-20 06.34's record 308. And `E-DUP` is two live records of
//! one id, sub-index and fragment link, where the reference reader leaves the link out and so flags every fragmented
//! file.
//!
//! The scan never panics on hostile bytes: every read is bounded, arithmetic is checked, and a page is walked at
//! most 65,536 records deep (`E-SCAN`). A page table may name one page many times, or pages that lie over each other: a
//! page is read once, so a scan's records are no more than the flash holds, and at most [`MAX_PROBLEMS`] findings are kept.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::endian::Order;

use crate::geometry::{Geometry, PageSlot};

/// The page magic and end marker.
pub const PAGE_MAGIC: u16 = 0xF0F0;
/// The PMM2 page format version.
pub const PAGE_VERSION: u16 = 2;
/// The page header's length.
pub const PAGE_HDR: u32 = 0x0C;
/// The record header's length.
pub const REC_HDR: u32 = 0x10;
/// Fewer free bytes than this after a page's last record is `W-TAIL`.
pub const TAIL_GUARD: u32 = 16;
/// The simple (unfragmented) record's `fraglink`.
pub const FRAG_SIMPLE: u8 = 0xFF;
/// A fragmented record's master (index) `fraglink`.
pub const FRAG_MASTER: u8 = 0x00;
/// The deepest a page is walked.
pub const MAX_RECORDS_PER_PAGE: u32 = 65_536;
/// The most findings a scan keeps.
pub const MAX_PROBLEMS: usize = 65_536;

/// The eight status fields, highest first.
pub const FIELDS: [u16; 8] = [0xC000, 0x3000, 0x0C00, 0x0300, 0x00C0, 0x0030, 0x000C, 0x0003];

/// The state of a raw status word: the highest field reading `00`, or `0` for an erased word (`0xFFFF`).
#[must_use]
pub fn decode_state(word: u16) -> u16 {
    FIELDS.iter().copied().find(|m| word & m == 0).unwrap_or(0)
}

/// A page state's name (the reference PMM reader's).
#[must_use]
pub fn page_state_name(state: u16) -> &'static str {
    match state {
        0x0000 => "erased",
        0x0003 => "formatted",
        0x000C => "opening",
        0x0030 | 0x00C0 => "active",
        0x0300 => "sealed",
        0x0C00 => "cleaning",
        0x3000 => "spent",
        0xC000 => "corrupt",
        _ => "?",
    }
}

/// A record state's dispatch class (`pmm_page_scan()`'s table, `0x0139AE5C..0x0139AEDC` in 04.08 \[C\]); `None` for
/// `0xC000`, which the dispatch does not take.
#[must_use]
pub fn record_state_name(state: u16) -> Option<&'static str> {
    match state {
        0x0000 => Some("free"),
        0x0003 => Some("reserved"),
        0x000C | 0x0030 => Some("header"),
        0x00C0 | 0x0C00 => Some("live"),
        0x0300 => Some("superseded"),
        0x3000 => Some("deleted"),
        _ => None,
    }
}

/// Whether a page state is active (`0x0030`, `0x00C0`).
#[must_use]
pub const fn page_active(state: u16) -> bool {
    matches!(state, 0x0030 | 0x00C0)
}

/// A read-only view of flash: segments of bytes at flash addresses, their words of one byte order; what no segment holds
/// reads `0xFF`.
#[derive(Clone, Debug)]
pub struct Space<'a> {
    order: Order,
    segs: Vec<(u32, &'a [u8])>,
}

impl Default for Space<'_> {
    fn default() -> Self {
        Space::new()
    }
}

impl<'a> Space<'a> {
    /// An empty big-endian space.
    #[must_use]
    pub const fn new() -> Space<'a> {
        Space {
            order: Order::Big,
            segs: Vec::new(),
        }
    }

    /// A big-endian space holding `bytes` at `base` (a flat PMM at its base, or a whole die at the flash base).
    #[must_use]
    pub fn flat(base: u32, bytes: &'a [u8]) -> Space<'a> {
        Space::of(Order::Big, base, bytes)
    }

    /// A space of `order` holding `bytes` at `base`.
    #[must_use]
    pub fn of(order: Order, base: u32, bytes: &'a [u8]) -> Space<'a> {
        Space {
            order,
            segs: alloc::vec![(base, bytes)],
        }
    }

    /// The byte order of its words.
    #[must_use]
    pub const fn order(&self) -> Order {
        self.order
    }

    /// Adds a segment.
    pub fn add(&mut self, base: u32, bytes: &'a [u8]) {
        self.segs.push((base, bytes));
    }

    /// The bytes `[addr, addr + len)` when one segment holds all of them.
    #[must_use]
    pub fn get(&self, addr: u32, len: u32) -> Option<&'a [u8]> {
        let end = u64::from(addr).checked_add(u64::from(len))?;
        self.segs.iter().find_map(|&(s, b)| {
            let s64 = u64::from(s);
            if s64 <= u64::from(addr) && end <= s64.saturating_add(b.len() as u64) {
                let off = usize::try_from(addr.checked_sub(s)?).ok()?;
                b.get(off..off.checked_add(usize::try_from(len).ok()?)?)
            } else {
                None
            }
        })
    }

    /// Whether one segment holds `[addr, addr + len)`.
    #[must_use]
    pub fn mapped(&self, addr: u32, len: u32) -> bool {
        self.get(addr, len).is_some()
    }

    /// The halfword at `addr` (`0xFFFF` where unmapped).
    #[must_use]
    pub fn u16(&self, addr: u32) -> u16 {
        self.get(addr, 2).and_then(|b| self.order.u16(b, 0)).unwrap_or(0xFFFF)
    }

    /// The word at `addr` (`0xFFFFFFFF` where unmapped).
    #[must_use]
    pub fn u32(&self, addr: u32) -> u32 {
        self.get(addr, 4)
            .and_then(|b| self.order.u32(b, 0))
            .unwrap_or(0xFFFF_FFFF)
    }
}

/// A page as the scan saw it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PageRow {
    /// Its index in the page table.
    pub page: usize,
    /// Its category.
    pub cat: Option<u8>,
    /// Its base.
    pub addr: u32,
    /// Its sector size.
    pub sector: u32,
    /// Its usable size.
    pub usable: u32,
    /// The raw status word.
    pub status_word: u16,
    /// The decoded state.
    pub state: u16,
    /// The generation counter.
    pub generation: u32,
    /// Live records in it.
    pub records: usize,
    /// Free bytes after the last record reached.
    pub free: u32,
}

/// What became of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Fate {
    /// Its space is set aside, or its state is one no scan takes.
    Reserved,
    /// Its header is laid and its payload not marked written: the writing stopped there.
    Unfinished,
    /// In use.
    Live,
    /// Written again elsewhere.
    Superseded,
    /// Deleted, never written again: what the phone does with a file a person deletes \[C:run\].
    Deleted,
}

/// The status field of a record written again elsewhere.
const SUPERSEDED: u16 = 0x0300;

/// What the raw status word `word` says became of its record. A superseded record is retired the way a deleted one is, but
/// keeps the mark of having been superseded.
#[must_use]
pub fn fate(word: u16) -> Fate {
    match record_state_name(decode_state(word)) {
        Some("live") => Fate::Live,
        Some("header") => Fate::Unfinished,
        Some("superseded") => Fate::Superseded,
        Some("deleted") if word & SUPERSEDED == 0 => Fate::Superseded,
        Some("deleted") => Fate::Deleted,
        _ => Fate::Reserved,
    }
}

/// A record as the scan saw it: a live one of [`scan`]'s, any other of [`dead`]'s.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RecordRow {
    /// The record id.
    pub id: u16,
    /// The sub-index.
    pub sub: u16,
    /// The payload length.
    pub len: u32,
    /// The total size, the scan stride.
    pub total: u32,
    /// The page's category.
    pub cat: Option<u8>,
    /// The page's index.
    pub page: usize,
    /// The header's address.
    pub addr: u32,
    /// The fragment link.
    pub fraglink: u8,
    /// The byte at `+0x07`.
    pub reserved: u8,
    /// The raw status word.
    pub status_word: u16,
    /// It is the copy in use: a live one, or one being replaced whose new copy is not live yet.
    pub used: bool,
}

impl RecordRow {
    /// What tells a record from the others of its store.
    const fn key(&self) -> (u16, u16, u8) {
        (self.id, self.sub, self.fraglink)
    }

    /// The payload's address.
    #[must_use]
    pub fn payload_addr(&self) -> u32 {
        self.addr.saturating_add(REC_HDR)
    }

    /// What became of it: [`Fate::Live`] for the copy in use.
    #[must_use]
    pub fn fate(&self) -> Fate {
        if self.used { Fate::Live } else { fate(self.status_word) }
    }

    /// The payload, read out of `space`.
    #[must_use]
    pub fn payload<'a>(&self, space: &Space<'a>) -> Option<&'a [u8]> {
        space.get(self.payload_addr(), self.len)
    }
}

/// A finding's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Code {
    /// The page magic is not `0xF0F0`.
    EMagic,
    /// The page version is not 2.
    EVersion,
    /// No end marker.
    EEndmark,
    /// An unreachable page state, or live records in a page that is not active.
    EPstate,
    /// A generation counter of 0.
    EGen,
    /// A record state the scan cannot dispatch.
    ERstate,
    /// A record id outside `1..=` the directory's maximum.
    ERid,
    /// A record id the directory does not declare.
    ERiddir,
    /// A total that is odd or too small.
    ETotal,
    /// A record crossing its page end.
    EOverrun,
    /// A record in a page of another category.
    ECat,
    /// Two live records with one id, sub-index and fragment link.
    EDup,
    /// An id's live records over its quota.
    EQuota,
    /// A page walked too deep.
    EScan,
    /// A sub-index at or above the declared count.
    WSubidx,
    /// Less than 16 free bytes after a page's last record.
    WTail,
    /// A used category without a spare page.
    WNospare,
    /// A record reserving more than its data uses.
    WReserve,
}

impl Code {
    /// The code as the reference PMM reader prints it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Code::EMagic => "E-MAGIC",
            Code::EVersion => "E-VERSION",
            Code::EEndmark => "E-ENDMARK",
            Code::EPstate => "E-PSTATE",
            Code::EGen => "E-GEN",
            Code::ERstate => "E-RSTATE",
            Code::ERid => "E-RID",
            Code::ERiddir => "E-RIDDIR",
            Code::ETotal => "E-TOTAL",
            Code::EOverrun => "E-OVERRUN",
            Code::ECat => "E-CAT",
            Code::EDup => "E-DUP",
            Code::EQuota => "E-QUOTA",
            Code::EScan => "E-SCAN",
            Code::WSubidx => "W-SUBIDX",
            Code::WTail => "W-TAIL",
            Code::WNospare => "W-NOSPARE",
            Code::WReserve => "W-RESERVE",
        }
    }

    /// Whether it is an error (`E-`), as opposed to a warning.
    #[must_use]
    pub const fn is_error(self) -> bool {
        !matches!(self, Code::WSubidx | Code::WTail | Code::WNospare | Code::WReserve)
    }
}

/// A finding: its code and the reference PMM reader's words for it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Problem {
    /// The code.
    pub code: Code,
    /// The message.
    pub message: String,
}

/// What a scan found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Scan {
    /// The pages walked (mapped ones only), in table order.
    pub pages: Vec<PageRow>,
    /// The live records, in scan order.
    pub records: Vec<RecordRow>,
    /// The records being replaced, in scan order, each with whether it is still the one in use. None in a store at rest.
    pub replaced: Vec<RecordRow>,
    /// The live records there are two of, by id and sub-index: a store taken while the phone moved or rewrote them.
    pub twice: BTreeSet<(u16, u16)>,
    /// The records whose writing was not finished: a header laid, the payload not marked written.
    pub unfinished: usize,
    /// The findings: per page as walked, then duplicates, quotas and spares.
    pub problems: Vec<Problem>,
}

impl Scan {
    /// Keeps `p` while there is room.
    fn note(&mut self, p: Problem) {
        if self.problems.len() < MAX_PROBLEMS {
            self.problems.push(p);
        }
    }

    /// The records in use: the live ones, and those being replaced whose new copies are not live yet.
    pub fn in_use(&self) -> impl Iterator<Item = &RecordRow> + '_ {
        self.records.iter().chain(self.replaced.iter().filter(|r| r.used))
    }

    /// Marks, of the records being replaced, the one in use of each that has no live copy: the last in scan order.
    fn mark_used(&mut self) {
        let mut seen: BTreeSet<(u16, u16, u8)> = self.records.iter().map(RecordRow::key).collect();
        for r in self.replaced.iter_mut().rev() {
            r.used = seen.insert(r.key());
        }
    }

    /// The errors.
    pub fn errors(&self) -> impl Iterator<Item = &Problem> + '_ {
        self.problems.iter().filter(|p| p.code.is_error())
    }

    /// The warnings.
    pub fn warnings(&self) -> impl Iterator<Item = &Problem> + '_ {
        self.problems.iter().filter(|p| !p.code.is_error())
    }

    /// The pages holding live records.
    #[must_use]
    pub fn used_pages(&self) -> usize {
        self.pages.iter().filter(|p| p.records > 0).count()
    }

    /// The live records' payload bytes.
    #[must_use]
    pub fn payload_bytes(&self) -> u64 {
        self.records.iter().map(|r| u64::from(r.len)).sum()
    }
}

/// The pages of device `device` that `space` holds, each once: one named again, or over one named before, is left out.
fn pages_once(space: &Space<'_>, geom: &Geometry, device: usize) -> Vec<PageSlot> {
    // the pages taken, which do not overlap: their ends by their starts
    let mut taken: BTreeMap<u32, u32> = BTreeMap::new();
    let mut slots = geom.device(device);
    slots.retain(|s| {
        let end = s.addr.saturating_add(s.sector);
        let over = taken.range(..end).next_back().is_some_and(|(_, e)| *e > s.addr);
        let read = !over && space.mapped(s.addr, s.sector);
        if read {
            taken.insert(s.addr, end);
        }
        read
    });
    slots
}

fn cat_text(c: Option<u8>) -> String {
    c.map_or_else(|| String::from("None"), |c| format!("{c}"))
}

/// The records of device `device`'s pages that are not in use, in scan order: those written again, deleted, set aside or not
/// finished. Their payloads stay until their page is cleaned.
#[must_use]
pub fn dead(space: &Space<'_>, geom: &Geometry, device: usize) -> Vec<RecordRow> {
    let mut dead = Vec::new();
    let mut live = Scan::default();
    for slot in &pages_once(space, geom, device) {
        scan_page(space, geom, slot, geom.max_id(), &mut live, Some(&mut dead));
    }
    live.mark_used();
    let used: BTreeSet<u32> = live.replaced.iter().filter(|r| r.used).map(|r| r.addr).collect();
    dead.retain(|r| !used.contains(&r.addr));
    dead
}

/// Walks device `device`'s pages of `geom` over `space`.
#[must_use]
pub fn scan(space: &Space<'_>, geom: &Geometry, device: usize) -> Scan {
    let mut out = Scan::default();
    let max_id = geom.max_id();
    for slot in &pages_once(space, geom, device) {
        scan_page(space, geom, slot, max_id, &mut out, None);
    }
    out.mark_used();
    // duplicates, quotas, spares
    let mut live: BTreeMap<(u16, u16, u8), usize> = BTreeMap::new();
    let mut per_id: BTreeMap<u16, u64> = BTreeMap::new();
    for r in &out.records {
        let n = live.entry((r.id, r.sub, r.fraglink)).or_default();
        *n = n.saturating_add(1);
        let e = per_id.entry(r.id).or_default();
        *e = e.saturating_add(u64::from(r.len));
    }
    for ((id, sub, frag), n) in &live {
        if *n > 1 {
            let fragment = if *frag == FRAG_SIMPLE {
                String::new()
            } else {
                format!(", fragment {frag}")
            };
            out.note(Problem {
                code: Code::EDup,
                message: format!("record {id}/{sub}{fragment} appears live {n} times"),
            });
            out.twice.insert((*id, *sub));
        }
    }
    for (id, used) in &per_id {
        if let Some(t) = geom.type_of(*id)
            && *used > u64::from(t.quota)
        {
            out.note(Problem {
                code: Code::EQuota,
                message: format!("record {id} uses {used} B of its {} B quota", t.quota),
            });
        }
    }
    let mut used_cats: Vec<Option<u8>> = out.pages.iter().filter(|p| p.records > 0).map(|p| p.cat).collect();
    used_cats.sort_unstable();
    used_cats.dedup();
    for c in used_cats {
        let spare = out
            .pages
            .iter()
            .any(|p| p.cat == c && p.records == 0 && !page_active(decode_state(p.status_word)));
        if !spare {
            out.note(Problem {
                code: Code::WNospare,
                message: format!("category {} has no formatted spare page", cat_text(c)),
            });
        }
    }
    out
}

fn scan_page(
    space: &Space<'_>,
    geom: &Geometry,
    slot: &PageSlot,
    max_id: u16,
    out: &mut Scan,
    mut dead: Option<&mut Vec<RecordRow>>,
) {
    let (page, base, sector, usable, cat) = (slot.index, slot.addr, slot.sector, slot.usable, slot.category);
    let mut probs: Vec<Problem> = Vec::new();
    let mut bad = |code, message: String| probs.push(Problem { code, message });
    let magic = space.u16(base);
    if magic == 0xFFFF && space.u16(base.saturating_add(2)) == 0xFFFF && space.u16(base.saturating_add(6)) == 0xFFFF {
        out.pages.push(PageRow {
            page,
            cat,
            addr: base,
            sector,
            usable,
            status_word: 0xFFFF,
            state: 0,
            generation: 0,
            records: 0,
            free: usable,
        });
        return;
    }
    if magic != PAGE_MAGIC {
        bad(
            Code::EMagic,
            format!("page {page} at 0x{base:08X}: magic 0x{magic:04X}"),
        );
        probs.into_iter().for_each(|p| out.note(p));
        return;
    }
    let ver = space.u16(base.saturating_add(2));
    if ver != PAGE_VERSION {
        bad(Code::EVersion, format!("page {page}: format version {ver}"));
    }
    let endmark = base.saturating_add(sector).saturating_sub(2);
    if space.u16(endmark) != PAGE_MAGIC {
        bad(
            Code::EEndmark,
            format!("page {page}: no 0xF0F0 end marker at 0x{endmark:08X}"),
        );
    }
    let pstat = space.u16(base.saturating_add(6));
    let pstate = decode_state(pstat);
    let gen_ = space.u32(base.saturating_add(8));
    if gen_ == 0 {
        bad(Code::EGen, format!("page {page}: generation counter 0"));
    }
    let order = space.order();
    let mut rows = 0usize;
    let page_end = u64::from(base)
        .saturating_add(u64::from(usable))
        .saturating_add(u64::from(PAGE_HDR));
    let mut addr = u64::from(base).saturating_add(u64::from(PAGE_HDR));
    let mut guard = 0u32;
    while addr < page_end {
        guard = guard.saturating_add(1);
        if guard > MAX_RECORDS_PER_PAGE {
            bad(Code::EScan, format!("page {page}: scan did not terminate"));
            break;
        }
        let Ok(a32) = u32::try_from(addr) else { break };
        let hdr = space.get(a32, REC_HDR);
        let st = hdr.and_then(|h| order.u16(h, 0)).unwrap_or(0xFFFF);
        let state = decode_state(st);
        if state == 0 {
            break;
        }
        let Some(h) = hdr else { break };
        let (rid, sub) = (order.u16(h, 2).unwrap_or(0), order.u16(h, 4).unwrap_or(0));
        let (frag, rsv) = (h.get(6).copied().unwrap_or(0), h.get(7).copied().unwrap_or(0));
        let (length, total) = (order.u32(h, 8).unwrap_or(0), order.u32(h, 12).unwrap_or(0));
        let Some(class) = record_state_name(state) else {
            bad(
                Code::ERstate,
                format!("page {page} at 0x{a32:08X}: status 0x{st:04X} -> 0x{state:04X}"),
            );
            break;
        };
        let need = u64::from(REC_HDR)
            .saturating_add(u64::from(length))
            .saturating_add(u64::from(length & 1));
        if u64::from(total) < need || total & 1 != 0 {
            bad(
                Code::ETotal,
                format!("record {rid}/{sub} at 0x{a32:08X}: total {total}, expected {need}"),
            );
            break;
        }
        if u64::from(total) > need {
            bad(
                Code::WReserve,
                format!("record {rid}/{sub} at 0x{a32:08X}: {total} B reserved for {need} B"),
            );
        }
        if addr.saturating_add(u64::from(total)) > page_end {
            bad(
                Code::EOverrun,
                format!("record {rid}/{sub} at 0x{a32:08X}: {total} B crosses page end 0x{page_end:08X}"),
            );
            break;
        }
        if class == "header" {
            out.unfinished = out.unfinished.saturating_add(1);
        }
        let row = RecordRow {
            id: rid,
            sub,
            len: length,
            total,
            cat,
            page,
            addr: a32,
            fraglink: frag,
            reserved: rsv,
            status_word: st,
            used: class == "live",
        };
        if class == "superseded" {
            out.replaced.push(row);
        }
        if class != "live"
            && let Some(dead) = dead.as_deref_mut()
        {
            dead.push(row);
        }
        if class == "live" {
            if rid == 0 || rid > max_id {
                bad(
                    Code::ERid,
                    format!("record id {rid} at 0x{a32:08X} outside 1..{max_id}"),
                );
            }
            match geom.type_of(rid) {
                None => bad(
                    Code::ERiddir,
                    format!("record id {rid} at 0x{a32:08X} is not in the type directory"),
                ),
                Some(t) => {
                    if Some(t.category) != cat {
                        bad(
                            Code::ECat,
                            format!(
                                "record {rid}/{sub} is in a category {} page but the directory says category {}",
                                cat_text(cat),
                                t.category
                            ),
                        );
                    }
                    if sub >= t.sub_count() {
                        bad(
                            Code::WSubidx,
                            format!("record {rid} sub {sub} >= declared count {}", t.sub_count()),
                        );
                    }
                }
            }
            out.records.push(row);
            rows = rows.saturating_add(1);
        }
        addr = addr.saturating_add(u64::from(total));
    }
    let free = u32::try_from(page_end.saturating_sub(addr)).unwrap_or(u32::MAX);
    if rows > 0 && !page_active(pstate) {
        bad(
            Code::EPstate,
            format!(
                "page {page}: {rows} live records but status 0x{pstat:04X} decodes to state 0x{pstate:04X} ({}), not an active state",
                page_state_name(pstate)
            ),
        );
    }
    if rows > 0 && free < TAIL_GUARD {
        bad(
            Code::WTail,
            format!("page {page}: only {free} free bytes after the last record"),
        );
    }
    probs.into_iter().for_each(|p| out.note(p));
    out.pages.push(PageRow {
        page,
        cat,
        addr: base,
        sector,
        usable,
        status_word: pstat,
        state: pstate,
        generation: gen_,
        records: rows,
        free,
    });
}

/// A fragmented record's index (`fraglink` 0), its words of `order`: `{u16 count, u16 FFFF, u32 address × count}` \[C\].
#[must_use]
pub fn fragment_index(payload: &[u8], order: Order) -> Option<Vec<u32>> {
    let count = usize::from(order.u16(payload, 0)?);
    (0..count)
        .map(|k| order.u32(payload, k.checked_mul(4)?.checked_add(4)?))
        .collect()
}

#[cfg(test)]
mod tests {
    /// The words measured on phones: live, deleted by a person, written again, and a header whose payload never came.
    #[test]
    fn a_record_s_word_says_what_became_of_it() {
        for (word, want) in [
            (0xFF30, Fate::Live),
            (0xCF30, Fate::Deleted),
            (0xCC30, Fate::Superseded),
            (0xFC30, Fate::Superseded),
            (0xFFCC, Fate::Unfinished),
            (0xFFFC, Fate::Reserved),
            (0x3F30, Fate::Reserved),
        ] {
            assert_eq!(fate(word), want, "{word:04X}");
        }
    }

    use super::{Code, Fate, Order, Space, decode_state, fate, fragment_index, page_state_name, record_state_name};

    #[test]
    fn status_words_decode_to_their_state() {
        assert_eq!(decode_state(0xFFFF), 0);
        assert_eq!(decode_state(0xFF30), 0x00C0);
        assert_eq!(decode_state(0xFFCC), 0x0030);
        assert_eq!(decode_state(0xFFFC), 0x0003);
        assert_eq!(decode_state(0xFC30), 0x0300);
        assert_eq!(decode_state(0xCC30), 0x3000);
        assert_eq!(decode_state(0x0000), 0xC000);
        assert_eq!(page_state_name(0x0030), "active");
        assert_eq!(record_state_name(0xC000), None);
        assert_eq!(record_state_name(0x0C00), Some("live"));
        assert!(Code::EDup.is_error() && !Code::WTail.is_error());
        assert_eq!(Code::WNospare.as_str(), "W-NOSPARE");
    }

    #[test]
    fn spaces_read_inside_one_segment_only() {
        let a = [1u8, 2, 3, 4];
        let b = [5u8, 6];
        let mut s = Space::flat(0x100, &a);
        s.add(0x104, &b);
        assert_eq!(s.get(0x102, 2), Some(&[3u8, 4][..]));
        assert_eq!(s.get(0x103, 2), None, "a read across two segments is unmapped");
        assert_eq!(s.u16(0x104), 0x0506);
        assert_eq!(s.u16(0x200), 0xFFFF);
        assert_eq!(s.u32(0xFFFF_FFFE), 0xFFFF_FFFF);
        assert_eq!(
            fragment_index(&[0, 2, 0xFF, 0xFF, 0, 0, 0, 1, 0, 0, 0, 2], Order::Big),
            Some(alloc::vec![1, 2])
        );
        assert_eq!(fragment_index(&[0, 2, 0xFF, 0xFF, 0, 0, 0, 1], Order::Big), None);
        assert_eq!(
            fragment_index(&[1, 0, 0xFF, 0xFF, 2, 1, 0, 0], Order::Little),
            Some(alloc::vec![0x0102])
        );
        let s = Space::of(Order::Little, 0x100, &a);
        assert_eq!((s.u16(0x102), s.u32(0x100)), (0x0403, 0x0403_0201));
    }
}
