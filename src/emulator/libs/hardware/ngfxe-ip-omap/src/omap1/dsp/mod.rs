// SPDX-License-Identifier: MPL-2.0

//! The blocks of the chip's DSP subsystem that only the DSP reaches, in its I/O space \[C:doc: SPRS197 tables 3-10 and
//! 3-52 to 3-65\], and its memory management unit, which only the MPU does ([`mmu`]).
//!
//! The I/O space counts words of 16 bits. A block's place is its first word ([`mod@port`]); an access's offset in it is
//! in bytes, two a word, as everywhere in this crate. Registers kept and no more ([`super::latches`]) have four bytes
//! of offset a word here, that model's step.

use super::latches::{Block, Latch};

pub mod dma;
pub mod intc;
pub mod mmu;
pub mod rom;
pub mod timer;

/// The blocks' first words in the DSP's I/O space \[C:doc: SPRS197 tables 3-10 to 3-13\].
pub mod port {
    /// The bridge to its peripherals: mode, idle configuration, idle status.
    pub const BRIDGE: u16 = 0x0000;
    /// The external memory interface.
    pub const EMIF: u16 = 0x0800;
    /// The DMA controller.
    pub const DMA: u16 = 0x0C00;
    /// The instruction cache.
    pub const ICACHE: u16 = 0x1400;
    /// The three timers.
    pub const TIMERS: [u16; 3] = [0x2800, 0x2C00, 0x3000];
    /// The watchdog.
    pub const WATCHDOG: u16 = 0x3400;
    /// The interrupt interface.
    pub const INTERFACE: u16 = 0x3800;
    /// The clock manager, which the MPU reaches too.
    pub const CLOCKS: u16 = 0x4000;
    /// The second-level interrupt handler.
    pub const LEVEL2: u16 = 0x4800;
    /// The UARTs' switches, the DSP's side.
    pub const UART_SWITCH: u16 = 0xE400;
    /// The GPIO, shared with the MPU.
    pub const GPIO: u16 = 0xF000;
    /// The mailboxes, shared with the MPU.
    pub const MAILBOX: u16 = 0xF800;
    /// The words a block's window has.
    pub const WINDOW: u16 = 0x0400;
}

const fn row(word: u32, name: &'static str, reset: u32, rw: bool) -> Latch {
    Latch {
        off: 4 * word,
        name,
        reset,
        rw,
    }
}

/// The external memory interface: its waits and priorities, which are not counted here. The data manual lists the
/// first two; the software of the phones writes `0x0803` to `0x080B` too, and those are kept as they are written
/// \[C:fw\].
pub static EMIF: Block = Block {
    name: "DSP EMIF",
    base: 0,
    size: 0x100,
    rows: &[
        row(0, "DSP_EMIF_GCR", 0x20, true),
        row(1, "DSP_EMIF_GRR", 0, true),
        row(3, "DSP_EMIF_3", 0, true),
        row(4, "DSP_EMIF_4", 0, true),
        row(5, "DSP_EMIF_5", 0, true),
        row(6, "DSP_EMIF_6", 0, true),
        row(7, "DSP_EMIF_7", 0, true),
        row(8, "DSP_EMIF_8", 0, true),
        row(9, "DSP_EMIF_9", 0, true),
        row(10, "DSP_EMIF_A", 0, true),
        row(11, "DSP_EMIF_B", 0, true),
    ],
};

/// The instruction cache: every fetch here reads the memory \[C:doc: SPRS197 table 3-63\].
pub static ICACHE: Block = Block {
    name: "DSP instruction cache",
    base: 0,
    size: 0x100,
    rows: &[
        row(0, "ICGC", 0xC006, true),
        row(3, "ICWC", 0x000D, true),
        row(4, "ICST", 0, false),
        row(5, "ICRC1", 0x000D, true),
        row(6, "ICRTAG1", 0, true),
        row(7, "ICRC2", 0x000D, true),
        row(8, "ICRTAG2", 0, true),
    ],
};

/// The interrupt interface: which lines are edges and which levels \[C:doc: SPRU757 tables 32 to 34, the same block's
/// text for the next chip\]. The core takes every line's edge.
pub static INTERFACE: Block = Block {
    name: "DSP interrupt interface",
    base: 0,
    size: 0x100,
    rows: &[row(0, "EDGE_EN_HI", 0, true), row(1, "EDGE_EN_LO", 0, true)],
};

/// The DSP's half of the UARTs' switches \[C:doc: SPRS197 table 3-65 on\].
pub static UART_SWITCH: Block = Block {
    name: "DSP UART switches",
    base: 0,
    size: 0x100,
    rows: &[
        row(0x00, "RHSW_DSP_CNF1", 1, true),
        row(0x02, "RHSW_DSP_STA1", 1, false),
        row(0x10, "RHSW_DSP_CNF2", 1, true),
        row(0x12, "RHSW_DSP_STA2", 1, false),
        row(0x20, "RHSW_DSP_CNF3", 1, true),
        row(0x22, "RHSW_DSP_STA3", 1, false),
    ],
};
