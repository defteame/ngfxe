// SPDX-License-Identifier: MPL-2.0

//! The DSP's DMA: six channels between the subsystem's RAMs, the chip's memories and the peripherals \[C:doc: SPRU890A
//! chapter 7; the registers' places SPRS197 table 3-52\].
//!
//! It is the system DMA's kin ([`super::super::dma`]) with the same control, enable and status bits. A channel copies a
//! block of frames of elements. Its programming registers are taken when it is enabled and, with `AUTOINIT`, again at
//! each block's end: at once with `REPEAT` or `ENDPROG`, which the copy clears, else when `ENDPROG` is written. Without
//! an event (`SYNC`) it runs through its frames; with one, each event moves an element or, with `FS`, a frame. An event
//! that comes while the channel is off is kept for the next time it is enabled \[C:doc: §7.2.12\].
//!
//! What differs: an address is a byte's of the DSP's memory or, at the peripheral port, of its I/O space. The
//! destination has indexes of its own with `DMA_GSCR`'s `DINDXMD`. An event before the last one was served turns the
//! channel off \[C:doc: §7.2.12.3\]. Each channel has an interrupt of its own, one edge for each enabled event of
//! table 58 \[S: TI doesn't say whether an unread status holds the next edge back\]; a time-out is the DSP's bus error.
//!
//! The block has no bus. The node asks for the next piece of work ([`DspDma::next_burst`]), moves its elements and says
//! it is done ([`DspDma::done`]). A piece moves at once and ends as many of the DSP's clocks later as its accesses take
//! at least: one at the subsystem's RAMs, five at a peripheral \[C:doc: §7.2.18\], [`EMIF_CLOCKS`] outside \[S: no
//! figure\]. High-priority channels go before the others, each group in turn. Packing and bursts change no data and are
//! not counted.
//!
//! While a block waits for `ENDPROG` its `EN` reads 1 here, where TI's figure 71 has it off in between \[S\].

use core::ops::Range;

use ngfxe_emu_bus::{Device, Fidelity, Rung};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

use super::super::dma::{ccr, event};
use super::super::marks::Marks;

/// The channels.
pub const CHANNELS: usize = 6;
/// The words from one channel's registers to the next one's.
pub const STRIDE: u32 = 0x20;
/// `DMA_GCR`'s word.
pub const GCR: u32 = 0x200;
/// `DMA_GTCR`'s.
pub const GTCR: u32 = 0x201;
/// `DMA_GSCR`'s.
pub const GSCR: u32 = 0x202;

/// `DMA_CCR`'s `PRIO`: the channel goes before the others.
pub const PRIO: u16 = 1 << 6;
/// `DMA_GSCR`'s `DINDXMD`: the destination has indexes of its own.
pub const DINDXMD: u16 = 1 << 0;
/// `DMA_GCR`'s reset: a bit TI wants written 1.
pub const GCR_RESET: u16 = 1 << 3;
/// The clocks an access outside the subsystem takes \[S\].
pub const EMIF_CLOCKS: u64 = 8;

/// The words of a channel's registers.
pub mod reg {
    /// `DMA_CSDP`.
    pub const CSDP: usize = 0x0;
    /// `DMA_CCR`.
    pub const CCR: usize = 0x1;
    /// `DMA_CICR`.
    pub const CICR: usize = 0x2;
    /// `DMA_CSR`.
    pub const CSR: usize = 0x3;
    /// `DMA_CSSA_L`; the upper half follows.
    pub const CSSA: usize = 0x4;
    /// `DMA_CDSA_L`; the upper half follows.
    pub const CDSA: usize = 0x6;
    /// `DMA_CEN`.
    pub const CEN: usize = 0x8;
    /// `DMA_CFN`.
    pub const CFN: usize = 0x9;
    /// `DMA_CSFI`.
    pub const CSFI: usize = 0xA;
    /// `DMA_CSEI`.
    pub const CSEI: usize = 0xB;
    /// `DMA_CSAC`.
    pub const CSAC: usize = 0xC;
    /// `DMA_CDAC`.
    pub const CDAC: usize = 0xD;
    /// `DMA_CDEI`. SPRS197 table 3-52 has this one and the next the other way round, among rows with other slips; the
    /// phone's sound program sends a pair of words to `DXR2` and `DXR1` in turn with 1 here and -3 there, which no
    /// other order does \[C:fw\].
    pub const CDEI: usize = 0xE;
    /// `DMA_CDFI`.
    pub const CDFI: usize = 0xF;
    /// How many there are.
    pub const COUNT: usize = 0x10;
}

