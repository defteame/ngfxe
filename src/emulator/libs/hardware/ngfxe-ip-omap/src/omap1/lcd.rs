// SPDX-License-Identifier: MPL-2.0

//! The LCD controller at [`BASE`] \[C:doc: SPRU675\]: it reads frames through the system DMA's LCD channel and clocks
//! them out to a panel.
//!
//! The model keeps the time and leaves the pixels to the reader. Enabled, it runs frames of the length its timing
//! registers give; the node hears of each start and end ([`Lcd::take_frames`]), which the DMA channel's status needs,
//! and whoever shows the picture reads the frame buffer by [`Lcd::layout`]. Disabled in a frame, it finishes it, then
//! sets `Done` \[C:doc: table 22\]. A frame starts with its palette, whose load sets `PL` where `PLM` has one; a 1
//! written or `LCDEN` 0 clears it \[S: the manual gives no way\].
//!
//! Not here: the passive panels' dithering, the ac-bias count, and the errors `FUF` and `Sync`, which never read set.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// Its base \[C:doc: SPRU675 table 10\].
pub const BASE: u32 = 0xFFFE_C000;
/// Its window.
pub const SIZE: u32 = 0x100;

/// `LcdControl`.
pub const CONTROL: u32 = 0x00;
/// `LcdTiming0`.
pub const TIMING0: u32 = 0x04;
/// `LcdTiming1`.
pub const TIMING1: u32 = 0x08;
/// `LcdTiming2`.
pub const TIMING2: u32 = 0x0C;
/// `LcdStatus`.
pub const STATUS: u32 = 0x10;
/// `LcdSubpanel`.
pub const SUBPANEL: u32 = 0x14;

/// `LcdControl`'s `LCDEN`.
pub const LCDEN: u32 = 1 << 0;
/// `LcdControl`'s `DoneMask`: a 1 lets `Done` interrupt.
pub const DONE_MASK: u32 = 1 << 3;
/// `LcdControl`'s `LoadMask`: a 1 lets `PL` interrupt.
pub const LOAD_MASK: u32 = 1 << 4;
/// `LcdControl`'s `LCDTFT`.
pub const LCDTFT: u32 = 1 << 7;
/// `LcdStatus`'s `Done`.
pub const DONE: u32 = 1 << 0;
/// `LcdStatus`'s `PL`.
pub const PL: u32 = 1 << 6;
/// `LcdTiming2`'s reserved bits, which read 1 \[C:doc: §8.4\].
const TIMING2_ONES: u32 = 0xFC00_0000;
/// `LcdTiming0`'s `PPL`'s low bits, which read 1 \[C:doc: §8.2\].
const PPL_ONES: u32 = 0x0F;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("lcd", STATE_VERSION);

/// What happened to the frames since the node last asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frames {
    /// Frames that ended.
    pub ended: u32,
    /// Whether the controller stopped after them.
    pub stopped: bool,
}

/// The frame buffer's layout: a palette, then the pixels line after line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Pixels a line.
    pub width: u32,
    /// Lines.
    pub height: u32,
    /// Whether the panel is an active one: 12- and 16-bit pixels as they are in memory.
    pub active: bool,
    /// Whether the frame starts with its palette (`PLM` not data only).
    pub palette: bool,
}

/// What a line of the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// The frame buffer's.
    Memory,
    /// One pixel value all along: outside the subpanel.
    Fixed(u16),
}

/// The controller.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "l->")]
pub struct Lcd {
    /// The net its interrupt drives (wiring).
    #[skip(wiring)]
    pub irq: Option<NetId>,
    /// `LCD_CK`, `None` while it stands: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// `LcdControl`.
    #[state]
    pub control: u32,
    /// `LcdTiming0` to `LcdTiming2`.
    #[state]
    pub timing: [u32; 3],
    /// `LcdStatus`.
    #[state]
    pub status: u32,
    /// `LcdSubpanel`.
    #[state]
    pub subpanel: u32,
    /// A frame is under way ...
    #[state]
    pub running: bool,
    /// ... until this time.
    #[state]
    end: u64,
    /// Whether the interrupt stands.
    #[state]
    line: bool,
    /// Frames that ended.
    #[state]
    pub n_frames: u64,
    /// What the node has not heard of.
    #[skip(transient)]
    heard: Frames,
}

impl Lcd {
    /// The controller at its reset, off; the timings, unknown to TI, 0 \[S\].
    #[must_use]
    pub const fn new(irq: Option<NetId>) -> Lcd {
        Lcd {
            irq,
            clock: None,
            control: 0,
            timing: [0; 3],
            status: 0,
            subpanel: 0,
            running: false,
            end: 0,
            line: false,
            n_frames: 0,
            heard: Frames {
                ended: 0,
                stopped: false,
            },
        }
    }

    /// The frame buffer's layout as the registers give it.
    #[must_use]
    pub const fn layout(&self) -> Layout {
        Layout {
            width: ((self.timing[0] & 0x3FF) | PPL_ONES) + 1,
            height: (self.timing[1] & 0x3FF) + 1,
            active: self.control & LCDTFT != 0,
            palette: self.control >> 20 & 3 != 2,
        }
    }

