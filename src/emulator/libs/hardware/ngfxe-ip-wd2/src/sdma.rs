// SPDX-License-Identifier: MPL-2.0

//! SDMA, the PDA generation's system DMA at `0x0C3A3000` (`0x200` bytes) on TIKU's die \[C:fw\]: eight copy channels
//! of Nokia's `IOCV` layout, a bus master with its own view.
//!
//! The register names are Nokia's register tool's, device "TikuEdge v1.1" \[C:fw\]: eight channels of twelve ([`reg`]),
//! `0x40` apart. The tool marks `SRCS` and `DSTS` write-only (code 2), so their reads are refused.
//!
//! The registers are a store, but `ID` reads [`CHANNEL_ID`] whatever is written \[C:fw: the boot block checks every
//! channel and asserts on a failure\]. A `COMMAND` write with [`START`] set starts the channel \[C:run: 05.50's driver
//! writes `2` last, after the pointers, increments, sizes and the count, and `0` to stop\]. The block has no bus: the
//! node takes the start ([`Sdma::take_started`]) and moves what its reading of the driver covers, the display
//! transfer: the channel's registers as one [`Transfer`] ([`Sdma::transfer`]), its elements moved through the node's
//! bus ([`Transfer::run`]) and the channel left as a finished transfer leaves it ([`Sdma::finish`]). Any other channel
//! stays a store.
//!
//! In the master's view, the die's own space (the MCU's from `0x0C000000`) sits [`VIEW_OFFSET`] above the MCU's
//! \[C:fw: the driver's per-request table names the display port's FIFO `0x103CB008` and ACCIF's receive word
//! `0x1034857C`; its stop takes the offset off a destination it reads back\]. The SDRAM is where the MCU has it
//! ([`Sdma::mcu_address`]). The reset values are 0 \[U\].

use ngfxe_emu_bus::{Bus, BusObserver, ByteOrder, Device, DeviceSet, Fidelity, Rung, regs};
use ngfxe_emu_core::{Access, AccessCtx, Ctx, Effects, ResetKind, Width};
use ngfxe_emu_state::Visit;

/// The block's base on TIKU's die \[C:fw\].
pub const BASE: u32 = 0x0C3A_3000;
/// Its window \[C:fw\].
pub const SIZE: u32 = 0x200;
/// The channels.
pub const CHANNELS: usize = 8;
/// A channel's registers.
pub const CHANNEL_WORDS: usize = 12;
/// A channel's stride.
pub const CHANNEL: u32 = 0x40;
/// What each channel's `ID` reads \[C:fw\].
pub const CHANNEL_ID: u32 = 0x6E;
/// `COMMAND`'s start bit.
pub const START: u32 = 1 << 1;
/// Where the master's view puts on-chip memory: from [`VIEW_LOW`], its address less this is the MCU's.
pub const VIEW_OFFSET: u32 = 0x0400_0000;
/// The first address of the master's view that is on-chip memory moved by [`VIEW_OFFSET`].
pub const VIEW_LOW: u32 = 0x1000_0000;
/// The first address past the moved range (the MCU's space ends at `0x10000000` \[D\]).
pub const VIEW_HIGH: u32 = 0x1400_0000;

/// The registers' offsets within a channel.
pub mod reg {
    /// `ID`.
    pub const ID: u32 = 0x00;
    /// `MODE`.
    pub const MODE: u32 = 0x04;
    /// `COMMAND`.
    pub const COMMAND: u32 = 0x08;
    /// `BUFFER`.
    pub const BUFFER: u32 = 0x0C;
    /// `GAUGE`.
    pub const GAUGE: u32 = 0x10;
    /// `SRCP`: the source pointer.
    pub const SRCP: u32 = 0x14;
    /// `SRCI`.
    pub const SRCI: u32 = 0x18;
    /// `SRCS` (write-only).
    pub const SRCS: u32 = 0x1C;
    /// `DSTP`: the destination pointer.
    pub const DSTP: u32 = 0x20;
    /// `DSTI`.
    pub const DSTI: u32 = 0x24;
    /// `DSTS` (write-only).
    pub const DSTS: u32 = 0x28;
    /// `COUNT`.
    pub const COUNT: u32 = 0x2C;
}

