// SPDX-License-Identifier: MPL-2.0

//! A record written again on the older store a phone has kept, the one whose pages open with `PMMCAT` (the 2300's, the
//! 1600's \[C:run\]): what the phone leaves when it writes one of its records anew. The phone writes the
//! new copy at the free end of the old copy's page and retires the old one; when it is done the new copy's status reads
//! `F4` and the old one's `A4` (written again), and nothing else in the page has changed \[C:run: the 2300's record
//! 0x16 and the 1600's, as each phone keeps a change of *Auto-update of date and time*, and the copies of every record
//! the phones write again in their runs\]. That end state is what this writes.
//!
//! It writes only inside the area it is given, the permanent memory's area the flashing erases (the MCU container's
//! erase area above the window: `0x011F0000` to `0x011FBFFF` on the 2300). The unit area above it (`0x011FC000` to
//! `0x011FFFFF` there), which no erase area covers, is never read or written here.
//!
//! The grammar, written here from the stores the phones format and write \[C:run\], big-endian:
//!
//! * a page is an erase block of the area, on an 8 KiB granule (8 KiB on the 2300, 64 KiB on the 1600): `F0F0`, its
//!   state (`FFF8` in use, `FFFE` formatted and spare), and on a page in use `0002`, `PMMCAT`, its generation (`u32`),
//!   its category (`u16`), `0000 FFFFFFFF` and its records' form (`u16`) at `+0x18`; the records from `+0x20`;
//! * a record of form 3: its status (`u8`), id (`u8`), sub-index (`u8`), `FF` (whole, not in fragments), its length
//!   (`u16`) and where the next record starts in the page (`u16`), then the payload, with no padding; the records end at
//!   a header whose status and id read `FF`. The 8310's pages say form 2, whose headers are 12 bytes \[C:run\]: refused
//!   here, as is any other form.
//!
//! The page's end is the next page's header (a granule from where its records end) or the area's end. The new copy
//! leaves room for one more header after it \[S\], as the PMM writer leaves its tail guard. The writer writes a record
//! again, never a first copy: a record with no live copy is refused, since which category it belongs to is the
//! firmware's own table, not read here. Only bits are cleared and only erased bytes written, as on the flash itself;
//! no code is shared with a reader.

use crate::again::Again;

/// The page magic.
const PAGE_MAGIC: u16 = 0xF0F0;
/// A page in use.
const PAGE_ACTIVE: u16 = 0xFFF8;
/// A page formatted and spare.
const PAGE_SPARE: u16 = 0xFFFE;
/// The tag after the page's state, on a page in use.
const PAGE_TAG: &[u8; 8] = b"\x00\x02PMMCAT";
/// Where the records' form is written in the page.
const FORM_AT: u32 = 0x18;
/// The records' form this writes.
const FORM_3: u16 = 3;
/// Where the records start in a page.
const RECORDS_AT: u32 = 0x20;
/// The pages' granule \[D: the 2300's pages, the smallest seen, are 8 KiB, and every page seen starts on one\].
const GRANULE: u32 = 0x2000;
/// A form-3 record header's length.
const REC_HDR_LEN: u32 = 8;
/// A whole record's link byte.
const LINK_WHOLE: u8 = 0xFF;
/// A live record.
const STATUS_LIVE: u8 = 0xF4;
/// A record written again elsewhere: the live status with `0x50` cleared.
const STATUS_WRITTEN_AGAIN: u8 = 0xA4;

