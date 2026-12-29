// SPDX-License-Identifier: MPL-2.0

//! The blocks whose registers this chip's models keep and act on nowhere, or only through what a node reads of them:
//! the configuration module, the traffic controller, the two peripheral bridges, the MPU's port into the DSP and the
//! local bus. One model, [`Latches`], and a table a block: each register's offset, name and reset value as the data
//! manual lists them \[C:doc: SPRS197 tables 3-38 to 3-46\].
//!
//! A write to a register the manual marks read-only changes nothing. What each register does on the chip and does not
//! here is its block's row in the known limitations.

use ngfxe_emu_bus::{Device, Fidelity, Rung, lanes};
use ngfxe_emu_core::{Access, Ctx, Effects, ResetKind, Width};

/// A register kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Latch {
    /// Its offset in the block.
    pub off: u32,
    /// TI's name.
    pub name: &'static str,
    /// Its value after a reset.
    pub reset: u32,
    /// Whether software writes it.
    pub rw: bool,
}

/// A register software reads and writes.
const fn rw(off: u32, name: &'static str, reset: u32) -> Latch {
    Latch {
        off,
        name,
        reset,
        rw: true,
    }
}

/// A register software only reads.
const fn ro(off: u32, name: &'static str, reset: u32) -> Latch {
    Latch {
        off,
        name,
        reset,
        rw: false,
    }
}

/// A block of such registers.
#[derive(Debug, PartialEq, Eq)]
pub struct Block {
    /// Its name.
    pub name: &'static str,
    /// Its base.
    pub base: u32,
    /// Its window.
    pub size: u32,
    /// Its registers in address order, at most [`MOST`].
    pub rows: &'static [Latch],
}

/// The most registers a block has.
pub const MOST: usize = 24;

/// The configuration module: pins, pull-downs, voltages and the modules' modes. Its registers past
/// `COMP_MODE_CTRL_0` act only once that holds [`NATIVE`] \[C:doc: SPRU671 §14.2\].
pub static CONFIG: Block = Block {
    name: "configuration",
    base: 0xFFFE_1000,
    size: 0x100,
    rows: &[
        rw(FUNC_MUX_CTRL_0, "FUNC_MUX_CTRL_0", 0),
        rw(0x04, "FUNC_MUX_CTRL_1", 0),
        rw(0x08, "FUNC_MUX_CTRL_2", 0),
        rw(0x0C, "COMP_MODE_CTRL_0", 0),
        rw(0x10, "FUNC_MUX_CTRL_3", 0),
        rw(0x14, "FUNC_MUX_CTRL_4", 0),
        rw(0x18, "FUNC_MUX_CTRL_5", 0),
        rw(0x1C, "FUNC_MUX_CTRL_6", 0),
        rw(0x20, "FUNC_MUX_CTRL_7", 0),
        rw(0x24, "FUNC_MUX_CTRL_8", 0),
        rw(0x28, "FUNC_MUX_CTRL_9", 0),
        rw(0x2C, "FUNC_MUX_CTRL_A", 0),
        rw(0x30, "FUNC_MUX_CTRL_B", 0),
        rw(0x34, "FUNC_MUX_CTRL_C", 0),
        rw(0x38, "FUNC_MUX_CTRL_D", 0),
        rw(0x40, "PULL_DWN_CTRL_0", 0),
        rw(PULL_DWN_CTRL_1, "PULL_DWN_CTRL_1", 0),
        rw(0x48, "PULL_DWN_CTRL_2", 0),
        rw(0x4C, "PULL_DWN_CTRL_3", 0),
        rw(0x50, "GATE_INH_CTRL_0", 0),
        rw(0x60, "VOLTAGE_CTRL_0", 0),
        rw(0x70, "TEST_DBG_CTRL_0", 0),
        rw(MOD_CONF_CTRL_0, "MOD_CONF_CTRL_0", 0),
    ],
};
/// `FUNC_MUX_CTRL_0`'s offset in [`CONFIG`].
pub const FUNC_MUX_CTRL_0: u32 = 0x00;
/// `COMP_MODE_CTRL_0`'s offset in [`CONFIG`].
pub const COMP_MODE_CTRL_0: u32 = 0x0C;
/// What `COMP_MODE_CTRL_0` holds for the configuration registers to act \[C:doc: SPRU671 table 83\].
pub const NATIVE: u32 = 0x0000_EAEF;
/// `PULL_DWN_CTRL_1`'s offset in [`CONFIG`]: a 1 turns a pin's pull-down off \[C:doc: SPRU671 table 96\].
pub const PULL_DWN_CTRL_1: u32 = 0x44;

