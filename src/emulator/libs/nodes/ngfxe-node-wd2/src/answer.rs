// SPDX-License-Identifier: MPL-2.0

//! What answers each row of the SoC table ([`crate::map::BLOCKS`]) on the machine: a memory, a model, or a catch-all.
//!
//! The models are the blocks the boot code and the kernel's start reach, each reused where another line's model has the
//! same registers at the same offsets: TIKU's memory controller at the same base, the UPP's three PLLs, DSPMIF, UIF (with
//! its CBUS master, in WD2's form, and the power chip and the current gauge behind it), CTSI, ACCIF, PUP and SIMIF (the
//! run's SIM card behind it) at their UPP8M offsets taken to this die, TESTIF in WD2's revision of the UPP's (its
//! connection-test lines at offsets of their own), the UPP's STI window, the PDA generation's display port, DMA and
//! GPIO; WD2's system controller, interrupt controllers and timers are its own ([`ngfxe_ip_wd2::sysctl`],
//! [`ngfxe_ip_wd2::sysicv`], [`ngfxe_ip_wd2::systimer`]). In LLE mode the DSP's side has the UPP's MFI, SCU and CODER
//! and the megacell's RHEA bridge ([`crate::devs::DspSide`]). The trace window is the UPP boards' OSMO part at this die's base
//! ([`crate::wiring::TRACE`]). The DSP's large RAM and the API RAM are stores in the DSP's order, each behind the
//! MCU's lanes ([`crate::dsp_views`], [`crate::api`]). Every other row is a catch-all ([`crate::catchall`]).

use crate::map::Block;

