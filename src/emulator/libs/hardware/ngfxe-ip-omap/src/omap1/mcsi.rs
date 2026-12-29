// SPDX-License-Identifier: MPL-2.0

//! The multichannel serial interfaces, MCSI1 and MCSI2 at [`BASES`] among the DSP's peripherals: voice, a word a
//! channel and frame each way \[C:doc: SPRU685A\]. MCSI1 is meant for a Bluetooth chip, MCSI2 for a modem.
//!
//! **A frame** has one channel or sixteen of 3 to 16 bits, and spare clocks after them (`OVER_CLOCK_REG`). As the
//! master the port gives the bit clock, 12 MHz by `CLOCK_FREQUENCY_REG`, and the syncs, from its enable on
//! ([`Mcsi::take_frame`]). As the slave it takes the far side's ([`Mcsi::come`]). The words in `TX_REG` go out at a
//! frame's sync, high bit first; what came is in `RX_REG` when the last channel used has come.
//!
//! **Serving it.** The transmitter's flag rises a clock after its channel's word starts, the receiver's a clock after
//! its channel's word has come (TI: half a clock), each with its interrupt where `INTERRUPTS_REG` lets it; writing 1
//! releases it. With DMA the port asks for the next words as the last channel starts, and to be read when that has
//! come, and neither flag rises. An overflow and an underflow go with their flags \[S: TI names no other end of them\].
//! A frame of another length than set flags an error at the sync that ends it \[S: TI has the flag of a long one as
//! soon as it is too long\].
//!
//! While the port is enabled its parameters can't be written. The software reset disables it and clears the status.
//!
//! Not here: the sync's shape, place and polarity and the clock's edge, which both ends of a wire must agree on.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, ClockDomain, Ctx, Effects, NetId, ResetKind, Time, Timed, Width};

/// MCSI1's base and MCSI2's in the MPU's map, through its port into the DSP \[C:doc: SPRU685A §3.4\].
pub const BASES: [u32; 2] = [0xE101_2800, 0xE101_2000];
/// A port's window, whose second half holds no register.
pub const SIZE: u32 = 0x100;
/// The channels of a frame that has more than one.
pub const CHANNELS: usize = 16;

/// `CONTROL_REG`.
pub const CONTROL: u32 = 0x00;
/// `MAIN_PARAMETERS_REG`.
pub const MAIN: u32 = 0x02;
/// `INTERRUPTS_REG`.
pub const INTERRUPTS: u32 = 0x04;
/// `CHANNEL_USED_REG`.
pub const USED: u32 = 0x06;
/// `OVER_CLOCK_REG`.
pub const OVER: u32 = 0x08;
/// `CLOCK_FREQUENCY_REG`.
pub const CLOCK: u32 = 0x0A;
/// `STATUS_REG`.
pub const STATUS: u32 = 0x0C;
/// `TX_REG0`.
pub const TX: u32 = 0x40;
/// `RX_REG0`.
pub const RX: u32 = 0x60;

/// `CONTROL_REG`: the port runs.
pub const ENABLE: u16 = 1 << 0;
/// `CONTROL_REG`: the software reset.
pub const SW_RESET: u16 = 1 << 1;
/// `MAIN_PARAMETERS_REG`: the port is the master.
pub const MASTER: u16 = 1 << 6;
/// `MAIN_PARAMETERS_REG`: sixteen channels.
pub const MULTI: u16 = 1 << 7;
/// `MAIN_PARAMETERS_REG`: the transmitter's words by DMA.
pub const TX_DMA: u16 = 1 << 14;
/// `MAIN_PARAMETERS_REG`: the receiver's.
pub const RX_DMA: u16 = 1 << 15;

/// The status' bits and the interrupts', which are these where `INTERRUPTS_REG` has them on.
pub mod status {
    /// A frame of the wrong length ...
    pub const FRAME_ERROR: u16 = 1 << 0;
    /// ... too long a one.
    pub const LONG: u16 = 1 << 1;
    /// The receiver's channel has come.
    pub const RX_READY: u16 = 1 << 2;
    /// Its words before were not read.
    pub const RX_OVERFLOW: u16 = 1 << 3;
    /// The transmitter's channel has started.
    pub const TX_READY: u16 = 1 << 4;
    /// There were no new words for it.
    pub const TX_UNDERFLOW: u16 = 1 << 5;
}
use status::{FRAME_ERROR, LONG, RX_OVERFLOW, RX_READY, TX_READY, TX_UNDERFLOW};

/// The nets a port drives (wiring).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct McsiNets {
    /// The DSP's interrupts: the transmitter's, the receiver's and the frame error's.
    pub dsp: [Option<NetId>; 3],
    /// The MPU's one interrupt for the three.
    pub mpu: Option<NetId>,
    /// The transmitter's DMA request.
    pub tx_dma: Option<NetId>,
    /// The receiver's.
    pub rx_dma: Option<NetId>,
}

