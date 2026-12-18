// SPDX-License-Identifier: MPL-2.0

//! BRAIN / MIf at `0x06100000`: the UPP8M memory interface, its two DMA channels, its abort controller and its
//! eight-region MPU, the only block on the chip with genuine 32-bit registers.
//!
//! The register file is 262 halfword slots: 78 named (Nokia's 70 plus the eight Hi/Lo halves of the four inferred
//! `+0x100` registers), 181 declared holes and 3 absent slots (`+0x114/+0x118/+0x11C`, which other builds write). A
//! 32-bit access decomposes big-endian (`[off]` carries bits 31:16) into two halfword accesses through the same table,
//! so a word access to a hole still reaches the reserved-hole report and an undeclared width is counted, not faulted.
//! Names and offsets are \[C\] from Nokia's register file; the `+0x100` group's offsets and width are \[C\], its names
//! \[D\] (inferred from `hw_dma`'s use). Every reset value is 0; ESIM's are \[S\] (the list's resets are commentary).
//! MIfAbortEnR/EnR1 are set/clear pairs (bits 7:0 on, 15:8 off; set wins) \[D\]; MIfAbortIdR/IdR1 are
//! write-one-to-clear \[D\]; the MPU is storage, counted, never enforced.
//!
//! The DMA engine: `MIfChNCtlR` bit 0 starts a channel (I/O address, RAM address, size from whichever size register was
//! written last, width bit 7, direction bit 3), and bit 1 stops it \[D\]. One unit moves per request pulse from the
//! peripheral ([`BrainPort::dreq`] consumes a pulse newer than the channel's start), so the peripheral paces the
//! transfer and a channel aimed at an unmodelled peripheral waits. The I/O side is a halfword port (an 8-bit unit
//! travels in the low byte). The count register counts up from 0 \[D\]; every firmware reader takes it as a length.
//! Completion raises the channel's net ([`BrainConfig`]). A unit's accesses go through [`BrainPort`], with full device
//! brackets on an MMIO target (the re-entrant cycle BRAIN → space → UIF/ACCIF).
//!
//! On a die whose main processor sends the ringing tones' words by DMA ([`Brain::bind_ring`]: the UPP2M) channel 1 runs
//! in a ring while `MIfMemCtlR` holds [`RING`]. The sound driver (`hw_wav.c`: the 1600's 07.02 at `0x01106F60`, the
//! 2300's 08.11) writes `0x20`, then `0x08` there before it starts the channel, and never again \[C:fw\]. So:
//! - the register is a set/clear pair there, as MIfAbortEnR: in a plain latch the second write would undo the first. It
//!   fits the 07.02's boot, whose `0x2800` clears these two bits and whose later `0x0200` clears a third \[D\];
//! - at a round's end the channel raises its net and goes on from its RAM address register, for the driver's handler
//!   takes the interrupt and starts nothing \[C:fw\], and the sound goes on \[D\];
//! - the size is the round's last unit, not their number: the driver writes its buffer's words less one \[C:fw\], and
//!   without the one a round would leave out the buffer's last word \[D\];
//! - channel 0 is not concerned: the screen refreshes over it while a tone sounds, once each time \[C:fw\].
//!
//! Which of the two bits does what is \[U\]; the driver sets both. Every other die's register stays a latch.
//!
//! A reset deliberately leaves the DMA channels alone (it clears only the register file and the boot write's record),
//! so a channel active across a reset keeps moving.

use ngfxe_emu_bus::{Contract, Device, Fidelity, RegRead, RegSpec, RegTable, RegWrite, Rung, Slot};
use ngfxe_emu_core::{Access, Ctx, DmaEngine, Effects, NetId, ResetKind, Stream, Time, Width};

/// The block's base \[C\] (the firmware's access-control table).
pub const BASE: u32 = 0x0610_0000;
/// The block's window \[C\].
pub const SIZE: u32 = 0x20C;
/// Halfword slots (262).
pub const NREGS: usize = (SIZE / 2) as usize;

