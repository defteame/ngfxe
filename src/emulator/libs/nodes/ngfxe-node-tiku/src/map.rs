// SPDX-License-Identifier: MPL-2.0

//! The TIKU EDGE die's map as its firmware addresses it: memories, register blocks, DSP windows and the trace window.
//! Every base and extent is the firmware's \[C:fw: the image's block table and the linker's region table\], held by a
//! firmware test; names are from Nokia's register tool. TIKU's and the PDA generation's blocks (`ngfxe-ip-tiku`,
//! `ngfxe-ip-wd2`) are placed by their crates; borrowed blocks, the 2G body's (`ngfxe-ip-upp`, whose bases are the
//! UPP8M's) and the Lead3 megacell's (`ngfxe-ip-lead3`), are placed here. Each block is answered by a model, a latch
//! block or a refusal ([`Answer`]).

use ngfxe_emu_bus::{Fidelity, Rung, widths};
use ngfxe_ip_lead3::{api, dspsio, dsptimer};
use ngfxe_ip_omap::w2fc;
use ngfxe_ip_tiku::{funcif, gprscip, tc, unnamed_c349};
use ngfxe_ip_wd2::{brain, ccp, dif, gpio, icv, mmc, rtc, sdma, timer};

/// The map's known-limitations rows: the C-DSP's body-side blocks left latched ([`BLOCKS`]).
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    Fidelity {
        device: "rxm",
        rung: Rung::L0,
        target: Rung::L1,
    },
    Fidelity {
        device: "bif",
        rung: Rung::L0,
        target: Rung::L1,
    },
];

/// What answers a block. A per-DSP index is 0 for the C-DSP, 1 for the A-DSP.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Answer {
    /// The 2G body's CTSI, in TIKU's revision.
    Ctsi,
    /// PUP: the GenIO pins.
    Pup,
    /// UIF, with its CBUS master.
    Uif,
    /// ACCIF.
    Accif,
    /// SIMIF.
    Simif,
    /// A PLL: 0 DSPPLL, 1 MCUPLL, 2 ACCPLL.
    Pll(u8),
    /// STI, apart from the reset latch.
    Sti,
    /// A DSP's memory interface.
    DspMif(u8),
    /// A DSP's LEAD3 MMI.
    Mmi(u8),
    /// A DSP's doorbell words.
    Api(u8),
    /// A DSP's RHEA bridge, its megacell's peripheral-bus controller.
    Rhea(u8),
    /// The C-DSP's timer.
    DspTimer,
    /// The C-DSP's serial port.
    DspSio,
    /// The A-DSP's serial port, a Bluetooth headset's voice (`crate::voice`).
    Pcm,
    /// The pin functions.
    Funcif,
    /// The memory controller.
    Tc,
    /// BRAIN (PDA).
    Brain,
    /// The interrupt controller on the IRQ line.
    Icv,
    /// The interrupt controller on the FIQ line.
    Ficv,
    /// SDMA.
    Sdma,
    /// A counter: Timer0–4, then RTC0 and RTC1.
    Counter(u8),
    /// A bank of GPIO.
    Gpio(u8),
    /// The card port.
    Mmc,
    /// The camera port.
    Ccp,
    /// The display port.
    Dif,
    /// The USB controller.
    Usb,
    /// The packet cipher.
    Gprscip,
    /// The unnamed 16-bit block.
    C349,
    /// MFI, the C-DSP's modem front end (`crate::devs::Devs::mfi`).
    Mfi,
    /// SCU, the C-DSP's RF-bus master (`crate::devs::Devs::scu`).
    Scu,
    /// CODER, the C-DSP's coder (`crate::devs::Devs::coder`).
    Coder,
    /// A latch block: no model on this rung's path; writes are kept and read back.
    Latches(u8),
    /// No driver of the image reaches it; an access stops the run with this description of the block.
    Refused(&'static str),
}

/// One row of the map.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Block {
    /// Its base on the MCU's bus.
    pub base: u32,
    /// Its size in bytes.
    pub size: u32,
    /// Its name.
    pub name: &'static str,
    /// The MCU's access widths.
    pub widths: u8,
    /// What answers it.
    pub answer: Answer,
}

const fn row(base: u32, size: u32, name: &'static str, widths: u8, answer: Answer) -> Block {
    Block {
        base,
        size,
        name,
        widths,
        answer,
    }
}

/// The 2G body's and the DSP pages' registers: halfwords \[C:run: every reached site of the boot\].
const H: u8 = widths::W16;
/// The PDA generation's: every width, a narrower access reaching the register's low lanes.
const W: u8 = widths::ALL;

/// The number of latch blocks; [`Answer::Latches`] indexes them in their section's order.
pub const LATCHES: usize = 3;
/// The A-DSP's trace interface among them.
pub(crate) const STI_ADSP: u8 = 0;

