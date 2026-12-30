// SPDX-License-Identifier: MPL-2.0

//! The system DMA at [`BASE`]: nine channels and the LCD's own \[C:doc: SPRU674\].
//!
//! A channel copies a block of frames of elements. Its programming registers are taken when it is enabled and, with
//! `AUTO_INIT`, again at each block's end (at once with `REPEAT` or `END_PROG`, else when `END_PROG` is written).
//! Without a request line it runs through its frames; with one (`SYNC`), each request moves an element or, with `FS`,
//! a frame. A channel keeps one request; another that comes before it is served is dropped and `CSR` says so. It keeps
//! one, too, while it is off, for the next time it is enabled: Symbian's MicroWire driver writes a first transfer's
//! first word itself and leaves every later one to the channel, enabled after the port last asked \[C:fw\]. TI only
//! says to enable a channel before its request. A block can take its request back ([`Dma::withdraw`]), as the camera
//! port does when its FIFO is emptied or its DMA switched off.
//!
//! The block has no bus. The node asks for the next piece of work ([`Dma::next_burst`]), moves it through its own bus
//! ([`Burst::run`]) and says it is done ([`Dma::done`]). A piece moves at once and ends [`ELEMENT_CLOCKS`] of the
//! traffic controller an element later \[S: no figure\], where its events and interrupts come. Packing, bursts and the
//! priorities change no data and are not counted: channels take turns by number.
//!
//! A block whose words came one by one, each with its request, may hand them over together. A channel that reads one
//! register and fills a memory has then moved them as they came ([`Dma::pieces`], [`Dma::moved`]): only the last piece
//! is still under way.
//!
//! The channels' interrupts are levels, channels 0, 1 and 2 sharing theirs with 6, 7 and 8. Two that share one have one
//! status word, `CSR` at either's address: the lower channel's in its low half, the other's above it, and a read clears
//! both \[C:doc: §3.1.15, figure 7; table 15 has each address show its own channel's below; C:fw: the 9500's kernel
//! reads 1's and 7's at 7's address and takes the low half for 1's (`0x500128BC`)\]. Only an event whose enable is set
//! shows \[C:doc: table 14's text\].
//!
//! The LCD channel holds the frame buffers' bounds for the LCD controller, which reads the memory itself and says here
//! when a frame ends ([`Dma::lcd_frame_end`]).

