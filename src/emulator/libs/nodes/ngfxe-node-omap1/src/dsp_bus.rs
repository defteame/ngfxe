// SPDX-License-Identifier: MPL-2.0

//! The DSP's bus \[C:doc: SPRS197 §3.3.3 and tables 3-7 to 3-13; SPRU890A chapters 6, 9 and 10\].
//!
//! **Memory**, by the program's byte address. The first 160 KiB are the subsystem's dual-access and single-access RAMs,
//! which the MPU reaches through its port. The last 32 KiB are the boot ROM while the core's `MPNMC` is 0, of which the
//! words are known that the phones' programs read ([`ngfxe_ip_omap::omap1::dsp::rom`]).
//! Everything between leaves the subsystem through the DSP's memory management unit, which the MPU programs, into the
//! chip's map; where that is a memory of the chip the access is made, a device's register is refused.
//!
//! **Byte order.** The subsystem's RAM holds the DSP's words most significant byte first, whatever the MPU's port does:
//! the MPU's halfword at the same place is the DSP's word, or that with its bytes exchanged, as the port's register says
//! ([`crate::dsp::State::swapped`], `Fab::dsp_window`). The other stores hold the bytes as the MPU sees them, and the
//! traffic controller's `ENDIANISM` says how a word of the DSP's lies there ([`Order`]). An instruction fetch leaves
//! the subsystem as 32 bits.
//!
//! **The DMA** moves its elements over the same memory and ports (`Fab::dsp_element`), each address at the port it
//! belongs to; those that lie one behind the other in plain memory go together (`Fab::dsp_row`).
//!
//! **Ports.** A block of the DSP's own is a model of [`crate::dsp::Side`]. The clock manager and the serial ports are
//! the chip's one block, reached through the MPU's window on the same registers. The mailboxes have a side for each
//! processor. The rest is kept or logged (known limitations, `ngfxe-node-omap1::dsp-ports`).

use alloc::collections::BTreeSet;
use core::hint::black_box;
use core::sync::atomic::{Ordering, compiler_fence};

use ngfxe_cpu_c55x::copr::{CoprOp, CoprResult, Shape};
use ngfxe_cpu_c55x::{BusError, BusFault, C55xBus, CoreFacts, LineFall, Mode, VectorSlot};
use ngfxe_emu_bus::Device;
use ngfxe_emu_core::{Access, AccessAttrs, AccessCtx, AccessKind, AddrSpace, Effects, Origin, StoreId, Stream, Width};
use ngfxe_ip_omap::omap1::dsp::dma::{Burst, Element, Place, Port};
use ngfxe_ip_omap::omap1::dsp::{port, rom};
use ngfxe_ip_omap::omap1::latches::ENDIANISM;
use ngfxe_ip_omap::omap1::mailbox::Mailbox;
use ngfxe_ip_tiku::hwe::{self, Flow};

use crate::dsp::{CPU_DOMAIN, DOMAINS, Side};
use crate::dsp_run::Core;
use crate::fabric::Fab;
use crate::map::{DSP_CLKM, DSP_MEMORY, MEMORIES, TRAFFIC};

/// The subsystem's RAM: the dual-access 64 KiB and the single-access 96 KiB behind them.
pub const RAM: u32 = 160 << 10;
/// The dual-access part.
const DARAM: u32 = 64 << 10;
/// Where the boot ROM starts.
pub const ROM: u32 = rom::FIRST << 1;
/// The MPU's window on the DSP's ports, two bytes a port.
const WINDOW: u32 = 0xE100_0000;
/// A page of [`Pages`].
const PAGE: u32 = 1 << 12;
/// The most bytes of the DMA's that move in one go.
pub(crate) const ROW: usize = 512;

/// How the traffic controller lays the bytes of the DSP's words into the MPU's memory \[C:doc: SPRU890A tables 87 and
/// 88\].
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Order {
    /// No conversion: a halfword, and a word of an access of 32 bits, has the MPU's value.
    Values,
    /// The bytes and the halfwords exchanged: each byte at its own address.
    Bytes,
    /// The halfwords exchanged: each halfword at its own address, with the MPU's value.
    Halfwords,
}

