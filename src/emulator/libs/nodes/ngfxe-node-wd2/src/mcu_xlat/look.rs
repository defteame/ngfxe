// SPDX-License-Identifier: MPL-2.0

//! The tables looked at for the NOR's pages (the windows), the front end's view of the machine at translation
//! ([`NodeSrc`]) and the soft TLB's fills.

use ngfxe_cpu_arm::{HeldPage, PageMmu};
use ngfxe_emu_bus::kind;
use ngfxe_emu_core::Width;
use ngfxe_xlat_arm::copies::{CODE_PAGE, CodePage, Copier};
use ngfxe_xlat_arm::front::Src;

use super::*;

/// The front end's view of the machine, and its copies' source: the windows' code in the arena.
pub(super) struct NodeSrc<'a> {
    pub(super) arena: &'a [u8],
    pub(super) segs: &'a [Seg],
    /// The breakpoints.
    pub(super) stops: &'a [u32],
    pub(super) windows: &'a [Window],
    /// The RAM's pages of code, by place in the arena.
    pub(super) ram: &'a [u32],
}

impl NodeSrc<'_> {
    /// The place of `a` in the arena, where a window has it.
    fn place(&self, a: u32) -> Option<u32> {
        let i = self.segs.partition_point(|s| s.va <= a).checked_sub(1)?;
        let s = self.segs.get(i)?;
        (a < s.end).then(|| s.at + (a - s.va))
    }

    /// `n` bytes of a window's memory at `a`, inside one page.
    fn part(&self, a: u32, n: usize) -> Option<&[u8]> {
        let at = self.place(a)? as usize;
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

    /// Every instruction of a window.
    fn ok(&self, pc: u32) -> bool {
        self.window(pc).is_some()
    }

    fn stop(&self, pc: u32, _: bool) -> bool {
        self.stops.contains(&pc)
    }

    /// The dies' code does; another program can lie in the RAM then.
    fn lasts(&self, pc: u32) -> bool {
        self.place(pc).is_some_and(|at| {
            let i = self.ram.partition_point(|&r| r <= at);
            i == 0 || at - self.ram[i - 1] >= 1 << PAGE
        })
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
        stops(self.stops)
    }
}

/// Breakpoints `at` as the dispatcher's stops: the keys of both states at each.
pub(super) fn stops(at: &[u32]) -> Vec<u32> {
    at.iter().flat_map(|&a| [a, a | 1]).collect()
}