/// Why a record was not written again.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PmmcatRefusal {
    /// The area does not lie in the die, or does not start on a granule.
    #[error("the area 0x{first:08X}..=0x{last:08X} is not in the die on a page's granule")]
    Outside {
        /// Its first address.
        first: u32,
        /// Its last address.
        last: u32,
    },
    /// No page header where a page must start.
    #[error("0x{addr:08X}: no page of the store starts here")]
    NotAPage {
        /// Where.
        addr: u32,
    },
    /// A page in use whose tag or records' form this writer does not write.
    #[error("page at 0x{addr:08X}: records of form {form} (this writes form 3, PMMCAT)")]
    Form {
        /// The page.
        addr: u32,
        /// The form it says (`0xFFFF` where the tag is missing).
        form: u16,
    },
    /// A record the page cannot hold as it is laid out.
    #[error("record at 0x{addr:08X} is not whole (next 0x{next:04X})")]
    Broken {
        /// The record's header.
        addr: u32,
        /// Its next-record field.
        next: u16,
    },
    /// Bytes after a page's records that are not erased, before the next page.
    #[error("0x{addr:08X}: not erased after the page's records")]
    Dirty {
        /// The first byte.
        addr: u32,
    },
    /// The record is being written already (a copy half written or half retired), in fragments, or live twice.
    #[error(
        "record {id}/{sub} at 0x{addr:08X} has status 0x{status:02X} and link 0x{link:02X}: not one live whole copy"
    )]
    NotSettled {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
        /// The copy's header.
        addr: u32,
        /// Its status.
        status: u8,
        /// Its link byte.
        link: u8,
    },
    /// No live copy to write again.
    #[error("record {id}/{sub} has no live copy in the store; a first copy is not written")]
    NoCopy {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
    },
    /// A payload of another length than the live copy's: the build's record is another.
    #[error("record {id}/{sub}: {len} B given, the live copy holds {live} B")]
    Length {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
        /// The payload's length.
        len: usize,
        /// The live copy's.
        live: u16,
    },
    /// An id, sub-index or payload wider than a form-3 record holds.
    #[error("record {id}/{sub}: {len} B does not fit a record")]
    Wide {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
        /// The payload's length.
        len: usize,
    },
    /// The old copy's page has no room for the new copy.
    #[error("record {id}/{sub}: its page at 0x{page:08X} has no {need} B free")]
    NoRoom {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
        /// The page.
        page: u32,
        /// The new copy's length with its header.
        need: u32,
    },
}

/// The die and the area's bounds: CPU addresses, the die from `base`.
struct Store<'a> {
    die: &'a [u8],
    base: u32,
    /// One past the area's last address.
    end: u32,
}

impl Store<'_> {
    fn bytes(&self, addr: u32, n: u32) -> Option<&[u8]> {
        let o = addr.checked_sub(self.base)? as usize;
        self.die.get(o..o.checked_add(n as usize)?)
    }

    fn u8(&self, addr: u32) -> Option<u8> {
        self.bytes(addr, 1)?.first().copied()
    }

    fn u16(&self, addr: u32) -> Option<u16> {
        let b = self.bytes(addr, 2)?;
        Some(u16::from_be_bytes([*b.first()?, *b.get(1)?]))
    }

    /// The page state at `addr`, where a page header starts there.
    fn page_state(&self, addr: u32) -> Option<u16> {
        (self.u16(addr)? == PAGE_MAGIC)
            .then(|| self.u16(addr.checked_add(2)?))
            .flatten()
            .filter(|s| matches!(*s, PAGE_ACTIVE | PAGE_SPARE))
    }

    /// The next page's start at or after `from` (rounded up to a granule), else the area's end.
    fn next_page(&self, from: u32) -> u32 {
        let mut g = from.div_ceil(GRANULE).saturating_mul(GRANULE);
        while g < self.end {
            if self.page_state(g).is_some() {
                return g;
            }
            g = g.saturating_add(GRANULE);
        }
        self.end
    }
}

/// A live copy found.
struct Live {
    /// Its header.
    addr: u32,
    /// Its page's start, its records' end and its page's end.
    page: (u32, u32, u32),
    /// Its page's index in the area.
    index: usize,
    /// Its length.
    len: u16,
}

