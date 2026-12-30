// SPDX-License-Identifier: MPL-2.0

//! The camera interface at [`BASE`]: a camera module's eight data lines with its picture, line and byte signals, a FIFO
//! of 128 words, an interrupt and a request of the system DMA \[C:doc: SPRU684\].
//!
//! **A picture.** The interface starts with the rise of the picture's signal, `CAM.VS`, so that a picture is taken from
//! its beginning. A byte counts while that signal and the line's, `CAM.HS`, are high and the line clock is let in
//! (`LCLK_EN`). Four make a word, the first in its top byte; with `ORDERCAMD` the bytes of each pair change places
//! \[C:doc: figures 4 and 5; C:fw: the 9500's picture library takes a pair's first pixel from bits 23 to 16 and its
//! second from bits 7 to 0, `0x50F88754` to `0x50F887A8`\]. What there is of a word when either signal falls is lost.
//!
//! **The FIFO.** A word that finds it full is lost, and `FIFO_FULL` says that it filled up. At `THRESHOLD` words it asks:
//! by `DATA_TRANSFER`, and with `DMA` by a pulse of the DMA's request. It asks again once those words were read and as
//! many are there. A threshold of 0 counts as 1 \[S: TI's text has it ask with every word, and has it ask without
//! any\]. `RAZ_FIFO` holds the FIFO empty, the status and the peak counter at 0, and ends the picture under way: the
//! next one is taken again. A request that nobody served falls with the words it was for \[D: the 7710's driver lets
//! pictures pass before it takes one (`0x502DF7D8`), and that one has to begin with its own first word\].
//!
//! **The interrupt** is a level: it stands while `IT_STATUS` has a flag whose enable in `MODE` is set. A read clears the
//! flags and with them the interrupt. A flag is set only while its interrupt is enabled: what happens before is not
//! told afterwards \[W: Linux's driver of this interface, `omap1_camera.c`, which ran on an OMAP1510: it disables
//! `V_DOWN` before each picture's end, enables it at the next one's start, and would take a flag from between for an
//! error; C:fw: the 9500's driver enables `V_DOWN` when a picture is asked for (`0x5010B0FC`) and does not clear the
//! status before; S: the same for the flags of the FIFO and of the lines\].
//!
//! The camera is the board's: the node gives its signals ([`Camera::vertical`], [`Camera::horizontal`]) and its bytes
//! ([`Camera::bytes`]), and takes the module's clock ([`Camera::clock_out`]) and its reset ([`Camera::reset_out`]). The
//! bytes come in pieces of up to [`Camera::at_once`] words, so the peak counter shows a piece where the chip's shows
//! what the DMA left waiting.
//!
//! `MCLK_EN` clocks the block: without it no signal is seen. Its registers answer all the same \[S: TI only says to set
//! it before\]. The 48 MHz of three of `CAM.EXCLK`'s rates are always there where `DPLL_EN` asks for them.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, Ctx, Effects, NetId, ResetKind, Width};

/// Its base \[C:doc: SPRU684 table 3\].
pub const BASE: u32 = 0xFFFB_6800;
/// Its window.
pub const SIZE: u32 = 0x100;
/// The FIFO's words.
pub const FIFO: usize = 128;

/// `CTRLCLOCK`.
pub const CTRLCLOCK: u32 = 0x00;
/// `IT_STATUS`, read-only: a read clears it.
pub const IT_STATUS: u32 = 0x04;
/// `MODE`.
pub const MODE: u32 = 0x08;
/// `STATUS`, read-only: the two signals.
pub const STATUS: u32 = 0x0C;
/// `CAMDATA`, read-only: a read takes the FIFO's oldest word.
pub const CAMDATA: u32 = 0x10;
/// `GPIO`: the camera module's reset.
pub const GPIO: u32 = 0x14;
/// `PEAK_COUNTER`: the most words the FIFO held.
pub const PEAK_COUNTER: u32 = 0x18;

/// `CTRLCLOCK`'s `LCLK_EN`: the camera's byte clock let in.
pub const LCLK_EN: u32 = 1 << 7;
/// `CTRLCLOCK`'s `DPLL_EN`: the 48 MHz source.
pub const DPLL_EN: u32 = 1 << 6;
/// `CTRLCLOCK`'s `MCLK_EN`: the block's clock.
pub const MCLK_EN: u32 = 1 << 5;
/// `CTRLCLOCK`'s `CAMEXCLK_EN`: the camera module's clock let out.
pub const CAMEXCLK_EN: u32 = 1 << 4;

