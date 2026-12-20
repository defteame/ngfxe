// SPDX-License-Identifier: MPL-2.0

//! The UPP8M's wiring table: the CTSI source or `hw_fiq` id each block instance's interrupt raises \[C\] (Nokia's
//! `hw_irq_ids` and `hw_fiq`), the scheduler callback id each scheduled instance posts under, and the blocks'
//! configurations made from them. No block names its own line or callback slot, so another node can wire the same
//! blocks from its own table.
//!
//! The blocks' bases are in `crate::node::BLOCKS`, the DSP's interrupt routes in `crate::lle::rhea`, and the sources of
//! the CTSI's units in the controller's layout (`ngfxe_ip_upp::ctsi`).

use ngfxe_emu_core::{CallbackId, NetId};
use ngfxe_ip_upp::accif::{AccifConfig, AccifNets};
use ngfxe_ip_upp::brain::BrainConfig;
use ngfxe_ip_upp::ctsi::CtsiConfig;
use ngfxe_ip_upp::mdi::irq::MdiIrqConfig;
use ngfxe_ip_upp::mdi::sm::MdiSmConfig;
use ngfxe_ip_upp::mdi::{MdiConfig, MdiNets};
use ngfxe_ip_upp::pll::{self, PllConfig};
use ngfxe_ip_upp::pup::MbusNets;
use ngfxe_ip_upp::simif::SimifConfig;
use ngfxe_ip_upp::uif::UifConfig;
use ngfxe_ip_upp::uif::cbus::{self, CbusConfig};
use ngfxe_mdi::Layout;

// --- the scheduler's callback ids: one per scheduled instance -------------------------------------------------------

/// The CBUS master's completion barrier (UIF's master, instance 0).
pub const CB_CBUS: CallbackId = CallbackId(0x10);
/// The UEM's watchdog (its starvation timer, [`ngfxe_pmic_uem::Uem::bind_timer`], context 0).
pub const CB_UEM_WDOG: CallbackId = CallbackId(0x11);
/// SIMIF's character and kick events.
pub const CB_SIMIF: CallbackId = CallbackId(0x12);

// --- the nets -------------------------------------------------------------------------------------------------------