/// `MIfMemCtlR`: the first MMIO write of every image, `<- 0x2800` (the boot write) \[C\].
pub const MEMCTLR: u32 = 0x000;
/// `MIfMemSizeR`.
pub const MEMSIZER: u32 = 0x002;
/// `MIfAbortEnR`: set/clear pairs.
pub const ABORTENR: u32 = 0x004;
/// `MIfAbortEnR1`.
pub const ABORTENR1: u32 = 0x006;
/// `MIfAbortIdR`: write-one-to-clear.
pub const ABORTIDR: u32 = 0x008;
/// `MIfAbortIdR1`: not in the `.ini` \[C\].
pub const ABORTIDR1: u32 = 0x00A;
/// `MIfCh0CtlR`.
pub const CH0CTLR: u32 = 0x010;
/// `MIfCh0SizeR`: 14-bit; above `0x3FFF` the firmware takes the 32-bit pair, [`CH0SIZE32R`] \[C\] (the literal at
/// `0x0134B9AC` in 04.08).
pub const CH0SIZER: u32 = 0x014;
/// `MIfCh0CountR`.
pub const CH0COUNTR: u32 = 0x016;
/// `MIfCh0IOHiAdR` / `MIfCh0IOLoAdR`: the I/O side's address.
pub const CH0IOR: u32 = 0x018;
/// `MIfCh0RAMHiAdR` / `MIfCh0RAMLoAdR`: the RAM side's address.
pub const CH0RAMR: u32 = 0x01C;
/// `MIfCh1CtlR`.
pub const CH1CTLR: u32 = 0x020;
/// `MIfCh1SizeR`: 14-bit, as channel 0's.
pub const CH1SIZER: u32 = 0x024;
/// `MIfCh1CountR`.
pub const CH1COUNTR: u32 = 0x026;
/// `MIfCh1IOHiAdR` / `MIfCh1IOLoAdR`.
pub const CH1IOR: u32 = 0x028;
/// `MIfCh1RAMHiAdR` / `MIfCh1RAMLoAdR`.
pub const CH1RAMR: u32 = 0x02C;
/// `MIfStartHiR` / `MIfStartLoR`.
pub const STARTR: u32 = 0x030;
/// `MIfEndHiR` / `MIfEndLoR`.
pub const ENDR: u32 = 0x034;
/// The MPU's first slot.
pub const MPU_LO: u32 = 0x040;
/// The MPU's last slot, inclusive (`MPUPerm7R`).
pub const MPU_HI: u32 = 0x0B8;
/// The MPU's regions: five registers each, a region every `0x10` bytes from [`MPU_LO`].
pub const MPU_REGIONS: u32 = 8;
/// `MIfCh0Size32HiR` / `MIfCh0Size32LoR`: channel 0's 32-bit size (names \[D\]).
pub const CH0SIZE32R: u32 = 0x100;
/// `MIfCh0Count32HiR` / `MIfCh0Count32LoR`.
pub const CH0COUNT32R: u32 = 0x104;
/// `MIfCh1Size32HiR` / `MIfCh1Size32LoR`.
pub const CH1SIZE32R: u32 = 0x108;
/// `MIfCh1Count32HiR` / `MIfCh1Count32LoR`.
pub const CH1COUNT32R: u32 = 0x10C;

/// A DMA channel's registers the engine reads and writes, by offset (its control's is the table's row).
#[derive(Copy, Clone)]
struct ChRegs {
    /// `MIfChNSizeR`.
    size: u32,
    /// `MIfChNCountR`.
    count: u32,
    /// The I/O side's address pair.
    io: u32,
    /// The RAM side's address pair.
    ram: u32,
    /// The 32-bit size pair.
    size32: u32,
    /// The 32-bit count pair.
    count32: u32,
}

/// The two channels' registers, by channel.
const CH: [ChRegs; 2] = [
    ChRegs {
        size: CH0SIZER,
        count: CH0COUNTR,
        io: CH0IOR,
        ram: CH0RAMR,
        size32: CH0SIZE32R,
        count32: CH0COUNT32R,
    },
    ChRegs {
        size: CH1SIZER,
        count: CH1COUNTR,
        io: CH1IOR,
        ram: CH1RAMR,
        size32: CH1SIZE32R,
        count32: CH1COUNT32R,
    },
];

/// The boot write's value \[C\].
pub const MEMCTLR_BOOT: u16 = 0x2800;
/// `MIfMemCtlR`'s bits 5 and 3, with which channel 1 runs in a ring ([`Brain::bind_ring`]).
pub const RING: u16 = 0x0028;

/// The `brain` section's version.
pub const STATE_VERSION: u32 = 3;
/// The block's section leaf (`upp.brain` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("brain", STATE_VERSION);

/// Where a declared 32-bit register's evidence comes from; never upgraded.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum W32Basis {
    /// A word access decoded in both measured images (04.08 and 06.34).
    MeasuredBoth = 0,
    /// The 06.34 image only (window 1).
    Measured0634 = 1,
    /// The 30-image probe only.
    Corpus = 2,
    /// A declaration in an older register list alone, with no measured word access.
    PlanOnly = 3,
}

/// One declared 32-bit register: a word access decomposes into `hi` (bits 31:16, at `off`) and `lo` (bits 15:0, at
/// `off + 2`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WordReg {
    /// Its offset.
    pub off: u16,
    /// The name of its high half.
    pub hi: &'static str,
    /// The name of its low half.
    pub lo: &'static str,
    /// Its evidence.
    pub basis: W32Basis,
}