/// `PULL_DWN_CTRL_1`'s bit of GPIO line `line`; `None` for a line whose pull is another register's \[C:doc: SPRU671
/// table 96\].
#[must_use]
pub const fn gpio_pull(line: u8) -> Option<u32> {
    Some(match line {
        0..=4 => 11 - line as u32,
        6 => 6,
        7 => 5,
        11..=15 => 15 - line as u32,
        _ => return None,
    })
}
/// `MOD_CONF_CTRL_0`'s offset in [`CONFIG`].
pub const MOD_CONF_CTRL_0: u32 = 0x80;

/// The traffic controller: the memories' priorities, waits and time-outs, whose accesses here take the node's own
/// times. `EMIFS_CONFIG_REG` resets with the ready and boot pins' levels in it, here 0 \[S\].
pub static TRAFFIC: Block = Block {
    name: "traffic controller",
    base: 0xFFFE_CC00,
    size: 0x100,
    rows: &[
        rw(0x00, "IMIF_PRIO", 0),
        rw(0x04, "EMIFS_PRIO_REG", 0),
        rw(0x08, "EMIFF_PRIO_REG", 0),
        rw(0x0C, "EMIFS_CONFIG_REG", 0),
        rw(0x10, "EMIFS_CS0_CONFIG", 0x0010_FFFB),
        rw(0x14, "EMIFS_CS1_CONFIG", 0x0010_FFFB),
        rw(0x18, "EMIFS_CS2_CONFIG", 0x0010_FFFB),
        rw(0x1C, "EMIFS_CS3_CONFIG", 0x0010_FFFB),
        rw(0x20, "EMIFF_SDRAM_CONFIG", 0x0061_8800),
        rw(0x24, "EMIFF_MRS", 0x37),
        rw(0x28, "TIMEOUT1", 0),
        rw(0x2C, "TIMEOUT2", 0),
        rw(0x30, "TIMEOUT3", 0),
        rw(ENDIANISM, "ENDIANISM", 0),
        rw(0x3C, "EMIFF_SDRAM_CONFIG_2", 3),
        rw(0x40, "EMIFS_CFG_DYN_WAIT", 0),
    ],
};

/// `ENDIANISM`'s offset in [`TRAFFIC`]: how the DSP's words lie in the MPU's memory \[C:doc: SPRU890A table 88\].
pub const ENDIANISM: u32 = 0x34;

/// A peripheral bridge's registers.
const BRIDGE: &[Latch] = &[
    rw(0x00, "TIPB_CNTL", 0xFF11),
    rw(0x04, "TIPB_BUS_ALLOC", 0x0009),
    rw(0x08, "MPU_TIPB_CNTL", 0),
    rw(0x0C, "ENHANCED_TIPB_CNTL", 0x0007),
    ro(0x10, "ADDRESS_DBG", 0xFFFF),
    ro(0x14, "DATA_DEBUG_LOW", 0xFFFF),
    ro(0x18, "DATA_DEBUG_HIGH", 0xFFFF),
    ro(0x1C, "DEBUG_CNTR_SIG", 0x00F8),
];
/// The bridge to the MPU's private peripherals.
pub static BRIDGE_PRIVATE: Block = Block {
    name: "private bridge",
    base: 0xFFFE_CA00,
    size: 0x100,
    rows: BRIDGE,
};
/// The bridge to the public ones.
pub static BRIDGE_PUBLIC: Block = Block {
    name: "public bridge",
    base: 0xFFFE_D300,
    size: 0x100,
    rows: BRIDGE,
};

