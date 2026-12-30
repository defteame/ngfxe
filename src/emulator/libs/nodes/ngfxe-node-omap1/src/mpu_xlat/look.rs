// SPDX-License-Identifier: MPL-2.0

//! The tables looked at for the pages of code (the windows), the front end's view of the machine at translation
//! ([`NodeSrc`]) and the soft TLB's fills.

use ngfxe_cpu_arm::{HeldPage, PageMmu};
use ngfxe_emu_bus::{Le, Region, View, kind};
use ngfxe_emu_core::Width;
use ngfxe_xlat_arm::copies::{CODE_PAGE, CodePage, Copier};
use ngfxe_xlat_arm::front::Src;

use super::*;
use crate::code::CodePages;

/// A page's bytes.
pub(super) const SIZE: u32 = 1 << PAGE;

/// The front end's view of the machine, and its copies' source: the windows' code in the arena.
pub(super) struct NodeSrc<'a> {
    pub(super) arena: &'a [u8],
    pub(super) segs: &'a [Seg],
    pub(super) windows: &'a [Window],
    /// The pages the software may write that are code while the core runs in them, sorted ([`MpuXlat::ran`]).
    pub(super) ran: &'a [u32],
}

impl NodeSrc<'_> {
    /// `n` bytes of a window's memory at `a`, inside one page.
    fn part(&self, a: u32, n: usize) -> Option<&[u8]> {
        let i = self.segs.partition_point(|s| s.va <= a).checked_sub(1)?;
        let s = self.segs.get(i).filter(|s| a < s.end)?;
        let at = (s.at + (a - s.va)) as usize;
        self.arena.get(at..at + n)
    }

    /// [`NodeSrc::part`] of `N` bytes.
    fn bytes<const N: usize>(&self, a: u32) -> Option<[u8; N]> {
        self.part(a, N)?.try_into().ok()
    }
}

impl Src for NodeSrc<'_> {
    fn code32(&self, pc: u32) -> u32 {
        self.bytes::<4>(pc).map_or(0, u32::from_le_bytes)
    }

    fn code16(&self, pc: u32) -> u16 {
        self.bytes::<2>(pc).map_or(0, u16::from_le_bytes)
    }

    fn window(&self, pc: u32) -> Option<Window> {
        self.windows.iter().copied().find(|w| w.holds(pc, 1))
    }

    fn windows(&self) -> Vec<Window> {
        self.windows.to_vec()
    }

    /// Every instruction of a page of code.
    fn ok(&self, pc: u32) -> bool {
        self.part(pc, 1).is_some()
    }

    /// A page User may not write holds the software's image or a program it loaded, at the next start as at this one;
    /// where another lies there then, the hash of a listed block's code tells.
    fn lasts(&self, pc: u32) -> bool {
        self.ran.binary_search(&(pc & !(SIZE - 1))).is_err()
    }

    fn literal(&self, a: u32) -> Option<u32> {
        if a & 3 != 0 {
            return None;
        }
        self.bytes::<4>(a).map(u32::from_le_bytes)
    }
}

impl Copier for NodeSrc<'_> {
    fn page(&self, a: u32) -> Option<CodePage> {
        let base = a & !(CODE_PAGE - 1);
        Some(CodePage {
            base,
            bytes: Box::from(self.part(base, CODE_PAGE as usize)?),
            ok: [u64::MAX; (CODE_PAGE / 128) as usize],
        })
    }

    fn stops(&self) -> Vec<u32> {
        Vec::new()
    }
}

/// The one window a block from elsewhere is held against ([`Src::windows`]): it is as right among other windows, as
/// long as its pages are code and its bytes the same.
pub(super) const ANYWHERE: [Window; 1] = [Window {
    base: 0,
    end: u32::MAX,
    ws: [0; 4],
}];

/// What a look at the tables found.
#[derive(Default)]
pub(super) struct Look {
    pub(super) segs: [Vec<Seg>; SIDES],
    /// The tables' words read for the pages, with their places in the arena.
    pub(super) words: Vec<(u32, u32)>,
    /// The pages of code, by place in the arena, and their domains, a bit each.
    pub(super) pages: Vec<u32>,
    pub(super) domains: u16,
    /// The pages, as the tables say them, of which the core's TLB holds another translation: it runs that one until its
    /// entry is dropped.
    pub(super) stale: Vec<(u32, TablePage)>,
}

/// The windows of pages `segs`: their runs of virtual addresses.
pub(super) fn windows(segs: &[Seg]) -> Vec<Window> {
    let mut out: Vec<Window> = Vec::new();
    for s in segs {
        match out.last_mut() {
            Some(w) if w.end == s.va => w.end = s.end,
            _ => out.push(Window {
                base: s.va,
                end: s.end,
                ws: [0; 4],
            }),
        }
    }
    out
}