/// The declared 32-bit set, sorted.
pub const WORD_REGS: [WordReg; 15] = [
    WordReg {
        off: 0x000,
        hi: "MIfMemCtlR",
        lo: "MIfMemSizeR",
        basis: W32Basis::Corpus,
    },
    WordReg {
        off: 0x004,
        hi: "MIfAbortEnR",
        lo: "MIfAbortEnR1",
        basis: W32Basis::PlanOnly,
    },
    WordReg {
        off: 0x008,
        hi: "MIfAbortIdR",
        lo: "MIfAbortIdR1",
        basis: W32Basis::Corpus,
    },
    WordReg {
        off: 0x018,
        hi: "MIfCh0IOHiAdR",
        lo: "MIfCh0IOLoAdR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x01C,
        hi: "MIfCh0RAMHiAdR",
        lo: "MIfCh0RAMLoAdR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x028,
        hi: "MIfCh1IOHiAdR",
        lo: "MIfCh1IOLoAdR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x02C,
        hi: "MIfCh1RAMHiAdR",
        lo: "MIfCh1RAMLoAdR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x030,
        hi: "MIfStartHiR",
        lo: "MIfStartLoR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x034,
        hi: "MIfEndHiR",
        lo: "MIfEndLoR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x100,
        hi: "MIfCh0Size32HiR",
        lo: "MIfCh0Size32LoR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x104,
        hi: "MIfCh0Count32HiR",
        lo: "MIfCh0Count32LoR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x108,
        hi: "MIfCh1Size32HiR",
        lo: "MIfCh1Size32LoR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x10C,
        hi: "MIfCh1Count32HiR",
        lo: "MIfCh1Count32LoR",
        basis: W32Basis::MeasuredBoth,
    },
    WordReg {
        off: 0x204,
        hi: "MIfStart1HiR",
        lo: "MIfStart1LoR",
        basis: W32Basis::Measured0634,
    },
    WordReg {
        off: 0x208,
        hi: "MIfEnd1HiR",
        lo: "MIfEnd1LoR",
        basis: W32Basis::Measured0634,
    },
];

/// The declared 32-bit register at `off`.
#[must_use]
pub fn word_reg(off: u32) -> Option<&'static WordReg> {
    WORD_REGS.iter().find(|w| u32::from(w.off) == off)
}

/// One DMA channel.
#[derive(ngfxe_emu_state::Visit, Copy, Clone, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "c->")]
pub struct BrainDma {
    /// Moving.
    #[state]
    pub active: bool,
    /// The 32-bit size register was written last.
    #[state]
    pub size32: bool,
    /// RAM -> I/O.
    #[state]
    pub to_io: bool,
    /// Bytes per unit: 1 or 2.
    #[state]
    pub width: u8,
    /// The I/O address, latched at start.
    #[state]
    pub io: u32,
    /// The RAM address; advances.
    #[state]
    pub ram: u32,
    /// Units to move.
    #[state]
    pub total: u32,
    /// Units moved.
    #[state]
    pub done: u32,
    /// Only request pulses after this tick count.
    #[state]
    pub start: u64,
    /// Transfers started.
    #[state]
    pub n_started: u64,
    /// Transfers completed, and a ring's rounds.
    #[state]
    pub n_completed: u64,
    /// Transfers stopped mid-way.
    #[state]
    pub n_aborted: u64,
    /// Units moved, ever.
    #[state]
    pub n_units: u64,
    /// The longest start-to-last-unit of a completed transfer each way (`[0]` I/O -> RAM, `[1]` RAM -> I/O).
    #[state]
    pub longest: [u64; 2],
    /// The peripheral each longest served.
    #[state]
    pub longest_io: [u32; 2],
}

/// The engine's way into the machine during its tick: the node's bus as the DMA master (a split borrow that excludes
/// the engine; accesses stamped `pc = 0` and the DMA attribute), the peripherals' request lines, and the fabric for the
/// completion raise (applied at once, before the next access's effects).
pub trait BrainPort {
    /// The current time in node ticks.
    fn now(&self) -> u64;
    /// A byte load through the space.
    fn read8(&mut self, addr: u32) -> u8;
    /// A halfword load through the space.
    fn read16(&mut self, addr: u32) -> u16;
    /// A byte store through the space.
    fn write8(&mut self, addr: u32, v: u8);
    /// A halfword store through the space.
    fn write16(&mut self, addr: u32, v: u16);
    /// Consume one request pulse from the peripheral at `io`, if one newer than `since` is due at `now`.
    fn dreq(&mut self, io: u32, to_io: bool, since: u64, now: u64) -> bool;
    /// A raise from the tick, outside any access's callback.
    fn raise(&mut self, net: NetId);
}

/// When each request line can next answer, side-effect free.
pub trait DreqDue {
    /// The earliest `now` at which the line of the peripheral at `io` may answer true or change anything;
    /// `u64::MAX`: not until it is accessed.
    fn dreq_due(&self, io: u32, to_io: bool, since: u64) -> u64;
}

/// BRAIN.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "b->")]
pub struct Brain {
    /// The whole register file, halfword-indexed.
    #[state]
    pub r: [u16; NREGS],
    /// Accesses read, all widths.
    #[state]
    pub reads: u64,
    /// Accesses written, all widths.
    #[state]
    pub writes: u64,
    /// Word reads.
    #[state]
    pub word_reads: u64,
    /// Word writes.
    #[state]
    pub word_writes: u64,
    /// Word accesses to an offset not declared 32-bit.
    #[state]
    pub word_undeclared: u64,
    /// Word accesses with `off & 3`.
    #[state]
    pub word_unaligned: u64,
    /// Byte accesses (must stay 0: the region is W16|W32).
    #[state]
    pub byte_accesses: u64,
    /// MPU accesses (0 over a boot: no measured image programs the MPU).
    #[state]
    pub mpu_accesses: u64,
    /// W1C writes that cleared at least one bit.
    #[state]
    pub abort_clears: u64,
    /// The boot write: the first write this block ever sees ...
    #[state]
    pub any_write: bool,
    /// ... its offset ...
    #[state]
    pub first_write_off: u16,
    /// ... its value ...
    #[state]
    pub first_write_val: u32,
    /// ... and its size.
    #[state]
    pub first_write_size: u8,
    /// The two DMA channels.
    #[state]
    pub dma: [BrainDma; 2],
    /// Set by [`Brain::bind_dma`].
    #[skip(wiring)]
    dma_bound: bool,
    /// Set by [`Brain::bind_dma_due`].
    #[skip(wiring)]
    due_bound: bool,
    /// Set by [`Brain::bind_ring`].
    #[skip(wiring)]
    ring_bound: bool,
    #[skip(wiring)]
    irq_ch0: NetId,
    #[skip(wiring)]
    fiq_ch1: NetId,
}