use ngfxe_emu_bus::{Bus, BusObserver, ByteOrder, Device, DeviceSet, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, AccessCtx, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

use super::marks::Marks;

/// Its base \[C:doc: SPRU674 §6\].
pub const BASE: u32 = 0xFFFE_D800;
/// Its window: the channels, the LCD's at [`LCD`], [`GCR`].
pub const SIZE: u32 = 0x500;
/// The channels.
pub const CHANNELS: usize = 9;
/// A channel's stride.
pub const STRIDE: u32 = 0x40;
/// The LCD channel's registers.
pub const LCD: u32 = 0x300;
/// `DMA_GCR`.
pub const GCR: u32 = 0x400;
/// The interrupt lines: the channels', then the LCD's.
pub const LINES: usize = 7;
/// Traffic controller clocks an element takes, a read and a write \[S\].
pub const ELEMENT_CLOCKS: u64 = 4;

/// A channel's registers.
pub mod reg {
    /// `DMA_CSDP`.
    pub const CSDP: u32 = 0x00;
    /// `DMA_CCR`.
    pub const CCR: u32 = 0x02;
    /// `DMA_CICR`.
    pub const CICR: u32 = 0x04;
    /// `DMA_CSR`.
    pub const CSR: u32 = 0x06;
    /// `DMA_CSSA_L`, the first of the programming set, to [`CEI`].
    pub const CSSA_L: u32 = 0x08;
    /// `DMA_CEI`.
    pub const CEI: u32 = 0x16;
    /// `DMA_CPC`.
    pub const CPC: u32 = 0x18;
}

/// `DMA_CCR`'s bits.
pub mod ccr {
    /// `SYNC`.
    pub const SYNC: u16 = 0x1F;
    /// `FS`.
    pub const FS: u16 = 1 << 5;
    /// `EN`.
    pub const EN: u16 = 1 << 7;
    /// `AUTO_INIT`.
    pub const AUTO_INIT: u16 = 1 << 8;
    /// `REPEAT`.
    pub const REPEAT: u16 = 1 << 9;
    /// `END_PROG`.
    pub const END_PROG: u16 = 1 << 11;
}

/// `DMA_CICR`'s and `DMA_CSR`'s bits.
pub mod event {
    /// A time-out: the bus refused an access.
    pub const TOUT: u16 = 1 << 0;
    /// A request dropped.
    pub const DROP: u16 = 1 << 1;
    /// Half a frame moved.
    pub const HALF: u16 = 1 << 2;
    /// A frame moved.
    pub const FRAME: u16 = 1 << 3;
    /// The last frame started.
    pub const LAST: u16 = 1 << 4;
    /// The block moved.
    pub const BLOCK: u16 = 1 << 5;
    /// `DMA_CSR` alone: a request is being served.
    pub const SYNC: u16 = 1 << 6;
}

/// `DMA_LCD_CTRL`'s bits.
pub mod lcd {
    /// `FRAME_MODE`: two buffers.
    pub const FRAME_MODE: u16 = 1 << 0;
    /// `FRAME_IT_IE`.
    pub const FRAME_IT_IE: u16 = 1 << 1;
    /// `FRAME_1_IT_COND`.
    pub const FRAME_1: u16 = 1 << 3;
    /// `FRAME_2_IT_COND`.
    pub const FRAME_2: u16 = 1 << 4;
    /// `LCD_SOURCE`: the internal memory.
    pub const SOURCE: u16 = 1 << 6;
    /// The bits software writes.
    pub const WRITABLE: u16 = 0x47;
}

/// `DMA_GCR`'s reset: `AUTOGATING_ON`.
pub const GCR_RESET: u16 = 1 << 3;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dma", STATE_VERSION);

/// One channel.
#[derive(ngfxe_emu_state::Visit, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "c->")]
pub struct Channel {
    /// `DMA_CSDP`.
    #[state]
    pub csdp: u16,
    /// `DMA_CCR`.
    #[state]
    pub ccr: u16,
    /// `DMA_CICR`.
    #[state]
    pub cicr: u16,
    /// `DMA_CSR`'s own seven bits.
    #[state]
    pub csr: u16,
    /// The programming set, `DMA_CSSA_L` to `DMA_CEI`.
    #[state]
    pub set: [u16; 8],
    /// `DMA_CPC`.
    #[state]
    pub cpc: u16,
    /// The working set: the next element's source ...
    #[state]
    src: u32,
    /// ... and destination.
    #[state]
    dst: u32,
    /// Elements a frame.
    #[state]
    en: u16,
    /// The frame index.
    #[state]
    fi: i16,
    /// The element index.
    #[state]
    ei: i16,
    /// Elements left in the frame.
    #[state]
    left: u16,
    /// Frames left with this one.
    #[state]
    frames: u16,
    /// A request waits.
    #[state]
    asked: bool,
    /// A piece is under way ...
    #[state]
    busy: bool,
    /// ... until this time.
    #[state]
    end: u64,
    /// The events the piece's end brings.
    #[state]
    owed: u16,
    /// The block ended and waits for `END_PROG`.
    #[state]
    waits: bool,
}

impl Channel {
    /// The element's width; the reserved type is a word's \[S\].
    const fn width(&self) -> Width {
        match self.csdp & 3 {
            0 => Width::W8,
            1 => Width::W16,
            _ => Width::W32,
        }
    }

    const fn enabled(&self) -> bool {
        self.ccr & ccr::EN != 0
    }

    /// The programming set into the working set.
    const fn load(&mut self) {
        let align = !((1 << (self.csdp & 3)) - 1);
        self.src = (self.set[0] as u32 | (self.set[1] as u32) << 16) & align;
        self.dst = (self.set[2] as u32 | (self.set[3] as u32) << 16) & align;
        self.en = self.set[4];
        self.frames = self.set[5];
        self.fi = self.set[6] as i16;
        self.ei = self.set[7] as i16;
        self.left = self.en;
        self.waits = false;
    }

    /// Starts from the working set: the channel enabled, or a block after another.
    const fn begin(&mut self) {
        self.load();
        // a count of 0 is TI's to forbid: nothing to move
        if self.left == 0 || self.frames == 0 {
            self.ccr &= !ccr::EN;
        }
    }

    /// The address after an element at `a` \[C:doc: §3.1.8 to §3.1.11\]: `last` of its frame, in mode `mode`.
    fn step(&self, a: u32, mode: u16, last: bool) -> u32 {
        let size = u32::from(self.width().bytes());
        // an index counts from the element's last byte
        let index = |i: i16| (size - 1).wrapping_add_signed(i32::from(i));
        a.wrapping_add(match mode {
            0 => 0,
            1 => size,
            2 => index(self.ei),
            _ if last => index(self.fi),
            _ => index(self.ei),
        })
    }

    /// Whether a piece of work is ready.
    const fn ready(&self) -> bool {
        self.enabled() && !self.busy && !self.waits && (self.ccr & ccr::SYNC == 0 || self.asked)
    }

    /// The elements the next piece has: one, or the frame's rest.
    const fn piece(&self) -> u16 {
        if self.ccr & ccr::SYNC != 0 && self.ccr & ccr::FS == 0 {
            1
        } else {
            self.left
        }
    }
}

/// A piece of a channel's work: elements to move, in the channel's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Burst {
    /// The channel.
    pub channel: usize,
    /// The channel's state, its addresses stepping as the elements move.
    at: Channel,
    /// Elements left.
    pub count: u16,
}