/// A frame that began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Its sync's time.
    pub at: Time,
    /// The channels' words, the first bit on top; the bits past a word's length and the channels not used are 0.
    pub words: [u16; CHANNELS],
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, one copy a port.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("mcsi", STATE_VERSION);

const NEVER: u64 = Time::NEVER.0;
/// Where the registers end.
const END: u32 = RX + 2 * CHANNELS as u32;
/// The registers below the words'.
const NREGS: usize = (STATUS / 2 + 1) as usize;

/// A port.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "m->")]
pub struct Mcsi {
    /// The nets it drives.
    #[skip(wiring)]
    pub nets: McsiNets,
    /// The 12 MHz clock, `None` while it stands: the node's to give, again after a load.
    #[skip(derived)]
    pub clock: Option<ClockDomain>,
    /// The registers in address order, the status last.
    #[state]
    r: [u16; NREGS],
    /// `TX_REG`.
    #[state]
    tx: [u16; CHANNELS],
    /// `RX_REG`.
    #[state]
    rx: [u16; CHANNELS],
    /// What the far side sends in the frame that runs.
    #[state]
    coming: [u16; CHANNELS],
    /// The running frame's sync; never while none has come since the enable.
    #[state]
    since: u64,
    /// The next sync, the port the master.
    #[state]
    next: u64,
    /// When the transmitter's flag or request comes in the running frame.
    #[state]
    tx_at: u64,
    /// The receiver's.
    #[state]
    rx_at: u64,
    /// `TX_REG` was written since its words last went out.
    #[state]
    fresh: bool,
    /// `RX_REG` was not read since words last came.
    #[state]
    unread: bool,
    /// Frames begun.
    #[state]
    pub n_frames: u64,
    /// The frame that began and the node has not taken.
    #[skip(transient)]
    opened: Option<Frame>,
}

impl Mcsi {
    /// A port at its reset, its words 0 \[S: TI leaves them open\].
    #[must_use]
    pub const fn new(nets: McsiNets) -> Mcsi {
        Mcsi {
            nets,
            clock: None,
            r: [0; NREGS],
            tx: [0; CHANNELS],
            rx: [0; CHANNELS],
            coming: [0; CHANNELS],
            since: NEVER,
            next: NEVER,
            tx_at: NEVER,
            rx_at: NEVER,
            fresh: false,
            unread: false,
            n_frames: 0,
            opened: None,
        }
    }

    const fn reg(&self, off: u32) -> u16 {
        self.r[(off / 2) as usize]
    }

    /// Whether the port runs and takes the far side's frames ([`Mcsi::come`]).
    #[must_use]
    pub const fn follows(&self) -> bool {
        self.reg(CONTROL) & ENABLE != 0 && self.reg(MAIN) & MASTER == 0
    }

    /// The bit clock the port gives as the master; `None` while it gives none.
    #[must_use]
    pub fn drives(&self) -> Option<ClockDomain> {
        let by = u64::from(self.reg(CLOCK) & 0x7FF);
        if self.reg(CONTROL) & ENABLE == 0 || self.reg(MAIN) & MASTER == 0 || by < 2 {
            return None;
        }
        let (num, den) = self.clock?.ratio();
        ClockDomain::new(num * by, den)
    }

    /// The bits of a word.
    fn bits(&self) -> u64 {
        u64::from(self.reg(MAIN) & 0xF) + 1
    }

    /// The clocks of a frame.
    fn length(&self) -> u64 {
        let channels = if self.reg(MAIN) & MULTI != 0 {
            CHANNELS as u64
        } else {
            1
        };
        channels * self.bits() + u64::from(self.reg(OVER) & 0x3FF)
    }

    /// Whether channel `n` has a word.
    const fn used(&self, n: usize) -> bool {
        if self.reg(MAIN) & MULTI != 0 {
            self.reg(USED) >> n & 1 != 0
        } else {
            n == 0
        }
    }

    /// The channel whose word's start or end is served: with DMA the last one used, else the one the interrupt names.
    fn served(&self, dma: u16, names: u16) -> u64 {
        if self.reg(MAIN) & MULTI == 0 {
            0
        } else if self.reg(MAIN) & dma != 0 {
            (0..CHANNELS).rev().find(|n| self.used(*n)).unwrap_or(0) as u64
        } else {
            u64::from(names & 0xF)
        }
    }

    /// `words` as the line has them: the channels used, each cut to its length.
    fn cut(&self, words: &[u16; CHANNELS]) -> [u16; CHANNELS] {
        let mask = u16::MAX << (16 - self.bits());
        core::array::from_fn(|n| if self.used(n) { words[n] & mask } else { 0 })
    }