/// How the node builds the block: its output nets (`ngfxe_node_upp::wiring::brain` on the UPP8M).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BrainConfig {
    /// Channel 0's completion net (the UPP8M's IRQ id `0x409`, `hw_dma.c` `0x0134B6EA` \[C\]).
    pub irq_ch0: NetId,
    /// Channel 1's (the UPP8M's `hw_fiq` id 0, `HW_MCUDMAInt2` \[C\]).
    pub fiq_ch1: NetId,
}

impl Brain {
    /// A new block. Nothing about it is a board choice: `cfg` is the node's wiring.
    #[must_use]
    pub const fn new(cfg: &BrainConfig) -> Brain {
        Brain {
            r: [0; NREGS],
            reads: 0,
            writes: 0,
            word_reads: 0,
            word_writes: 0,
            word_undeclared: 0,
            word_unaligned: 0,
            byte_accesses: 0,
            mpu_accesses: 0,
            abort_clears: 0,
            any_write: false,
            first_write_off: 0,
            first_write_val: 0,
            first_write_size: 0,
            dma: [BrainDma {
                active: false,
                size32: false,
                to_io: false,
                width: 0,
                io: 0,
                ram: 0,
                total: 0,
                done: 0,
                start: 0,
                n_started: 0,
                n_completed: 0,
                n_aborted: 0,
                n_units: 0,
                longest: [0; 2],
                longest_io: [0; 2],
            }; 2],
            dma_bound: false,
            due_bound: false,
            ring_bound: false,
            irq_ch0: cfg.irq_ch0,
            fiq_ch1: cfg.fiq_ch1,
        }
    }

    /// Gives the DMA engine a bus and request lines: the node will hand [`Brain::tick`] a [`BrainPort`]. Without it a
    /// started channel is recorded but moves nothing.
    pub const fn bind_dma(&mut self) {
        self.dma_bound = true;
    }

    /// The lines' due times are known: [`Brain::tick_due`] asks them.
    pub const fn bind_dma_due(&mut self) {
        self.due_bound = true;
    }

    /// The die's `MIfMemCtlR` is a set/clear pair, and its channel 1 runs in a ring while the register holds [`RING`]
    /// (the module's doc). Wiring, never state: the bits are in the register file.
    pub const fn bind_ring(&mut self) {
        self.ring_bound = true;
    }

    /// Whether channel `ch` runs in a ring.
    const fn rings(&self, ch: usize) -> bool {
        self.ring_bound && ch == 1 && self.reg(MEMCTLR) & RING == RING
    }

    /// The node tick of the access.
    const fn now_of(&self, a: &Access) -> u64 {
        crate::clock::ticks(a.time)
    }

    /// Raw halfword, no side effect; 0 out of range.
    #[must_use]
    pub const fn reg(&self, off: u32) -> u16 {
        if (off >> 1) as usize >= NREGS {
            return 0;
        }
        self.r[(off >> 1) as usize]
    }

    /// The big-endian composition of `off` and `off + 2`.
    #[must_use]
    pub const fn word(&self, off: u32) -> u32 {
        ((self.reg(off) as u32) << 16) | self.reg(off.wrapping_add(2)) as u32
    }

    // --- handlers --------------------------------------------------------------------------------------------------