/// The blocks by base: the image table's rows with a driver or a place, plus the C-DSP's window onto the 2G body, which
/// the table leaves out and the reset stub's first store goes through. Both DSPs' RHEA windows show the same body and
/// CTSI \[D: the descriptors' two RHEA windows; the store clears `SSSR` bit 7 \[C:run\]\].
pub const BLOCKS: &[Block] = &[
    row(tc::BASE, tc::SIZE, "TC", W, Answer::Tc),
    row(0x0C30_0000, 0x0E, "RHEA.CDSP", H, Answer::Rhea(0)),
    row(0x0C30_2000, 0x0E, "LEAD3MMI.CDSP", H, Answer::Mmi(0)),
    row(0x0C30_5000, 0x28, "DSPPLL", H, Answer::Pll(0)),
    row(0x0C30_5100, 0x28, "MCUPLL", H, Answer::Pll(1)),
    row(0x0C30_5200, 0x28, "ACCPLL", H, Answer::Pll(2)),
    row(0x0C30_5400, 0x1A, "STI", H, Answer::Sti),
    row(0x0C30_5500, 0x08, "DSPMIF.CDSP", H, Answer::DspMif(0)),
    // the C-DSP's timer and serial port [C:fw: Nokia's register tool, device "TikuEdge v1.1"; 05.50's block table lists
    // the C-DSP's only]; the A-DSP's timer (0x0C345600 by the tool) has no row
    row(0x0C30_5600, dsptimer::SIZE, "DSPTIMER", H, Answer::DspTimer),
    row(0x0C30_5700, dspsio::SIZE, "DSPSIO", H, Answer::DspSio),
    row(funcif::BASE, funcif::SPAN, "FUNCIF", H, Answer::Funcif),
    row(
        0x0C30_8000,
        ngfxe_ip_upp::ctsi::tiku::SIZE,
        "CTSI.CDSP",
        H,
        Answer::Ctsi,
    ),
    row(0x0C34_2000, 0x0E, "LEAD3MMI.ADSP", H, Answer::Mmi(1)),
    row(0x0C34_5400, 0x12, "STI.ADSP", H, Answer::Latches(STI_ADSP)),
    row(0x0C34_5500, 0x08, "DSPMIF.ADSP", H, Answer::DspMif(1)),
    // the A-DSP's ports 0x2B80 to 0x2B82 [C:fw: its program's use; the tool's place]
    row(0x0C34_5700, dspsio::SIZE, "DSPSIO.ADSP", H, Answer::Pcm),
    row(0x0C34_8000, ngfxe_ip_upp::ctsi::tiku::SIZE, "CTSI", H, Answer::Ctsi),
    row(0x0C34_8200, 0x50, "PUP", H, Answer::Pup),
    row(0x0C34_8300, 0x0C, "CODER", H, Answer::Coder),
    row(0x0C34_8400, 0x5A, "UIF", H, Answer::Uif),
    row(ACCIF, 0x8E, "ACCIF", H, Answer::Accif),
    row(0x0C34_8600, 0x16, "RXM", H, Answer::Latches(1)),
    row(0x0C34_8700, 0x16, "SCU", H, Answer::Scu),
    row(0x0C34_8800, 0x16, "SIMIF", H, Answer::Simif),
    row(0x0C34_8900, 0x5C, "MFI", H, Answer::Mfi),
    row(0x0C34_8A00, 0x02, "BIF", H, Answer::Latches(2)),
    row(unnamed_c349::BASE, unnamed_c349::SIZE, "C349", H, Answer::C349),
    // each DSP's API control words [C:fw: Nokia's register tool, device "TikuEdge v1.1"; the 6230's block table]
    row(0x0C38_0000, api::SIZE, "API.CDSP", H, Answer::Api(0)),
    row(0x0C39_0000, api::SIZE, "API.ADSP", H, Answer::Api(1)),
    row(brain::BASE, brain::SIZE, "BRAIN", W, Answer::Brain),
    row(icv::IRQ_BASE, icv::SIZE, "ICV", W, Answer::Icv),
    row(icv::FIQ_BASE, icv::SIZE, "FICV", W, Answer::Ficv),
    row(sdma::BASE, sdma::SIZE, "SDMA", W, Answer::Sdma),
    row(timer::base(0), timer::SPAN, "TIMER0", W, Answer::Counter(0)),
    row(timer::base(1), timer::SPAN, "TIMER1", W, Answer::Counter(1)),
    row(timer::base(2), timer::SPAN, "TIMER2", W, Answer::Counter(2)),
    row(timer::base(3), timer::SPAN, "TIMER3", W, Answer::Counter(3)),
    row(timer::base(4), timer::SPAN, "TIMER4", W, Answer::Counter(4)),
    row(rtc::base(0), timer::SPAN, "RTC0", W, Answer::Counter(5)),
    row(rtc::base(1), timer::SPAN, "RTC1", W, Answer::Counter(6)),
    row(gpio::base(0), gpio::SPAN, "GPIO0", W, Answer::Gpio(0)),
    row(gpio::base(1), gpio::SPAN, "GPIO1", W, Answer::Gpio(1)),
    row(mmc::BASE, mmc::SPAN, "MMC", W, Answer::Mmc),
    // IR4M, the PDA generation's fast infrared block: no TIKU build read drives it; ACCIF serves both infrared speeds
    // [C:fw]
    row(0x0C3C_9000, 0x3C, "IR4M", W, Answer::Refused("the fast infrared block")),
    row(ccp::BASE, ccp::SPAN, "CCP", W, Answer::Ccp),
    row(dif::BASE, dif::SPAN, "DIF", W, Answer::Dif),
    row(w2fc::BASE, w2fc::SIZE, "USB", W, Answer::Usb),
    row(gprscip::BASE, gprscip::SIZE, "GPRSCIP", W, Answer::Gprscip),
    // the cipher group's KASUMI block, WCDMA's [C:fw]
    row(
        0x0C3C_E000,
        0x370,
        "KASUMI",
        W,
        Answer::Refused("the KASUMI cipher block"),
    ),
    // three more cipher-group blocks no TIKU build read drives; roles unread [U]
    row(
        0x0C3C_F000,
        0x24,
        "SST",
        W,
        Answer::Refused("a block of the cipher group"),
    ),
    row(
        0x0C3D_0000,
        0x28,
        "SSR",
        W,
        Answer::Refused("a block of the cipher group"),
    ),
    row(
        0x0C3D_1000,
        0x28,
        "SFI",
        W,
        Answer::Refused("a block of the cipher group"),
    ),
    // TI's I2C controller: no TIKU build read drives it; their I2C runs on pins [C:fw]
    row(0x0C3D_2000, 0x40, "I2C", W, Answer::Refused("the I2C controller")),
];