    /// The interrupts as the status has them, where it was `was` with `on` let through.
    fn lines(&self, was: u16, on: u16, fx: &mut Effects) {
        const LINES: [(u16, u16); 3] = [(TX_READY, 1 << 9), (RX_READY, 1 << 8), (FRAME_ERROR, 1 << 10)];
        let up = |status: u16, on: u16| LINES.map(|(flag, lets)| status & flag != 0 && on & lets != 0);
        let (before, now) = (up(was, on), up(self.reg(STATUS), self.reg(INTERRUPTS)));
        let mut set = |net: Option<NetId>, before: bool, now: bool| match net {
            Some(net) if now && !before => fx.raise(net),
            Some(net) if before && !now => fx.lower(net),
            _ => {}
        };
        for (net, (before, now)) in self.nets.dsp.into_iter().zip(before.into_iter().zip(now)) {
            set(net, before, now);
        }
        set(self.nets.mpu, before.contains(&true), now.contains(&true));
    }

    /// The status' bits `clear` off, then `set` on.
    fn mark(&mut self, clear: u16, set: u16, fx: &mut Effects) {
        let was = self.reg(STATUS);
        self.r[(STATUS / 2) as usize] = was & !clear | set;
        self.lines(was, self.reg(INTERRUPTS), fx);
    }

    fn pulse(net: Option<NetId>, fx: &mut Effects) {
        if let Some(net) = net {
            fx.raise(net);
            fx.lower(net);
        }
    }

    /// A frame's sync at `t`, its bit clock `bit`.
    fn open(&mut self, t: u64, bit: &ClockDomain, fx: &mut Effects) -> Frame {
        let at = |clocks: u64| bit.edge_time(Time(t), clocks).0;
        if self.since != NEVER && self.reg(MAIN) & MASTER == 0 {
            let right = bit.edge_time(Time(self.since), self.length()).0;
            if t != right {
                let long = if t > right { LONG } else { 0 };
                self.mark(LONG, FRAME_ERROR | long, fx);
            }
        }
        self.since = t;
        self.n_frames = self.n_frames.wrapping_add(1);
        // the words start a clock behind the sync
        let tx = self.served(TX_DMA, self.reg(INTERRUPTS) >> 4);
        let rx = self.served(RX_DMA, self.reg(INTERRUPTS));
        self.tx_at = at(tx * self.bits() + 2);
        self.rx_at = at((rx + 1) * self.bits() + 2);
        if self.reg(MAIN) & MASTER != 0 {
            self.next = at(self.length());
            (self.tx_at, self.rx_at) = (self.tx_at.min(self.next), self.rx_at.min(self.next));
        }
        if !self.fresh {
            self.mark(0, TX_UNDERFLOW, fx);
        }
        self.fresh = false;
        Frame {
            at: Time(t),
            words: self.cut(&self.tx),
        }
    }

    /// The transmitter's word is on its way.
    fn started(&mut self, fx: &mut Effects) {
        self.tx_at = NEVER;
        if self.reg(MAIN) & TX_DMA != 0 {
            Self::pulse(self.nets.tx_dma, fx);
        } else {
            self.mark(0, TX_READY, fx);
        }
    }

    /// The receiver's word is there.
    fn came(&mut self, fx: &mut Effects) {
        self.rx_at = NEVER;
        let lost = if self.unread { RX_OVERFLOW } else { 0 };
        for (n, word) in self.cut(&self.coming).into_iter().enumerate() {
            if self.used(n) {
                self.rx[n] = word;
            }
        }
        self.unread = true;
        if self.reg(MAIN) & RX_DMA != 0 {
            self.mark(0, lost, fx);
            Self::pulse(self.nets.rx_dma, fx);
        } else {
            self.mark(0, RX_READY | lost, fx);
        }
    }

    fn catch_up(&mut self, t: Time, fx: &mut Effects) {
        loop {
            let due = self.next_due().0;
            if due > t.0 || due == NEVER {
                return;
            }
            if self.tx_at == due {
                self.started(fx);
            } else if self.rx_at == due {
                self.came(fx);
            } else if let Some(bit) = self.drives() {
                let frame = self.open(due, &bit, fx);
                self.opened = Some(frame);
            } else {
                self.next = NEVER;
            }
        }
    }

    /// A frame the port as the master began since the last call: the node gives its words to the far side and that
    /// one's to [`Mcsi::hear`].
    pub const fn take_frame(&mut self) -> Option<Frame> {
        self.opened.take()
    }

    /// The far side's words of the frame that runs, the first bit on top.
    pub const fn hear(&mut self, words: [u16; CHANNELS]) {
        self.coming = words;
    }