    fn rd_store<const OFF: u32>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.r[(OFF >> 1) as usize])
    }

    fn wr_store<const OFF: u32>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.r[(OFF >> 1) as usize] = v as u16;
    }

    fn rd_mpu<const OFF: u32>(&mut self, _: &Access, _: &mut Effects) -> u32 {
        self.mpu_accesses += 1;
        u32::from(self.r[(OFF >> 1) as usize])
    }

    fn wr_mpu<const OFF: u32>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.mpu_accesses += 1;
        self.r[(OFF >> 1) as usize] = v as u16;
    }

    /// MIfMemCtlR: a latch, or on a die with the ring a set/clear pair as MIfAbortEnR.
    fn wr_memctl(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if self.ring_bound {
            self.wr_aborten::<MEMCTLR>(a, fx, v);
        } else {
            self.wr_store::<MEMCTLR>(a, fx, v);
        }
    }

    /// MIfAbortEnR/EnR1: bits 7:0 turn sources on, 15:8 turn them off; a read returns the enabled set. A write naming
    /// a source in both halves is \[U\]; set wins.
    fn wr_aborten<const OFF: u32>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        let i = (OFF >> 1) as usize;
        let en = self.r[i] & 0x00FF;
        self.r[i] = (en & !(((v >> 8) & 0xFF) as u16)) | (v & 0xFF) as u16;
    }

    /// MIfAbortIdR/IdR1: write-one-to-clear \[D\] (the read-then-write-back pair of 30/30 images).
    fn wr_abortid<const OFF: u32>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        let i = (OFF >> 1) as usize;
        let before = self.r[i];
        let after = before & !(v as u16);
        if after != before {
            self.abort_clears += 1;
        }
        self.r[i] = after;
    }

    /// A size register remembers which of the pair was written last.
    fn wr_size<const OFF: u32, const CH: usize, const IS32: bool>(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.r[(OFF >> 1) as usize] = v as u16;
        self.dma[CH].size32 = IS32;
    }

    /// MIfChNCtlR: the latch, then the channel's start or stop.
    fn wr_ctl<const OFF: u32, const CH: usize>(&mut self, a: &Access, _: &mut Effects, v: u32) {
        self.r[(OFF >> 1) as usize] = v as u16;
        let now = self.now_of(a);
        self.dma_ctl(CH, now, v);
    }

    /// The units moved, into the 16-bit count and its 32-bit pair.
    const fn dma_set_count(&mut self, ch: usize, moved: u32) {
        let c = CH[ch];
        self.r[(c.count >> 1) as usize] = moved as u16;
        self.r[(c.count32 >> 1) as usize] = (moved >> 16) as u16;
        self.r[((c.count32 + 2) >> 1) as usize] = moved as u16;
    }

    /// The control word: bit 1 stops, bit 0 starts.
    fn dma_ctl(&mut self, ch: usize, now: u64, v: u32) {
        let c = CH[ch];
        if v & 0x0002 != 0 {
            if self.dma[ch].active {
                self.dma[ch].n_aborted += 1;
            }
            self.dma[ch].active = false;
            return;
        }
        if v & 0x0001 == 0 {
            return;
        }
        let io = self.word(c.io);
        let ram = self.word(c.ram);
        let size = if self.dma[ch].size32 {
            self.word(c.size32)
        } else {
            u32::from(self.r[(c.size >> 1) as usize])
        };
        // a ring's size is its round's last unit
        let total = if self.rings(ch) { size.wrapping_add(1) } else { size };
        let d = &mut self.dma[ch];
        d.io = io;
        d.ram = ram;
        d.total = total;
        d.width = if v & 0x0080 != 0 { 2 } else { 1 };
        d.to_io = v & 0x0008 != 0;
        d.done = 0;
        d.start = now;
        d.active = d.total != 0;
        d.n_started += 1;
        self.dma_set_count(ch, 0);
    }

    // --- the 32-bit access path --------------------------------------------------------------------------------------

    /// A word access to an offset not declared 32-bit is reported, never faulted.
    fn note_word(&mut self, a: &Access, off: u32, is_write: bool, v: u32, fx: &mut Effects) {
        if off & 3 != 0 {
            self.word_unaligned += 1;
        }
        if word_reg(off).is_some() {
            return;
        }
        self.word_undeclared += 1;
        fx.print(
            Stream::Stderr,
            format_args!(
                "[brain] +0x{:03X}: 32-bit {} of an offset NOT declared 32-bit (value 0x{:08X}, pc=0x{:08X}).  It still \
                 decomposes big-endian into +0x{:03X} and +0x{:03X}.",
                off,
                if is_write { "write" } else { "read" },
                v,
                a.origin.pc,
                off,
                off.wrapping_add(2)
            ),
        );
    }

    /// One unit through the space (`is_dma`, `pc = 0`).
    fn dma_unit<P: BrainPort + ?Sized>(&mut self, ch: usize, port: &mut P) {
        let d = self.dma[ch];
        if d.to_io {
            let v = if d.width == 2 {
                u32::from(port.read16(d.ram))
            } else {
                u32::from(port.read8(d.ram))
            };
            port.write16(d.io, v as u16);
        } else {
            let v = port.read16(d.io);
            if d.width == 2 {
                port.write16(d.ram, v);
            } else {
                port.write8(d.ram, v as u8);
            }
        }
        let d = &mut self.dma[ch];
        d.ram = d.ram.wrapping_add(u32::from(d.width));
        d.done = d.done.wrapping_add(1);
        d.n_units += 1;
    }

    /// Moves one unit per pending request pulse; cheap when no channel is active. The completion raise happens after
    /// the unit's accesses, in tick context.
    pub fn tick<P: BrainPort + ?Sized>(&mut self, port: &mut P) {
        let now = port.now();
        for (ch, regs) in CH.iter().enumerate() {
            if !self.dma[ch].active || !self.dma_bound {
                continue;
            }
            let mut moved = false;
            loop {
                let d = self.dma[ch];
                if !d.active || !port.dreq(d.io, d.to_io, d.start, now) {
                    break;
                }
                self.dma_unit(ch, port);
                moved = true;
                if self.dma[ch].done < self.dma[ch].total {
                    continue;
                }
                // a ring's next round, from the RAM address the register holds
                let again = self.rings(ch).then(|| self.word(regs.ram));
                let d = &mut self.dma[ch];
                d.n_completed += 1;
                if let Some(ram) = again {
                    d.done = 0;
                    d.ram = ram;
                } else {
                    d.active = false;
                    let way = usize::from(d.to_io);
                    if now.wrapping_sub(d.start) > d.longest[way] {
                        d.longest[way] = now.wrapping_sub(d.start);
                        d.longest_io[way] = d.io;
                    }
                }
                port.raise(if ch == 0 { self.irq_ch0 } else { self.fiq_ch1 });
            }
            if moved {
                let done = self.dma[ch].done;
                self.dma_set_count(ch, done);
            }
        }
    }

    /// The earliest `now` at which [`Brain::tick`] does anything: the soonest an active channel's line can answer,
    /// `u64::MAX` with none active. `lines` gives the peripherals' due times; without them an active channel is due at
    /// once.
    #[must_use]
    pub fn tick_due<L: DreqDue + ?Sized>(&self, lines: Option<&L>) -> u64 {
        let mut due = u64::MAX;
        for d in &self.dma {
            if !d.active || !self.dma_bound {
                continue;
            }
            let Some(l) = lines.filter(|_| self.due_bound) else {
                return 0;
            };
            let t = l.dreq_due(d.io, d.to_io, d.start);
            if t < due {
                due = t;
            }
        }
        due
    }

    /// The block's report.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "brain: 0x{:08X} 0x{:03X}  r={} w={} (word r={} w={})",
            BASE, SIZE, self.reads, self.writes, self.word_reads, self.word_writes
        )?;
        if self.any_write {
            let boot = u32::from(self.first_write_off) == MEMCTLR && self.first_write_val == u32::from(MEMCTLR_BOOT);
            writeln!(
                f,
                "  first write: +0x{:03X} <- 0x{:08X} ({}-bit){}",
                self.first_write_off,
                self.first_write_val,
                u32::from(self.first_write_size) * 8,
                if boot {
                    "  == the boot write"
                } else {
                    "  <<< NOT the 30/30 boot write"
                }
            )?;
        } else {
            writeln!(f, "  first write: (none -- the boot write never happened)")?;
        }
        writeln!(
            f,
            "  MPU accesses {} (predicted 0)  undeclared-width words {}  byte accesses {}  unaligned words {}",
            self.mpu_accesses, self.word_undeclared, self.byte_accesses, self.word_unaligned
        )?;
        writeln!(f, "  abort W1C clears {}", self.abort_clears)?;
        for (ch, d) in self.dma.iter().enumerate() {
            if d.n_started == 0 {
                continue;
            }
            let state = if d.active {
                if d.done != 0 {
                    "  ACTIVE"
                } else {
                    "  WAITING for its first request pulse"
                }
            } else {
                ""
            };
            writeln!(
                f,
                "  dma ch{}: started={} completed={} aborted={} units={} longest ram->io={} ticks (io=0x{:08X}) \
                 io->ram={} ticks (io=0x{:08X}){}  last io=0x{:08X} ram=0x{:08X} {}/{} x{} {}",
                ch,
                d.n_started,
                d.n_completed,
                d.n_aborted,
                d.n_units,
                d.longest[1],
                d.longest_io[1],
                d.longest[0],
                d.longest_io[0],
                state,
                d.io,
                d.ram,
                d.done,
                d.total,
                d.width,
                if d.to_io { "ram->io" } else { "io->ram" }
            )?;
        }
        Ok(())
    }
}

