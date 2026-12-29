// SPDX-License-Identifier: MPL-2.0

//! The OMAP1510's map as its MPU sees it, block by block ([`BLOCKS`]), by TI's data manual for the OMAP5910, the same
//! chip sold to anybody \[C:doc: SPRS197 tables 3-1 to 3-6\]. The memories are [`MEMORIES`]; the SDRAM's size is the
//! board's. An address in none of them decodes nowhere: the access is counted, a read gives 0.

use ngfxe_ip_omap::omap1::{
    camera, clocks, dma, dsp, gpio, i2c, intc, latches, lcd, mailbox, mcbsp, mcsi, mmc, mpuio, rtc, timer, timer32k,
    uart, ulpd, uwire, watchdog,
};
use ngfxe_ip_omap::w2fc;

/// What answers a block's registers.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Answer {
    /// The level 1 interrupt handler.
    Level1,
    /// The level 2 one.
    Level2,
    /// An MPU timer: 0, 1 or 2.
    Timer(u8),
    /// The 32 kHz timer.
    Timer32k,
    /// The real-time clock.
    Rtc,
    /// The watchdog.
    Watchdog,
    /// The clock manager.
    Clkm,
    /// DPLL1.
    Dpll,
    /// ULPD.
    Ulpd,
    /// Registers kept: the place in [`KEPT`].
    Kept(u8),
    /// The GPIO.
    Gpio,
    /// MPUIO and the keyboard.
    Mpuio,
    /// A UART: 0, 1 or 2.
    Uart(u8),
    /// The system DMA.
    Dma,
    /// The MicroWire.
    Uwire,
    /// I²C.
    I2c,
    /// The USB function controller.
    Usb,
    /// The camera interface.
    Camera,
    /// The memory card controller.
    Mmc,
    /// The LCD controller.
    Lcd,
    /// The mailboxes.
    Mailbox,
    /// The DSP's memory management unit.
    DspMmu,
    /// A buffered serial port: 0, 1 or 2 for McBSP1, 2 and 3.
    Mcbsp(u8),
    /// A voice port: 0 or 1 for MCSI1 and 2.
    Mcsi(u8),
    /// The boot device's chip select: the board's DiskOnChip, or nothing fitted, logged as [`Answer::CatchAll`] is.
    BootDevice,
    /// The chip select of a wireless network's controller: the board's, or nothing fitted, logged likewise.
    Wlan,
    /// No model: its accesses are logged ([`crate::catchall`]).
    CatchAll,
}

/// A block of registers or a window.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Block {
    /// Its name.
    pub name: &'static str,
    /// Its first address.
    pub base: u32,
    /// Its size in bytes.
    pub size: u32,
    /// What answers it.
    pub answer: Answer,
}

const fn block(name: &'static str, base: u32, size: u32, answer: Answer) -> Block {
    Block {
        name,
        base,
        size,
        answer,
    }
}

const fn catch_all(name: &'static str, base: u32, size: u32) -> Block {
    block(name, base, size, Answer::CatchAll)
}

/// The blocks whose registers are kept, in the order of [`Answer::Kept`].
pub static KEPT: [&latches::Block; 10] = [
    &latches::CONFIG,
    &latches::TRAFFIC,
    &latches::BRIDGE_PRIVATE,
    &latches::BRIDGE_PUBLIC,
    &latches::MPUI,
    &latches::LOCAL_BUS,
    &latches::UART_SWITCH,
    &latches::DSP_CLKM,
    &latches::JTAG_ID,
    &latches::DIE_ID,
];
/// The configuration module's place in [`KEPT`].
pub const CONFIG: usize = 0;
/// The traffic controller's.
pub const TRAFFIC: usize = 1;
/// The MPU's port into the DSP's.
pub const MPUI: usize = 4;
/// The DSP's clock manager's.
pub const DSP_CLKM: usize = 7;

const fn kept(n: u8) -> Block {
    let b = KEPT[n as usize];
    block(b.name, b.base, b.size, Answer::Kept(n))
}