/// A port of the controller, by `DMA_CSDP`'s `SRC` and `DST`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Port {
    /// The single-access RAM.
    Saram,
    /// The dual-access RAM.
    Daram,
    /// The memory outside, through the external memory interface.
    Emif,
    /// The peripherals, in the I/O space.
    Peripheral,
    /// A value TI reserves.
    Reserved,
}

impl Port {
    const fn of(field: u16) -> Port {
        match field & 0xF {
            0 => Port::Saram,
            1 => Port::Daram,
            2 => Port::Emif,
            3 => Port::Peripheral,
            _ => Port::Reserved,
        }
    }

    /// The clocks an element of `width` takes here.
    const fn clocks(self, width: Width) -> u64 {
        // the ports outside the RAMs have 16 bits
        let halves = if matches!(width, Width::W32) { 2 } else { 1 };
        match self {
            Port::Saram | Port::Daram | Port::Reserved => 1,
            Port::Emif => EMIF_CLOCKS * halves,
            Port::Peripheral => 5 * halves,
        }
    }
}

/// An end of an element's way: the port and the byte address there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The port.
    pub port: Port,
    /// The first byte, in the DSP's memory or its I/O space.
    pub at: u32,
}

/// An element to move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Element {
    /// Where it is.
    pub from: Place,
    /// Where it goes.
    pub to: Place,
    /// Its width.
    pub width: Width,
}

/// What a line's next events move before one of them tells anybody anything ([`DspDma::untold`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Untold {
    /// How many events.
    pub events: u64,
    /// The port they read ...
    pub port: Port,
    /// ... and the bytes there: of each of a frame's two elements, or of all with what lies between them.
    pub bytes: [Range<u32>; 2],
    /// The clocks a piece of theirs takes.
    pub clocks: u64,
}

/// The rows of a channel's block after the one under way, where none of them tells anybody anything before the block's
/// end ([`DspDma::rest`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rest {
    /// The port they read and the bytes there, with what lies between them; nothing after the last row.
    pub from: (Port, Range<u32>),
    /// The same of those they write.
    pub to: (Port, Range<u32>),
    /// When the block ends.
    pub end: Time,
}

impl Rest {
    /// Whether `rest` is what is left of the same block.
    #[must_use]
    pub fn holds(&self, rest: &Rest) -> bool {
        let within = |a: &(Port, Range<u32>), b: &(Port, Range<u32>)| {
            b.1.is_empty() || a.0 == b.0 && a.1.start <= b.1.start && b.1.end <= a.1.end
        };
        self.end == rest.end && within(&self.from, &rest.from) && within(&self.to, &rest.to)
    }
}

impl Channel {
    /// The bytes of `frames` whole frames from `at` on in mode `mode`, by the element's and the frame's index; `None`
    /// where an address wraps.
    fn frames(&self, at: u32, mode: u16, index: [u16; 2], frames: u16) -> Option<Range<u32>> {
        if frames == 0 {
            return Some(0..0);
        }
        let size = i64::from(self.width().bytes());
        let by = |i: u16| size - 1 + i64::from(i as i16);
        let (element, frame) = match mode {
            0 => (0, 0),
            1 => (size, size),
            2 => (by(index[0]), by(index[0])),
            _ => (by(index[0]), by(index[1])),
        };
        let across = element * (i64::from(self.en) - 1);
        let down = (across + frame) * (i64::from(frames) - 1);
        let ends = [0, across, down, across + down];
        let (low, high) = ends.iter().fold((0, 0), |(l, h), e| (l.min(*e), h.max(*e)));
        let at = i64::from(at);
        let (low, high) = (u32::try_from(at + low).ok()?, u32::try_from(at + high + size).ok()?);
        (high <= 1 << 24).then_some(low..high)
    }