impl Burst {
    /// The request line it answers, 0 for none.
    #[must_use]
    pub const fn line(&self) -> u16 {
        self.at.ccr & ccr::SYNC
    }

    /// The next element: its source, its destination, its width.
    #[must_use]
    pub const fn element(&self) -> (u32, u32, Width) {
        (self.at.src, self.at.dst, self.at.width())
    }

    /// One element moved: the addresses step.
    pub fn step(&mut self) {
        self.at.left -= 1;
        self.count -= 1;
        let last = self.at.left == 0;
        self.at.cpc = self.at.dst as u16;
        self.at.src = self.at.step(self.at.src, self.at.ccr >> 12 & 3, last);
        self.at.dst = self.at.step(self.at.dst, self.at.ccr >> 14 & 3, last);
    }

    /// Moves every element through `bus`, each access with `ac` (the DMA's).
    pub fn run<D, O, B>(&mut self, bus: &mut Bus<'_, D, O, B>, ac: &AccessCtx)
    where
        D: DeviceSet + ?Sized,
        O: BusObserver + ?Sized,
        B: ByteOrder,
    {
        while self.count != 0 {
            let (src, dst, width) = self.element();
            match width {
                Width::W8 => {
                    let v = bus.read8(ac, src);
                    bus.write8(ac, dst, v);
                }
                Width::W16 => {
                    let v = bus.read16(ac, src);
                    bus.write16(ac, dst, v);
                }
                Width::W32 => {
                    let v = bus.read32(ac, src);
                    bus.write32(ac, dst, v);
                }
            }
            self.step();
        }
    }
}

/// The controller.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "d->")]
pub struct Dma {
    /// The nets its interrupts drive, a line each (wiring).
    #[skip(wiring)]
    pub irqs: [Option<NetId>; LINES],
    /// The traffic controller's clock: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// The channels.
    #[state]
    pub ch: [Channel; CHANNELS],
    /// `DMA_GCR`.
    #[state]
    pub gcr: u16,
    /// `DMA_LCD_CTRL`.
    #[state]
    pub lcd_ctrl: u16,
    /// `DMA_LCD_TOP_F1_L` to `DMA_LCD_BOT_F2_U`.
    #[state]
    pub lcd_set: [u16; 8],
    /// The interrupt lines that stand, a bit each.
    #[state]
    lines: u8,
    /// The channel that worked last: the next one goes first.
    #[state]
    turn: u8,
    /// Elements moved.
    #[state]
    pub n_elements: u64,
    /// The channels to look at.
    #[state]
    marks: Marks<CHANNELS>,
}

impl Dma {
    /// The controller at its reset \[C:doc: tables 11 to 25\], what TI leaves undefined 0 \[S\].
    #[must_use]
    pub fn new(irqs: [Option<NetId>; LINES]) -> Dma {
        let reset = Channel {
            cicr: event::TOUT | event::DROP,
            ..Channel::default()
        };
        Dma {
            irqs,
            clock: None,
            ch: [reset; CHANNELS],
            gcr: GCR_RESET,
            lcd_ctrl: 0,
            lcd_set: [0; 8],
            lines: 0,
            turn: 0,
            n_elements: 0,
            marks: Marks::NONE,
        }
    }