impl Order {
    /// The order `ENDIANISM` gives.
    #[must_use]
    pub const fn of(endianism: u32) -> Order {
        match endianism & 3 {
            1 => Order::Bytes,
            3 => Order::Halfwords,
            _ => Order::Values,
        }
    }

    /// What the address of a byte of the DSP's word is exclusive-ored with. An access of 32 bits is made here as two
    /// of 16, so with no conversion its halfwords are not exchanged \[S\].
    const fn data(self) -> u32 {
        match self {
            Order::Bytes => 0,
            Order::Values | Order::Halfwords => 1,
        }
    }

    /// The same for an instruction's byte.
    const fn fetch(self) -> u32 {
        match self {
            Order::Values => 3,
            Order::Bytes => 0,
            Order::Halfwords => 1,
        }
    }
}

/// Where the DSP's pages outside the subsystem lie, as last looked up: no state, dropped where the management unit's
/// entries change.
#[derive(Clone, Debug)]
pub struct Pages {
    pages: [Page; 64],
    /// The order the traffic controller lays bytes in.
    order: Order,
}

impl Pages {
    /// The pages are looked up anew, the order kept.
    pub(crate) fn forgets(&mut self) {
        self.pages = [NONE; 64];
    }
}

/// A page: the DSP's page number above the write's bit, its store and the offset there.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Page {
    page: u32,
    store: StoreId,
    offset: u32,
}

/// No page.
const NONE: Page = Page {
    page: u32::MAX,
    store: StoreId(0),
    offset: 0,
};

impl Default for Pages {
    fn default() -> Pages {
        Pages {
            pages: [NONE; 64],
            order: Order::Values,
        }
    }
}

impl Fab {
    /// What the MPU changed of the DSP's memory since the DSP last ran, seen by its core: words of the subsystem's RAM
    /// it wrote; the management unit's entries and the traffic controller's order.
    pub(crate) fn dsp_sees(&mut self, core: &mut Core) {
        let order = Order::of(self.d.kept[TRAFFIC].get(ENDIANISM));
        if self.d.side.mmu.take_changed() || order != self.places.order {
            self.places = Pages {
                order,
                ..Pages::default()
            };
            core.flush_code();
            self.rows_forget();
        }
        self.dsp_sees_dma(core);
        let Some(map) = self.stores.dirty_mut(self.dsp_ram) else {
            return;
        };
        let bytes = 1 << map.shift();
        let mut any = false;
        for c in map.chunks() {
            let lo = c as u32 * bytes;
            core.invalidate(lo, lo + bytes);
            any = true;
        }
        if any {
            map.clear();
        }
    }

    /// What the DSP's own DMA wrote into the subsystem's RAM, seen by its core: that RAM has no cache before it, so the
    /// core fetches the new bytes at once.
    pub(crate) fn dsp_sees_dma(&mut self, core: &mut Core) {
        for (lo, hi) in self.dsp_dma_wrote.drain(..) {
            core.invalidate(lo, hi);
        }
    }

    /// The MPU's port exchanges the bytes of the subsystem's RAM's halfwords or not, as its register `ctrl` says: the
    /// DSP's words stay what they are, the MPU sees them the other way.
    pub(crate) fn dsp_port_order(&mut self, ctrl: u32) {
        // `BYTE_SWAP`: 10 all accesses, 11 the memory's alone [C:doc: SPRU890A table 90]
        self.d.side.s.swapped = ctrl >> 17 & 1 != 0;
        self.dsp_window();
    }

    /// The MPU's window on the subsystem's RAM reads its bytes as they lie, or each halfword with its value, as the
    /// port is set. Wiring, not state: said again after a load.
    pub(crate) fn dsp_window(&mut self) {
        let layout = (!self.d.side.s.swapped).then_some(ngfxe_emu_bus::Order::Be16);
        let Some(i) = self.view.region_at(MEMORIES[DSP_MEMORY].base) else {
            return;
        };
        if self.view.region(i).is_some_and(|r| r.layout != layout)
            && let Some(r) = self.view.region_mut(i)
        {
            r.layout = layout;
        }
    }