    /// The bytes the next `n` elements read, as [`Untold::bytes`] has them; `None` where they start inside a frame whose
    /// elements do not follow each other.
    fn reads(&self, n: u64) -> Option<[Range<u32>; 2]> {
        let size = i64::from(self.width().bytes());
        let by = |i: u16| size - 1 + i64::from(i as i16);
        let (element, frame) = match self.control() >> 12 & 3 {
            0 => (0, 0),
            1 => (size, size),
            2 => (by(self.index[0]), by(self.index[0])),
            _ => (by(self.index[0]), by(self.index[1])),
        };
        let (n, en) = (i64::try_from(n).ok()?, i64::from(self.en));
        let at = |by: i64| u32::try_from(i64::from(self.src) + by).ok();
        let all = |a: i64, b: i64| Some(at(a.min(b))?..at(a.max(b) + size)?);
        if element == frame {
            return Some([all(0, element * (n - 1).max(0))?, 0..0]);
        }
        if self.left != self.en {
            return None;
        }
        // from a frame's first element to the last one's, and over a frame
        let down = (element * (en - 1) + frame) * ((n - 1).max(0) / en);
        if en == 2 {
            return Some([all(0, down)?, all(element, element + down)?]);
        }
        let across = element * (n.min(en) - 1).max(0);
        let ends = [0, down, across, down + across];
        let (low, high) = ends.iter().fold((0, 0), |(l, h), e| (*e.min(&l), *e.max(&h)));
        Some([all(low, high)?, 0..0])
    }
}

/// The nets it pulses (wiring).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DspDmaNets {
    /// Each channel's interrupt.
    pub channels: [Option<NetId>; CHANNELS],
    /// The DSP's bus error, for a time-out.
    pub bus_error: Option<NetId>,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dsp-dma", STATE_VERSION);

/// One channel.
#[derive(ngfxe_emu_state::Visit, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "c->")]
pub struct Channel {
    /// Its registers ([`reg`]).
    #[state]
    pub r: [u16; reg::COUNT],
    /// The working set: the next element's source ...
    #[state]
    src: u32,
    /// ... and destination.
    #[state]
    dst: u32,
    /// Elements a frame.
    #[state]
    en: u16,
    /// The element's and the frame's index of the source, then the destination's.
    #[state]
    index: [u16; 4],
    /// Elements left in the frame.
    #[state]
    left: u16,
    /// Frames left with this one.
    #[state]
    frames: u16,
    /// An event waits.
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
    /// The block ended and waits for `ENDPROG`.
    #[state]
    waits: bool,
}

impl Channel {
    const RESET: Channel = {
        let mut r = [0; reg::COUNT];
        r[reg::CICR] = event::TOUT | event::DROP;
        Channel {
            r,
            src: 0,
            dst: 0,
            en: 0,
            index: [0; 4],
            left: 0,
            frames: 0,
            asked: false,
            busy: false,
            end: 0,
            owed: 0,
            waits: false,
        }
    };

    const fn control(&self) -> u16 {
        self.r[reg::CCR]
    }

    /// The element's width; the reserved type is a word's \[S\].
    const fn width(&self) -> Width {
        match self.r[reg::CSDP] & 3 {
            0 => Width::W8,
            1 => Width::W16,
            _ => Width::W32,
        }
    }

    const fn ports(&self) -> (Port, Port) {
        (Port::of(self.r[reg::CSDP] >> 2), Port::of(self.r[reg::CSDP] >> 9))
    }