    /// Channel `n` was written, moved or came to an end.
    #[inline]
    const fn mark(&mut self, n: usize) {
        let c = &self.ch[n];
        self.marks.set(n, c.enabled(), c.busy);
    }

    /// After a load, which left every mark.
    #[inline]
    fn know(&mut self) {
        if self.marks.unknown() {
            self.marks = Marks::NONE;
            for n in 0..CHANNELS {
                self.mark(n);
            }
        }
        debug_assert!(
            (0..CHANNELS).all(|n| self.marks.has(n, self.ch[n].enabled(), self.ch[n].busy)),
            "a channel changed and was not marked"
        );
    }

    /// Request line `line` (1 to 31, table 9) asks at `t`: every channel on it keeps the request or, with one not yet
    /// served, drops it. One that comes while a piece takes its time counts for the next: the piece's data moved at its
    /// start, so what it fed may ask before its end.
    pub fn request(&mut self, line: u16, t: Time, fx: &mut Effects) {
        self.catch_up(t, fx);
        let mut dropped = false;
        for c in &mut self.ch {
            if c.ccr & ccr::SYNC != line {
                continue;
            }
            if c.enabled() {
                dropped |= c.asked;
                c.csr |= if c.asked { event::DROP & c.cicr } else { event::SYNC };
            }
            c.asked = true;
        }
        if dropped {
            self.settle(fx);
        }
    }

    /// Request line `line` fell with its request not served: no channel keeps it.
    pub fn withdraw(&mut self, line: u16) {
        for c in &mut self.ch {
            if c.ccr & ccr::SYNC == line && c.asked {
                c.asked = false;
                if !c.busy {
                    c.csr &= !event::SYNC;
                }
            }
        }
    }

    /// Whether a channel that is on waits for request `line`.
    #[must_use]
    pub fn listens(&self, line: u16) -> bool {
        let mut on = self.marks.on_after(0).map(|n| &self.ch[n]);
        on.any(|c| c.enabled() && c.ccr & ccr::SYNC == line)
    }

    /// The next piece of work, the channels in turn; `None` when none is ready or the clock stands.
    pub fn next_burst(&mut self) -> Option<Burst> {
        self.clock?;
        self.know();
        let n = self.marks.on_after(self.turn).find(|n| self.ch[*n].ready())?;
        Some(Burst {
            channel: n,
            at: self.ch[n],
            count: self.ch[n].piece(),
        })
    }