/// What a look at the tables found.
#[derive(Default)]
pub(super) struct Look {
    pub(super) segs: [Vec<Seg>; SIDES],
    pub(super) domains: [u16; SIDES],
    /// The tables' words read for the pages, with their places in the arena.
    pub(super) words: Vec<(u32, u32)>,
    /// The RAM's pages of code, by place in the arena.
    pub(super) ram: Vec<u32>,
    /// The domains of the NOR's pages, a bit each.
    pub(super) nor_domains: u16,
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

/// Where the NOR's regions lie: base, size, store, offset. What a die answers its reads with changes none of it.
pub(super) fn shape(f: &Fab) -> impl Iterator<Item = [u32; 4]> {
    nor_regions(f).filter_map(|r| {
        let b = r.backing?;
        Some([r.base, r.size, u32::from(b.store.0), b.offset])
    })
}

/// The view's regions over the NOR dies the core may fetch from, at their own addresses, whatever a die answers its
/// reads with: a fetch is the array's.
pub(super) fn nor_regions(f: &Fab) -> impl Iterator<Item = &Region> {
    f.view.regions().iter().filter(|r| {
        r.exec_ok
            && r.alias_delta == 0
            && r.kind != kind::UNMAPPED
            && r.accepts(Width::W32)
            && r.backing
                .is_some_and(|b| f.mem.banks.iter().any(|&(s, _)| s == b.store))
    })
}

/// A page of code the tables map ([`page_at`]).
pub(super) struct CodeAt {
    pub(super) page: TablePage,
    /// Its place in the arena.
    pub(super) at: u32,
    /// It lies in the RAM.
    ram: bool,
    /// The places of the tables' words that map it.
    pub(super) words: (u32, Option<u32>),
}

/// The page of `va` where it holds code as the tables say it: a page of the NOR, or one of the RAM that User may read
/// and not write, as the software maps a program it has loaded. A page a program writes itself is none: what it runs
/// there is the interpreter's.
fn page_at(f: &Fab, mmu: &PageMmu, va: u32, own: Option<u32>) -> Option<CodeAt> {
    let (p, (a1, a2)) = mmu.table_page(va, |pa| f.word(pa))?;
    let read_only = match own {
        None => p.reads[0] && !p.writes[0],
        Some(dacr) => !p.reads[0] && manager(dacr, p.domain),
    };
    let r = f.view.region(f.view.region_at(p.pa)?)?;
    let b = r.backing?;
    let ram = !f.mem.banks.iter().any(|&(s, _)| s == b.store);
    let off = p.pa.wrapping_sub(r.base);
    // a die's region whatever it answers its reads with: a fetch is the array's
    let code = r.exec_ok
        && r.alias_delta == 0
        && r.accepts(Width::W32)
        && off < r.size
        && r.size - off >= 1 << PAGE
        && if ram {
            read_only && r.kind == kind::RAM
        } else {
            r.kind != kind::UNMAPPED
        };
    if !code {
        return None;
    }
    // the words that say so, in memory a write to which is seen
    let words = match a2 {
        None => (place(f, a1)?, None),
        Some(a2) => (place(f, a1)?, Some(place(f, a2)?)),
    };
    Some(CodeAt {
        page: p,
        at: f.code.place(b.store)?.0 + b.offset + off,
        ram,
        words,
    })
}

/// Whether the page of `va` holds code side `i` may run, in a domain of the NOR's (`domains`, a bit each): asked where no
/// window has it. A look finds it then ([`look`] asks the same).
pub(super) fn is_code(f: &Fab, mmu: &PageMmu, domains: u16, i: usize, va: u32) -> bool {
    page_at(f, mmu, va & !((1 << PAGE) - 1), None)
        .is_some_and(|p| p.page.reads[usize::from(i == 1)] && (!p.ram || domains >> p.page.domain & 1 != 0))
}

/// The page of `va` where the running program may hold code of its own in it: one of the RAM that User may not read by
/// its access bits, in a domain that is a manager's now.
pub(super) fn own_at(f: &Fab, mmu: &PageMmu, va: u32) -> Option<CodeAt> {
    page_at(f, mmu, va & !((1 << PAGE) - 1), Some(mmu.dacr())).filter(|p| p.ram)
}

/// User's pages `segs` with the program's own (`pages`, by address), neighbours as one.
pub(super) fn with_own(segs: &[Seg], pages: &[OwnPage]) -> Vec<Seg> {
    let own = pages.iter().map(|p| Seg {
        va: p.va,
        end: p.va.saturating_add(1 << PAGE),
        at: p.at,
    });
    let mut all: Vec<Seg> = segs.iter().copied().chain(own).collect();
    all.sort_unstable_by_key(|s| s.va);
    let mut out: Vec<Seg> = Vec::new();
    for s in all {
        match out.last_mut() {
            Some(l) if l.end == s.va && l.at + (s.va - l.va) == s.at => l.end = s.end,
            _ => out.push(s),
        }
    }
    out
}

/// Looks at the whole of the tables for the code's pages.
pub(super) fn look(f: &Fab, mmu: &PageMmu) -> Look {
    const MB: u32 = 0x10_0000;
    const SIZE: u32 = 1 << PAGE;
    let mut out = Look::default();
    if !mmu.enabled() {
        return out;
    }
    let mut found: Vec<(u32, CodeAt)> = Vec::new();
    for mb in 0..4096u32 {
        let first = mb * MB;
        let mva = if first < 0x0200_0000 { first | mmu.fcse() } else { first };
        // a megabyte with no first-level entry has no page at all
        if f.word((mmu.ttb() & 0xFFFF_C000) | (mva >> 20 << 2))
            .is_none_or(|l1| l1 & 3 == 0)
        {
            continue;
        }
        for k in 0..MB / SIZE {
            let va = first + k * SIZE;
            if let Some(p) = page_at(f, mmu, va, None) {
                found.push((va, p));
            }
        }
    }
    for (_, p) in found.iter().filter(|p| !p.1.ram && p.1.page.reads != [false; 2]) {
        out.nor_domains |= 1 << p.page.domain;
    }
    // a program's pages only where the NOR's are open too: a closed domain would keep every block from running
    found.retain(|(_, p)| !p.ram || out.nor_domains >> p.page.domain & 1 != 0);
    for (va, p) in &found {
        let (va, at) = (*va, p.at);
        if mmu.holds_other(va, &p.page) {
            out.stale.push((va, p.page));
        }
        for (i, reads) in p.page.reads.into_iter().enumerate() {
            if reads {
                out.domains[i] |= 1 << p.page.domain;
                match out.segs[i].last_mut() {
                    Some(s) if s.end == va && s.at + (va - s.va) == at && va != 0 => s.end = va.saturating_add(SIZE),
                    _ => out.segs[i].push(Seg {
                        va,
                        end: va.saturating_add(SIZE),
                        at,
                    }),
                }
            }
        }
        if p.ram {
            out.ram.push(at);
        }
        for a in [Some(p.words.0), p.words.1].into_iter().flatten() {
            if out.words.last().is_none_or(|w| w.0 != a) {
                out.words.push((a, 0));
            }
        }
    }
    out.words.sort_unstable();
    out.words.dedup();
    out.ram.sort_unstable();
    out.ram.dedup();
    out
}

/// The arena's offset of physical address `pa`, where it is plain memory of the arena.
pub(super) fn place(f: &Fab, pa: u32) -> Option<u32> {
    let r = f.view.region(f.view.region_at(pa)?)?;
    let b = r.backing?;
    Some(f.code.place(b.store)?.0 + b.offset.wrapping_add(pa.wrapping_sub(r.base)))
}

/// The TLB's entry for the page of `va` that the core's TLB holds as `held`: plain memory of the arena, whole in its
/// region, for reads; for writes too where the region is writable RAM with no device and nothing watches the page (the
/// stores watch the pages that hold code). `None`: a device, a hole, a page the regime does not let be read.
pub(super) fn entry(f: &Fab, va: u32, held: HeldPage) -> Option<TlbEntry> {
    const SIZE: u32 = 1 << PAGE;
    let page = va & !(SIZE - 1);
    let pa = held.pa;
    let r = f.view.region(f.view.region_at(pa)?)?;
    let plain = held.read
        && r.kind != kind::MMIO
        && r.kind != kind::UNMAPPED
        && r.alias_delta == 0
        && r.crossed::<ngfxe_emu_bus::Le>().is_none()
        && r.accepts(Width::W8)
        && r.accepts(Width::W16)
        && r.accepts(Width::W32);
    let whole = u64::from(pa) + u64::from(SIZE) <= u64::from(r.base) + u64::from(r.size);
    let b = r.backing.filter(|_| plain && whole && pa >= r.base)?;
    let off = b.offset.wrapping_add(pa - r.base);
    let at = f.code.place(b.store)?.0 + off;
    let stores = &f.mem.stores;
    let writable = held.write
        && r.writable
        && r.kind == kind::RAM
        && r.dev.is_none()
        && !r.notify
        && stores.dirty(b.store).is_none()
        && !stores.watches(b.store).iter().any(|&(o, l)| {
            u64::from(o) < u64::from(off) + u64::from(SIZE) && u64::from(off) < u64::from(o) + u64::from(l)
        });
    Some(TlbEntry {
        read: u64::from(page),
        write: if writable { u64::from(page) } else { TlbEntry::NONE },
        addend: u64::from(at).wrapping_sub(u64::from(page)),
    })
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
}