    /// Where the DSP's byte `at` outside the subsystem lies: its store and the offset there.
    fn dsp_outside(&mut self, at: u32, write: bool) -> Result<(StoreId, u32), Missed> {
        let page = ((at / PAGE) << 1) | u32::from(write);
        let n = (page % 64) as usize;
        let known = self.places.pages[n];
        if known.page == page {
            return Ok((known.store, known.offset + at % PAGE));
        }
        let (pa, last) = self.d.side.mmu.translate(at, write).map_err(Missed::Fault)?;
        let region = self.view.region_at(pa).and_then(|i| self.view.region(i));
        let Some((r, b)) = region.and_then(|r| Some((r, r.backing?))) else {
            return Err(Missed::Nothing);
        };
        let offset = b.offset + (pa - r.base);
        // the page whole behind one entry and in one memory is kept
        let (first, to_end) = (at % PAGE, PAGE - 1 - at % PAGE);
        let whole = at + to_end <= last
            && self.d.side.mmu.translate(at - first, write).ok().map(|x| x.0) == Some(pa.wrapping_sub(first))
            && pa.wrapping_sub(first) >= r.base
            && u64::from(pa) + u64::from(to_end) < u64::from(r.base) + u64::from(r.size);
        if whole {
            self.places.pages[n] = Page {
                page,
                store: b.store,
                offset: offset - first,
            };
        }
        if self.log.is_some() {
            let end = if whole { offset + to_end } else { offset | 1 };
            self.page_here(b.store, offset, at);
            self.page_here(b.store, if whole { offset - first } else { offset }, at);
            self.page_here(b.store, end, at);
        }
        Ok((b.store, offset))
    }

    /// The places ([`crate::ahead::place`]) of the pages outside the subsystem that have the DSP's code `spans`.
    pub(crate) fn code_pages(&mut self, spans: &[(u32, u32)]) -> BTreeSet<u32> {
        let x = self.places.order.fetch();
        let mut pages = BTreeSet::new();
        for &(lo, hi) in spans {
            let mut at = lo;
            while at < hi {
                if at >= RAM
                    && !self.dsp_rom(at)
                    && let Ok((store, from)) = self.dsp_outside(at ^ x, false)
                {
                    pages.insert(crate::ahead::place(store, from / PAGE * PAGE));
                }
                at = (at / PAGE + 1) * PAGE;
            }
        }
        pages
    }

    /// Where the DSP's byte `at` outside the subsystem lies, if its page is one memory's whole.
    pub(crate) fn dsp_page(&mut self, at: u32, write: bool) -> Option<(StoreId, u32)> {
        if self.dsp_rom(at) {
            return None;
        }
        let place = self.dsp_outside(at, write).ok()?;
        self.dsp_page_known(at, write).then_some(place)
    }

    /// Whether the page of the DSP's byte `at` is one that [`Fab::dsp_outside`] found to lie whole behind one entry and
    /// in one memory.
    fn dsp_page_known(&self, at: u32, write: bool) -> bool {
        let page = ((at / PAGE) << 1) | u32::from(write);
        self.places.pages[(page % 64) as usize].page == page
    }

    /// Whether the DSP's word at `word` outside the subsystem's RAM is a memory's that takes a write at once, without a
    /// fault or a hole. Nothing is done.
    #[cfg(mpu_xlat)]
    pub(crate) fn dsp_takes(&mut self, word: u32) -> bool {
        let b = word << 1;
        b >= RAM
            && !self.dsp_rom(b)
            && self
                .dsp_outside(b, true)
                .is_ok_and(|(store, at)| !self.rows_meet(store, at, true))
    }

    /// The DSP's word at `word` outside the subsystem's RAM where a read only answers: a memory's, or one of the boot
    /// ROM's that is known. `None` with nothing done for a fault, a hole and a word that is not known, of which the
    /// interpreter's read tells.
    #[cfg(mpu_xlat)]
    pub(crate) fn dsp_gives(&mut self, word: u32) -> Option<u16> {
        let b = word << 1;
        if b < RAM {
            return None;
        }
        if self.dsp_rom(b) {
            return self.rom.word(word);
        }
        let (store, at) = self.dsp_outside(b, false).ok()?;
        if self.rows_meet(store, at, false) {
            return None;
        }
        if self.log.is_some() {
            self.note_read(store, at);
        }
        self.dsp_stored(store, at, self.places.order.data())
    }