    const fn enabled(&self) -> bool {
        self.control() & ccr::EN != 0
    }

    const fn synchronized(&self) -> bool {
        self.control() & ccr::SYNC != 0
    }

    /// Starts from the registers: the channel enabled, or a block after another. `apart`: the destination has indexes
    /// of its own.
    const fn begin(&mut self, apart: bool) {
        let r = &self.r;
        let align = !((1 << (r[reg::CSDP] & 3)) - 1);
        self.src = (r[reg::CSSA] as u32 | (r[reg::CSSA + 1] as u32 & 0xFF) << 16) & align;
        self.dst = (r[reg::CDSA] as u32 | (r[reg::CDSA + 1] as u32 & 0xFF) << 16) & align;
        self.en = r[reg::CEN];
        self.frames = r[reg::CFN];
        self.index = if apart {
            [r[reg::CSEI], r[reg::CSFI], r[reg::CDEI], r[reg::CDFI]]
        } else {
            [r[reg::CSEI], r[reg::CSFI], r[reg::CSEI], r[reg::CSFI]]
        };
        self.left = self.en;
        self.waits = false;
        self.r[reg::CCR] &= !ccr::END_PROG;
        self.r[reg::CSAC] = self.src as u16;
        self.r[reg::CDAC] = self.dst as u16;
        // a count of 0 is TI's to forbid: nothing to move
        if self.left == 0 || self.frames == 0 {
            self.r[reg::CCR] &= !ccr::EN;
        }
    }

    /// The address after an element at `a` \[C:doc: §7.3.5, §7.3.11\]: `last` of its frame, in mode `mode`, by the
    /// element's and the frame's index.
    fn step(&self, a: u32, mode: u16, last: bool, index: [u16; 2]) -> u32 {
        let size = u32::from(self.width().bytes());
        // an index counts from the element's last byte
        let by = |i: u16| (size - 1).wrapping_add_signed(i32::from(i as i16));
        a.wrapping_add(match mode {
            0 => 0,
            1 => size,
            2 => by(index[0]),
            _ if last => by(index[1]),
            _ => by(index[0]),
        }) & 0xFF_FFFF
    }

    /// Whether a piece of work is ready. While the controller `rests`, only the buffered serial ports' events wake it
    /// \[C:doc: §7.2.16\].
    const fn ready(&self, rests: bool) -> bool {
        self.enabled()
            && !self.busy
            && !self.waits
            && (!self.synchronized() || self.asked)
            && (!rests || matches!(self.control() & ccr::SYNC, 8..=11))
    }

    /// The elements the next piece has: one, or the frame's rest.
    const fn piece(&self) -> u16 {
        if self.synchronized() && self.control() & ccr::FS == 0 {
            1
        } else {
            self.left
        }
    }

