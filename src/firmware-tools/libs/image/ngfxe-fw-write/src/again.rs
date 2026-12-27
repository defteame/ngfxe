// SPDX-License-Identifier: MPL-2.0

//! A record written again on a store a phone has kept: what the phone leaves when it writes one of its own records anew,
//! here on a die after the phone has run. The phone writes the new copy at the free end of a page of the record's
//! category and retires the old one, and when it is done the new copy reads `FF30` and the old `CC30` (written again
//! elsewhere) \[C:run: the twelve builds' 96/0 as each phone keeps a change of Auto-update of date and time, and every
//! record stage C's factory set writes again\]; that end state is what this writes. The page: the old copy's, while it
//! has room (where the phone puts it, RH-20 06.34 \[C:run\]); else the active page of the category with the most room;
//! a record with no copy yet goes there too.
//!
//! The grammar is written here from its description (`F0F0 0002 FFFF <status> <generation>` pages, `<status> id sub
//! fraglink FF len total` records, eight 2-bit status fields cleared one at a time), as the PMM writer's is: no code is
//! shared with the reader, and the tests re-read what this writes with it. Only bits are cleared and only erased bytes
//! written, as on the flash itself. The record's quota is not checked: the phone's own copy of 96/0 on RH-20 06.34 and
//! the 3220 is 24 B against a directory quota of 22 \[C:run\].
//!
//! The numbers are in the geometry's byte order: a little-endian phone (the 6230) keeps the same pages and records with
//! each number turned, the fragment link and the byte after it as they are \[C:run: 05.50's own store\].

use alloc::vec::Vec;

use ngfxe_bytes::endian::Order;
use ngfxe_fw_mcu::pmdir::{GeometryError, PmmGeometry};

/// The page magic.
const PAGE_MAGIC: u16 = 0xF0F0;
/// The page header's length.
const PAGE_HDR_LEN: u32 = 0x0C;
/// The record header's length.
const REC_HDR_LEN: u32 = 0x10;
/// No record ends within this many bytes of its page's usable end, as the PMM writer keeps it.
const PAGE_TAIL_GUARD: u32 = REC_HDR_LEN;
/// The simple record's `fraglink`.
const FRAGLINK_SIMPLE: u8 = 0xFF;
/// A live record: `0x0003`, `0x000C` and `0x0030` cleared.
const STATUS_LIVE: u16 = 0xFF30;
/// What a live record's status is cleared with as its new copy goes live: `0xCC30`, written again elsewhere.
const STATUS_WRITTEN_AGAIN: u16 = 0xCC30;
/// The eight status fields, highest first.
const FIELDS: [u16; 8] = [0xC000, 0x3000, 0x0C00, 0x0300, 0x00C0, 0x0030, 0x000C, 0x0003];

/// The state of a status word: its highest field reading `00`, `0` for an erased word.
fn state(word: u16) -> u16 {
    FIELDS.iter().copied().find(|m| word & m == 0).unwrap_or(0)
}

/// Why a record was not written again.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AgainRefusal {
    /// A page of the category the geometry cannot place.
    #[error("the store's geometry: {0}")]
    Geometry(GeometryError),
    /// A record id the directory does not declare.
    #[error("record id {id} is not in the type directory")]
    NotInDirectory {
        /// The id.
        id: u16,
    },
    /// A page of the category outside the die.
    #[error("page {page} at 0x{addr:08X} lies outside the die")]
    Outside {
        /// The page.
        page: usize,
        /// Its base.
        addr: u32,
    },
    /// A record the page cannot hold as it is laid out.
    #[error("page {page}: record at 0x{addr:08X} is not whole (total {total})")]
    Broken {
        /// The page.
        page: usize,
        /// The record's header.
        addr: u32,
        /// Its total.
        total: u32,
    },
    /// The record is being written already (a copy half written or half replaced), or live twice.
    #[error("record {id}/{sub} at 0x{addr:08X} has status 0x{status:04X}: not one live copy")]
    NotSettled {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
        /// The copy's header.
        addr: u32,
        /// Its status.
        status: u16,
    },
    /// No active page of the category has room for the new copy.
    #[error("record {id}/{sub}: no active page of category {cat} has {need} B free")]
    NoRoom {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
        /// The category.
        cat: u8,
        /// The new copy's total.
        need: u32,
    },
    /// Bytes where the new copy goes that are not erased.
    #[error("0x{addr:08X}: not erased where the new copy goes")]
    NotErased {
        /// The first byte.
        addr: u32,
    },
    /// A payload wider than a record holds.
    #[error("record {id}/{sub}: {len} B is wider than a record")]
    Wide {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
        /// The payload's length.
        len: usize,
    },
}