    /// The DSP's word at `at` in `store`, its bytes exchanged where `x` is not 0.
    #[inline]
    fn dsp_stored(&self, store: StoreId, at: u32, x: u32) -> Option<u16> {
        let at = at as usize;
        match self.stores.bytes(store).get(at..at + 2) {
            Some(&[a, b]) if x == 0 => Some(u16::from_be_bytes([a, b])),
            Some(&[a, b]) => Some(u16::from_le_bytes([a, b])),
            _ => None,
        }
    }

    /// Where the DSP's word at byte `b` lies, and what exchanges its bytes.
    fn dsp_word(&mut self, b: u32, write: bool) -> Result<(StoreId, u32, u32), BusFault> {
        if b < RAM {
            return Ok((self.dsp_ram, b, 0));
        }
        if self.dsp_rom(b) {
            return Err(BusFault::Unmapped);
        }
        match self.dsp_outside(b, write) {
            Ok((store, at)) => Ok((store, at, self.places.order.data())),
            Err(Missed::Nothing) => Err(BusFault::Unmapped),
            Err(Missed::Fault(cause)) => {
                if self.halts() {
                    return Err(BusFault::Stall);
                }
                self.d.side.mmu.faults(b, cause, &mut self.cx.fx);
                self.cx.fx.touch();
                self.drain();
                Err(BusFault::Stall)
            }
        }
    }

    /// Whether the DSP's byte `b` is the boot ROM's.
    pub(crate) const fn dsp_rom(&self, b: u32) -> bool {
        b >= ROM && self.dsp_has_rom
    }

    /// The boot ROM's word at `word`: `None` where the address is not the ROM's, or the word is not known, which the
    /// report counts and the log tells. The DSP then has the answer of an address with nothing behind it, never a value.
    #[cold]
    fn dsp_rom_word(&mut self, word: u32) -> Option<u16> {
        if !self.dsp_rom(word << 1) {
            return None;
        }
        let known = self.rom.word(word);
        if known.is_none() && !self.halts() {
            let s = &mut self.d.side.s;
            s.rom_gaps = s.rom_gaps.wrapping_add(1);
            let n = s.rom_gaps;
            if n == 1 || self.prints {
                self.cx.fx.print(
                    Stream::Stderr,
                    format_args!("dsp       reads its boot ROM at word 0x{word:06X}, which is not known ({n} so far)"),
                );
            }
        }
        known
    }

    /// The boot ROM is in the DSP's map or not, as `MPNMC` of its core says \[C:doc: SPRU371F §2.10.4.7\].
    pub(crate) fn dsp_rom_mode(&mut self, core: &mut Core) {
        let has = !core.mode(Mode::Mpnmc);
        if has != self.dsp_has_rom {
            self.rows_forget();
            self.dsp_has_rom = has;
            core.invalidate(ROM, ROM + 2 * rom::WORDS);
        }
    }

    /// The context of the DSP's access by the bundle at `pc`.
    const fn dsp_ac(&self, pc: u32) -> AccessCtx {
        AccessCtx {
            master: crate::masters::DSP,
            origin: Origin { pc, lr: 0, mode: 0 },
            attrs: AccessAttrs::CPU,
            time: self.d.side.at,
        }
    }

    /// A word at `port`, read, or `value` written.
    pub(crate) fn dsp_port(&mut self, port: u16, value: Option<u16>, pc: u32) -> u16 {
        self.words_first();
        self.rows_first();
        if self.log.is_some() && crate::ahead::shares(port) {
            return self.port_noted(port, value, pc);
        }
        self.port_access(port, value, pc)
    }