/// What answers a row.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Answer {
    /// A memory the board's facts place: a NOR die (a chip select's row) or the SDRAM. The machine lays it from the
    /// board, not from the row.
    Board,
    /// The on-chip RAM the boot copies its flash routines to.
    Sram,
    /// The on-chip mask ROM: read as data as a unit reads it, only its declared entries run ([`crate::rom`]).
    Rom,
    /// The DSP's large RAM as the MCU loads it: the row a window of big-endian 32-bit cells onto the RAM's store, held in
    /// the DSP's order ([`crate::dsp_views`]), where the cellular software's DSP start copies the program's vector table
    /// and the start of its main code section.
    DspMem,
    /// The MDI's API RAM: a store in the DSP's order, MCU halfwords the DSP's words in address order ([`crate::api`]).
    Api,
    /// The memory controller: TIKU's (`ngfxe-ip-tiku`'s `tc`), at the same base with the same layout \[C:fw: the
    /// registers reached, `TC_ctrl`, `SDRAM_cfg`, `SDRAM_mode`, `FLASH_config_0`-`3`\].
    Tc,
    /// The system controller ([`ngfxe_ip_wd2::sysctl`]).
    SysCtl,
    /// The IRQ controller ([`ngfxe_ip_wd2::sysicv`]).
    Icv,
    /// The FIQ controller: the same model.
    Ficv,
    /// The six timers ([`ngfxe_ip_wd2::systimer`]).
    Timers,
    /// MCUPLL: the UPP's PLL (`ngfxe-ip-upp`'s `pll`).
    McuPll,
    /// DSPPLL: the same model.
    DspPll,
    /// ACCPLL: the same model.
    AccPll,
    /// DSPMIF: the UPP's (`ngfxe-ip-upp`'s `dspmif`), which answers the die's id.
    DspMif,
    /// LEAD3MMI: the UPP's latches (`ngfxe-ip-upp`'s `lead3mmi`), at its UPP8M offset in this die's DSP side, which the
    /// DSP start writes before its copies.
    Lead3Mmi,
    /// UIF: the UPP's (`ngfxe-ip-upp`'s `uif`), its CBUS master reaching the power chip.
    Uif,
    /// The 2G body's CTSI: the UPP's (`ngfxe-ip-upp`'s `ctsi`), at the same offsets in this die's 2G body, its two
    /// outputs cascaded into the interrupt controllers.
    Ctsi,
    /// The accessory interface: the UPP's (`ngfxe-ip-upp`'s `accif`), its FBUS UART and IrDA path, its lines the CTSI's.
    Accif,
    /// SIMIF, the SIM UART: the UPP's (`ngfxe-ip-upp`'s `simif`) at its UPP8M offset in this die's 2G body, its line
    /// the CTSI's, the run's SIM card behind it ([`crate::sim`]).
    Simif,
    /// The GenIO pins and the MBUS USART: the UPP's PUP (`ngfxe-ip-upp`'s `pup`) at its UPP8M offset in this die's 2G
    /// body \[C:fw: the cellular software's pin table, at `0x52AD0054` on 4.0421.4, gives GenIO 0 to 33 the UPP8M's set,
    /// clear, status, direction and pull registers\], the self-test wiring its read filter where the board has its nets.
    Pup,
    /// The test interface: WD2's revision of the UPP's TESTIF (`ngfxe-ip-upp`'s `testif::wd2`), its connection-test lines
    /// copied into the self-test wiring's where the board has its nets.
    TestIf,
    /// STI: the UPP's window (`ngfxe-ip-upp`'s `sti`), at its UPP8M offset in this die's DSP side, `STICR0`'s bit 8 read
    /// set; its section the node's own ([`crate::devs::STI_SECTION`]).
    Sti,
    /// The DMA: TIKU's (`ngfxe-ip-wd2`'s `sdma`), eight channels of the same layout at this die's base, the display
    /// transfer moved by the node ([`crate::fabric`]) \[C:fw: the kernel's DMA helpers reach `+0x04` to `+0x2C` of each
    /// channel, TIKU's eleven registers, 11 of 11\].
    Sdma,
    /// The display port (`ngfxe-ip-wd2`'s `dif`) with its panel ([`crate::panel`]).
    Dif,
    /// The PDA GPIO: one bank of TIKU's (`ngfxe-ip-wd2`'s `gpio`), the same seven registers at the same offsets
    /// \[C:fw: the keyboard driver reads `DATAIN` (`+0x04`) and writes `DATASET` (`+0x0C`), `DATACLEAR` (`+0x10`) and
    /// `DATADIR` (`+0x14`), the display driver `DATACLEAR`, `DATADIR` and `+0x18`\], the board's keys on its lines
    /// ([`crate::keys`]).
    Gpio,
    /// The card port: TIKU's (`ngfxe-ip-wd2`'s `mmc`), MMC001 at this die's base, the same ten registers at the same
    /// offsets \[C:fw: the card driver reaches `CONTROL` to `DATA`\], with the card in the slot where the session lays one
    /// ([`crate::card`]).
    Mmc,
    /// The camera port: TIKU's (`ngfxe-ip-wd2`'s `ccp`), at this die's base, the same sixteen registers at the same
    /// offsets \[C:fw: the camera driver reaches `LNR` to `+0x3C`\], with the camera module behind it where the board
    /// fits one (`crate::camera`).
    Ccp,
    /// The modem front end, the DSP's side of the RF interface: in LLE mode the UPP's (`ngfxe-ip-upp`'s `mfi`), at its
    /// UPP8M offset in this die's 2G body, its SIO-A reaching the power chip's DBUS target, its paths and FSMs joined to
    /// the board's RF die and to the cell's air or the noise floor ([`crate::devs::DspSide`], `crate::radio`); a
    /// catch-all without the DSP (no MCU code reaches it).
    Mfi,
    /// The burst coder, the fire code's unit of 45.003 §4.1.2 the DSP checks each received block with and encodes each
    /// block it sends with: in LLE mode the UPP's (`ngfxe-ip-upp`'s `coder`), at its UPP8M offset in this die's 2G body
    /// ([`crate::devs::DspSide`]) \[C:run: with a catch-all there every block the 7610 sends carries forty parity bits
    /// of 1, the complement of the zero words it read back, and the network refuses it\]; a catch-all without the DSP
    /// (no MCU code reaches it).
    Coder,
    /// The serial control unit, the RF bus's master: in LLE mode the UPP's (`ngfxe-ip-upp`'s `scu`), at TIKU's offset for
    /// it in this die's 2G body, the board's RF die behind it ([`crate::devs::DspSide`]); a catch-all without the DSP.
    Scu,
    /// The megacell's RHEA bridge: in LLE mode `ngfxe-ip-lead3`'s latches, at the UPP's offset in this die's DSP side
    /// ([`crate::devs::DspSide`]); a catch-all without the DSP (no MCU code reaches it).
    Rhea,
    /// The trace window: `ngfxe-part-trace`'s OSMO at the row's place ([`crate::wiring::TRACE`]), unless the run leaves
    /// it unmapped (`--no-osmo`), when it is a catch-all.
    Trace,
    /// No model: every access logged and counted as unknown, a read zero.
    CatchAll,
}