/// What writing a record again did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Again {
    /// The live copy already holds the payload: nothing written.
    Same {
        /// The live copy's header.
        addr: u32,
    },
    /// The new copy written, the old one (if any) retired.
    Written {
        /// The new copy's page (a page-table index).
        page: usize,
        /// The new copy's header.
        addr: u32,
        /// The old copy's header.
        old: Option<u32>,
        /// The new copy's total.
        total: u32,
    },
}

/// A page of the category as it stands.
struct Page {
    index: usize,
    /// Where its next record would start.
    free_at: u32,
    /// The bytes free before the tail guard.
    room: u32,
    active: bool,
}

/// `v` as the store of `order` holds it.
const fn half(order: Order, v: u16) -> [u8; 2] {
    match order {
        Order::Big => v.to_be_bytes(),
        Order::Little => v.to_le_bytes(),
    }
}

/// `v` as the store of `order` holds it.
const fn word(order: Order, v: u32) -> [u8; 4] {
    match order {
        Order::Big => v.to_be_bytes(),
        Order::Little => v.to_le_bytes(),
    }
}

/// Writes `payload` as record `id`/`sub` again on `die`, the flash from `base` on, whose store `geom` lays out (device
/// 0): the new copy `FF30` at the free end of the chosen page, the old live copy cleared to `CC30`.
///
/// # Errors
/// [`AgainRefusal`]: the id not in the directory, a page outside the die or not whole, the record not settled (a copy
/// half written, or live twice), no room, or bytes not erased where the new copy goes.
pub fn write_again(
    die: &mut [u8],
    base: u32,
    geom: &PmmGeometry,
    (id, sub): (u16, u16),
    payload: &[u8],
) -> Result<Again, AgainRefusal> {
    let order = geom.order;
    let t = geom.directory.get(id).ok_or(AgainRefusal::NotInDirectory { id })?;
    let cat = t.category;
    let len = u32::try_from(payload.len()).map_err(|_| AgainRefusal::Wide {
        id,
        sub,
        len: payload.len(),
    })?;
    let need = REC_HDR_LEN
        .checked_add(len)
        .and_then(|n| n.checked_add(len & 1))
        .ok_or(AgainRefusal::Wide {
            id,
            sub,
            len: payload.len(),
        })?;
    let off = |addr: u32| addr.checked_sub(base).map(|o| o as usize);
    let mut pages: Vec<Page> = Vec::new();
    let mut live: Option<(usize, u32, Vec<u8>)> = None;
    for p in geom.category_pages(cat) {
        let addr = geom.page_addr(p).map_err(AgainRefusal::Geometry)?;
        let size = geom.page_size(p).map_err(AgainRefusal::Geometry)?;
        let end = addr
            .checked_add(PAGE_HDR_LEN)
            .and_then(|a| a.checked_add(size))
            .ok_or(AgainRefusal::Outside { page: p, addr })?;
        let (Some(o), Some(e)) = (off(addr), off(end)) else {
            return Err(AgainRefusal::Outside { page: p, addr });
        };
        if e > die.len() {
            return Err(AgainRefusal::Outside { page: p, addr });
        }
        if order.u16(die, o) != Some(PAGE_MAGIC) {
            continue; // erased, or no page: nothing in it
        }
        let pstate = order.u16(die, o.saturating_add(6)).map_or(0, state);
        let mut at = addr.saturating_add(PAGE_HDR_LEN);
        // to the first erased status, or the page's end
        while let Some(a) = off(at).filter(|_| at.saturating_add(REC_HDR_LEN) <= end)
            && let Some(st) = order.u16(die, a).filter(|s| *s != 0xFFFF)
        {
            let (rid, rsub) = (order.u16(die, a.saturating_add(2)), order.u16(die, a.saturating_add(4)));
            let frag = die.get(a.saturating_add(6)).copied();
            let rlen = order.u32(die, a.saturating_add(8)).unwrap_or(u32::MAX);
            let total = order.u32(die, a.saturating_add(12)).unwrap_or(0);
            let whole = rlen
                .checked_add(REC_HDR_LEN)
                .and_then(|n| n.checked_add(rlen & 1))
                .is_some_and(|n| total >= n)
                && total & 1 == 0
                && at.checked_add(total).is_some_and(|x| x <= end);
            if !whole {
                return Err(AgainRefusal::Broken {
                    page: p,
                    addr: at,
                    total,
                });
            }
            if rid == Some(id) && rsub == Some(sub) && frag == Some(FRAGLINK_SIMPLE) {
                match state(st) {
                    // live (both paths)
                    0x00C0 | 0x0C00 if live.is_none() => {
                        let body = die
                            .get(a.saturating_add(16)..a.saturating_add(16).saturating_add(rlen as usize))
                            .unwrap_or_default()
                            .to_vec();
                        live = Some((p, at, body));
                    }
                    // retired: written again, or deleted
                    0x3000 => {}
                    _ => {
                        return Err(AgainRefusal::NotSettled {
                            id,
                            sub,
                            addr: at,
                            status: st,
                        });
                    }
                }
            }
            at = at.saturating_add(total);
        }
        let used = at.saturating_sub(addr.saturating_add(PAGE_HDR_LEN));
        pages.push(Page {
            index: p,
            free_at: at,
            room: size.saturating_sub(PAGE_TAIL_GUARD).saturating_sub(used),
            active: matches!(pstate, 0x0030 | 0x00C0),
        });
    }
    if let Some((_, addr, body)) = &live
        && body.as_slice() == payload
    {
        return Ok(Again::Same { addr: *addr });
    }
    let fits = |pg: &&Page| pg.active && pg.room >= need;
    let own = live
        .as_ref()
        .and_then(|(p, _, _)| pages.iter().filter(fits).find(|pg| pg.index == *p));
    let roomiest = pages.iter().filter(fits).fold(None::<&Page>, |best, pg| match best {
        Some(b) if b.room >= pg.room => Some(b),
        _ => Some(pg),
    });
    let page = own.or(roomiest).ok_or(AgainRefusal::NoRoom { id, sub, cat, need })?;
    let at = page.free_at;
    let a = off(at).ok_or(AgainRefusal::NotErased { addr: at })?;
    let span = die
        .get_mut(a..a.saturating_add(need as usize))
        .ok_or(AgainRefusal::NotErased { addr: at })?;
    if span.iter().any(|b| *b != 0xFF) {
        return Err(AgainRefusal::NotErased { addr: at });
    }
    let mut rec = Vec::with_capacity(need as usize);
    rec.extend_from_slice(&half(order, STATUS_LIVE));
    rec.extend_from_slice(&half(order, id));
    rec.extend_from_slice(&half(order, sub));
    rec.extend_from_slice(&[FRAGLINK_SIMPLE, 0xFF]);
    rec.extend_from_slice(&word(order, len));
    rec.extend_from_slice(&word(order, need));
    rec.extend_from_slice(payload);
    rec.resize(need as usize, 0xFF); // the odd pad byte stays erased
    span.copy_from_slice(&rec);
    let old = live.map(|(_, addr, _)| addr);
    if let Some(o) = old.and_then(off)
        && let Some(s) = die.get_mut(o..o.saturating_add(2))
    {
        let w = order.u16(s, 0).unwrap_or(0) & STATUS_WRITTEN_AGAIN;
        s.copy_from_slice(&half(order, w));
    }
    Ok(Again::Written {
        page: page.index,
        addr: at,
        old,
        total: need,
    })
}
