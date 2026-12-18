// SPDX-License-Identifier: MPL-2.0

//! The front end's view of the machine at translation ([`NodeSrc`]), the executable windows and the soft TLB's fills.

use ngfxe_cpu_arm::SectionMmu;
use ngfxe_emu_bus::kind;
use ngfxe_emu_core::Width;
use ngfxe_xlat_arm::copies::{CODE_PAGE, CodePage, Copier};
use ngfxe_xlat_arm::front::Src;

use super::*;
use crate::dsp_views::{SDRAM_WINDOW_AT, SDRAM_WINDOW_BYTES};

/// The front end's view of the machine, and its copies' source: the windows' code, which lies at its own address.
pub(super) struct NodeSrc<'a> {
    pub(super) f: &'a Fab,
    pub(super) windows: &'a [Window],
    /// The waiting loops' heads, the dispatcher's stops (`crate::mcu_wait`).
    pub(super) stops: &'a [u32],
}

impl NodeSrc<'_> {
    /// `N` bytes of a window's memory at `a`.
    fn bytes<const N: usize>(&self, a: u32) -> Option<[u8; N]> {
        self.windows.iter().find(|w| w.holds(a, N as u32))?;
        self.f.peek(a, N as u32)?.try_into().ok()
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

    /// Every instruction of a window: no instrument looks at one while a run may start (`Fab::may_stretch`).
    fn ok(&self, pc: u32) -> bool {
        self.window(pc).is_some()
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
        if !self.windows.iter().any(|w| w.holds(base, CODE_PAGE)) {
            return ngfxe_xlat_arm::copies::page_as::<Ti925t>(self, a);
        }
        Some(CodePage {
            base,
            bytes: Box::from(self.f.peek(base, CODE_PAGE)?),
            ok: [u64::MAX; (CODE_PAGE / 128) as usize],
        })
    }

    fn stops(&self) -> Vec<u32> {
        self.stops.to_vec()
    }
}

/// The executable windows: plain memory of the arena the core may fetch from, in megabytes that lie at their own
/// address, neighbours joined; each with its region's wait states, the first the memory's fold (`crate::clock`).
pub(super) fn windows(f: &Fab, mmu: &SectionMmu) -> Vec<Window> {
    const MB: u32 = 0x10_0000;
    let word = |at: u32| {
        let b = f.peek(at, 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let mut out: Vec<Window> = Vec::new();
    for r in f.view.regions() {
        let plain = r.exec_ok && r.kind != kind::MMIO && r.alias_delta == 0;
        if !plain || r.size == 0 || !r.backing.is_some_and(|b| f.code.place(b.store).is_some()) {
            continue;
        }
        let end = u64::from(r.base) + u64::from(r.size);
        let ws = [r.ws[0][0], r.ws[0][1], r.ws[1][0], r.ws[1][1]];
        let mut a = u64::from(r.base);
        while a < end {
            let next = ((a | u64::from(MB - 1)) + 1).min(end);
            if mmu.flat(a as u32, true, word) {
                let (lo, hi) = (a as u32, u32::try_from(next).unwrap_or(u32::MAX));
                match out.last_mut() {
                    Some(w) if w.end == lo && lo != r.base => w.end = hi,
                    _ => out.push(Window { base: lo, end: hi, ws }),
                }
            }
            a = next;
        }
    }
    out
}

/// The arena's offset of physical address `pa`, where it is plain memory of the arena.
pub(super) fn place(f: &Fab, pa: u32) -> Option<u32> {
    let r = f.view.region(f.view.region_at(pa)?)?;
    let b = r.backing?;
    Some(f.code.place(b.store)?.0 + b.offset.wrapping_add(pa.wrapping_sub(r.base)))
}

/// What physical addresses the arena's `[lo, hi)` has, handed to `g`: each region over it.
pub(super) fn addresses(f: &Fab, lo: u32, hi: u32, mut g: impl FnMut(u32, u32)) {
    for r in f.view.regions() {
        let Some((b, (at, _))) = r.backing.and_then(|b| Some((b, f.code.place(b.store)?))) else {
            continue;
        };
        let first = at + b.offset;
        let (a, z) = (lo.max(first), hi.min(first.saturating_add(r.size)));
        if a < z {
            g(r.base + (a - first), r.base + (z - first));
        }
    }
}

/// The arena's bytes `[lo, hi)` the SDRAM the DSPs' window shows lies at (none without an SDRAM in the arena).
pub(super) fn window_range(f: &Fab) -> (u64, u64) {
    f.code.place(f.ids.sdram).map_or((0, 0), |(at, _)| {
        let lo = u64::from(at) + u64::from(SDRAM_WINDOW_AT);
        (lo, lo + u64::from(SDRAM_WINDOW_BYTES))
    })
}

/// The TLB's entry for the page of `va`, whose read and write go to the pages `read` and `write` (the MMU's answers):
/// plain memory of the arena, whole in its region, for reads; for writes too where the region is writable RAM with no
/// device and nothing watches the page (the stores watch the pages that hold code). Whether the entry writes into the
/// SDRAM the DSPs' window shows (a lead run's may not, `lead`); `None` where no entry is made (a device, a hole, an
/// address the MMU refuses): the entry there stays as it was.
pub(super) fn fill(
    f: &Fab,
    tlb: &mut [TlbEntry],
    va: u32,
    read: Option<u32>,
    write: Option<u32>,
    st: &mut XStats,
) -> Option<bool> {
    const SIZE: u32 = 1 << PAGE;
    let page = va & !(SIZE - 1);
    let entry = || {
        let pa = read? & !(SIZE - 1);
        let r = f.view.region(f.view.region_at(pa)?).copied()?;
        let plain = r.kind != kind::MMIO
            && r.kind != kind::UNMAPPED
            && r.alias_delta == 0
            && r.accepts(Width::W8)
            && r.accepts(Width::W16)
            && r.accepts(Width::W32);
        let whole = u64::from(pa) + u64::from(SIZE) <= u64::from(r.base) + u64::from(r.size);
        let b = r.backing.filter(|_| plain && whole && pa >= r.base)?;
        let off = b.offset.wrapping_add(pa - r.base);
        let at = f.code.place(b.store)?.0 + off;
        let watched = f.stores.watches(b.store).iter().any(|&(o, l)| {
            u64::from(o) < u64::from(off) + u64::from(SIZE) && u64::from(off) < u64::from(o) + u64::from(l)
        });
        let writable = write.is_some_and(|w| w & !(SIZE - 1) == pa)
            && r.writable
            && r.kind == kind::RAM
            && r.dev.is_none()
            && !r.notify
            && !watched
            && f.stores.dirty(b.store).is_none();
        let window = b.store == f.ids.sdram && off.wrapping_sub(SDRAM_WINDOW_AT) < SDRAM_WINDOW_BYTES;
        Some((at, writable, writable && window))
    };
    let Some((at, writable, window)) = entry() else {
        st.unmapped += 1;
        return None;
    };
    tlb[tlb_index(va)] = TlbEntry {
        read: u64::from(page),
        write: if writable { u64::from(page) } else { TlbEntry::NONE },
        addend: u64::from(at).wrapping_sub(u64::from(page)),
    };
    st.fills += 1;
    st.read_only += u64::from(!writable);
    Some(window)
}