/// ACCIF's: `HW_AccFBusActivityInt`, `HW_AccFBusTxInt`, `HW_AccFBusRxInt` (FIQ ids `0x15`, `0x16`, `0x17`),
/// `HW_AccFIRFrameEndInt` (`0x0F`) and `HW_AccIRRxInt1` (`0x14`) \[C\].
pub const ACCIF_NETS: AccifNets = AccifNets {
    wake: NetId(0x15),
    tx: NetId(0x16),
    rx: NetId(0x17),
    ir_frame_end: NetId(0x0F),
    ir_rx: NetId(0x14),
};
/// BRAIN's DMA channel 0's completion: IRQ id `0x409` (`hw_dma.c` `0x0134B6EA`) \[C\].
pub const BRAIN_DMA_CH0: NetId = NetId(0x409);
/// BRAIN's DMA channel 1's: `hw_fiq` id 0, `HW_MCUDMAInt2` \[C\].
pub const BRAIN_DMA_CH1: NetId = NetId(0x000);
/// The accessory line's engine (`ngfxe_ip_upp::pup::accline`): `hw_fiq` id 11, handled by the accessory driver and
/// acknowledged at the CTSI \[C:fw, C:run\].
pub const ACCLINE_FIQ: NetId = NetId(11);
/// SIMIF's line: `hw_fiq` id 9, CTSI group 0 bit 2 \[C\].
pub const SIMIF_FIQ: NetId = NetId(9);
/// PUP's MBUS USART (`ngfxe_ip_upp::pup::mbus`): its interrupt is `hw_fiq` id 11, CTSI group 0 bit 0, the line
/// [`ACCLINE_FIQ`] is on the Pop-Port boards (the NHM-7's 06.20 registers its handler `0x012C902C` there,
/// `0x012C888A`); its bus-idle interrupt is `0x40A`, group 2 bit 5 (the driver masks, acknowledges and unmasks it,
/// `0x012D7046`; its handler `0x012C8FDC` sends a waiting frame's first byte) \[C:fw\].
pub const MBUS: MbusNets = MbusNets {
    usart: NetId(11),
    idle: NetId(0x40A),
};
/// UIF's keypad: `HW_KeyboardInt1`, `0x40D`, CTSI group 2 bit 2 \[C\].
pub const UIF_KBD: NetId = NetId(0x40D);
/// UIF's camera port: `HW_CameraTxInt`, `0x40B` \[C\].
pub const UIF_CAM: NetId = NetId(0x40B);
/// The UEM's interrupt line, UEMINT: `HW_UEMInt`, `0x400`, CTSI group 2 bit 15 \[C\].
pub const UEM_INT: NetId = NetId(0x400);
/// PUP's GenIO interrupt lines: line *n* is CTSI `0x418` − *n*, group 3 bit *n*. Line 5 `0x413` (the select key's),
/// line 6 `0x412` (the cover's) and line 7 `0x411` (the push-to-talk key's) \[C:run\], lines 2–4 by the firmware's own
/// switch over the six \[C:fw\], lines 0 and 1 by the group's layout \[D\].
pub const GENIO_LINES: [NetId; 8] = [
    NetId(0x418),
    NetId(0x417),
    NetId(0x416),
    NetId(0x415),
    NetId(0x414),
    NetId(0x413),
    NetId(0x412),
    NetId(0x411),
];
/// The MDI's two (the window's in HLE mode, its interrupt logic's in LLE mode): `HW_D2MInt` `0x405` (the DSP posted,
/// group 2 bit 10) and `HW_M2DInt` `0x406` (the DSP drained, bit 9) \[C\].
pub const MDI: MdiNets = MdiNets {
    d2m: NetId(0x405),
    m2d: NetId(0x406),
};
/// The MDI's shared-memory state machines' (LLE mode): `HW_D2MSMInt` `0x427` (id 39, IIDR5 bit 1) and `HW_M2DSMInt`
/// `0x428` (id 40, IIDR5 bit 0: v14's source) \[C\].
pub const MDI_SM: MdiNets = MdiNets {
    d2m: NetId(0x427),
    m2d: NetId(0x428),
};
/// UIF's codec interface (LLE mode): `HW_AudioInt`, `hw_irq_ids` 35, `0x423`, IIDR5 bit 5; the Lead3's vector 4
/// \[C\].
pub const UIF_CODEC: NetId = NetId(0x423);
/// The Lead3 megacell's DMA (LLE mode): `HW_DSPDMAInt`, `hw_irq_ids` 36, `0x424`, IIDR5 bit 4; the Lead3's vector 6
/// \[C\].
pub const LEAD3_DMA: NetId = NetId(0x424);
/// The MFI's RX FSM's event (LLE mode): `HW_MFIRxFSMInt`, `0x433`, IIDR6 bit 3; the Lead3's vector 7, whose handler
/// reads the event's id in `MFIFSMIIDR` bits 7–4 \[C\] (`ngfxe_ip_upp::mfi::fsm`).
pub const MFI_RX_FSM: NetId = NetId(0x433);
/// The MFI's TX FSM's event (LLE mode): `HW_MFITxFSMInt`, `0x434`, IIDR6 bit 2; the Lead3's vector 7, whose handler
/// reads the event's id in `MFIFSMIIDR` bits 3–0 \[C\].
pub const MFI_TX_FSM: NetId = NetId(0x434);

// --- the Lead3's direct lines, not through the CTSI ------------------------------------------------------------------

/// The MFI's receive request: a direct line to the Lead3's vector 2 \[D\] (`ngfxe_ip_upp::mfi`: v2 reads no `IIDR` and
/// writes no mask).
pub const MFI_RX_VECTOR: u8 = 2;
/// The MFI's transmit request: a direct line to the Lead3's vector 3 \[D\] (`ngfxe_ip_upp::mfi::tx`).
pub const MFI_TX_VECTOR: u8 = 3;

// --- the blocks' configurations, from the table ----------------------------------------------------------------------