    /// How many pieces like `b`, itself among them, its channel moves with `requests` requests, each made once the last
    /// was served: no more than its block has left, and `b` alone where it doesn't read one address and write upwards,
    /// where software hears of more than the block's end, or where another channel has the line too.
    #[must_use]
    pub fn pieces(&self, b: &Burst, requests: u16) -> u16 {
        let c = &b.at;
        let upwards = c.ccr >> 12 & 3 == 0 && c.ccr >> 14 & 3 == 1;
        let whole = c.ccr & ccr::FS == 0 || c.left == c.en;
        let told = c.cicr & (event::HALF | event::FRAME | event::LAST) != 0;
        let alone = self.ch.iter().filter(|o| o.ccr & ccr::SYNC == b.line()).count() == 1;
        if b.line() == 0 || b.count == 0 || !upwards || !whole || told || !alone {
            return 1;
        }
        let left = u32::from(c.left) + u32::from(c.en) * u32::from(c.frames.saturating_sub(1));
        let most = left / u32::from(b.count);
        if most < u32::from(requests) {
            most as u16
        } else {
            requests
        }
        .max(1)
    }

    /// The channel of `b` moved `n` pieces like it, fewer than [`Dma::pieces`] says; `b` is the one after them.
    pub fn moved(&mut self, b: &mut Burst, n: u16) {
        let elements = u32::from(n) * u32::from(b.count);
        let c = &mut b.at;
        if c.en == 0 {
            return;
        }
        let gone = u32::from(c.en - c.left) + elements;
        c.frames -= (gone / u32::from(c.en)) as u16;
        c.left = c.en - (gone % u32::from(c.en)) as u16;
        c.dst = c.dst.wrapping_add(elements * u32::from(c.width().bytes()));
        self.ch[b.channel] = *c;
        self.n_elements += u64::from(elements);
    }

    /// Whether [`Dma::next_burst`] has work.
    #[must_use]
    pub fn has_work(&self) -> bool {
        self.clock.is_some() && self.ch.iter().any(Channel::ready)
    }

    /// `b` was moved at `t`, whole, or up to an access the bus `failed`, which stops the channel.
    pub fn done(&mut self, b: &Burst, failed: bool, t: Time, fx: &mut Effects) {
        let clock = self.clock;
        self.turn = b.channel as u8;
        let c = &mut self.ch[b.channel];
        let moved = c.left - b.at.left;
        self.n_elements += u64::from(moved);
        c.asked = false;
        if failed {
            c.ccr &= !ccr::EN;
            c.csr = c.csr & !event::SYNC | event::TOUT & c.cicr;
            self.mark(b.channel);
            self.settle(fx);
            return;
        }
        let starts_last = c.left == c.en && c.frames == 1;
        if starts_last {
            c.csr |= event::LAST & c.cicr;
        }
        let half = c.en / 2;
        c.owed = if c.left > half && b.at.left <= half {
            event::HALF
        } else {
            0
        };
        (c.src, c.dst, c.cpc, c.left) = (b.at.src, b.at.dst, b.at.cpc, b.at.left);
        if c.left == 0 {
            c.owed |= event::FRAME;
            c.frames -= 1;
            c.left = c.en;
            if c.frames == 0 {
                c.owed |= event::BLOCK;
            }
        }
        c.busy = true;
        c.end = clock.map_or(t.0, |k| k.edge_time(t, u64::from(moved) * ELEMENT_CLOCKS).0);
        self.mark(b.channel);
        if starts_last {
            self.settle(fx);
        }
    }

    /// The pieces that end by `t`.
    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        self.know();
        let mut ended = false;
        for n in self.marks.busy() {
            let c = &mut self.ch[n];
            if c.end > t.0 {
                continue;
            }
            ended = true;
            c.busy = false;
            c.csr = c.csr & !event::SYNC | c.owed & c.cicr;
            if c.asked {
                c.csr |= event::SYNC;
            }
            if c.owed & event::BLOCK != 0 {
                if c.ccr & ccr::AUTO_INIT == 0 {
                    c.ccr &= !ccr::EN;
                } else if c.ccr & (ccr::REPEAT | ccr::END_PROG) != 0 {
                    c.begin();
                } else {
                    c.waits = true;
                }
            }
            c.owed = 0;
            self.mark(n);
        }
        if ended {
            self.settle(fx);
        }
    }

