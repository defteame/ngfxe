// SPDX-License-Identifier: MPL-2.0

//! The front end's view of the machine at translation, and its copies' source (`NodeSrc`); the soft TLB's fills; the
//! memory reads and writes of the journal's undo and the lockstep's comparison.

use super::*;

/// The front end's view of the machine at translation, and its copies' source.
pub(super) struct NodeSrc<'a> {
    pub(super) f: &'a Fab,
    /// The waiting loop's stops' keys.
    pub(super) stops: &'a [u32],
}

impl NodeSrc<'_> {
    /// Region `i` as an executable window, if it is one: plain memory of the arena, not the boot ROM, in a store whose
    /// every write reaches the code pages.
    fn region_window(&self, i: u8) -> Option<(Window, ngfxe_emu_bus::Region)> {
        let r = *self.f.view.region(i)?;
        if !r.exec_ok || r.kind == kind::MMIO || r.notify || r.alias_delta != 0 || in_rom(r.base) {
            return None;
        }
        let b = r.backing?;
        self.f.stores.arena_of(b.store)?;
        if !self.reported(b.store) {
            return None;
        }
        Some((
            Window {
                base: r.base,
                end: r.base.saturating_add(r.size),
                ws: [r.ws[0][0], r.ws[0][1], r.ws[1][0], r.ws[1][1]],
            },
            r,
        ))
    }

    /// Whether every write that can change `store` reaches the core's code pages (`CodeReach::ok`): code and literals
    /// read from it may be kept.
    fn reported(&self, store: StoreId) -> bool {
        self.f.code.ok.get(usize::from(store.0)).copied().unwrap_or(false)
    }

    /// `N` bytes of code at `pc` (its region's backing), memory order.
    fn bytes<const N: usize>(&self, pc: u32) -> Option<[u8; N]> {
        let i = self.f.view.fetch_region(pc)?;
        let r = self.f.view.region(i)?;
        let b = r.backing?;
        let off = b.offset.wrapping_add(pc.wrapping_sub(r.base)) as usize;
        self.f.stores.bytes(b.store).get(off..off + N)?.try_into().ok()
    }
}

impl Src for NodeSrc<'_> {
    fn code32(&self, pc: u32) -> u32 {
        self.bytes::<4>(pc).map_or(0, u32::from_be_bytes)
    }

    fn code16(&self, pc: u32) -> u16 {
        self.bytes::<2>(pc).map_or(0, u16::from_be_bytes)
    }

    fn window(&self, pc: u32) -> Option<Window> {
        if in_rom(pc) {
            return None;
        }
        let i = self.f.view.fetch_region(pc)?;
        self.region_window(i).map(|w| w.0)
    }

    fn windows(&self) -> Vec<Window> {
        (0..self.f.view.regions().len() as u8)
            .filter_map(|i| self.region_window(i).map(|w| w.0))
            .collect()
    }

    fn ok(&self, pc: u32) -> bool {
        self.f.obs.poll.counts_only(pc) && !self.f.panic.at(pc) && !in_rom(pc)
    }

    fn stop(&self, pc: u32, thumb: bool) -> bool {
        self.stops.contains(&(pc | u32::from(thumb)))
    }

    fn literal(&self, a: u32) -> Option<u32> {
        if a & 3 != 0 {
            return None;
        }
        let i = self.f.view.region_at(a)?;
        let r = self.f.view.region(i)?;
        if r.kind == kind::MMIO
            || r.kind == kind::UNMAPPED
            || r.dev.is_some()
            || r.alias_delta != 0
            || r.notify
            || !r.accepts(Width::W32)
        {
            return None;
        }
        let b = r.backing?;
        self.f.stores.arena_of(b.store)?;
        if !self.reported(b.store) {
            return None;
        }
        let off = b.offset.wrapping_add(a.wrapping_sub(r.base)) as usize;
        let s = self.f.stores.bytes(b.store).get(off..off + 4)?;
        Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
}