/// BRAIN: its two DMA completion nets.
#[must_use]
pub const fn brain() -> BrainConfig {
    BrainConfig {
        irq_ch0: BRAIN_DMA_CH0,
        fiq_ch1: BRAIN_DMA_CH1,
    }
}

/// The CTSI on a board at `machine_hz`.
#[must_use]
pub const fn ctsi(machine_hz: u64) -> CtsiConfig {
    CtsiConfig::machine(machine_hz)
}

/// ACCIF on a board at `machine_hz`, the UART clocked by the machine clock \[S\].
#[must_use]
pub const fn accif(machine_hz: u64) -> AccifConfig {
    AccifConfig {
        machine_hz,
        uart_hz: machine_hz as u32,
        nets: ACCIF_NETS,
    }
}

/// SIMIF on a board at `machine_hz`, a card in the holder.
#[must_use]
pub const fn simif(machine_hz: u64) -> SimifConfig {
    SimifConfig {
        machine_hz,
        instant: false,
        card_fitted: true,
        fiq: SIMIF_FIQ,
        cb: CB_SIMIF,
    }
}

/// UIF's CBUS master, instance 0, with CBUSCLK at `cbus_hz` (1 MHz on every registered UPP board).
#[must_use]
pub const fn cbus(machine_hz: u64, cbus_hz: u32) -> CbusConfig {
    CbusConfig {
        cb: CB_CBUS,
        inst_id: 0,
        bit_ticks: cbus::bit_ticks(machine_hz, cbus_hz),
        form: cbus::CbusForm::Upp,
    }
}

/// UIF on a board at `machine_hz` whose CBUSCLK is `cbus_hz`.
#[must_use]
pub const fn uif(machine_hz: u64, cbus_hz: u32) -> UifConfig {
    UifConfig {
        cbus: cbus(machine_hz, cbus_hz),
        kbd_irq: UIF_KBD,
        cam_irq: UIF_CAM,
    }
}

/// The MDI's window in the first layout, raising when `raise_irqs`; the node then applies the DSP program's layout
/// (`MdiConfig::with_layout`).
#[must_use]
pub const fn mdi(raise_irqs: bool) -> MdiConfig {
    MdiConfig::machine(raise_irqs, MDI)
}

/// The MDI's interrupt logic (LLE mode), raising when `raise`, over the first layout's cursors until the node gives it
/// the DSP program's.
#[must_use]
pub const fn mdi_irq(raise: bool) -> MdiIrqConfig {
    MdiIrqConfig {
        raise,
        nets: MDI,
        layout: Layout::RINGS_250_250,
    }
}

/// The MDI's state machines (LLE mode): v14's source on, the d2m twin off.
#[must_use]
pub const fn mdi_sm() -> MdiSmConfig {
    MdiSmConfig::new(MDI_SM)
}

/// The three PLLs in build order, each with the board's settle time.
#[must_use]
pub const fn plls(settle_ticks: u32) -> [PllConfig; 3] {
    const fn one(name: &'static str, base: u32, settle_ticks: u32, locked_at_reset: bool) -> PllConfig {
        PllConfig {
            name,
            base,
            settle_ticks,
            locked_at_reset,
        }
    }
    [
        one("DSPPLL", pll::DSPPLL_BASE, settle_ticks, false),
        one("MCUPLL", pll::MCUPLL_BASE, settle_ticks, false),
        one("ACCPLL", pll::ACCPLL_BASE, settle_ticks, true),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The callback ids are one per instance, none the scheduler's "none".
    #[test]
    fn every_callback_id_is_its_instances_own() {
        let ids = [CB_CBUS, CB_UEM_WDOG, CB_SIMIF];
        for (k, a) in ids.iter().enumerate() {
            assert_ne!(*a, CallbackId::NONE);
            assert!(ids[k + 1..].iter().all(|b| b != a), "{a:?} twice");
        }
        assert_eq!(cbus(26_000_000, 1_000_000).cb, CB_CBUS);
        assert_eq!(simif(26_000_000).cb, CB_SIMIF);
    }
}
