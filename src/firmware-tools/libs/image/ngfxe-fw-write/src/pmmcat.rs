// SPDX-License-Identifier: MPL-2.0

//! A record written again on the older store a phone has kept, the one whose pages open with `PMMCAT` (the 2300's, the
//! 1600's, the 8310's \[C:run\]): what the phone leaves when it writes one of its records anew. The phone writes the
//! new copy at the free end of the old copy's page and retires the old one; when it is done the new copy's status reads
//! `F4` and the old one's `A4` (written again), and nothing else in the page has changed \[C:run: the 2300's record
//! 0x16 and the 1600's, as each phone keeps a change of *Auto-update of date and time*, and the copies of every record
//! the phones write again in their runs\]. That end state is what this writes.
//!
//! It reads and writes only inside the area it is given, the permanent memory's area the flashing erases (the MCU
//! container's erase area above the window: `0x011F0000` to `0x011FBFFF` on the 2300, `0x01670000` to `0x017EFFFF` on
//! the 8310). The unit area above it, which no erase area covers, is never read or written: an area that reaches into
//! the unit area of a phone whose store this writes (`0x011FC000` to `0x011FFFFF` on the 2300 and the 1100,
//! `0x017F0000` to `0x017FFFFF` on the 8310) is refused before anything is read.
//!
//! The grammar, written here from the stores the phones format and write \[C:run\], big-endian:
//!
//! * a page is an erase block of the area, on an 8 KiB granule (8 KiB on the 2300, 64 KiB on the 1600): `F0F0`, its
//!   state (`FFF8` in use, `FFFE` formatted and spare), and on a page in use `0002`, `PMMCAT`, its generation (`u32`),
//!   its category (`u16`), `0000 FFFFFFFF` and its records' form (`u16`) at `+0x18`; the records from `+0x20`;
//! * a record of form 3 (the 2300's, the 1600's): its status (`u8`), id (`u8`), sub-index (`u8`), `FF` (whole, not in
//!   fragments), its length (`u16`) and where the next record starts in the page (`u16`), then the payload, with no
//!   padding;
//! * a record of form 2 (the 8310's): its status (`u8`), id (`u8`), sub-index (`u16`), `55 FF FF FF`, its length
//!   (`u16`) and where the next record starts (`u16`), then the payload. Every record the 8310 writes reads
//!   `55 FF FF FF` there \[C:run\]; what else those bytes could hold is not known \[U\], and a record with anything
//!   else in them is refused;
//! * the records end at a header whose status and id read `FF`. Any other form is refused.
//!
//! The page's end is the next page's header (a granule from where its records end) or the area's end. The new copy
//! leaves room for one more header after it \[S\], as the PMM writer leaves its tail guard. A record with no live copy
//! yet is written at the free end of the area's page in use where the area has only one, as the 8310 writes its record
//! 0x60/0 the first time its setting is changed, in its area's one page \[C:run\]. Where the area has more pages in
//! use, which one the record belongs in (its category) is the firmware's own table, not read here, and a first copy is
//! refused. Only bits are cleared and only erased bytes written, as on the flash itself; no code is shared with a
//! reader.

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
/// Where the records start in a page.
const RECORDS_AT: u32 = 0x20;
/// The pages' granule \[D: the 2300's pages, the smallest seen, are 8 KiB, and every page seen starts on one\].
const GRANULE: u32 = 0x2000;
/// The unit areas of the phones whose stores this writes, first and last address: the 2300's and the 1100's, the
/// 8310's. An area that reaches into one is refused.
const UNIT_AREAS: [(u32, u32); 2] = [(0x011F_C000, 0x011F_FFFF), (0x017F_0000, 0x017F_FFFF)];
/// The longest record header, of form 2.
const REC_HDR_MAX: usize = 12;
/// A live record.
const STATUS_LIVE: u8 = 0xF4;
/// A record written again elsewhere: the live status with `0x50` cleared.
const STATUS_WRITTEN_AGAIN: u8 = 0xA4;

/// A records' form this writes, as a page in use says it at `+0x18`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    /// The 8310's: a 12-byte header, its sub-index 16 bits wide.
    Two,
    /// The 2300's and the 1600's: an 8-byte header.
    Three,
}

/// A record's header as read.
#[derive(Clone, Copy)]
struct Header {
    status: u8,
    id: u16,
    sub: u16,
    /// The bytes between the sub-index and the length.
    mark: u32,
    len: u16,
    next: u16,
}

impl Form {
    const fn of(form: u16) -> Option<Self> {
        match form {
            2 => Some(Self::Two),
            3 => Some(Self::Three),
            _ => None,
        }
    }

    /// The header's length.
    const fn header_len(self) -> u32 {
        match self {
            Self::Two => 12,
            Self::Three => 8,
        }
    }

    /// The mark of a whole record: form 3's link byte `FF`, form 2's `55 FF FF FF`.
    const fn whole(self) -> u32 {
        match self {
            Self::Two => 0x55FF_FFFF,
            Self::Three => 0xFF,
        }
    }