    /// The interrupt lines follow the channels' status: said wherever a bit of one but `SYNC`, or the LCD's control, may
    /// have moved.
    fn settle(&mut self, fx: &mut Effects) {
        let mut lines = 0u8;
        for (n, c) in self.ch.iter().enumerate() {
            if c.csr & !event::SYNC != 0 {
                lines |= 1 << (n % 6);
            }
        }
        if self.lcd_ctrl & lcd::FRAME_IT_IE != 0 && self.lcd_ctrl & (lcd::FRAME_1 | lcd::FRAME_2) != 0 {
            lines |= 1 << 6;
        }
        let moved = lines ^ self.lines;
        if moved == 0 {
            return;
        }
        self.lines = lines;
        for (n, net) in self.irqs.iter().enumerate() {
            if let Some(net) = *net
                && moved & 1 << n != 0
            {
                if lines & 1 << n != 0 {
                    fx.raise(net);
                } else {
                    fx.lower(net);
                }
            }
        }
    }

    /// The LCD's frame buffer `n` (0 or 1): its first byte and its last halfword's address.
    #[must_use]
    pub const fn lcd_frame(&self, n: usize) -> (u32, u32) {
        let s = &self.lcd_set;
        let k = (n & 1) * 4;
        (
            s[k] as u32 & !1 | (s[k + 1] as u32) << 16,
            s[k + 2] as u32 & !1 | (s[k + 3] as u32) << 16,
        )
    }

    /// Whether the LCD's channel reads two buffers in turn.
    #[must_use]
    pub const fn lcd_dual(&self) -> bool {
        self.lcd_ctrl & lcd::FRAME_MODE != 0
    }

    /// The LCD controller has read frame buffer `n` to its end.
    pub fn lcd_frame_end(&mut self, n: usize, fx: &mut Effects) {
        self.lcd_ctrl |= if n & 1 == 0 { lcd::FRAME_1 } else { lcd::FRAME_2 };
        self.settle(fx);
    }

    // --- the registers -------------------------------------------------------------------------------------------

    /// The channel `off` is in, with the register's offset, for a channel's own registers.
    const fn channel(off: u32) -> Option<(usize, u32)> {
        let n = (off / STRIDE) as usize;
        if n < CHANNELS && off % STRIDE <= reg::CPC {
            Some((n, off % STRIDE))
        } else {
            None
        }
    }

    /// The two channels that share `n`'s interrupt and its status word, the one in the low half first.
    const fn pair(n: usize) -> Option<[usize; 2]> {
        match n {
            0..=2 => Some([n, n + 6]),
            6..=8 => Some([n - 6, n]),
            _ => None,
        }
    }