/// The on-chip ROM's base \[C:fw: the first megabyte of the MMU's section 192 and the service entries near its top\].
pub const ROM_BASE: u32 = 0x0C00_0000;
/// ACCIF, the 2G body's accessory block.
pub const ACCIF: u32 = 0x0C34_8500;
/// The first DSP window: the A-DSP's lower piece \[D: the walk of the loaders\].
pub const ADSP_LO: u32 = 0x0C09_0000;
/// The C-DSP's window, onto its bytes `0x800000`–`0x83FFFF` \[D\].
pub const CDSP_WINDOW: u32 = 0x0C0A_0000;
/// The A-DSP's upper piece \[D\].
pub const ADSP_HI: u32 = 0x0C0E_0000;
/// An A-DSP piece's size.
pub const ADSP_PIECE: u32 = 0x1_0000;
/// The C-DSP window's size.
pub const CDSP_WINDOW_BYTES: u32 = 0x4_0000;
/// The on-chip RAM's base \[C:fw: section 193, the C runtime's copy to `0x0C122000`\].
pub const IRAM_BASE: u32 = 0x0C10_0000;
/// The C-DSP's API RAM \[C:fw\].
pub const API_CDSP: u32 = 0x0C20_0000;
/// The A-DSP's API RAM.
pub const API_ADSP: u32 = 0x0C21_0000;
/// An API RAM's bytes \[C:fw\].
pub const API_BYTES: u32 = 0x1000;
/// The trace window's base \[C:fw: 813 store sites\].
pub const TRACE_BASE: u32 = 0x0C40_0000;
/// A trace port's stride \[C:fw\].
pub const TRACE_STRIDE: u32 = 0x400;
/// The trace window's ports \[C\]: a byte names one.
pub const TRACE_PORTS: u16 = 256;
/// The NAND adapter's window, chip select 1 \[C:fw: sections 32–39\].
pub const NAND_BASE: u32 = 0x0200_0000;

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::{Answer, BLOCKS};

    /// The blocks no driver of the image reaches are refused, each stop naming what the block is.
    #[test]
    fn the_blocks_no_driver_reaches_are_refused_in_words() {
        let refused: Vec<(&str, &str)> = BLOCKS
            .iter()
            .filter_map(|b| match b.answer {
                Answer::Refused(what) => Some((b.name, what)),
                _ => None,
            })
            .collect();
        assert_eq!(
            refused,
            [
                ("IR4M", "the fast infrared block"),
                ("KASUMI", "the KASUMI cipher block"),
                ("SST", "a block of the cipher group"),
                ("SSR", "a block of the cipher group"),
                ("SFI", "a block of the cipher group"),
                ("I2C", "the I2C controller"),
            ]
        );
    }
}