    /// The access itself.
    pub(crate) fn port_access(&mut self, port: u16, value: Option<u16>, pc: u32) -> u16 {
        let window = port & !(port::WINDOW - 1);
        if window != port::DMA {
            // the core returns after this bundle: a line or a due may have moved
            self.cx.fx.touch();
        }
        let ac = self.dsp_ac(pc);
        let kind = if value.is_some() {
            AccessKind::Write
        } else {
            AccessKind::Read
        };
        let word = u32::from(port % port::WINDOW);
        // two bytes of offset a word; four where the registers are kept
        let near = Access::new(&ac, AddrSpace::Io, 2 * word, Width::W16, kind);
        let wide = Access::new(&ac, AddrSpace::Io, 4 * word, Width::W16, kind);
        let (side, fx) = (&mut self.d.side, &mut self.cx.fx);
        macro_rules! at {
            ($m:expr, $a:expr) => {
                match value {
                    Some(v) => {
                        Device::write($m, $a, u32::from(v), fx);
                        v
                    }
                    None => Device::read($m, $a, fx) as u16,
                }
            };
        }
        match window {
            port::BRIDGE => match (word, value) {
                (0, Some(v)) => side.s.bridge = v,
                (0, None) => return side.s.bridge,
                (1, Some(v)) => side.s.icr = v & DOMAINS,
                (1, None) => return side.s.icr,
                (2, None) => return side.s.istr,
                (2, Some(_)) => fx.count_ro_write(),
                _ => fx.count_unknown(value.is_some()),
            },
            port::EMIF => return at!(&mut side.kept[0], &wide),
            port::ICACHE => return at!(&mut side.kept[1], &wide),
            port::INTERFACE => return at!(&mut side.kept[2], &wide),
            port::UART_SWITCH => return at!(&mut side.kept[3], &wide),
            p if port::TIMERS.contains(&p) => {
                let n = port::TIMERS.iter().position(|t| *t == p).unwrap_or(0);
                return at!(&mut side.timers[n], &near);
            }
            port::WATCHDOG => return at!(&mut side.watchdog, &near),
            port::LEVEL2 => return at!(&mut side.level2, &near),
            port::DMA => {
                // the phones' coders lay a channel's registers one by one, 150,000 a second, before they turn it on:
                // such an access leaves nothing for the node, and the core goes on. An event that came between two
                // runs waits for the first stop, which stays where it is
                let nothing = |side: &Side, fx: &Effects| side.asks == 0 && side.dma.off(word) && !fx.is_live();
                let before = nothing(side, fx);
                let v = at!(&mut side.dma, &near);
                if !(self.quiet && before && nothing(side, fx)) {
                    self.late_rows.look();
                    fx.touch();
                }
                return v;
            }
            port::MAILBOX => {
                let Some((n, part)) = Mailbox::place(2 * word) else {
                    fx.count_unknown(value.is_some());
                    return 0;
                };
                match value {
                    Some(v) => self.d.mailbox.dsp_write(n, part, v, fx),
                    None => return self.d.mailbox.dsp_read(n, part, fx),
                }
            }
            port::CLOCKS | 0x8C00 | 0x9000 | 0x9400 | 0xB800 => {
                let pa = WINDOW + 2 * u32::from(port);
                return self.on_bus(|bus| match value {
                    Some(v) => {
                        bus.write16(&ac, pa, v);
                        v
                    }
                    None => bus.read16(&ac, pa),
                });
            }
            _ => {
                side.ports.note(port, value.is_some(), pc);
                fx.count_unknown(value.is_some());
            }
        }
        0
    }
}

impl Fab {
    /// The word of the DMA's at `p`; `None` where the port has none.
    fn dma_read(&mut self, p: Place) -> Option<u16> {
        match p.port {
            Port::Peripheral => Some(self.dsp_port((p.at >> 1) as u16, None, 0)),
            port if holds(port, p.at) => C55xBus::read(self, p.at >> 1, Origin::default()).ok(),
            _ => None,
        }
    }

    /// `v` to the word at `p`. Whether the port has it.
    fn dma_write(&mut self, p: Place, v: u16) -> bool {
        match p.port {
            Port::Peripheral => {
                self.dsp_port((p.at >> 1) as u16, Some(v), 0);
                true
            }
            port if holds(port, p.at) => {
                if p.at < RAM {
                    let lo = p.at & !1;
                    self.dma_wrote(lo, lo + 2);
                }
                C55xBus::write(self, p.at >> 1, v, Origin::default()).is_ok()
            }
            _ => false,
        }
    }