/// Whether the block at `pa` is one the DSP reaches too, or one whose registers say how the DSP runs.
#[must_use]
pub const fn shared(pa: u32) -> bool {
    // the window on the DSP's ports, 128 KiB
    pa >> 17 == 0xE100_0000 >> 17
        || matches!(
            pa & !0xFF,
            gpio::BASE | mailbox::BASE | 0xFFFE_C900 | 0xFFFE_CC00 | clocks::CLKM_BASE | dsp::mmu::BASE
        )
}

/// The size of a chip select.
const SELECT: u32 = 32 << 20;

/// The blocks, in address order. Chip selects 1 and 3 are here until a board puts something on them.
pub static BLOCKS: &[Block] = &[
    block("chip select 0", 0x0000_0000, SELECT, Answer::BootDevice),
    catch_all("chip select 1", 0x0400_0000, SELECT),
    block("chip select 2", 0x0800_0000, SELECT, Answer::Wlan),
    catch_all("chip select 3", 0x0C00_0000, SELECT),
    kept(7),
    block("McBSP1", mcbsp::DSP_BASES[0], mcbsp::SIZE, Answer::Mcbsp(0)),
    block("MCSI2", mcsi::BASES[1], mcsi::SIZE, Answer::Mcsi(1)),
    block("MCSI1", mcsi::BASES[0], mcsi::SIZE, Answer::Mcsi(0)),
    block("McBSP3", mcbsp::DSP_BASES[1], mcbsp::SIZE, Answer::Mcbsp(2)),
    block("UART1", uart::BASES[0], uart::SIZE, Answer::Uart(0)),
    block("UART2", uart::BASES[1], uart::SIZE, Answer::Uart(1)),
    block("McBSP2", mcbsp::BASE, mcbsp::SIZE, Answer::Mcbsp(1)),
    block("MicroWire", uwire::BASE, uwire::SIZE, Answer::Uwire),
    block("I2C", i2c::BASE, i2c::SIZE, Answer::I2c),
    block("USB function", 0xFFFB_4000, w2fc::SIZE, Answer::Usb),
    block("RTC", rtc::BASE, rtc::SIZE, Answer::Rtc),
    block("MPUIO", mpuio::BASE, mpuio::SIZE, Answer::Mpuio),
    catch_all("PWL", 0xFFFB_5800, 0x100),
    catch_all("PWT", 0xFFFB_6000, 0x100),
    block("camera interface", camera::BASE, camera::SIZE, Answer::Camera),
    block("MMC/SD", mmc::BASE, mmc::SIZE, Answer::Mmc),
    block("32 kHz timer", timer32k::BASE, timer32k::SIZE, Answer::Timer32k),
    block("UART3", uart::BASES[2], uart::SIZE, Answer::Uart(2)),
    catch_all("USB host", 0xFFFB_A000, 0x100),
    catch_all("FAC", 0xFFFB_A800, 0x100),
    catch_all("HDQ/1-Wire", 0xFFFB_C000, 0x100),
    kept(6),
    catch_all("LPG1", 0xFFFB_D000, 0x100),
    catch_all("LPG2", 0xFFFB_D800, 0x100),
    block("GPIO", gpio::BASE, gpio::SIZE, Answer::Gpio),
    block("mailboxes", mailbox::BASE, mailbox::SIZE, Answer::Mailbox),
    block("level 2 interrupt handler", intc::L2_BASE, intc::SIZE, Answer::Level2),
    block("ULPD", ulpd::BASE, ulpd::SIZE, Answer::Ulpd),
    kept(CONFIG as u8),
    kept(9),
    block("LCD controller", lcd::BASE, lcd::SIZE, Answer::Lcd),
    kept(5),
    catch_all("local bus MMU", 0xFFFE_C200, 0x100),
    block("MPU timer 1", timer::BASES[0], timer::SIZE, Answer::Timer(0)),
    block("MPU timer 2", timer::BASES[1], timer::SIZE, Answer::Timer(1)),
    block("MPU timer 3", timer::BASES[2], timer::SIZE, Answer::Timer(2)),
    block("watchdog", watchdog::BASE, watchdog::SIZE, Answer::Watchdog),
    kept(4),
    kept(2),
    block("level 1 interrupt handler", intc::L1_BASE, intc::SIZE, Answer::Level1),
    kept(1),
    block("clock manager", clocks::CLKM_BASE, clocks::SIZE, Answer::Clkm),
    block("DPLL1", clocks::DPLL1_BASE, clocks::SIZE, Answer::Dpll),
    block("DSP MMU", dsp::mmu::BASE, dsp::mmu::SIZE, Answer::DspMmu),
    kept(3),
    kept(8),
    block("system DMA", dma::BASE, dma::SIZE, Answer::Dma),
];