    /// The far side as the master begins a frame at `t` with its bit clock `bit` and its words `heard`: the port's words
    /// of it, `None` where the port takes no frames of another's.
    pub fn come(&mut self, t: Time, bit: ClockDomain, heard: [u16; CHANNELS], fx: &mut Effects) -> Option<Frame> {
        if !self.follows() {
            return None;
        }
        self.catch_up(t, fx);
        if self.tx_at != NEVER {
            self.started(fx);
        }
        if self.rx_at != NEVER {
            self.came(fx);
        }
        self.coming = heard;
        Some(self.open(t.0, &bit, fx))
    }

    /// The 12 MHz clock is `clock` from `t` on: a master that waited for it begins its frames, one that loses it stops.
    pub fn set_clock(&mut self, clock: Option<ClockDomain>, t: Time) {
        if clock == self.clock {
            return;
        }
        self.clock = clock;
        if self.reg(MAIN) & MASTER != 0 {
            self.stop();
            if self.drives().is_some() {
                self.next = t.0;
            }
        }
    }

    /// The frames stop.
    const fn stop(&mut self) {
        (self.since, self.next, self.tx_at, self.rx_at) = (NEVER, NEVER, NEVER, NEVER);
    }

    fn rd(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.catch_up(a.time, fx);
        if (RX..END).contains(&a.off) {
            self.unread = false;
        }
        u32::from(self.value(a.off & !1))
    }

    /// The register at `off` (even), with no read's effect.
    #[must_use]
    pub fn value(&self, off: u32) -> u16 {
        let n = (off / 2) as usize;
        match off {
            ..=STATUS => self.r[n],
            TX..RX => self.tx[n % CHANNELS],
            RX..END => self.rx[n % CHANNELS],
            _ => 0,
        }
    }

    fn wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.catch_up(a.time, fx);
        let (off, v) = (a.off & !1, v as u16);
        let n = (off / 2) as usize;
        match off {
            CONTROL => {
                let ran = self.reg(CONTROL) & ENABLE != 0;
                self.r[n] = if v & SW_RESET != 0 { SW_RESET } else { v & ENABLE };
                let runs = self.reg(CONTROL) & ENABLE != 0;
                if v & SW_RESET != 0 {
                    self.mark(u16::MAX, 0, fx);
                }
                if !runs {
                    self.stop();
                } else if !ran && self.drives().is_some() {
                    self.next = a.time.0;
                }
            }
            STATUS => {
                let mut clear = v & (FRAME_ERROR | RX_READY | TX_READY);
                for (flag, with) in [(FRAME_ERROR, LONG), (RX_READY, RX_OVERFLOW), (TX_READY, TX_UNDERFLOW)] {
                    if v & flag != 0 {
                        clear |= with;
                    }
                }
                self.mark(clear, 0, fx);
            }
            // the parameters: not while the port runs
            ..STATUS if self.reg(CONTROL) & ENABLE == 0 => {
                let on = self.reg(INTERRUPTS);
                self.r[n] = v;
                self.lines(self.reg(STATUS), on, fx);
            }
            TX..RX => {
                self.tx[n % CHANNELS] = v;
                self.fresh = true;
            }
            _ => {}
        }
    }
}

regs! {
    /// A port's registers.
    pub const REGS: RegTable<Mcsi> = "OMAP1 MCSI" {
        0x00 CONTROL_REG         L1 off rw(Mcsi::rd, Mcsi::wr);
        0x02 MAIN_PARAMETERS_REG L1 off rw(Mcsi::rd, Mcsi::wr);
        0x04 INTERRUPTS_REG      L1 off rw(Mcsi::rd, Mcsi::wr);
        0x06 CHANNEL_USED_REG    L1 off rw(Mcsi::rd, Mcsi::wr);
        0x08 OVER_CLOCK_REG      L1 off rw(Mcsi::rd, Mcsi::wr);
        0x0A CLOCK_FREQUENCY_REG L1 off rw(Mcsi::rd, Mcsi::wr);
        0x0C STATUS_REG          L1 off rw(Mcsi::rd, Mcsi::wr);
    }
}

impl Device for Mcsi {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.mcsi`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.mcsi",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        if a.off >= TX {
            self.rd(a, fx)
        } else {
            REGS.read(self, a, fx)
        }
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        if a.off >= TX {
            self.wr(a, fx, v);
        } else {
            REGS.write(self, a, v, fx);
        }
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(u32::from(self.value(off & !1)))
    }

    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        self.mark(u16::MAX, 0, &mut cx.fx);
        *self = Mcsi {
            clock: self.clock,
            n_frames: self.n_frames,
            ..Mcsi::new(self.nets)
        };
    }
}

impl Timed for Mcsi {
    fn next_due(&self) -> Time {
        Time(self.next.min(self.tx_at).min(self.rx_at))
    }

    fn advance(&mut self, now: Time, cx: &mut Ctx) {
        self.catch_up(now, &mut cx.fx);
    }
}