/// Writes `payload` as record `id`/`sub` again on `die`, the flash from `base` on, in the older store of the area
/// `first..=last`: the new copy `F4` at the free end of the old copy's page, the old copy cleared to `A4`.
///
/// # Errors
/// [`PmmcatRefusal`]: the area not in the die, a page that is not one or of another form, a record not whole, bytes not
/// erased after a page's records, the record not settled or with no live copy, another length than the live copy's, or
/// no room in its page. A refusal writes nothing.
pub fn write_again(
    die: &mut [u8],
    base: u32,
    (first, last): (u32, u32),
    (id, sub): (u16, u16),
    payload: &[u8],
) -> Result<Again, PmmcatRefusal> {
    let wide = PmmcatRefusal::Wide {
        id,
        sub,
        len: payload.len(),
    };
    let (Ok(id8), Ok(sub8), Ok(len)) = (u8::try_from(id), u8::try_from(sub), u16::try_from(payload.len())) else {
        return Err(wide);
    };
    let outside = PmmcatRefusal::Outside { first, last };
    let end = last.checked_add(1).ok_or(outside.clone())?;
    let s = Store { die: &*die, base, end };
    if first.checked_rem(GRANULE) != Some(0) || first >= end || s.bytes(first, end.saturating_sub(first)).is_none() {
        return Err(outside);
    }
    let live = find(&s, first, (id, sub), (id8, sub8))?.ok_or(PmmcatRefusal::NoCopy { id, sub })?;
    let (page, free, page_end) = live.page;
    let body = s
        .bytes(live.addr.saturating_add(REC_HDR_LEN), u32::from(live.len))
        .unwrap_or_default();
    if body == payload {
        return Ok(Again::Same { addr: live.addr });
    }
    if live.len != len {
        return Err(PmmcatRefusal::Length {
            id,
            sub,
            len: payload.len(),
            live: live.len,
        });
    }
    let need = REC_HDR_LEN.saturating_add(u32::from(len));
    let no_room = PmmcatRefusal::NoRoom { id, sub, page, need };
    // the walk found the page erased from `free` to its end; the new copy leaves room for one more header after it
    if page_end.saturating_sub(free).saturating_sub(REC_HDR_LEN) < need {
        return Err(no_room);
    }
    // where the record after the new copy would start, in the page
    let next = u16::try_from(free.saturating_add(need).saturating_sub(page)).map_err(|_| no_room.clone())?;
    let at = |addr: u32| addr.checked_sub(base).map(|o| o as usize);
    let (Some(n), Some(o)) = (at(free), at(live.addr)) else {
        return Err(no_room);
    };
    let span = die.get_mut(n..n.saturating_add(need as usize)).ok_or(no_room)?;
    let [l0, l1] = len.to_be_bytes();
    let [n0, n1] = next.to_be_bytes();
    let head = [STATUS_LIVE, id8, sub8, LINK_WHOLE, l0, l1, n0, n1];
    for (d, v) in span.iter_mut().zip(head.iter().chain(payload)) {
        *d = *v;
    }
    if let Some(st) = die.get_mut(o) {
        *st &= STATUS_WRITTEN_AGAIN;
    }
    Ok(Again::Written {
        page: live.index,
        addr: free,
        old: Some(live.addr),
        total: need,
    })
}

/// The live copy of `id`/`sub` in the area from `first`, walking every page: each page's records to their end, checked
/// whole, and the bytes after them to the next page erased.
fn find(
    s: &Store<'_>,
    first: u32,
    (id, sub): (u16, u16),
    (id8, sub8): (u8, u8),
) -> Result<Option<Live>, PmmcatRefusal> {
    let mut live: Option<Live> = None;
    let mut page = first;
    let mut index = 0usize;
    while page < s.end {
        let state = s.page_state(page).ok_or(PmmcatRefusal::NotAPage { addr: page })?;
        let mut free = page.saturating_add(RECORDS_AT);
        if state == PAGE_ACTIVE {
            let tagged = s.bytes(page.saturating_add(4), 8) == Some(PAGE_TAG.as_slice());
            let form = s.u16(page.saturating_add(FORM_AT)).filter(|_| tagged).unwrap_or(0xFFFF);
            if form != FORM_3 {
                return Err(PmmcatRefusal::Form { addr: page, form });
            }
            loop {
                let hdr = s
                    .bytes(free, REC_HDR_LEN)
                    .ok_or(PmmcatRefusal::Broken { addr: free, next: 0 })?;
                let [st, rid, rsub, link, l0, l1, n0, n1] = <[u8; 8]>::try_from(hdr).unwrap_or([0; 8]);
                if st == 0xFF && rid == 0xFF {
                    break;
                }
                let (rlen, next) = (u16::from_be_bytes([l0, l1]), u16::from_be_bytes([n0, n1]));
                let ends = free.saturating_add(REC_HDR_LEN).saturating_add(u32::from(rlen));
                if page.saturating_add(u32::from(next)) != ends || ends > s.end {
                    return Err(PmmcatRefusal::Broken { addr: free, next });
                }
                if rid == id8 && rsub == sub8 {
                    match st {
                        STATUS_LIVE if link == LINK_WHOLE && live.is_none() => {
                            live = Some(Live {
                                addr: free,
                                page: (page, 0, 0),
                                index,
                                len: rlen,
                            });
                        }
                        STATUS_WRITTEN_AGAIN => {}
                        _ => {
                            return Err(PmmcatRefusal::NotSettled {
                                id,
                                sub,
                                addr: free,
                                status: st,
                                link,
                            });
                        }
                    }
                }
                free = ends;
            }
        }
        let page_end = s.next_page(free.max(page.saturating_add(GRANULE)));
        if state == PAGE_ACTIVE
            && let Some(dirty) = (free..page_end).find(|a| s.u8(*a) != Some(0xFF))
        {
            return Err(PmmcatRefusal::Dirty { addr: dirty });
        }
        if let Some(l) = live.as_mut()
            && l.page.0 == page
        {
            l.page = (page, free, page_end);
        }
        page = page_end;
        index = index.saturating_add(1);
    }
    Ok(live)
}