/// A memory on the chip.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub struct Memory {
    /// Its name.
    pub name: &'static str,
    /// Its first address.
    pub base: u32,
    /// Its size in bytes: a power of two where the MPU runs code from it.
    pub size: u32,
    /// Whether the MPU runs code from it.
    pub code: bool,
}

/// The chip's memories: the internal SRAM's 192 KiB in two windows, one after the other; the DSP's dual-access and
/// single-access RAMs, 160 KiB, through the MPU's port into it, whose byte order the port's register sets
/// (`Fab::dsp_window`) \[C:doc: SPRS197 tables 3-1, 3-8 and 3-9\].
pub static MEMORIES: [Memory; 3] = [
    Memory {
        name: "internal SRAM",
        base: 0x2000_0000,
        size: 128 << 10,
        code: true,
    },
    Memory {
        name: "internal SRAM's last third",
        base: 0x2002_0000,
        size: 64 << 10,
        code: true,
    },
    Memory {
        name: "DSP memory",
        base: 0xE000_0000,
        size: 160 << 10,
        code: false,
    },
];

/// The DSP's memory's place in [`MEMORIES`].
pub const DSP_MEMORY: usize = 2;

/// The row of the block `answer` answers.
#[must_use]
pub fn row(answer: Answer) -> Option<usize> {
    BLOCKS.iter().position(|b| b.answer == answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blocks_are_in_order_and_apart() {
        for w in BLOCKS.windows(2) {
            assert!(
                u64::from(w[0].base) + u64::from(w[0].size) <= u64::from(w[1].base),
                "{} and {}",
                w[0].name,
                w[1].name
            );
        }
    }

    /// A kept phone's address space holds the base and size of each region, and a node of another shape refuses it: a
    /// block that gets a model keeps both.
    #[test]
    fn a_kept_phone_finds_its_blocks() {
        let fold = |h: u64, v: u32| (h ^ u64::from(v)).wrapping_mul(0x0100_0000_01B3);
        let shape = BLOCKS
            .iter()
            .fold(0xCBF2_9CE4_8422_2325, |h, b| fold(fold(h, b.base), b.size));
        assert_eq!((BLOCKS.len(), shape), (52, 0xDA83_6FA1_8CA5_5845));
    }

    #[test]
    fn each_model_answers_one_block() {
        for (n, b) in BLOCKS.iter().enumerate() {
            if b.answer != Answer::CatchAll {
                assert_eq!(row(b.answer), Some(n), "{}", b.name);
            }
        }
        assert_eq!((KEPT[CONFIG].name, KEPT[MPUI].name), ("configuration", "MPUI"));
        assert_eq!(
            (KEPT[TRAFFIC].name, KEPT[DSP_CLKM].name),
            ("traffic controller", "DSP clock manager")
        );
        assert!(shared(KEPT[MPUI].base) && shared(KEPT[TRAFFIC].base) && shared(KEPT[DSP_CLKM].base));
        for n in 0..KEPT.len() as u8 {
            assert!(row(Answer::Kept(n)).is_some(), "{}", KEPT[usize::from(n)].name);
        }
    }

    #[test]
    fn code_runs_from_windows_a_fetch_can_take() {
        for m in MEMORIES.iter().filter(|m| m.code) {
            assert!(m.size.is_power_of_two() && m.base.is_multiple_of(m.size), "{}", m.name);
        }
    }
}