/// The MPU's port into the DSP. `DSP_STATUS_REG`, undefined after a reset, is 0 \[S\].
pub static MPUI: Block = Block {
    name: "MPUI",
    base: 0xFFFE_C900,
    size: 0x100,
    rows: &[
        rw(MPUI_CTRL, "CTRL_REG", 0x0003_FF1B),
        ro(0x04, "DEBUG_ADDR", 0x01FF_FFFF),
        ro(0x08, "DEBUG_DATA", u32::MAX),
        ro(0x0C, "DEBUG_FLAG", 0x0800),
        ro(0x10, "STATUS_REG", 0),
        ro(0x14, "DSP_STATUS_REG", 0),
        rw(DSP_BOOT_CONFIG, "DSP_BOOT_CONFIG", 0),
        rw(0x1C, "DSP_MPUI_CONFIG", 0xFFFF),
    ],
};
/// `CTRL_REG`'s offset in [`MPUI`].
pub const MPUI_CTRL: u32 = 0x00;
/// `DSP_BOOT_CONFIG`'s offset in [`MPUI`].
pub const DSP_BOOT_CONFIG: u32 = 0x18;

/// The local bus's control. Nothing sits on the bus.
pub static LOCAL_BUS: Block = Block {
    name: "local bus",
    base: 0xFFFE_C100,
    size: 0x100,
    rows: &[
        rw(0x00, "LB_MPU_TIMEOUT", 0xFF),
        rw(0x04, "LB_HOLD_TIMER", 0),
        rw(0x08, "LB_PRIORITY_REG", 0),
        rw(0x0C, "LB_CLOCK_DIV", 0xFC),
        ro(0x10, "LB_ABORT_ADD", u32::MAX),
        ro(0x14, "LB_ABORT_DATA", u32::MAX),
        ro(0x18, "LB_ABORT_STATUS", 0),
        rw(0x1C, "LB_IRQ_OUTPUT", 0),
        rw(0x20, "LB_IRQ_INPUT", 0),
    ],
};

/// The switches that give each UART to the MPU or the DSP: the MPU's, which has all three \[C:doc: table 3-45\].
pub static UART_SWITCH: Block = Block {
    name: "UART switches",
    base: 0xFFFB_C800,
    size: 0x100,
    rows: &[
        rw(0x00, "RHSW_ARM_CNF1", 1),
        ro(0x04, "RHSW_ARM_STA1", 1),
        rw(0x40, "RHSW_ARM_CNF2", 1),
        ro(0x44, "RHSW_ARM_STA2", 1),
        rw(0x80, "RHSW_ARM_CNF3", 1),
        ro(0x84, "RHSW_ARM_STA3", 1),
    ],
};

/// The DSP's clock manager as the MPU sees it at `0xE100_8000`: its peripherals' clocks and reset, none of them here.
/// The register list gives `DSP_CKCTL` 0 after a reset, its own table 1 in `TIMXO` and `GPIOXO` \[C:doc:
/// SPRU678A tables 17 and 18\]: the list's value stands.
pub static DSP_CLKM: Block = Block {
    name: "DSP clock manager",
    base: 0xE100_8000,
    size: 0x100,
    rows: &[
        rw(0x00, "DSP_CKCTL", 0),
        rw(0x04, "DSP_IDLECT1", 0),
        rw(0x08, "DSP_IDLECT2", 0),
        rw(0x14, "DSP_RSTCT2", 0),
        rw(0x18, "DSP_SYSST", 0),
    ],
};