/// The block. Its fields are its section's, in order.
#[derive(Clone, PartialEq, Eq, Debug, Visit)]
#[schema(prefix = "s->")]
pub struct Sdma {
    /// Every channel's words, channel after channel.
    #[state]
    pub words: [u32; CHANNELS * CHANNEL_WORDS],
    /// `COMMAND` writes.
    #[state]
    pub n_commands: u64,
    /// The channels a `COMMAND` write started that the node has not taken yet (within one access).
    #[skip(transient)]
    started: u8,
}

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`tiku.sdma` on TIKU's node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("sdma", STATE_VERSION);

impl Default for Sdma {
    fn default() -> Self {
        Sdma::new()
    }
}

impl Sdma {
    /// The block at its reset.
    #[must_use]
    pub const fn new() -> Sdma {
        Sdma {
            words: [0; CHANNELS * CHANNEL_WORDS],
            n_commands: 0,
            started: 0,
        }
    }

    /// The word at `off` (a channel's register), if the window has one there.
    #[must_use]
    pub const fn index(off: u32) -> Option<usize> {
        let (c, w) = ((off / CHANNEL) as usize, (off % CHANNEL) / 4);
        if off >= SIZE || off & 3 != 0 || w as usize >= CHANNEL_WORDS {
            None
        } else {
            Some(c * CHANNEL_WORDS + w as usize)
        }
    }

    /// A channel's register.
    #[must_use]
    pub const fn word(&self, channel: usize, reg: u32) -> u32 {
        match Sdma::index(channel as u32 * CHANNEL + reg) {
            Some(i) => self.words[i],
            None => 0,
        }
    }

    /// The reset: every word 0, the count kept.
    pub fn reset_state(&mut self) {
        self.words = [0; CHANNELS * CHANNEL_WORDS];
    }

    fn word_rd(&mut self, a: &Access, _: &mut Effects) -> u32 {
        Sdma::index(a.off).map_or(0, |i| self.words[i])
    }

    fn id_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        CHANNEL_ID
    }

    fn word_wr(&mut self, a: &Access, _: &mut Effects, v: u32) {
        if let Some(i) = Sdma::index(a.off) {
            self.words[i] = v;
        }
    }

    fn command_wr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.n_commands = self.n_commands.wrapping_add(1);
        self.word_wr(a, fx, v);
        if v & START != 0 {
            self.started |= 1 << ((a.off / CHANNEL) & 7);
        }
    }

    /// A channel a `COMMAND` write started since the last call, the lowest first; `None` when none waits.
    pub fn take_started(&mut self) -> Option<usize> {
        if self.started == 0 {
            return None;
        }
        let ch = self.started.trailing_zeros() as usize;
        self.started &= !(1 << ch);
        Some(ch)
    }

    /// Sets a channel's register, as the node that moves the channel leaves it.
    pub fn set_word(&mut self, channel: usize, reg: u32, v: u32) {
        if let Some(i) = Sdma::index(channel as u32 * CHANNEL + reg) {
            self.words[i] = v;
        }
    }

    /// The MCU's address of the master's address `a`.
    #[must_use]
    pub const fn mcu_address(a: u32) -> u32 {
        if a >= VIEW_LOW && a < VIEW_HIGH {
            a - VIEW_OFFSET
        } else {
            a
        }
    }

    /// Channel `ch`'s transfer as its registers stand: `COUNT` + 1 elements of `SRCS` bits from `SRCP` (step `SRCI`) to
    /// `DSTP` (step `DSTI`), each `DSTS` bits wide. `None` where a size is not 8, 16 or 32 bits, which no driver read
    /// writes: such a start moves nothing.
    #[must_use]
    pub const fn transfer(&self, ch: usize) -> Option<Transfer> {
        let (Some(src_width), Some(dst_width)) = (element(self.word(ch, reg::SRCS)), element(self.word(ch, reg::DSTS)))
        else {
            return None;
        };
        Some(Transfer {
            src: self.word(ch, reg::SRCP),
            src_step: self.word(ch, reg::SRCI),
            src_width,
            dst: self.word(ch, reg::DSTP),
            dst_step: self.word(ch, reg::DSTI),
            dst_width,
            count: self.word(ch, reg::COUNT) as u64 + 1,
        })
    }

    /// Channel `ch` as transfer `t` leaves it once moved: its pointers past the last element, `COMMAND` 0, so the
    /// driver's stop finds it idle \[S: what the hardware leaves is not read\].
    pub fn finish(&mut self, ch: usize, t: &Transfer) {
        self.set_word(ch, reg::SRCP, t.src);
        self.set_word(ch, reg::DSTP, t.dst);
        self.set_word(ch, reg::COMMAND, 0);
    }
}