/// The addresses of `old` that `new` does not map where `old` does, as ranges.
pub(super) fn gone(old: &[Seg], new: &[Seg]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    for o in old {
        let mut va = o.va;
        while va < o.end {
            let i = new.partition_point(|s| s.va <= va);
            let here = i.checked_sub(1).and_then(|i| new.get(i)).filter(|n| va < n.end);
            let end = match here {
                Some(n) => n.end,
                None => new.get(i).map_or(o.end, |n| n.va),
            }
            .min(o.end);
            if here.is_none_or(|n| n.at + (va - n.va) != o.at + (va - o.va)) {
                match out.last_mut() {
                    Some(g) if g.1 == va => g.1 = end,
                    _ => out.push((va, end)),
                }
            }
            va = end;
        }
    }
    out
}

/// The domains open under `dacr`, a bit each: a client's, whose access bits count, or a manager's.
pub(super) fn open(dacr: u32) -> u16 {
    (0..16).fold(0, |o, d| o | ((dacr >> (2 * d) & 1) as u16) << d)
}

/// The region that holds `pa` as plain memory, and its offset there.
fn plain(view: &View<Le>, pa: u32) -> Option<(&Region, u32)> {
    let r = view.region(view.region_at(pa)?)?;
    let off = pa.wrapping_sub(r.base);
    (r.kind == kind::RAM
        && r.dev.is_none()
        && r.alias_delta == 0
        && r.crossed::<Le>().is_none()
        && [Width::W8, Width::W16, Width::W32].iter().all(|&w| r.accepts(w)))
    .then_some((r, off))
}

/// The arena's offset of physical address `pa`, where it is plain memory of the arena.
pub(super) fn place(view: &View<Le>, code: &CodePages, pa: u32) -> Option<u32> {
    let (r, off) = plain(view, pa)?;
    let b = r.backing?;
    Some(code.place(b.store)? + b.offset + off)
}

/// The arena's offset of the page at physical address `pa`, whole in one region of plain memory; and whether the core
/// may fetch from it.
fn page_place(f: &Fab, pa: u32) -> Option<(u32, bool)> {
    let (r, off) = plain(&f.view, pa)?;
    let whole = off < r.size && r.size - off >= SIZE;
    let b = r.backing.filter(|_| whole)?;
    Some((f.code.place(b.store)? + b.offset + off, r.exec_ok))
}

/// A page of code the tables map ([`page_at`]).
struct CodeAt {
    page: TablePage,
    /// Its place in the arena.
    at: u32,
    /// The places of the tables' words that map it.
    words: (u32, Option<u32>),
}

/// The page of `va` where it holds code as the tables say it: one that User may read and not write; or one of `ran`,
/// those the core was met in.
fn page_at(f: &Fab, mmu: &PageMmu, ran: &[u32], va: u32) -> Option<CodeAt> {
    let (p, (a1, a2)) = mmu.table_page(va, |pa| f.word(pa))?;
    if (!p.reads[0] || p.writes[0]) && ran.binary_search(&va).is_err() {
        return None;
    }
    let (at, exec) = page_place(f, p.pa)?;
    // the words that say so, in memory a write to which is seen
    let of = |pa| place(&f.view, &f.code, pa);
    let words = match a2 {
        None => (of(a1)?, None),
        Some(a2) => (of(a1)?, Some(of(a2)?)),
    };
    exec.then_some(CodeAt { page: p, at, words })
}

/// What the page of `va` is, asked where no window has it.
pub(super) enum Met {
    /// Code, by the tables, in this domain: a look finds it.
    Code(u8),
    /// A page the software may write, at this place in the arena, that User or the privileged modes read; its domain.
    Ran(u32, u8),
    /// Nothing a block may run from.
    None,
}

/// What the page of `va`, in one of `domains`, is ([`Met`]).
pub(super) fn met(f: &Fab, mmu: &PageMmu, domains: u16, va: u32) -> Met {
    let va = va & !(SIZE - 1);
    let Some(p) = page_at(f, mmu, &[va], va).filter(|p| domains >> p.page.domain & 1 != 0) else {
        return Met::None;
    };
    match (p.page.reads, p.page.writes[0]) {
        ([true, _], false) => Met::Code(p.page.domain),
        ([false, false], _) => Met::None,
        _ => Met::Ran(p.at, p.page.domain),
    }
}