// --- the table -----------------------------------------------------------------------------------------------------

const fn named(off: u16, name: &'static str, rung: Rung, rd: RegRead<Brain>, wr: RegWrite<Brain>) -> Slot<Brain> {
    Slot::Reg(RegSpec {
        off,
        name,
        rung,
        contract: Contract::Off,
        read: Some(rd),
        write: Some(wr),
        legal_mask: 0,
    })
}

macro_rules! store {
    ($t:ident, $($off:literal $name:literal),* $(,)?) => {$(
        $t[$off >> 1] = named($off, $name, Rung::L1, Brain::rd_store::<$off>, Brain::wr_store::<$off>);
    )*};
}

macro_rules! mpu_region {
    ($t:ident, $n:literal, $base:expr) => {
        $t[($base >> 1) as usize] = named(
            $base as u16,
            concat!("MPUStart", $n, "HiAdR"),
            Rung::L0,
            Brain::rd_mpu::<{ $base }>,
            Brain::wr_mpu::<{ $base }>,
        );
        $t[(($base + 2) >> 1) as usize] = named(
            ($base + 2) as u16,
            concat!("MPUStart", $n, "LoAdR"),
            Rung::L0,
            Brain::rd_mpu::<{ $base + 2 }>,
            Brain::wr_mpu::<{ $base + 2 }>,
        );
        $t[(($base + 4) >> 1) as usize] = named(
            ($base + 4) as u16,
            concat!("MPUEnd", $n, "HiAdR"),
            Rung::L0,
            Brain::rd_mpu::<{ $base + 4 }>,
            Brain::wr_mpu::<{ $base + 4 }>,
        );
        $t[(($base + 6) >> 1) as usize] = named(
            ($base + 6) as u16,
            concat!("MPUEnd", $n, "LoAdR"),
            Rung::L0,
            Brain::rd_mpu::<{ $base + 6 }>,
            Brain::wr_mpu::<{ $base + 6 }>,
        );
        $t[(($base + 8) >> 1) as usize] = named(
            ($base + 8) as u16,
            concat!("MPUPerm", $n, "R"),
            Rung::L0,
            Brain::rd_mpu::<{ $base + 8 }>,
            Brain::wr_mpu::<{ $base + 8 }>,
        );
    };
}