impl Copier for NodeSrc<'_> {
    fn page(&self, a: u32) -> Option<CodePage> {
        let base = a & !(CODE_PAGE - 1);
        let i = self.f.view.fetch_region(base)?;
        let (w, r) = self.region_window(i)?;
        if !w.holds(base, CODE_PAGE) {
            return ngfxe_xlat_arm::copies::page_of(self, a);
        }
        let b = r.backing?;
        let off = b.offset.wrapping_add(base.wrapping_sub(r.base)) as usize;
        let src = self.f.stores.bytes(b.store).get(off..off + CODE_PAGE as usize)?;
        // each halfword's `ok`: the poll detector's answers for the page at once, less the panic landmarks and the boot
        // ROM (halfword by halfword only where the page meets the ROM)
        let mut ok = self.f.obs.poll.counts_only_page(base);
        let p = &self.f.panic;
        for va in [p.assert_va, p.reset_va] {
            // (an odd landmark is no halfword's: `Panic::at` never meets it)
            if va != 0 && va & 1 == 0 && va & !(CODE_PAGE - 1) == base {
                let i = ((va - base) / 2) as usize;
                ok[i / 64] &= !(1 << (i % 64));
            }
        }
        let rom = crate::bootrom::BASE..crate::bootrom::BASE + crate::bootrom::SIZE;
        if base < rom.end && rom.start < base + CODE_PAGE {
            for i in 0..(CODE_PAGE / 2) as usize {
                if in_rom(base + 2 * i as u32) {
                    ok[i / 64] &= !(1 << (i % 64));
                }
            }
        }
        debug_assert!(
            (0..CODE_PAGE / 2).all(|i| (ok[(i / 64) as usize] >> (i % 64) & 1 != 0) == self.ok(base + 2 * i)),
            "a page's answers are each halfword's"
        );
        Some(CodePage {
            base,
            bytes: Box::from(src),
            ok,
        })
    }

    fn stops(&self) -> Vec<u32> {
        self.stops.to_vec()
    }
}

/// Memory's value of `w` bytes at `a` (plain memory of a store), counted nowhere.
pub(super) fn get(f: &Fab, a: u32, w: u8) -> Option<u32> {
    let r = f.view.region(f.view.region_at(a)?)?;
    let b = r.backing?;
    let off = b.offset.wrapping_add(a.wrapping_sub(r.base)) as usize;
    let s = f.stores.bytes(b.store).get(off..off + usize::from(w))?;
    Some(s.iter().fold(0u32, |v, &x| (v << 8) | u32::from(x)))
}

/// Memory's `w` bytes at `a` set to `v` (a check's undo), with no mark and no watch.
pub(super) fn put(f: &mut Fab, a: u32, w: u8, v: u32) {
    let Some(r) = f.view.region_at(a).and_then(|i| f.view.region(i)).copied() else {
        return;
    };
    let Some(b) = r.backing else { return };
    let off = b.offset.wrapping_add(a.wrapping_sub(r.base)) as usize;
    let be = v.to_be_bytes();
    if let Some(d) = f.stores.bytes_mut(b.store).get_mut(off..off + usize::from(w)) {
        d.copy_from_slice(&be[4 - usize::from(w)..]);
    }
}

/// The TLB's entry for the page of `va` filled from the view: plain memory of the arena, whole in its region, for
/// reads; for writes too where the region is writable RAM with no device and no `notify`, its store keeps no dirty map
/// and no watch over the page, and the page holds no code (`code`: the core's code pages mark it). A page of a bank the
/// MCU holds (`crate::fabric`'s `held`) is such memory; the DSP may execute there, so its write entry is noted in
/// `held`, and the DSP is owed the page's code after each run ([`Fab::owe_dsp_code`]).
pub(super) fn fill(f: &Fab, code: bool, tlb: &mut [TlbEntry], va: u32, st: &mut XStats, held: &mut HeldPages) {
    let page = va & !((1 << PAGE) - 1);
    let refuse = |st: &mut XStats| st.unmapped += 1;
    let Some(r) = f.view.region_at(va).and_then(|i| f.view.region(i)).copied() else {
        return refuse(st);
    };
    let own = f
        .held_banks()
        .and_then(|_| f.held_at(page))
        .is_some_and(|(s, o)| f.held_at(page + (1 << PAGE) - 1) == Some((s, o + (1 << PAGE) - 1)));
    let plain = (own || r.kind != kind::MMIO)
        && r.kind != kind::UNMAPPED
        && r.alias_delta == 0
        && r.accepts(Width::W8)
        && r.accepts(Width::W16)
        && r.accepts(Width::W32);
    let whole = page >= r.base && u64::from(page) + (1 << PAGE) <= u64::from(r.base) + u64::from(r.size);
    let Some(b) = r.backing.filter(|_| plain && whole) else {
        return refuse(st);
    };
    let Some(at) = f
        .stores
        .arena_of(b.store)
        .and_then(|a| a.parts.iter().find(|p| p.0 == b.store))
        .map(|p| p.1)
    else {
        return refuse(st);
    };
    let off = b.offset.wrapping_add(page - r.base);
    let phys = at as u64 + u64::from(off);
    let watched = f
        .stores
        .watches(b.store)
        .iter()
        .any(|&(o, l)| u64::from(o) < u64::from(off) + (1 << PAGE) && u64::from(off) < u64::from(o) + u64::from(l));
    let writable = r.writable
        && (own || r.kind == kind::RAM && r.dev.is_none() && !watched)
        && !r.notify
        && f.stores.dirty(b.store).is_none()
        && !code;
    tlb[tlb_index(va)] = TlbEntry {
        read: u64::from(page),
        write: if writable { u64::from(page) } else { TlbEntry::NONE },
        addend: phys.wrapping_sub(u64::from(page)),
    };
    if own && writable {
        held.note(b.store, off);
    }
    st.fills += 1;
}