    /// The register at `off` (even), with no read's effect.
    #[must_use]
    pub fn value(&self, off: u32) -> u16 {
        if let Some((n, r)) = Self::channel(off) {
            let c = &self.ch[n];
            return match r {
                reg::CSDP => c.csdp,
                reg::CCR => c.ccr,
                reg::CICR => c.cicr,
                reg::CSR => Self::pair(n).map_or(c.csr, |[low, high]| self.ch[low].csr | self.ch[high].csr << 7),
                reg::CPC => c.cpc,
                _ => c.set[((r - reg::CSSA_L) / 2) as usize],
            };
        }
        match off {
            GCR => self.gcr,
            LCD => self.lcd_ctrl,
            _ if off > LCD && off <= LCD + 0x10 => self.lcd_set[((off - LCD) / 2 - 1) as usize],
            _ => 0,
        }
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let off = a.off & !1;
        let v = self.value(off);
        match Self::channel(off) {
            Some((n, reg::CSR)) => {
                for n in Self::pair(n).unwrap_or([n; 2]) {
                    self.ch[n].csr &= event::SYNC;
                }
                self.settle(fx);
            }
            None if off == LCD => {
                self.lcd_ctrl &= lcd::WRITABLE;
                self.settle(fx);
            }
            _ => {}
        }
        u32::from(v >> (8 * (a.off & 1)))
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let off = a.off & !1;
        let v = if a.size() == 1 {
            let at = 8 * (a.off & 1);
            self.value(off) & !(0xFF << at) | (v as u16 & 0xFF) << at
        } else {
            v as u16
        };
        if let Some((n, r)) = Self::channel(off) {
            let c = &mut self.ch[n];
            match r {
                reg::CSDP => c.csdp = v,
                reg::CCR => {
                    let was = c.enabled();
                    // the request kept is its line's
                    c.asked &= (c.ccr ^ v) & ccr::SYNC == 0;
                    c.ccr = v & !(1 << 10);
                    if c.enabled() && !was {
                        c.busy = false;
                        c.csr &= !event::SYNC;
                        if c.asked {
                            c.csr |= event::SYNC;
                        }
                        c.begin();
                    } else if !c.enabled() {
                        c.busy = false;
                        c.waits = false;
                        c.csr &= !event::SYNC;
                    } else if c.waits && v & (ccr::REPEAT | ccr::END_PROG) != 0 {
                        c.begin();
                    }
                }
                reg::CICR => c.cicr = v & 0x3F,
                reg::CPC | reg::CSR => fx.count_ro_write(),
                _ => c.set[((r - reg::CSSA_L) / 2) as usize] = v,
            }
            self.mark(n);
        } else {
            match off {
                GCR => self.gcr = v & 0x0C,
                LCD => self.lcd_ctrl = self.lcd_ctrl & !lcd::WRITABLE & v | v & lcd::WRITABLE,
                _ => self.lcd_set[((off - LCD) / 2 - 1) as usize] = v,
            }
        }
        self.settle(fx);
    }
}