    /// The next elements of `b` moved in one go, where they lie one behind the other in plain memory at both ends: the
    /// same words, marks and order as one by one ([`Fab::dsp_element`]). How many; 0, and nothing done, where the next
    /// one is to go by itself.
    pub(crate) fn dsp_row(&mut self, b: &Burst) -> u16 {
        let (e, size) = (b.element(), u32::from(b.element().width.bytes()));
        let most = b.row().min((ROW as u32 / size) as u16);
        if most < 2 || size < 2 || (e.from.at | e.to.at) & 1 != 0 {
            return 0;
        }
        // to the end of a page of the memory outside
        let left = |p: Place| {
            if p.at < RAM {
                u32::from(most)
            } else {
                (PAGE - p.at % PAGE) / size
            }
        };
        let n = u32::from(most).min(left(e.from)).min(left(e.to));
        let len = n * size;
        let words = e.to.at >> 1..(e.to.at + len) >> 1;
        if n < 2 || self.late.sends_of(&words) {
            return 0;
        }
        let (Some((from, a, x)), Some((to, b, y))) = (self.dma_row(e.from, len, false), self.dma_row(e.to, len, true))
        else {
            return 0;
        };
        let len = len as usize;
        if from == to && a < b + len && b < a + len {
            // each element may read what the one before wrote
            return 0;
        }
        let mut row = [0; ROW];
        let row = &mut row[..len];
        if self.log.is_some() {
            self.note_reads(from, a as u32, len);
        }
        match self.stores.bytes(from).get(a..a + len) {
            Some(bytes) => row.copy_from_slice(bytes),
            None => return 0,
        }
        if (x == 0) != (y == 0) {
            for [high, low] in row.as_chunks_mut::<2>().0 {
                core::mem::swap(high, low);
            }
        }
        if self.log.is_some() {
            self.note_writes(to, b as u32, row);
        }
        match self.stores.bytes_mut(to).get_mut(b..b + len) {
            Some(bytes) => bytes.copy_from_slice(row),
            None => return 0,
        }
        if to == self.dsp_ram {
            self.dma_wrote(e.to.at, e.to.at + len as u32);
        } else {
            self.stores.mark_dirty(to, b as u32, len as u32);
        }
        n as u16
    }

    /// Where the DMA's `len` bytes from `p` on lie together, and what exchanges their bytes; `None` where a word of them
    /// has no plain memory, or may have another place.
    fn dma_row(&mut self, p: Place, len: u32, write: bool) -> Option<(StoreId, usize, u32)> {
        let last = p.at + len - 1;
        if !holds(p.port, p.at) || !holds(p.port, last) || self.dsp_rom(last) {
            return None;
        }
        if p.at < RAM {
            return Some((self.dsp_ram, p.at as usize, 0));
        }
        let (store, at) = self.dsp_outside(p.at, write).ok()?;
        self.dsp_page_known(p.at, write)
            .then(|| (store, at as usize, self.places.order.data()))
    }

    /// The DMA wrote the subsystem's RAM from `lo` to `hi`.
    fn dma_wrote(&mut self, lo: u32, hi: u32) {
        match self.dsp_dma_wrote.last_mut() {
            Some(last) if last.1 == lo => last.1 = hi,
            _ => self.dsp_dma_wrote.push((lo, hi)),
        }
    }

    /// An element of the DMA's moved. Whether both ports had it: a time-out where not.
    pub(crate) fn dsp_element(&mut self, e: Element) -> bool {
        let second = |p: Place| Place { at: p.at + 2, ..p };
        match e.width {
            Width::W8 => {
                if e.from.port == Port::Peripheral || e.to.port == Port::Peripheral {
                    // TI has no bytes at the peripherals
                    return false;
                }
                // the byte at a word's own address is its upper half
                let (Some(from), Some(to)) = (self.dma_read(e.from), self.dma_read(e.to)) else {
                    return false;
                };
                let byte = if e.from.at & 1 == 0 { from >> 8 } else { from & 0xFF };
                let word = if e.to.at & 1 == 0 {
                    to & 0xFF | byte << 8
                } else {
                    to & 0xFF00 | byte
                };
                self.dma_write(e.to, word)
            }
            Width::W16 => self.dma_read(e.from).is_some_and(|v| self.dma_write(e.to, v)),
            Width::W32 => {
                let (Some(high), Some(low)) = (self.dma_read(e.from), self.dma_read(second(e.from))) else {
                    return false;
                };
                self.dma_write(e.to, high) && self.dma_write(second(e.to), low)
            }
        }
    }
}