/// Looks at the whole of the tables for the pages of code in `domains`, those of `ran` among them.
pub(super) fn look(f: &Fab, mmu: &PageMmu, domains: u16, ran: &[u32]) -> Look {
    const MB: u32 = 0x10_0000;
    let mut out = Look::default();
    if !mmu.enabled() {
        return out;
    }
    for mb in 0..4096u32 {
        // a megabyte with no first-level entry has no page at all
        if f.word((mmu.ttb() & 0xFFFF_C000) | mb << 2).is_none_or(|l1| l1 & 3 == 0) {
            continue;
        }
        for k in 0..MB / SIZE {
            let va = mb * MB + k * SIZE;
            let Some(p) = page_at(f, mmu, ran, va).filter(|p| domains >> p.page.domain & 1 != 0) else {
                continue;
            };
            let at = p.at;
            if mmu.holds_other(va, &p.page) {
                out.stale.push((va, p.page));
            }
            out.domains |= 1 << p.page.domain;
            for (segs, _) in out.segs.iter_mut().zip(p.page.reads).filter(|s| s.1) {
                match segs.last_mut() {
                    Some(s) if s.end == va && s.at + (va - s.va) == at && va != 0 => s.end = va.saturating_add(SIZE),
                    _ => segs.push(Seg {
                        va,
                        end: va.saturating_add(SIZE),
                        at,
                    }),
                }
            }
            out.pages.push(at);
            for a in [Some(p.words.0), p.words.1].into_iter().flatten() {
                if out.words.last().is_none_or(|w| w.0 != a) {
                    out.words.push((a, 0));
                }
            }
        }
    }
    out.words.sort_unstable();
    out.words.dedup();
    out.pages.sort_unstable();
    out.pages.dedup();
    out
}

/// The TLB's entry for the page of `va` that the core's TLB holds as `held`: plain memory of the arena, for reads; for
/// writes too where nothing watches the page (the stores watch the pages that hold code). `None`: a device, a hole, a
/// memory outside the arena, a page the regime does not let be read.
pub(super) fn entry(f: &Fab, va: u32, held: HeldPage) -> Option<TlbEntry> {
    let (at, _) = page_place(f, held.pa).filter(|_| held.read)?;
    Some(entry_at(f, va & !(SIZE - 1), at, held.write))
}

/// [`entry`] of the page at `page` that lies at the arena's place `at`, which the regime lets be read, and (`write`)
/// written.
#[inline]
pub(super) fn entry_at(f: &Fab, page: u32, at: u32, write: bool) -> TlbEntry {
    TlbEntry {
        read: u64::from(page),
        write: if write && !f.code.watched(at) {
            u64::from(page)
        } else {
            TlbEntry::NONE
        },
        addend: u64::from(at).wrapping_sub(u64::from(page)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pages gone, mapped elsewhere and split off, and those that only have new neighbours.
    #[test]
    fn what_goes_is_what_is_mapped_otherwise() {
        let seg = |va: u32, end: u32, at: u32| Seg { va, end, at };
        let old = [seg(0x1000, 0x5000, 0x10_0000), seg(0x8000, 0xA000, 0x20_0000)];
        assert_eq!(gone(&old, &old), []);
        assert_eq!(gone(&old, &[]), [(0x1000, 0x5000), (0x8000, 0xA000)]);
        assert_eq!(gone(&[], &old), []);
        // the same pages in longer and in shorter runs
        let split = [
            seg(0x0000, 0x3000, 0x0F_F000),
            seg(0x3000, 0x6000, 0x10_2000),
            seg(0x8000, 0x9000, 0x20_0000),
            seg(0x9000, 0xA000, 0x20_1000),
        ];
        assert_eq!(gone(&old, &split), []);
        // the third page elsewhere, the fourth and the last gone
        let new = [
            seg(0x1000, 0x3000, 0x10_0000),
            seg(0x3000, 0x4000, 0x30_0000),
            seg(0x8000, 0x9000, 0x20_0000),
        ];
        assert_eq!(gone(&old, &new), [(0x3000, 0x5000), (0x9000, 0xA000)]);
    }

    /// Code in a page the software may write is gone at the next start, that in every other page is not.
    #[test]
    fn code_lasts_where_the_software_may_not_write_it() {
        let src = NodeSrc {
            arena: &[],
            segs: &[],
            windows: &[],
            ran: &[0x1000, 0x5000],
        };
        assert_eq!(
            [0x0FFE, 0x1000, 0x1FFE, 0x2000, 0x5ABC, 0x6000].map(|pc| src.lasts(pc)),
            [true, false, false, true, false, true]
        );
    }

    #[test]
    fn a_domain_is_open_to_a_client_and_a_manager() {
        assert_eq!(open(0), 0);
        assert_eq!(open(0x4000_000D), 1 << 15 | 0b11);
        assert_eq!(open(0x2), 0, "the reserved value");
    }
}