/// `MODE`'s `RAZ_FIFO`.
pub const RAZ_FIFO: u32 = 1 << 18;
/// `MODE`'s `EN_FIFO_FULL`.
pub const EN_FIFO_FULL: u32 = 1 << 17;
/// `MODE`'s `EN_NIRQ`: the interrupt of the threshold.
pub const EN_NIRQ: u32 = 1 << 16;
/// `MODE`'s `THRESHOLD`, seven bits from this one on.
pub const THRESHOLD: u32 = 9;
/// `MODE`'s `DMA`.
pub const DMA: u32 = 1 << 8;
/// `MODE`'s `EN_H_DOWN`.
pub const EN_H_DOWN: u32 = 1 << 7;
/// `MODE`'s `EN_H_UP`.
pub const EN_H_UP: u32 = 1 << 6;
/// `MODE`'s `EN_V_DOWN`.
pub const EN_V_DOWN: u32 = 1 << 5;
/// `MODE`'s `EN_V_UP`.
pub const EN_V_UP: u32 = 1 << 4;
/// `MODE`'s `ORDERCAMD`.
pub const ORDERCAMD: u32 = 1 << 3;

/// `IT_STATUS`'s `DATA_TRANSFER`.
pub const DATA_TRANSFER: u32 = 1 << 5;
/// `IT_STATUS`'s `FIFO_FULL`.
pub const FIFO_FULL: u32 = 1 << 4;
/// `IT_STATUS`'s `H_DOWN`: a line ended.
pub const H_DOWN: u32 = 1 << 3;
/// `IT_STATUS`'s `H_UP`: a line started.
pub const H_UP: u32 = 1 << 2;
/// `IT_STATUS`'s `V_DOWN`: a picture ended.
pub const V_DOWN: u32 = 1 << 1;
/// `IT_STATUS`'s `V_UP`: a picture started.
pub const V_UP: u32 = 1 << 0;

/// `MODE` at reset: a threshold of 1.
pub const MODE_RESET: u32 = 1 << THRESHOLD;
/// The bits `MODE` keeps, the reserved lowest three with them.
const MODE_BITS: u32 = 0x0007_FFFF;
/// The peak counter's bits.
const PEAK: u8 = 0x7F;
/// The words of a piece while no interrupt counts them: a line of 176 pixels, and room for a DMA that is late.
const PIECE: usize = 96;

/// The nets the interface drives: the interrupt a level, the DMA's request pulses (wiring).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CameraNets {
    /// Its interrupt.
    pub irq: Option<NetId>,
    /// Its DMA request.
    pub dma: Option<NetId>,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("camif", STATE_VERSION);

/// The interface.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "c->")]
pub struct Camera {
    /// The nets it drives.
    #[skip(wiring)]
    pub nets: CameraNets,
    /// `CTRLCLOCK`.
    #[state]
    ctrl: u8,
    /// `MODE`.
    #[state]
    mode: u32,
    /// `IT_STATUS`.
    #[state]
    flags: u32,
    /// `GPIO`.
    #[state]
    reset_out: bool,
    /// `CAM.VS` is high.
    #[state]
    vs: bool,
    /// `CAM.HS` is high.
    #[state]
    hs: bool,
    /// The picture under way is taken: it began while the interface was ready.
    #[state]
    taking: bool,
    /// The bytes of the word under way ...
    #[state]
    part: [u8; 4],
    /// ... and how many.
    #[state]
    parts: u8,
    /// The FIFO, a ring ...
    #[state]
    fifo: [u32; FIFO],
    /// ... from its oldest word on ...
    #[state]
    first: u8,
    /// ... and how many it holds.
    #[state]
    level: u8,
    /// What an empty FIFO's read gives: the last word read \[S\].
    #[state]
    last: u32,
    /// `PEAK_COUNTER`.
    #[state]
    peak: u8,
    /// The words still to read for the last request: until then it asks for no more.
    #[state]
    asked: u8,
    /// The request fell, for the DMA to know at once.
    #[skip(transient)]
    fell: bool,
    /// Whether the interrupt stands.
    #[state]
    asks: bool,
    /// Pictures whose start was taken.
    #[state]
    pub n_pictures: u64,
    /// Words that came in.
    #[state]
    pub n_words: u64,
    /// Words that found the FIFO full.
    #[state]
    pub n_lost: u64,
}

impl Camera {
    /// The interface at its reset.
    #[must_use]
    pub const fn new(nets: CameraNets) -> Camera {
        Camera {
            nets,
            ctrl: 0,
            mode: MODE_RESET,
            flags: 0,
            reset_out: false,
            vs: false,
            hs: false,
            taking: false,
            part: [0; 4],
            parts: 0,
            fifo: [0; FIFO],
            first: 0,
            level: 0,
            last: 0,
            peak: 0,
            asked: 0,
            fell: false,
            asks: false,
            n_pictures: 0,
            n_words: 0,
            n_lost: 0,
        }
    }

    const fn has(&self, bit: u32) -> bool {
        self.ctrl as u32 & bit != 0
    }