/// What answers `b`, by its name in the table.
#[must_use]
pub fn answer(b: &Block) -> Answer {
    match b.name {
        "NOR.CS0" | "NOR.CS1" | "NOR.CS2" | "SDRAM" => Answer::Board,
        "SRAM" => Answer::Sram,
        "ROM" => Answer::Rom,
        "DSP.MEM" => Answer::DspMem,
        "API" => Answer::Api,
        "LEAD3MMI" => Answer::Lead3Mmi,
        "TC" => Answer::Tc,
        "BRAIN" => Answer::SysCtl,
        "ICV" => Answer::Icv,
        "FICV" => Answer::Ficv,
        "TIMER" => Answer::Timers,
        "MCUPLL" => Answer::McuPll,
        "DSPPLL" => Answer::DspPll,
        "ACCPLL" => Answer::AccPll,
        "DSPMIF" => Answer::DspMif,
        "UIF" => Answer::Uif,
        "CTSI" => Answer::Ctsi,
        "ACCIF" => Answer::Accif,
        "SIMIF" => Answer::Simif,
        "PUP" => Answer::Pup,
        "TESTIF" => Answer::TestIf,
        "STI" => Answer::Sti,
        "SDMA" => Answer::Sdma,
        "DIF" => Answer::Dif,
        "GPIO" => Answer::Gpio,
        "MMC" => Answer::Mmc,
        "CCP" => Answer::Ccp,
        "MFI" => Answer::Mfi,
        "CODER" => Answer::Coder,
        "SCU" => Answer::Scu,
        "RHEA" => Answer::Rhea,
        "TRACE" => Answer::Trace,
        _ => Answer::CatchAll,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::{BLOCKS, Kind};

    /// Every model answers one row, each at the place its model's block has; the memories are the table's memories;
    /// everything else is a catch-all.
    #[test]
    fn each_model_answers_one_row() {
        let at = |a: Answer| -> alloc::vec::Vec<u32> {
            BLOCKS
                .iter()
                .filter(|b| answer(b) == a)
                .filter_map(|b| b.span().map(|s| s.base))
                .collect()
        };
        assert_eq!(at(Answer::Tc), [0x0800_0000]);
        assert_eq!(at(Answer::SysCtl), [ngfxe_ip_wd2::sysctl::BASE]);
        assert_eq!(at(Answer::Icv), [ngfxe_ip_wd2::sysicv::IRQ_BASE]);
        assert_eq!(at(Answer::Ficv), [ngfxe_ip_wd2::sysicv::FIQ_BASE]);
        assert_eq!(at(Answer::Timers), [ngfxe_ip_wd2::systimer::BASE]);
        let size = |a: Answer| {
            BLOCKS
                .iter()
                .find(|b| answer(b) == a)
                .and_then(|b| b.span())
                .map(|s| s.size)
        };
        assert_eq!(
            size(Answer::Timers),
            Some(ngfxe_ip_wd2::systimer::SPAN),
            "the six timers' window"
        );
        assert_eq!(size(Answer::Icv), Some(ngfxe_ip_wd2::sysicv::SIZE), "three banks");
        assert_eq!(size(Answer::Ficv), Some(ngfxe_ip_wd2::sysicv::SIZE), "three banks");
        assert_eq!(at(Answer::McuPll), [0x0C14_9000]);
        assert_eq!(at(Answer::DspPll), [crate::wiring::DSPPLL.base]);
        assert_eq!(at(Answer::AccPll), [crate::wiring::ACCPLL.base]);
        assert_eq!(at(Answer::DspMif), [0x0C14_B000]);
        assert_eq!(at(Answer::Uif), [0x0C15_0400]);
        assert_eq!(at(Answer::Ctsi), [0x0C15_0000]);
        assert_eq!(size(Answer::Ctsi), Some(ngfxe_ip_upp::ctsi::SIZE), "the UPP's window");
        assert_eq!(at(Answer::Accif), [0x0C15_0500]);
        assert_eq!(size(Answer::Accif), Some(ngfxe_ip_upp::accif::SPAN), "the UPP's window");
        assert_eq!(at(Answer::Simif), [ngfxe_ip_upp::simif::BASE + 0x0614_0000]);
        assert_eq!(size(Answer::Simif), Some(ngfxe_ip_upp::simif::SPAN), "the UPP's window");
        assert_eq!(at(Answer::Pup), [ngfxe_ip_upp::pup::BASE + 0x0614_0000]);
        assert_eq!(size(Answer::Pup), Some(ngfxe_ip_upp::pup::SPAN), "the UPP's window");
        assert_eq!(at(Answer::TestIf), [ngfxe_ip_upp::testif::BASE + 0x0614_0000]);
        assert_eq!(
            size(Answer::TestIf),
            Some(ngfxe_ip_upp::testif::wd2::SIZE),
            "WD2's revision's window"
        );
        assert_eq!(at(Answer::Sti), [0x0C14_D000]);
        assert_eq!(size(Answer::Sti), Some(ngfxe_ip_upp::sti::STI_SIZE), "the UPP's window");
        assert_eq!(at(Answer::Dif), [0x0C12_1200]);
        assert_eq!(
            (at(Answer::Gpio), size(Answer::Gpio)),
            (alloc::vec![0x0C12_0C00], Some(ngfxe_ip_wd2::gpio::SPAN)),
            "one bank of TIKU's"
        );
        assert_eq!(
            (at(Answer::Mmc), size(Answer::Mmc)),
            (alloc::vec![crate::map::MMC_BASE], Some(ngfxe_ip_wd2::mmc::SPAN)),
            "TIKU's card port"
        );
        assert_eq!(
            (at(Answer::Ccp), size(Answer::Ccp)),
            (alloc::vec![crate::map::CCP_BASE], Some(ngfxe_ip_wd2::ccp::SPAN)),
            "TIKU's camera port"
        );
        assert_eq!(
            (at(Answer::Sdma), size(Answer::Sdma)),
            (alloc::vec![crate::map::SDMA_BASE], Some(ngfxe_ip_wd2::sdma::SIZE)),
            "eight channels of TIKU's stride"
        );
        assert_eq!(
            (at(Answer::Coder), size(Answer::Coder)),
            (
                alloc::vec![ngfxe_ip_upp::coder::BASE + 0x0614_0000],
                Some(ngfxe_ip_upp::coder::SIZE)
            ),
            "the UPP's window"
        );
        assert_eq!(at(Answer::Trace), [crate::wiring::TRACE.base()]);
        assert_eq!(size(Answer::Trace), Some(crate::wiring::TRACE.window_size()));
        assert_eq!(at(Answer::Sram), [0x0C00_4000]);
        assert_eq!(at(Answer::Rom), [0x0C00_0000]);
        assert_eq!(
            (at(Answer::DspMem), size(Answer::DspMem)),
            (alloc::vec![0x0C03_0000], Some(0x0004_0000))
        );
        assert_eq!(
            (at(Answer::Api), size(Answer::Api)),
            (alloc::vec![0x0C10_0000], Some(0x1000))
        );
        assert_eq!(
            (at(Answer::Lead3Mmi), size(Answer::Lead3Mmi)),
            (alloc::vec![0x0C14_2000], Some(ngfxe_ip_upp::lead3mmi::SPAN))
        );
        assert_eq!(at(Answer::Board), [0, 0x0200_0000, 0x0400_0000, 0x0A00_0000]);
        for b in BLOCKS.iter().filter(|b| answer(b) == Answer::Board) {
            assert_eq!(b.kind, Kind::Memory, "{}", b.name);
        }
    }
}