/// Whether the byte `at` of the DSP's memory lies behind `port`.
pub(crate) const fn holds(port: Port, at: u32) -> bool {
    match port {
        Port::Daram => at < DARAM,
        Port::Saram => at >= DARAM && at < RAM,
        Port::Emif => at >= RAM,
        Port::Peripheral | Port::Reserved => false,
    }
}

/// Why an address outside the subsystem has no place.
enum Missed {
    /// The management unit's cause.
    Fault(u16),
    /// No memory of the chip is behind it.
    Nothing,
}

impl C55xBus for Fab {
    /// A vector's bytes 4 to 7 hold an instruction the phones' operating system runs: each writes its interrupt's
    /// number, `MOV #n, mmap(@37h)`, which the common handlers read \[C:fw\]. An input that falls and rises again
    /// between two bundles asks again ([`LineFall`]).
    const CORE: CoreFacts = CoreFacts {
        vector_slot: VectorSlot::Executed,
        line_fall: LineFall::AtOnce,
        ..CoreFacts::REFERENCE
    };

    /// Everything outside the subsystem: the MPU writes there past the core, and the program clears its cache
    /// \[C:doc: SPRU890A §4.6.2\]. What is written into the subsystem's RAM the core is told (`Fab::dsp_sees`,
    /// `Fab::dsp_sees_dma`).
    const UNTOLD_CODE: Option<u32> = Some(RAM);

    fn fetch(&mut self, addr: u32, buf: &mut [u8]) -> usize {
        self.rows_fetched(addr & 0xFF_FFFF, (addr & 0xFF_FFFF) + buf.len() as u32);
        let mut n = 0;
        while n < buf.len() {
            let b = addr.wrapping_add(n as u32) & 0xFF_FFFF;
            // where the bytes up to `end` lie one behind the other: the first one's place without the exchange, and
            // what a byte's address is exclusive-ored with
            let (store, first, end, x) = if b < RAM {
                (self.dsp_ram, 0, RAM, 0)
            } else if self.dsp_rom(b) {
                return n;
            } else {
                let x = self.places.order.fetch();
                match self.dsp_outside(b ^ x, false) {
                    Ok((store, at)) if self.dsp_page_known(b, false) => {
                        (store, at.wrapping_sub((b ^ x) % PAGE), PAGE, x)
                    }
                    // a page in parts goes byte by byte
                    Ok((store, at)) => (store, at.wrapping_sub((b ^ x) % PAGE), b % PAGE + 1, x),
                    Err(Missed::Nothing) => return n,
                    Err(Missed::Fault(cause)) => {
                        self.dsp_missed = Some((b, cause));
                        return n;
                    }
                }
            };
            let from = if b < RAM { b } else { b % PAGE };
            if self.log.is_some() && from < end {
                let to = end.min(from + (buf.len() - n) as u32);
                self.note_fetch(store, first.wrapping_add(from), first.wrapping_add(to));
            }
            let bytes = self.stores.bytes(store);
            for (out, at) in buf[n..].iter_mut().zip(from..end) {
                let Some(&byte) = bytes.get(first.wrapping_add(at ^ x) as usize) else {
                    return n;
                };
                *out = byte;
                n += 1;
            }
        }
        self.dsp_missed = None;
        buf.len()
    }

    #[inline]
    fn read(&mut self, word: u32, _: Origin) -> Result<u16, BusFault> {
        let (store, at, x) = match self.dsp_word(word << 1, false) {
            Ok(place) => place,
            Err(fault) => return self.dsp_rom_word(word).ok_or(fault),
        };
        self.rows_before(store, at, false);
        if self.log.is_some() {
            self.note_read(store, at);
        }
        self.dsp_stored(store, at, x).ok_or(BusFault::Unmapped)
    }