    /// When the piece's end shows: never by itself where it brings no interrupt, starts nothing and nobody waits.
    const fn shows(&self) -> u64 {
        let told = self.owed & (self.r[reg::CICR] | event::BLOCK) != 0;
        if self.busy && (told || self.asked || !self.synchronized()) {
            self.end
        } else {
            u64::MAX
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
    /// The next element.
    #[must_use]
    pub const fn element(&self) -> Element {
        let (from, to) = self.at.ports();
        Element {
            from: Place {
                port: from,
                at: self.at.src,
            },
            to: Place {
                port: to,
                at: self.at.dst,
            },
            width: self.at.width(),
        }
    }

    /// How many of the elements left lie one behind the other at both ends, from the next one on: 1 where the second
    /// does not follow the first.
    #[must_use]
    pub fn row(&self) -> u16 {
        let c = &self.at;
        let size = u32::from(c.width().bytes());
        // an index counts from the element's last byte
        let follows = |mode: u16, index: u16| mode == 1 || mode > 1 && index == 1;
        let whole = |a: u32| a + size * u32::from(self.count) <= 1 << 24;
        if follows(c.control() >> 12 & 3, c.index[0])
            && follows(c.control() >> 14 & 3, c.index[2])
            && whole(c.src)
            && whole(c.dst)
        {
            self.count
        } else {
            self.count.min(1)
        }
    }

    /// `n` elements of a [`Burst::row`] moved.
    pub fn pass(&mut self, n: u16) {
        let Some(before) = n.checked_sub(1) else { return };
        let c = &mut self.at;
        let by = u32::from(c.width().bytes()) * u32::from(before);
        (c.src, c.dst) = (c.src + by, c.dst + by);
        c.left -= before;
        self.count -= before;
        self.step();
    }

    /// One element moved: the addresses step.
    pub fn step(&mut self) {
        let c = &mut self.at;
        c.left -= 1;
        self.count -= 1;
        let last = c.left == 0;
        let [se, sf, de, df] = c.index;
        c.src = c.step(c.src, c.control() >> 12 & 3, last, [se, sf]);
        c.dst = c.step(c.dst, c.control() >> 14 & 3, last, [de, df]);
    }
}

/// The controller.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "d->")]
pub struct DspDma {
    /// The nets it pulses.
    #[skip(wiring)]
    pub nets: DspDmaNets,
    /// The channels.
    #[state]
    pub ch: [Channel; CHANNELS],
    /// `DMA_GCR`, `DMA_GTCR` and `DMA_GSCR`.
    #[state]
    pub global: [u16; 3],
    /// The channel that worked last: the next one goes first.
    #[state]
    turn: u8,
    /// Elements moved.
    #[state]
    pub n_elements: u64,
    /// Blocks moved.
    #[state]
    pub n_blocks: u64,
    /// Events dropped, each of which turned its channel off.
    #[state]
    pub n_drops: u64,
    /// Accesses the DSP's bus refused.
    #[state]
    pub n_refused: u64,
    /// The channels to look at.
    #[state]
    marks: Marks<CHANNELS>,
}

impl DspDma {
    /// The controller at its reset \[C:doc: SPRS197 table 3-52\], what TI leaves undefined 0 \[S\].
    #[must_use]
    pub const fn new(nets: DspDmaNets) -> DspDma {
        DspDma {
            nets,
            ch: [Channel::RESET; CHANNELS],
            global: [GCR_RESET, 0, 0],
            turn: 0,
            n_elements: 0,
            n_blocks: 0,
            n_drops: 0,
            n_refused: 0,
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

    const fn apart(&self) -> bool {
        self.global[2] & DINDXMD != 0
    }

    /// The events `events` happened to channel `n`: those it wants told stand in its status and interrupt the DSP.
    fn tell(&mut self, n: usize, events: u16, fx: &mut Effects) {
        let c = &mut self.ch[n];
        let told = events & c.r[reg::CICR];
        c.r[reg::CSR] |= told;
        let pulse = |net: Option<NetId>, fx: &mut Effects| {
            if let Some(net) = net {
                fx.raise(net);
                fx.lower(net);
            }
        };
        if told & event::TOUT != 0 {
            pulse(self.nets.bus_error, fx);
        }
        if told & !event::TOUT != 0 {
            pulse(self.nets.channels[n], fx);
        }
    }

    /// Event `line` (1 to 31, table 50) comes at `t`: every channel on it keeps it or, with one not yet served, drops
    /// it and is off. One that comes while a piece takes its time counts for the next: the piece's data moved at its
    /// start, so what it fed may ask before its end.
    pub fn request(&mut self, line: u16, t: Time, fx: &mut Effects) {
        self.know();
        for n in 0..CHANNELS {
            if self.ch[n].control() & ccr::SYNC != line {
                continue;
            }
            // the others' pieces end in their own time, which the DSP may not have reached
            self.end(n, t, fx);
            let c = &mut self.ch[n];
            // a block that waits for `ENDPROG` has its channel off as TI draws it: the event is kept
            if c.enabled() && !c.waits && c.asked {
                c.asked = false;
                c.r[reg::CCR] &= !ccr::EN;
                c.r[reg::CSR] &= !event::SYNC;
                self.n_drops = self.n_drops.wrapping_add(1);
                self.mark(n);
                self.tell(n, event::DROP, fx);
                continue;
            }
            if c.enabled() {
                c.r[reg::CSR] |= event::SYNC;
            }
            c.asked = true;
        }
    }

    /// The channel whose turn it is, of those that are ready.
    fn chosen(&self, rests: bool) -> Option<usize> {
        let mut low = None;
        for n in self.marks.on_after(self.turn) {
            let c = &self.ch[n];
            if !c.ready(rests) {
                continue;
            }
            if c.control() & PRIO != 0 {
                return Some(n);
            }
            low = low.or(Some(n));
        }
        low
    }

    /// The next piece of work; `None` when none is ready. The controller `rests` while its domain idles.
    #[must_use]
    pub fn next_burst(&mut self, rests: bool) -> Option<Burst> {
        self.know();
        let n = self.chosen(rests)?;
        Some(Burst {
            channel: n,
            at: self.ch[n],
            count: self.ch[n].piece(),
        })
    }

    /// What the next events on `line`, `most` of them or fewer, move from the DSP's RAM to a peripheral before one ends a
    /// block or brings an interrupt: `None` unless one channel alone waits for them, at rest.
    #[must_use]
    pub fn untold(&self, line: u16, most: u64) -> Option<Untold> {
        let all = || self.marks.on_after(0).map(|n| &self.ch[n]);
        let mut on = all().filter(|c| c.enabled() && c.control() & ccr::SYNC == line);
        let (c, None) = (on.next()?, on.next()) else {
            return None;
        };
        let (from, to) = c.ports();
        let waiting = c.asked || c.waits || c.left == 0 || c.frames == 0 || all().any(|c| c.ready(false));
        let plain = matches!(from, Port::Saram | Port::Daram) && to == Port::Peripheral && c.width() != Width::W8;
        if waiting || !plain {
            return None;
        }
        let told = c.r[reg::CICR];
        let tells = |events: u16| told & events != 0;
        let (left, en, half, frames) = (
            u64::from(c.left),
            u64::from(c.en),
            u64::from(c.en / 2),
            u64::from(c.frames),
        );
        // the elements before the one that tells something
        let quiet = if tells(event::HALF) && left > half {
            left - half - 1
        } else if tells(event::HALF | event::FRAME) {
            left - 1
        } else if !tells(event::LAST) {
            left + (frames - 1) * en - 1
        } else if frames > 1 {
            left + (frames - 2) * en
        } else if left == en {
            0
        } else {
            left - 1
        };
        let piece = if c.control() & ccr::FS == 0 { 1 } else { left };
        let events = (quiet / piece).min(most);
        Some(Untold {
            events,
            port: from,
            bytes: c.reads(events * piece)?,
            clocks: piece * (from.clocks(c.width()) + to.clocks(c.width())),
        })
    }

    /// The rows left of channel `n`'s block behind the one under way, `fewest` of them at least: `None` where the channel
    /// waits for events, has a peripheral at an end, or a row of them brings an interrupt. `clock` is the DSP's.
    #[must_use]
    pub fn rest(&self, n: usize, fewest: u16, clock: ClockDomain) -> Option<Rest> {
        let c = &self.ch[n];
        let plain = |p: Port| matches!(p, Port::Saram | Port::Daram | Port::Emif);
        let (from, to) = c.ports();
        let told = c.r[reg::CICR] & (event::HALF | event::FRAME | event::LAST) != 0;
        let whole = c.busy && c.enabled() && !c.synchronized() && c.left == c.en;
        if !whole || told || c.frames < fewest || !plain(from) || !plain(to) {
            return None;
        }
        let (mode, [se, sf, de, df]) = (c.control(), c.index);
        let row = u64::from(c.en) * (from.clocks(c.width()) + to.clocks(c.width()));
        let each = clock.edge_time(Time::ZERO, row).0;
        Some(Rest {
            from: (from, c.frames(c.src, mode >> 12 & 3, [se, sf], c.frames)?),
            to: (to, c.frames(c.dst, mode >> 14 & 3, [de, df], c.frames)?),
            end: Time(c.end.checked_add(each.checked_mul(u64::from(c.frames))?)?),
        })
    }

    /// Whether a channel that waits for no event has a piece under way.
    #[must_use]
    pub fn runs_on(&self) -> bool {
        self.marks.busy().any(|n| !self.ch[n].synchronized())
    }

    /// When channel `n`'s piece under way ends.
    #[must_use]
    pub const fn piece_ends(&self, n: usize) -> Option<Time> {
        let c = &self.ch[n];
        if c.busy { Some(Time(c.end)) } else { None }
    }

    /// The earliest time a channel changes by itself, a channel `instead` names at the time it says.
    pub fn due_with(&self, instead: impl Fn(usize) -> Option<Time>) -> Time {
        let ends = self
            .marks
            .busy()
            .map(|n| instead(n).map_or_else(|| self.ch[n].shows(), |t| t.0));
        Time(ends.fold(Time::NEVER.0, u64::min))
    }

    /// `b` was moved at `t`, whole, or up to an access the bus `failed`, which stops the channel. `clock` is the DSP's.
    pub fn done(&mut self, b: &Burst, failed: bool, t: Time, clock: ClockDomain, fx: &mut Effects) {
        self.turn = b.channel as u8;
        let n = b.channel;
        let c = &mut self.ch[n];
        let moved = c.left - b.at.left;
        self.n_elements = self.n_elements.wrapping_add(u64::from(moved));
        c.asked = false;
        c.r[reg::CSR] &= !event::SYNC;
        if failed {
            c.r[reg::CCR] &= !ccr::EN;
            self.mark(n);
            self.n_refused = self.n_refused.wrapping_add(1);
            self.tell(n, event::TOUT, fx);
            return;
        }
        let starts_last = c.left == c.en && c.frames == 1;
        let half = c.en / 2;
        c.owed = if c.left > half && b.at.left <= half {
            event::HALF
        } else {
            0
        };
        (c.src, c.dst, c.left) = (b.at.src, b.at.dst, b.at.left);
        c.r[reg::CSAC] = c.src as u16;
        c.r[reg::CDAC] = c.dst as u16;
        if c.left == 0 {
            c.owed |= event::FRAME;
            c.frames -= 1;
            c.left = c.en;
            if c.frames == 0 {
                c.owed |= event::BLOCK;
                self.n_blocks = self.n_blocks.wrapping_add(1);
            }
        }
        let (from, to) = c.ports();
        let clocks = from.clocks(c.width()) + to.clocks(c.width());
        c.busy = true;
        c.end = clock.edge_time(t, u64::from(moved) * clocks).0;
        self.mark(n);
        if starts_last {
            self.tell(n, event::LAST, fx);
        }
    }

    /// The pieces that end by `t`.
    pub fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        self.know();
        for n in self.marks.busy() {
            self.end(n, t, fx);
        }
    }

    /// Channel `n`'s piece, if it ends by `t`.
    fn end(&mut self, n: usize, t: Time, fx: &mut Effects) {
        let apart = self.apart();
        let c = &mut self.ch[n];
        if !c.busy || c.end > t.0 {
            return;
        }
        c.busy = false;
        let owed = core::mem::take(&mut c.owed);
        if owed & event::BLOCK != 0 {
            if c.control() & ccr::AUTO_INIT == 0 {
                c.r[reg::CCR] &= !ccr::EN;
            } else if c.control() & (ccr::REPEAT | ccr::END_PROG) != 0 {
                c.begin(apart);
            } else {
                c.waits = true;
            }
        }
        self.mark(n);
        if owed != 0 {
            self.tell(n, owed, fx);
        }
    }

    // --- the registers -------------------------------------------------------------------------------------------

    /// The channel a word belongs to and its register there.
    const fn channel(word: u32) -> Option<(usize, usize)> {
        let (n, r) = ((word / STRIDE) as usize, (word % STRIDE) as usize);
        if n < CHANNELS && r < reg::COUNT {
            Some((n, r))
        } else {
            None
        }
    }

    /// Whether `word` is a register of a channel that is off. An access that leaves it so moves nothing but the register:
    /// no piece is ready for it, it has no time of its own, and what waits for the other channels stands.
    #[must_use]
    pub const fn off(&self, word: u32) -> bool {
        match Self::channel(word) {
            Some((n, _)) => !self.ch[n].enabled(),
            None => false,
        }
    }

    /// The register at `word`, with no read's effect; `None` where there is none.
    #[must_use]
    pub const fn value(&self, word: u32) -> Option<u16> {
        match Self::channel(word) {
            Some((n, r)) => Some(self.ch[n].r[r]),
            None if word >= GCR && word <= GSCR => Some(self.global[(word - GCR) as usize]),
            None => None,
        }
    }

    /// `DMA_CCR` of channel `n` written.
    fn control(&mut self, n: usize, v: u16) {
        let apart = self.apart();
        let c = &mut self.ch[n];
        let was = c.enabled();
        // the event kept is its line's
        c.asked &= (c.control() ^ v) & ccr::SYNC == 0;
        // bit 10 is reserved
        c.r[reg::CCR] = v & !(1 << 10);
        if c.enabled() && !was {
            c.busy = false;
            c.owed = 0;
            c.r[reg::CSR] &= !event::SYNC;
            if c.asked {
                c.r[reg::CSR] |= event::SYNC;
            }
            c.begin(apart);
        } else if !c.enabled() {
            c.busy = false;
            c.owed = 0;
            c.waits = false;
            c.r[reg::CSR] &= !event::SYNC;
        } else if c.waits && v & (ccr::REPEAT | ccr::END_PROG) != 0 {
            c.begin(apart);
        }
        self.mark(n);
    }

    /// The report's line, where a channel has worked.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        write!(
            f,
            "dsp       DMA: {} element(s) in {} block(s), {} event(s) dropped, {} access(es) refused",
            self.n_elements, self.n_blocks, self.n_drops, self.n_refused
        )
    }
}

impl Device for DspDma {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.dsp.dma`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.dsp.dma",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        let word = a.off / 2;
        let Some(v) = self.value(word) else {
            fx.count_unknown(false);
            return 0;
        };
        if let Some((n, reg::CSR)) = Self::channel(word) {
            // the event under way stays, as in the system DMA [S: TI has a read clear every bit]
            self.ch[n].r[reg::CSR] &= event::SYNC;
        }
        u32::from(v)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        self.catch_up(a.time, fx);
        let (word, v) = (a.off / 2, v as u16);
        match Self::channel(word) {
            Some((n, reg::CCR)) => self.control(n, v),
            Some((_, reg::CSR)) => fx.count_ro_write(),
            Some((n, reg::CICR)) => self.ch[n].r[reg::CICR] = v & 0x3F,
            Some((n, r)) => self.ch[n].r[r] = v,
            None => match word {
                GCR => self.global[0] = v & 0xF,
                GTCR => self.global[1] = v & 3,
                GSCR => self.global[2] = v & DINDXMD,
                _ => fx.count_unknown(true),
            },
        }
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.value(off / 2).map_or(0, u32::from))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        *self = DspDma {
            n_elements: self.n_elements,
            n_blocks: self.n_blocks,
            n_drops: self.n_drops,
            n_refused: self.n_refused,
            ..DspDma::new(self.nets)
        };
    }
}

impl Timed for DspDma {
    fn next_due(&self) -> Time {
        let ends = self.marks.busy().map(|n| self.ch[n].shows());
        Time(ends.fold(Time::NEVER.0, u64::min))
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