    /// The header in `h` (at least [`Form::header_len`] bytes).
    fn read(self, h: &[u8]) -> Option<Header> {
        let b = |i: usize| h.get(i).copied();
        let w = |i: usize| Some(u16::from_be_bytes([b(i)?, b(i.checked_add(1)?)?]));
        Some(match self {
            Self::Two => Header {
                status: b(0)?,
                id: u16::from(b(1)?),
                sub: w(2)?,
                mark: u32::from_be_bytes([b(4)?, b(5)?, b(6)?, b(7)?]),
                len: w(8)?,
                next: w(10)?,
            },
            Self::Three => Header {
                status: b(0)?,
                id: u16::from(b(1)?),
                sub: u16::from(b(2)?),
                mark: u32::from(b(3)?),
                len: w(4)?,
                next: w(6)?,
            },
        })
    }

    /// A live whole record's header, its first [`Form::header_len`] bytes; `None` where the id or the sub-index is
    /// wider than the form holds.
    fn header(self, (id, sub): (u16, u16), len: u16, next: u16) -> Option<[u8; REC_HDR_MAX]> {
        let id = u8::try_from(id).ok()?;
        let [l0, l1] = len.to_be_bytes();
        let [n0, n1] = next.to_be_bytes();
        Some(match self {
            Self::Two => {
                let [s0, s1] = sub.to_be_bytes();
                let [m0, m1, m2, m3] = self.whole().to_be_bytes();
                [STATUS_LIVE, id, s0, s1, m0, m1, m2, m3, l0, l1, n0, n1]
            }
            Self::Three => {
                let s = u8::try_from(sub).ok()?;
                [STATUS_LIVE, id, s, 0xFF, l0, l1, n0, n1, 0xFF, 0xFF, 0xFF, 0xFF]
            }
        })
    }
}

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
    /// The area reaches into a phone's unit area, which is never read or written.
    #[error("the area 0x{first:08X}..=0x{last:08X} reaches into a unit area, which is never read or written")]
    UnitArea {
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
    #[error("page at 0x{addr:08X}: records of form {form} (this writes forms 2 and 3, PMMCAT)")]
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
        "record {id}/{sub} at 0x{addr:08X} has status 0x{status:02X} and mark 0x{mark:02X}: not one live whole copy"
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
        /// The bytes between its sub-index and its length: a whole record's are `FF` in form 3, `55FFFFFF` in form 2.
        mark: u32,
    },
    /// No live copy to write again, and not one page in use for a first copy.
    #[error(
        "record {id}/{sub} has no live copy in the store, whose area has {in_use} pages in use: where a first copy          goes is the firmware's own table"
    )]
    NoCopy {
        /// The id.
        id: u16,
        /// The sub-index.
        sub: u16,
        /// The area's pages in use.
        in_use: usize,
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
    /// An id, sub-index or payload wider than a record holds.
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
    /// `n` bytes from `addr`, where they lie in the die and end in the area: nothing past it is read.
    fn bytes(&self, addr: u32, n: u32) -> Option<&[u8]> {
        if addr.checked_add(n)? > self.end {
            return None;
        }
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

/// A page in use, as the walk found it.
#[derive(Clone, Copy)]
struct InUse {
    /// Its start, its records' end and its end.
    at: (u32, u32, u32),
    /// Its index among the area's pages.
    index: usize,
    /// Its records' form.
    form: Form,
}

/// What the walk found: the record's live copy (its header, its length and its page), and the area's pages in use
/// (the only one, and how many).
struct Walk {
    live: Option<(u32, u16, InUse)>,
    only: Option<InUse>,
    in_use: usize,
}

/// Writes `payload` as record `id`/`sub` again on `die`, the flash from `base` on, in the older store of the area
/// `first..=last`: the new copy `F4` at the free end of the old copy's page, in that page's form, the old copy cleared
/// to `A4`. A record with no copy yet is written at the free end of the area's page in use where it has only one, as
/// the 8310 writes record 0x60/0 the first time its setting is changed \[C:run\]; where it has more, which page the
/// record belongs in is the firmware's own table, and it is refused.
///
/// # Errors
/// [`PmmcatRefusal`]: the area reaching into a unit area or not in the die, a page that is not one or of another form,
/// a record not whole, bytes not erased after a page's records, the record not settled, or with no live copy and not
/// one page in use, another length than the live copy's, or no room in its page. A refusal writes nothing.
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
    let (true, Ok(len)) = (id <= 0xFF, u16::try_from(payload.len())) else {
        return Err(wide);
    };
    if UNIT_AREAS.iter().any(|&(lo, hi)| first <= hi && lo <= last) {
        return Err(PmmcatRefusal::UnitArea { first, last });
    }
    let outside = PmmcatRefusal::Outside { first, last };
    let end = last.checked_add(1).ok_or(outside.clone())?;
    let s = Store { die: &*die, base, end };
    if first.checked_rem(GRANULE) != Some(0) || first >= end || s.bytes(first, end.saturating_sub(first)).is_none() {
        return Err(outside);
    }
    let walk = find(&s, first, (id, sub))?;
    let (old, at) = match (walk.live, walk.only) {
        (Some((addr, live_len, at)), _) => {
            let body = s
                .bytes(addr.saturating_add(at.form.header_len()), u32::from(live_len))
                .unwrap_or_default();
            if body == payload {
                return Ok(Again::Same { addr });
            }
            if live_len != len {
                return Err(PmmcatRefusal::Length {
                    id,
                    sub,
                    len: payload.len(),
                    live: live_len,
                });
            }
            (Some(addr), at)
        }
        (None, Some(at)) if walk.in_use == 1 => (None, at),
        (None, _) => {
            return Err(PmmcatRefusal::NoCopy {
                id,
                sub,
                in_use: walk.in_use,
            });
        }
    };
    let ((page, free, page_end), hdr_len) = (at.at, at.form.header_len());
    let need = hdr_len.saturating_add(u32::from(len));
    let no_room = PmmcatRefusal::NoRoom { id, sub, page, need };
    // the walk found the page erased from `free` to its end; the new copy leaves room for one more header after it
    if page_end.saturating_sub(free).saturating_sub(hdr_len) < need {
        return Err(no_room);
    }
    // where the record after the new copy would start, in the page
    let next = u16::try_from(free.saturating_add(need).saturating_sub(page)).map_err(|_| no_room.clone())?;
    let head = at.form.header((id, sub), len, next).ok_or(wide)?;
    let offset = |addr: u32| addr.checked_sub(base).map(|o| o as usize);
    let n = offset(free).ok_or(no_room.clone())?;
    let span = die.get_mut(n..n.saturating_add(need as usize)).ok_or(no_room)?;
    for (d, v) in span.iter_mut().zip(head.iter().take(hdr_len as usize).chain(payload)) {
        *d = *v;
    }
    if let Some(st) = old.and_then(offset).and_then(|o| die.get_mut(o)) {
        *st &= STATUS_WRITTEN_AGAIN;
    }
    Ok(Again::Written {
        page: at.index,
        addr: free,
        old,
        total: need,
    })
}

/// The live copy of `id`/`sub` in the area from `first` and its pages in use, walking every page: each page's records
/// to their end, checked whole, and the bytes after them to the next page erased.
fn find(s: &Store<'_>, first: u32, (id, sub): (u16, u16)) -> Result<Walk, PmmcatRefusal> {
    let mut walk = Walk {
        live: None,
        only: None,
        in_use: 0,
    };
    let mut page = first;
    let mut index = 0usize;
    while page < s.end {
        let state = s.page_state(page).ok_or(PmmcatRefusal::NotAPage { addr: page })?;
        let mut free = page.saturating_add(RECORDS_AT);
        let mut found: Option<(u32, u16)> = None;
        let mut form_here = None;
        if state == PAGE_ACTIVE {
            let tagged = s.bytes(page.saturating_add(4), 8) == Some(PAGE_TAG.as_slice());
            let said = s.u16(page.saturating_add(FORM_AT)).filter(|_| tagged).unwrap_or(0xFFFF);
            let form = Form::of(said).ok_or(PmmcatRefusal::Form { addr: page, form: said })?;
            form_here = Some(form);
            let hdr_len = form.header_len();
            loop {
                let h = s
                    .bytes(free, hdr_len)
                    .and_then(|b| form.read(b))
                    .ok_or(PmmcatRefusal::Broken { addr: free, next: 0 })?;
                if h.status == 0xFF && h.id == 0xFF {
                    break;
                }
                let ends = free.saturating_add(hdr_len).saturating_add(u32::from(h.len));
                if page.saturating_add(u32::from(h.next)) != ends || ends > s.end {
                    return Err(PmmcatRefusal::Broken {
                        addr: free,
                        next: h.next,
                    });
                }
                if h.id == id && h.sub == sub {
                    match h.status {
                        STATUS_LIVE if h.mark == form.whole() && walk.live.is_none() && found.is_none() => {
                            found = Some((free, h.len));
                        }
                        STATUS_WRITTEN_AGAIN => {}
                        _ => {
                            return Err(PmmcatRefusal::NotSettled {
                                id,
                                sub,
                                addr: free,
                                status: h.status,
                                mark: h.mark,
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
        if let Some(form) = form_here {
            let here = InUse {
                at: (page, free, page_end),
                index,
                form,
            };
            walk.in_use = walk.in_use.saturating_add(1);
            walk.only = Some(here);
            if let Some((addr, len)) = found {
                walk.live = Some((addr, len, here));
            }
        }
        page = page_end;
        index = index.saturating_add(1);
    }
    Ok(walk)
}