    #[inline]
    fn write(&mut self, word: u32, value: u16, _: Origin) -> Result<(), BusFault> {
        if self.late.sends(word) {
            self.words_first();
        }
        let (store, at, x) = self.dsp_word(word << 1, true)?;
        self.rows_before(store, at, true);
        let raw = if x == 0 {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        };
        if self.log.is_some() {
            self.note_write(store, at, raw);
        }
        let at = at as usize;
        let Some(to) = self.stores.bytes_mut(store).get_mut(at..at + 2) else {
            return Err(BusFault::Unmapped);
        };
        to.copy_from_slice(&raw);
        if store != self.dsp_ram {
            // the MPU's translated code may lie there
            self.stores.mark_dirty(store, at as u32, 2);
        }
        Ok(())
    }

    fn io_read(&mut self, port: u16, at: Origin) -> Result<u16, BusFault> {
        Ok(self.dsp_port(port, None, at.pc))
    }

    fn io_write(&mut self, port: u16, value: u16, at: Origin) -> Result<(), BusFault> {
        self.dsp_port(port, Some(value), at.pc);
        if port & !(port::WINDOW - 1) == port::CLOCKS && self.d.kept[DSP_CLKM].take_any_written() {
            let (ckctl, idlect2) = crate::dsp::clock_registers(&self.d);
            let at = self.d.side.at;
            self.note_taken();
            self.d.side.set_clocks(ckctl, idlect2, at, &mut self.cx.fx);
            self.d.give_dsp_clocks(at);
        }
        Ok(())
    }

    fn bus_error(&mut self, e: &BusError) -> Result<(), BusFault> {
        let _ = self.halts();
        if self.prints {
            self.cx.fx.print(Stream::Stderr, format_args!("dsp       {e}"));
        }
        Ok(())
    }

    /// The core returns after this bundle, and the next one has the map it asked for (`Fab::dsp_rom_mode`).
    fn rom_mode(&mut self) {
        self.cx.fx.touch();
    }

    /// The configuration becomes the status, and the core waits if its own domain is in it \[C:doc: SPRU890A
    /// §12.3.2.2\].
    fn idle(&mut self) -> Option<bool> {
        self.words_first();
        self.rows_first();
        self.late_rows.look();
        let s = &mut self.d.side.s;
        s.istr = s.icr;
        let (whole, waits) = (s.istr == DOMAINS, s.istr & CPU_DOMAIN != 0);
        if core::mem::replace(&mut self.d.clkm.dsp_idle, whole) != whole {
            self.note_idle();
        }
        // the core returns after this bundle: an interrupt taken next ends its domain's idle
        self.cx.fx.touch();
        Some(waits)
    }

    /// TI's extensions for image and video beside the core \[C: SPRS197D §3.13; C:fw: the phone's video and picture
    /// coders use them\]: the model TIKU's A-DSP has, `ngfxe_ip_tiku::hwe`.
    ///
    /// The operands are taken one by one: the caller has just written each by itself, and two copied as one would wait
    /// for both writes to reach the cache, at every operation. The compiler would join them: behind [`black_box`] it
    /// knows neither what lies beside the words nor that nobody writes them, and [`compiler_fence`] keeps the reads
    /// apart.
    fn copr(&mut self, op: &CoprOp) -> Option<CoprResult> {
        let extensions = &mut self.d.side.hwe;
        let flow = match op.shape {
            None => {
                extensions.nop();
                return Some(CoprResult::default());
            }
            Some(Shape::Xy) => Flow::Xy,
            Some(Shape::Dual) => Flow::Dual,
            Some(Shape::Acc) => Flow::Acc,
            Some(Shape::Long) => Flow::Long,
        };
        let apart = || compiler_fence(Ordering::SeqCst);
        let acx = op.acx;
        apart();
        let acy = op.acy;
        let mem = black_box(&op.mem).each_ref().map(|word| {
            apart();
            *word
        });
        let out = extensions.run(&hwe::Op {
            code: op.code,
            flow,
            acx,
            acy,
            mem,
        });
        Some(CoprResult {
            acx: out.acx,
            acy: out.acy,
        })
    }

    /// With the management unit on, an entry may be missing.
    fn may_stall(&mut self) -> bool {
        self.d.side.mmu.on()
    }

    fn entry_may_stall(&mut self) -> bool {
        self.d.side.mmu.on()
    }
}