/// The width of an element of `size` bits, a size register's value.
const fn element(size: u32) -> Option<Width> {
    match size {
        0x08 => Some(Width::W8),
        0x10 => Some(Width::W16),
        0x20 => Some(Width::W32),
        _ => None,
    }
}

/// A channel's transfer ([`Sdma::transfer`]): its pointers in the master's view, as they advance.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Transfer {
    /// The next element's source.
    pub src: u32,
    /// The source's step (`SRCI`).
    pub src_step: u32,
    /// The source's element (`SRCS`).
    pub src_width: Width,
    /// The next element's destination.
    pub dst: u32,
    /// The destination's step (`DSTI`).
    pub dst_step: u32,
    /// The destination's element (`DSTS`).
    pub dst_width: Width,
    /// The elements left.
    pub count: u64,
}

impl Transfer {
    /// Moves every element at once through `bus`, each access with `ac` (the master's): a load at the source in its
    /// width, then a store of it at the destination in its own, both addresses taken to the MCU's
    /// ([`Sdma::mcu_address`]), the pointers stepping after each element. The transfer's time is not modelled
    /// (known-limitations row `ngfxe-ip-wd2::sdma`).
    pub fn run<D, O, B>(&mut self, bus: &mut Bus<'_, D, O, B>, ac: &AccessCtx)
    where
        D: DeviceSet + ?Sized,
        O: BusObserver + ?Sized,
        B: ByteOrder,
    {
        while self.count != 0 {
            let a = Sdma::mcu_address(self.src);
            let v = match self.src_width {
                Width::W8 => u32::from(bus.read8(ac, a)),
                Width::W16 => u32::from(bus.read16(ac, a)),
                Width::W32 => bus.read32(ac, a),
            };
            let b = Sdma::mcu_address(self.dst);
            match self.dst_width {
                Width::W8 => bus.write8(ac, b, v as u8),
                Width::W16 => bus.write16(ac, b, v as u16),
                Width::W32 => bus.write32(ac, b, v),
            }
            self.src = self.src.wrapping_add(self.src_step);
            self.dst = self.dst.wrapping_add(self.dst_step);
            self.count -= 1;
        }
    }
}

regs! {
    /// SDMA's table, in the register tool's names.
    pub const REGS: RegTable<Sdma> = "SDMA" {
        0x0000 "[0].ID"       L0 off rw(Sdma::id_rd, Sdma::word_wr);
        0x0004 "[0].MODE"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0008 "[0].COMMAND"  L0 off rw(Sdma::word_rd, Sdma::command_wr);
        0x000C "[0].BUFFER"   L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0010 "[0].GAUGE"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0014 "[0].SRCP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0018 "[0].SRCI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x001C "[0].SRCS"     L0 off w(Sdma::word_wr);
        0x0020 "[0].DSTP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0024 "[0].DSTI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0028 "[0].DSTS"     L0 off w(Sdma::word_wr);
        0x002C "[0].COUNT"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0040 "[1].ID"       L0 off rw(Sdma::id_rd, Sdma::word_wr);
        0x0044 "[1].MODE"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0048 "[1].COMMAND"  L0 off rw(Sdma::word_rd, Sdma::command_wr);
        0x004C "[1].BUFFER"   L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0050 "[1].GAUGE"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0054 "[1].SRCP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0058 "[1].SRCI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x005C "[1].SRCS"     L0 off w(Sdma::word_wr);
        0x0060 "[1].DSTP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0064 "[1].DSTI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0068 "[1].DSTS"     L0 off w(Sdma::word_wr);
        0x006C "[1].COUNT"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0080 "[2].ID"       L0 off rw(Sdma::id_rd, Sdma::word_wr);
        0x0084 "[2].MODE"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0088 "[2].COMMAND"  L0 off rw(Sdma::word_rd, Sdma::command_wr);
        0x008C "[2].BUFFER"   L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0090 "[2].GAUGE"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0094 "[2].SRCP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0098 "[2].SRCI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x009C "[2].SRCS"     L0 off w(Sdma::word_wr);
        0x00A0 "[2].DSTP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00A4 "[2].DSTI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00A8 "[2].DSTS"     L0 off w(Sdma::word_wr);
        0x00AC "[2].COUNT"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00C0 "[3].ID"       L0 off rw(Sdma::id_rd, Sdma::word_wr);
        0x00C4 "[3].MODE"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00C8 "[3].COMMAND"  L0 off rw(Sdma::word_rd, Sdma::command_wr);
        0x00CC "[3].BUFFER"   L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00D0 "[3].GAUGE"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00D4 "[3].SRCP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00D8 "[3].SRCI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00DC "[3].SRCS"     L0 off w(Sdma::word_wr);
        0x00E0 "[3].DSTP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00E4 "[3].DSTI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x00E8 "[3].DSTS"     L0 off w(Sdma::word_wr);
        0x00EC "[3].COUNT"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0100 "[4].ID"       L0 off rw(Sdma::id_rd, Sdma::word_wr);
        0x0104 "[4].MODE"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0108 "[4].COMMAND"  L0 off rw(Sdma::word_rd, Sdma::command_wr);
        0x010C "[4].BUFFER"   L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0110 "[4].GAUGE"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0114 "[4].SRCP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0118 "[4].SRCI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x011C "[4].SRCS"     L0 off w(Sdma::word_wr);
        0x0120 "[4].DSTP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0124 "[4].DSTI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0128 "[4].DSTS"     L0 off w(Sdma::word_wr);
        0x012C "[4].COUNT"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0140 "[5].ID"       L0 off rw(Sdma::id_rd, Sdma::word_wr);
        0x0144 "[5].MODE"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0148 "[5].COMMAND"  L0 off rw(Sdma::word_rd, Sdma::command_wr);
        0x014C "[5].BUFFER"   L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0150 "[5].GAUGE"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0154 "[5].SRCP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0158 "[5].SRCI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x015C "[5].SRCS"     L0 off w(Sdma::word_wr);
        0x0160 "[5].DSTP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0164 "[5].DSTI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0168 "[5].DSTS"     L0 off w(Sdma::word_wr);
        0x016C "[5].COUNT"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0180 "[6].ID"       L0 off rw(Sdma::id_rd, Sdma::word_wr);
        0x0184 "[6].MODE"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0188 "[6].COMMAND"  L0 off rw(Sdma::word_rd, Sdma::command_wr);
        0x018C "[6].BUFFER"   L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0190 "[6].GAUGE"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0194 "[6].SRCP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x0198 "[6].SRCI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x019C "[6].SRCS"     L0 off w(Sdma::word_wr);
        0x01A0 "[6].DSTP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01A4 "[6].DSTI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01A8 "[6].DSTS"     L0 off w(Sdma::word_wr);
        0x01AC "[6].COUNT"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01C0 "[7].ID"       L0 off rw(Sdma::id_rd, Sdma::word_wr);
        0x01C4 "[7].MODE"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01C8 "[7].COMMAND"  L0 off rw(Sdma::word_rd, Sdma::command_wr);
        0x01CC "[7].BUFFER"   L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01D0 "[7].GAUGE"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01D4 "[7].SRCP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01D8 "[7].SRCI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01DC "[7].SRCS"     L0 off w(Sdma::word_wr);
        0x01E0 "[7].DSTP"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01E4 "[7].DSTI"     L0 off rw(Sdma::word_rd, Sdma::word_wr);
        0x01E8 "[7].DSTS"     L0 off w(Sdma::word_wr);
        0x01EC "[7].COUNT"    L0 off rw(Sdma::word_rd, Sdma::word_wr);
    }
}

impl Device for Sdma {
    const FIDELITY: Fidelity = Fidelity {
        device: "sdma",
        rung: Rung::L0,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        REGS.write(self, a, v, fx);
    }

    /// Side-effect free: a channel's word; 0 for anything else.
    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(Sdma::index(off).map_or(0, |i| self.words[i]))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.reset_state();
    }
}