regs! {
    /// The controller's registers.
    pub const REGS: RegTable<Dma> = "OMAP1 system DMA" {
        0x0000 "[0].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x0002 "[0].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x0004 "[0].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x0006 "[0].CSR"    L1 off r(Dma::rd);
        0x0008 "[0].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x000A "[0].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x000C "[0].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x000E "[0].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x0010 "[0].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x0012 "[0].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x0014 "[0].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x0016 "[0].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x0018 "[0].CPC"    L1 off r(Dma::rd);
        0x0040 "[1].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x0042 "[1].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x0044 "[1].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x0046 "[1].CSR"    L1 off r(Dma::rd);
        0x0048 "[1].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x004A "[1].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x004C "[1].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x004E "[1].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x0050 "[1].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x0052 "[1].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x0054 "[1].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x0056 "[1].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x0058 "[1].CPC"    L1 off r(Dma::rd);
        0x0080 "[2].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x0082 "[2].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x0084 "[2].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x0086 "[2].CSR"    L1 off r(Dma::rd);
        0x0088 "[2].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x008A "[2].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x008C "[2].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x008E "[2].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x0090 "[2].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x0092 "[2].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x0094 "[2].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x0096 "[2].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x0098 "[2].CPC"    L1 off r(Dma::rd);
        0x00C0 "[3].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x00C2 "[3].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x00C4 "[3].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x00C6 "[3].CSR"    L1 off r(Dma::rd);
        0x00C8 "[3].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x00CA "[3].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x00CC "[3].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x00CE "[3].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x00D0 "[3].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x00D2 "[3].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x00D4 "[3].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x00D6 "[3].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x00D8 "[3].CPC"    L1 off r(Dma::rd);
        0x0100 "[4].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x0102 "[4].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x0104 "[4].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x0106 "[4].CSR"    L1 off r(Dma::rd);
        0x0108 "[4].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x010A "[4].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x010C "[4].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x010E "[4].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x0110 "[4].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x0112 "[4].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x0114 "[4].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x0116 "[4].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x0118 "[4].CPC"    L1 off r(Dma::rd);
        0x0140 "[5].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x0142 "[5].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x0144 "[5].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x0146 "[5].CSR"    L1 off r(Dma::rd);
        0x0148 "[5].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x014A "[5].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x014C "[5].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x014E "[5].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x0150 "[5].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x0152 "[5].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x0154 "[5].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x0156 "[5].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x0158 "[5].CPC"    L1 off r(Dma::rd);
        0x0180 "[6].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x0182 "[6].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x0184 "[6].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x0186 "[6].CSR"    L1 off r(Dma::rd);
        0x0188 "[6].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x018A "[6].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x018C "[6].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x018E "[6].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x0190 "[6].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x0192 "[6].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x0194 "[6].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x0196 "[6].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x0198 "[6].CPC"    L1 off r(Dma::rd);
        0x01C0 "[7].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x01C2 "[7].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x01C4 "[7].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x01C6 "[7].CSR"    L1 off r(Dma::rd);
        0x01C8 "[7].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x01CA "[7].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x01CC "[7].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x01CE "[7].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x01D0 "[7].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x01D2 "[7].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x01D4 "[7].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x01D6 "[7].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x01D8 "[7].CPC"    L1 off r(Dma::rd);
        0x0200 "[8].CSDP"   L1 off rw(Dma::rd, Dma::wr);
        0x0202 "[8].CCR"    L1 off rw(Dma::rd, Dma::wr);
        0x0204 "[8].CICR"   L1 off rw(Dma::rd, Dma::wr);
        0x0206 "[8].CSR"    L1 off r(Dma::rd);
        0x0208 "[8].CSSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x020A "[8].CSSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x020C "[8].CDSA_L" L1 off rw(Dma::rd, Dma::wr);
        0x020E "[8].CDSA_U" L1 off rw(Dma::rd, Dma::wr);
        0x0210 "[8].CEN"    L1 off rw(Dma::rd, Dma::wr);
        0x0212 "[8].CFN"    L1 off rw(Dma::rd, Dma::wr);
        0x0214 "[8].CFI"    L1 off rw(Dma::rd, Dma::wr);
        0x0216 "[8].CEI"    L1 off rw(Dma::rd, Dma::wr);
        0x0218 "[8].CPC"    L1 off r(Dma::rd);
        0x0300 DMA_LCD_CTRL     L1 off rw(Dma::rd, Dma::wr);
        0x0302 DMA_LCD_TOP_F1_L L1 off rw(Dma::rd, Dma::wr);
        0x0304 DMA_LCD_TOP_F1_U L1 off rw(Dma::rd, Dma::wr);
        0x0306 DMA_LCD_BOT_F1_L L1 off rw(Dma::rd, Dma::wr);
        0x0308 DMA_LCD_BOT_F1_U L1 off rw(Dma::rd, Dma::wr);
        0x030A DMA_LCD_TOP_F2_L L1 off rw(Dma::rd, Dma::wr);
        0x030C DMA_LCD_TOP_F2_U L1 off rw(Dma::rd, Dma::wr);
        0x030E DMA_LCD_BOT_F2_L L1 off rw(Dma::rd, Dma::wr);
        0x0310 DMA_LCD_BOT_F2_U L1 off rw(Dma::rd, Dma::wr);
        0x0400 DMA_GCR          L0 off rw(Dma::rd, Dma::wr);
    }
}

impl Device for Dma {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.dma`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.dma",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        let v = u32::from(self.value(off & !1)) >> (8 * (off & 1));
        Some(if w == Width::W8 { v & 0xFF } else { v })
    }

    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        *self = Dma {
            clock: self.clock,
            lines: self.lines,
            n_elements: self.n_elements,
            ..Dma::new(self.irqs)
        };
        self.settle(&mut cx.fx);
    }
}

impl Timed for Dma {
    fn next_due(&self) -> Time {
        let ends = self.marks.busy().map(|n| &self.ch[n]).filter(|c| c.busy);
        Time(ends.fold(Time::NEVER.0, |due, c| due.min(c.end)))
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