    /// What line `n` shows \[C:doc: table 23, figure 19\]: `HOLS` puts the refreshed lines above the threshold, else
    /// they are those up to it.
    #[must_use]
    pub const fn shows(&self, n: u32) -> Line {
        if self.subpanel >> 31 == 0 {
            return Line::Memory;
        }
        let threshold = self.subpanel >> 16 & 0x3FF;
        let above = self.subpanel >> 29 & 1 != 0;
        if (n > threshold) == above {
            Line::Memory
        } else {
            Line::Fixed(self.subpanel as u16)
        }
    }

    /// `LCD_CK`s a frame \[C:doc: §8.2 to §8.4\].
    #[must_use]
    pub fn frame_clocks(&self) -> u64 {
        let [t0, t1, t2] = self.timing.map(u64::from);
        let layout = self.layout();
        let across = u64::from(layout.width) + (t0 >> 24) + 1 + (t0 >> 16 & 0xFF) + 1 + (t0 >> 10 & 0x3F) + 1;
        let down = u64::from(layout.height) + (t1 >> 24) + (t1 >> 16 & 0xFF) + (t1 >> 10 & 0x3F) + 1;
        across * down * (t2 & 0xFF).max(2)
    }

    /// What happened to the frames since the last call.
    pub fn take_frames(&mut self) -> Frames {
        core::mem::take(&mut self.heard)
    }

    /// The node gives `LCD_CK` (`None` while it stands) at `t`: a frame under way keeps its end.
    pub fn set_clock(&mut self, clock: Option<ClockDomain>, t: Time, fx: &mut Effects) {
        self.catch_up(t, fx);
        self.clock = clock;
        if self.control & LCDEN != 0 && !self.running {
            self.start(t);
            self.settle(fx);
        }
    }

    /// A frame starts at `t`: its palette first.
    fn start(&mut self, t: Time) {
        let Some(clock) = self.clock else {
            self.running = false;
            return;
        };
        self.running = true;
        self.end = clock.edge_time(t, self.frame_clocks()).0;
        if self.layout().palette {
            self.status |= PL;
        }
    }

    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        if !self.running || self.end > t.0 {
            return;
        }
        while self.running && self.end <= t.0 {
            self.n_frames += 1;
            self.heard.ended += 1;
            if self.control & LCDEN != 0 {
                self.start(Time(self.end));
            } else {
                self.running = false;
                self.heard.stopped = true;
                self.status |= DONE;
            }
        }
        self.settle(fx);
    }

    fn settle(&mut self, fx: &mut Effects) {
        let line = self.status & DONE != 0 && self.control & DONE_MASK != 0
            || self.status & PL != 0 && self.control & LOAD_MASK != 0;
        if line == self.line {
            return;
        }
        self.line = line;
        if let Some(net) = self.irq {
            if line {
                fx.raise(net);
            } else {
                fx.lower(net);
            }
        }
    }

    /// The register at `off`.
    #[must_use]
    pub const fn value(&self, off: u32) -> u32 {
        match off & !3 {
            CONTROL => self.control,
            TIMING0 => self.timing[0] | PPL_ONES,
            TIMING1 => self.timing[1],
            TIMING2 => self.timing[2] | TIMING2_ONES,
            STATUS => self.status,
            SUBPANEL => self.subpanel,
            _ => 0,
        }
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        lanes::read(self.value(a.off), a)
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let off = a.off & !3;
        if off == STATUS {
            self.status &= !(lanes::merge(0, a, v) & PL);
            self.settle(fx);
            return;
        }
        let v = lanes::merge(self.value(off), a, v);
        match off {
            CONTROL => {
                let was = self.control & LCDEN != 0;
                self.control = v & 0x01FF_F39B;
                let is = v & LCDEN != 0;
                if is && !was {
                    self.status &= !DONE;
                    if !self.running {
                        self.start(a.time);
                    }
                } else if was && !is {
                    self.status &= !PL;
                    if !self.running {
                        self.status |= DONE;
                    }
                }
            }
            SUBPANEL => self.subpanel = v & 0xA3FF_FFFF,
            _ => self.timing[((off - TIMING0) / 4) as usize] = v,
        }
        self.settle(fx);
    }
}

regs! {
    /// The controller's registers.
    pub const REGS: RegTable<Lcd> = "OMAP1 LCD controller" {
        0x00 LcdControl  L1 off rw(Lcd::rd, Lcd::wr);
        0x04 LcdTiming0  L1 off rw(Lcd::rd, Lcd::wr);
        0x08 LcdTiming1  L1 off rw(Lcd::rd, Lcd::wr);
        0x0C LcdTiming2  L1 off rw(Lcd::rd, Lcd::wr);
        0x10 LcdStatus   L1 off rw(Lcd::rd, Lcd::wr);
        0x14 LcdSubpanel L1 off rw(Lcd::rd, Lcd::wr);
    }
}

impl Device for Lcd {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.lcd`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.lcd",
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

    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        let running = self.running;
        *self = Lcd {
            clock: self.clock,
            line: self.line,
            n_frames: self.n_frames,
            heard: Frames {
                stopped: running,
                ..self.heard
            },
            ..Lcd::new(self.irq)
        };
        self.settle(&mut cx.fx);
    }
}

impl Timed for Lcd {
    fn next_due(&self) -> Time {
        if self.running { Time(self.end) } else { Time::NEVER }
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