// the eight regions end at the MPU's last slot, region 7's permission register
const _: () = assert!(MPU_LO + (MPU_REGIONS - 1) * 0x10 + 8 == MPU_HI);

/// The table's 262 slots: a declared hole unless named below, and `+0x114/+0x118/+0x11C` absent (other builds write
/// them, so "reserved" would be false). No row carries an L1c contract: no register's bit layout is known.
const SLOTS: [Slot<Brain>; NREGS] = {
    let mut t = [Slot::Reserved; NREGS];
    // memory interface and abort controller
    t[(MEMCTLR >> 1) as usize] = named(
        MEMCTLR as u16,
        "MIfMemCtlR",
        Rung::L1,
        Brain::rd_store::<MEMCTLR>,
        Brain::wr_memctl,
    );
    store!(t, 0x002 "MIfMemSizeR", 0x00E "MIfMemSizeR1");
    t[0x004 >> 1] = named(
        0x004,
        "MIfAbortEnR",
        Rung::L1,
        Brain::rd_store::<0x004>,
        Brain::wr_aborten::<0x004>,
    );
    t[0x006 >> 1] = named(
        0x006,
        "MIfAbortEnR1",
        Rung::L1,
        Brain::rd_store::<0x006>,
        Brain::wr_aborten::<0x006>,
    );
    t[0x008 >> 1] = named(
        0x008,
        "MIfAbortIdR",
        Rung::L1,
        Brain::rd_store::<0x008>,
        Brain::wr_abortid::<0x008>,
    );
    t[0x00A >> 1] = named(
        0x00A,
        "MIfAbortIdR1",
        Rung::L1,
        Brain::rd_store::<0x00A>,
        Brain::wr_abortid::<0x00A>,
    );
    // DMA channel 0
    t[(CH0CTLR >> 1) as usize] = named(
        CH0CTLR as u16,
        "MIfCh0CtlR",
        Rung::L1,
        Brain::rd_store::<CH0CTLR>,
        Brain::wr_ctl::<CH0CTLR, 0>,
    );
    t[(CH0SIZER >> 1) as usize] = named(
        CH0SIZER as u16,
        "MIfCh0SizeR",
        Rung::L1,
        Brain::rd_store::<CH0SIZER>,
        Brain::wr_size::<CH0SIZER, 0, false>,
    );
    store!(
        t,
        0x016 "MIfCh0CountR",
        0x018 "MIfCh0IOHiAdR",
        0x01A "MIfCh0IOLoAdR",
        0x01C "MIfCh0RAMHiAdR",
        0x01E "MIfCh0RAMLoAdR",
    );
    // DMA channel 1
    t[(CH1CTLR >> 1) as usize] = named(
        CH1CTLR as u16,
        "MIfCh1CtlR",
        Rung::L1,
        Brain::rd_store::<CH1CTLR>,
        Brain::wr_ctl::<CH1CTLR, 1>,
    );
    t[(CH1SIZER >> 1) as usize] = named(
        CH1SIZER as u16,
        "MIfCh1SizeR",
        Rung::L1,
        Brain::rd_store::<CH1SIZER>,
        Brain::wr_size::<CH1SIZER, 1, false>,
    );
    store!(
        t,
        0x026 "MIfCh1CountR",
        0x028 "MIfCh1IOHiAdR",
        0x02A "MIfCh1IOLoAdR",
        0x02C "MIfCh1RAMHiAdR",
        0x02E "MIfCh1RAMLoAdR",
    );
    // window 0
    store!(t, 0x030 "MIfStartHiR", 0x032 "MIfStartLoR", 0x034 "MIfEndHiR", 0x036 "MIfEndLoR");
    // the eight-region MPU: storage, counted, never enforced
    mpu_region!(t, "0", MPU_LO);
    mpu_region!(t, "1", MPU_LO + 0x10);
    mpu_region!(t, "2", MPU_LO + 0x20);
    mpu_region!(t, "3", MPU_LO + 0x30);
    mpu_region!(t, "4", MPU_LO + 0x40);
    mpu_region!(t, "5", MPU_LO + 0x50);
    mpu_region!(t, "6", MPU_LO + 0x60);
    mpu_region!(t, "7", MPU_LO + 0x70);
    // the 32-bit DMA size/count group (names [D])
    t[(CH0SIZE32R >> 1) as usize] = named(
        CH0SIZE32R as u16,
        "MIfCh0Size32HiR",
        Rung::L1,
        Brain::rd_store::<CH0SIZE32R>,
        Brain::wr_size::<CH0SIZE32R, 0, true>,
    );
    t[((CH0SIZE32R + 2) >> 1) as usize] = named(
        (CH0SIZE32R + 2) as u16,
        "MIfCh0Size32LoR",
        Rung::L1,
        Brain::rd_store::<{ CH0SIZE32R + 2 }>,
        Brain::wr_size::<{ CH0SIZE32R + 2 }, 0, true>,
    );
    store!(t, 0x104 "MIfCh0Count32HiR", 0x106 "MIfCh0Count32LoR");
    t[(CH1SIZE32R >> 1) as usize] = named(
        CH1SIZE32R as u16,
        "MIfCh1Size32HiR",
        Rung::L1,
        Brain::rd_store::<CH1SIZE32R>,
        Brain::wr_size::<CH1SIZE32R, 1, true>,
    );
    t[((CH1SIZE32R + 2) >> 1) as usize] = named(
        (CH1SIZE32R + 2) as u16,
        "MIfCh1Size32LoR",
        Rung::L1,
        Brain::rd_store::<{ CH1SIZE32R + 2 }>,
        Brain::wr_size::<{ CH1SIZE32R + 2 }, 1, true>,
    );
    store!(t, 0x10C "MIfCh1Count32HiR", 0x10E "MIfCh1Count32LoR");
    // +0x114, +0x118, +0x11C: absent on purpose
    t[0x114 >> 1] = Slot::Absent;
    t[0x118 >> 1] = Slot::Absent;
    t[0x11C >> 1] = Slot::Absent;
    // window 1: the newer software generation
    store!(
        t,
        0x200 "MIfMatchCtl1R",
        0x204 "MIfStart1HiR",
        0x206 "MIfStart1LoR",
        0x208 "MIfEnd1HiR",
        0x20A "MIfEnd1LoR",
    );
    t
};