    /// The words at which it asks.
    const fn threshold(&self) -> u8 {
        let n = (self.mode >> THRESHOLD & 0x7F) as u8;
        if n == 0 { 1 } else { n }
    }

    // --- the camera's side ---------------------------------------------------------------------------------------

    /// `CAM.EXCLK`, the camera module's clock, in Hz; `None` while it stands, or at a rate TI does not name \[S\].
    #[must_use]
    pub const fn clock_out(&self) -> Option<u32> {
        if !self.has(CAMEXCLK_EN) {
            return None;
        }
        let (hz, source) = match self.ctrl & 7 {
            0 => (12_000_000, MCLK_EN),
            2 => (6_000_000, MCLK_EN),
            4 => (9_600_000, DPLL_EN),
            5 => (24_000_000, DPLL_EN),
            6 => (8_000_000, DPLL_EN),
            _ => return None,
        };
        if self.has(source) { Some(hz) } else { None }
    }

    /// `CAM.RSTZ`, the camera module's reset: high lets it run.
    #[must_use]
    pub const fn reset_out(&self) -> bool {
        self.reset_out
    }

    /// Whether `CAM.VS` is high.
    #[must_use]
    pub const fn in_picture(&self) -> bool {
        self.vs
    }

    /// Whether `CAM.HS` is high.
    #[must_use]
    pub const fn in_line(&self) -> bool {
        self.hs
    }

    /// Whether the picture under way is taken: it began while the interface was ready, and nothing emptied the FIFO
    /// since.
    #[must_use]
    pub const fn taking(&self) -> bool {
        self.taking
    }

    /// Whether the FIFO has no room: what comes in is lost.
    #[must_use]
    pub const fn full(&self) -> bool {
        self.level as usize == FIFO
    }

    /// The most words a piece may have without software seeing it is one: those of the threshold where an interrupt
    /// counts them.
    #[must_use]
    pub const fn at_once(&self) -> usize {
        if self.mode & EN_NIRQ != 0 {
            self.threshold() as usize
        } else {
            PIECE
        }
    }

    /// `CAM.VS` goes `high`, or low: a picture starts or ends.
    pub fn vertical(&mut self, high: bool, fx: &mut Effects) {
        if high == self.vs {
            return;
        }
        self.vs = high;
        self.parts = 0;
        if !self.has(MCLK_EN) || self.mode & RAZ_FIFO != 0 {
            self.taking = false;
            return;
        }
        self.taking = high && self.has(LCLK_EN);
        self.n_pictures += u64::from(self.taking);
        self.flag(if high { V_UP } else { V_DOWN });
        self.settle(fx);
    }

    /// `CAM.HS` goes `high`, or low: a line starts or ends.
    pub fn horizontal(&mut self, high: bool, fx: &mut Effects) {
        if high == self.hs {
            return;
        }
        self.hs = high;
        self.parts = 0;
        if self.has(MCLK_EN) && self.mode & RAZ_FIFO == 0 {
            self.flag(if high { H_UP } else { H_DOWN });
            self.settle(fx);
        }
    }

    /// `data` come in on the eight lines, a byte with each of the camera's clocks.
    pub fn bytes(&mut self, data: &[u8], fx: &mut Effects) {
        if !(self.taking && self.vs && self.hs && self.has(MCLK_EN) && self.has(LCLK_EN)) {
            return;
        }
        for &b in data {
            self.part[usize::from(self.parts)] = b;
            self.parts += 1;
            if self.parts == 4 {
                self.parts = 0;
                self.word(fx);
            }
        }
        self.settle(fx);
    }

    /// A word is whole.
    fn word(&mut self, fx: &mut Effects) {
        self.n_words += 1;
        if self.full() {
            self.n_lost += 1;
            return;
        }
        let [a, b, c, d] = self.part;
        let word = u32::from_be_bytes(if self.mode & ORDERCAMD != 0 {
            [b, a, d, c]
        } else {
            [a, b, c, d]
        });
        self.fifo[(usize::from(self.first) + usize::from(self.level)) % FIFO] = word;
        self.level += 1;
        self.peak = self.peak.max(self.level.min(PEAK));
        if self.full() {
            self.flag(FIFO_FULL);
        }
        if self.level >= self.threshold() {
            self.flag(DATA_TRANSFER);
        }
        self.ask(fx);
    }

    // --- software's side -----------------------------------------------------------------------------------------

    /// Asks the DMA where the FIFO holds the threshold's words and the last request's were read.
    fn ask(&mut self, fx: &mut Effects) {
        if self.mode & DMA == 0 || self.asked != 0 || self.level < self.threshold() {
            return;
        }
        self.asked = self.threshold();
        if let Some(net) = self.nets.dma {
            fx.raise(net);
            fx.lower(net);
        }
    }