/// The chip's identification words. TI's JTAG code: manufacturer `0x17`, part `0xB470`, version 1 \[C:fw: the boot
/// code compares the word\]. The word below it isn't in TI's documents: the phone's kernel takes the chip for this
/// line when any of its bits `0x31_0000` is set, and its DSP driver chooses the DSP's boot by that \[C:fw\]; the value
/// is the one Linux lists for the OMAP1510 \[R\]. The die id reads 0 \[S: a chip's own number\].
pub static JTAG_ID: Block = Block {
    name: "JTAG identification",
    base: 0xFFFE_D400,
    size: 0x100,
    rows: &[ro(0x00, "OMAP_ID", 0x0331_0100), ro(0x04, "JTAG_ID", 0x1B47_002F)],
};
/// The die's own number.
pub static DIE_ID: Block = Block {
    name: "die identification",
    base: 0xFFFE_1800,
    size: 0x100,
    rows: &[ro(0x00, "DIE_ID_LSB", 0), ro(0x04, "DIE_ID_MSB", 0)],
};

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf, one copy a block.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("latches", STATE_VERSION);

/// One block's registers.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "l->")]
pub struct Latches {
    /// The block (wiring).
    #[skip(wiring)]
    pub block: &'static Block,
    /// Its registers' values, in the table's order.
    #[state]
    pub v: [u32; MOST],
    /// Writes so far.
    #[state]
    pub n_wr: u64,
    /// The registers written since the node last asked, a bit a row.
    #[skip(transient)]
    written: u32,
}

impl Latches {
    /// `block` after a reset.
    #[must_use]
    pub fn new(block: &'static Block) -> Latches {
        let mut l = Latches {
            block,
            v: [0; MOST],
            n_wr: 0,
            written: 0,
        };
        l.clear();
        l
    }

    fn clear(&mut self) {
        self.v = [0; MOST];
        for (v, r) in self.v.iter_mut().zip(self.block.rows) {
            *v = r.reset;
        }
    }

    /// The row a register at `off` has.
    fn row(&self, off: u32) -> Option<usize> {
        self.block.rows.iter().position(|r| r.off == off & !3)
    }

    /// Whether software wrote the register at `off` since the last call of this, for the node that acts on it.
    pub fn take_written(&mut self, off: u32) -> bool {
        let bit = self.row(off).map_or(0, |n| 1 << n);
        let was = self.written & bit != 0;
        self.written &= !bit;
        was
    }

    /// Whether software wrote any of the registers since the last call, for the node that acts on them.
    pub const fn take_any_written(&mut self) -> bool {
        let was = self.written != 0;
        self.written = 0;
        was
    }

    /// The register at `off`; 0 where the block has none.
    #[must_use]
    pub fn get(&self, off: u32) -> u32 {
        self.row(off).map_or(0, |n| self.v[n])
    }
}

impl Device for Latches {
    // Its known-limitations row is `ngfxe-ip-omap::omap1.latches`.
    const FIDELITY: Fidelity = Fidelity {
        device: "omap1.latches",
        rung: Rung::L0,
        target: Rung::L1,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        match self.row(a.off) {
            Some(n) => lanes::read(self.v[n], a),
            None => {
                fx.count_unknown(false);
                fx.fault_value(a.size())
            }
        }
    }

    fn write(&mut self, a: &Access, v: u32, fx: &mut Effects) {
        match self.row(a.off) {
            Some(n) if self.block.rows[n].rw => {
                self.v[n] = lanes::merge(self.v[n], a, v);
                self.n_wr = self.n_wr.wrapping_add(1);
                self.written |= 1 << n;
            }
            Some(_) => fx.count_ro_write(),
            None => fx.count_unknown(true),
        }
    }

    fn peek(&self, off: u32, w: Width) -> Option<u32> {
        Some(lanes::peek(self.get(off), off, w))
    }

    fn reset(&mut self, _: ResetKind, _: &mut Ctx) {
        self.clear();
    }
}