/// The register table, named `"BRAIN"` in every diagnostic.
pub const REGS: RegTable<Brain> = RegTable::new("BRAIN", &SLOTS);

impl Device for Brain {
    // Its known-limitations row is `ngfxe-ip-upp::brain` (the register table says BRAIN).
    const FIDELITY: Fidelity = Fidelity {
        device: "brain",
        rung: Rung::L1,
        target: Rung::L2,
    };

    /// A word read is two table reads, `[off]` the high half.
    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.reads += 1;
        match a.width {
            Width::W32 => {
                self.word_reads += 1;
                self.note_word(a, a.off, false, 0, fx);
                let hi_a = Access {
                    width: Width::W16,
                    ..*a
                };
                let lo_a = Access {
                    off: a.off.wrapping_add(2),
                    width: Width::W16,
                    ..*a
                };
                let hi = REGS.read(self, &hi_a, fx);
                let lo = REGS.read(self, &lo_a, fx);
                ((hi & 0xFFFF) << 16) | (lo & 0xFFFF)
            }
            Width::W8 => {
                // the region is W16|W32: the bus refuses this first; counted if it ever arrives
                self.byte_accesses += 1;
                fx.fault_value(1)
            }
            Width::W16 => REGS.read(self, a, fx),
        }
    }

    /// The boot write's record first, then a word write as two table writes, the high half first.
    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.writes += 1;
        if !self.any_write {
            self.any_write = true;
            self.first_write_off = a.off as u16;
            self.first_write_val = value;
            self.first_write_size = a.size();
        }
        match a.width {
            Width::W32 => {
                self.word_writes += 1;
                self.note_word(a, a.off, true, value, fx);
                let hi_a = Access {
                    width: Width::W16,
                    ..*a
                };
                let lo_a = Access {
                    off: a.off.wrapping_add(2),
                    width: Width::W16,
                    ..*a
                };
                REGS.write(self, &hi_a, (value >> 16) & 0xFFFF, fx);
                REGS.write(self, &lo_a, value & 0xFFFF, fx);
            }
            Width::W8 => self.byte_accesses += 1,
            Width::W16 => REGS.write(self, a, value, fx),
        }
    }

    /// No counter moves.
    fn peek(&self, off: u32, width: Width) -> Option<u32> {
        Some(match width {
            Width::W32 => self.word(off),
            Width::W16 => u32::from(self.reg(off)),
            Width::W8 => 0,
        })
    }

    /// Every kind the same: the register file goes to 0 and the boot write's record clears; the counters and the DMA
    /// channels survive.
    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.r = [0; NREGS];
        self.any_write = false;
        self.first_write_off = 0;
        self.first_write_val = 0;
        self.first_write_size = 0;
    }
}

/// The framework's DMA-engine role: `advance` is [`Brain::tick`]. `next_due` cannot ask the peripherals' lines (the
/// trait gives it no port), so it answers as with no due function bound: at once while a bound channel is active. The
/// node computes the exact due with [`Brain::tick_due`] and its lines.
impl<P: BrainPort + ?Sized> DmaEngine<P> for Brain {
    fn next_due(&self) -> Time {
        crate::clock::time(self.tick_due::<dyn DreqDue>(None))
    }

    fn advance(&mut self, _now: Time, port: &mut P) {
        self.tick(port);
    }
}