    /// The requests the interface makes with the words it holds, the one that stands among them, where each is served
    /// with `words` words: 0 where those are not the threshold's.
    #[must_use]
    pub const fn requests(&self, words: u16) -> u16 {
        if self.asked as u16 == words && self.asked == self.threshold() {
            (self.level / self.asked) as u16
        } else {
            0
        }
    }

    /// The words that many requests are for, read from the FIFO into `words` as by [`CAMDATA`].
    pub fn read_out(&mut self, words: &mut [u32], fx: &mut Effects) {
        for v in &mut words[..] {
            *v = self.fifo[usize::from(self.first) % FIFO];
            self.last = *v;
            self.first = (self.first + 1) % FIFO as u8;
        }
        self.level -= words.len() as u8;
        self.asked = 0;
        self.ask(fx);
    }

    /// Whether the request to the DMA fell since this was last asked.
    pub const fn fell(&mut self) -> bool {
        core::mem::replace(&mut self.fell, false)
    }

    /// The flags whose interrupts are enabled.
    const fn enabled(&self) -> u32 {
        let mut enabled = self.mode >> 4 & 0xF;
        if self.mode & EN_FIFO_FULL != 0 {
            enabled |= FIFO_FULL;
        }
        if self.mode & EN_NIRQ != 0 {
            enabled |= DATA_TRANSFER;
        }
        enabled
    }

    /// `flag` is set if its interrupt is enabled.
    const fn flag(&mut self, flag: u32) {
        self.flags |= flag & self.enabled();
    }

    /// The interrupt follows the flags.
    fn settle(&mut self, fx: &mut Effects) {
        let asks = self.flags & self.enabled() != 0;
        if asks != self.asks {
            self.asks = asks;
            if let Some(net) = self.nets.irq {
                if asks {
                    fx.raise(net);
                } else {
                    fx.lower(net);
                }
            }
        }
    }

    /// The register at `off`, with no read's effect.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        match off & !3 {
            CTRLCLOCK => self.ctrl as u32,
            IT_STATUS => self.flags,
            MODE => self.mode,
            STATUS => (self.hs as u32) << 1 | self.vs as u32,
            CAMDATA if self.level == 0 => self.last,
            CAMDATA => self.fifo[self.first as usize % FIFO],
            GPIO => self.reset_out as u32,
            PEAK_COUNTER => self.peak as u32,
            _ => 0,
        }
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        let v = self.value(a.off);
        match a.off & !3 {
            IT_STATUS => {
                self.flags = 0;
                self.settle(fx);
            }
            CAMDATA if self.level != 0 => {
                self.last = v;
                self.first = (self.first + 1) % FIFO as u8;
                self.level -= 1;
                self.asked = self.asked.saturating_sub(1);
                self.ask(fx);
            }
            _ => {}
        }
        lanes::read(v, a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        let v = lanes::merge(self.value(a.off), a, v);
        match a.off & !3 {
            CTRLCLOCK => self.ctrl = v as u8,
            MODE => {
                self.mode = v & MODE_BITS;
                if self.mode & RAZ_FIFO != 0 {
                    self.level = 0;
                    self.first = 0;
                    self.parts = 0;
                    self.peak = 0;
                    self.flags = 0;
                    self.taking = false;
                }
                if self.mode & DMA == 0 || self.level == 0 {
                    // the request falls
                    self.fell |= self.asked != 0;
                    self.asked = 0;
                }
                self.ask(fx);
                self.settle(fx);
            }
            GPIO => self.reset_out = v & 1 != 0,
            PEAK_COUNTER => self.peak = v as u8 & PEAK,
            _ => {}
        }
    }
}

regs! {
    /// The interface's registers.
    pub const REGS: RegTable<Camera> = "OMAP1 camera interface" {
        0x00 CTRLCLOCK    L1 off rw(Camera::rd, Camera::wr);
        0x04 IT_STATUS    L1 off r(Camera::rd);
        0x08 MODE         L1 off rw(Camera::rd, Camera::wr);
        0x0C STATUS       L1 off r(Camera::rd);
        0x10 CAMDATA      L1 off r(Camera::rd);
        0x14 GPIO         L1 off rw(Camera::rd, Camera::wr);
        0x18 PEAK_COUNTER L1 off rw(Camera::rd, Camera::wr);
    }
}

impl Device for Camera {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.camera`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.camera",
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
        Some(lanes::peek(self.value(off), off, w))
    }

    /// The camera's signals are its own: they stay, and the next picture is the first to be taken.
    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        *self = Camera {
            vs: self.vs,
            hs: self.hs,
            asks: self.asks,
            n_pictures: self.n_pictures,
            n_words: self.n_words,
            n_lost: self.n_lost,
            ..Camera::new(self.nets)
        };
        self.settle(&mut cx.fx);
    }
}
