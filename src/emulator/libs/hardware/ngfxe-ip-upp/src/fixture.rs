// SPDX-License-Identifier: MPL-2.0

//! The device tests' fixture, behind the feature `fixture` (never in a product build): the UPP node's wiring restated
//! ([`wiring`]) for this crate's tests and for the trials that hold it equal to the node's table. The tests drive the
//! blocks on `ngfxe-device-bench`'s bench.

/// The UPP node's wiring, restated: the nets and callback ids `ngfxe_node_upp::wiring` gives the blocks on the UPP8M,
/// and the configurations made from them. A block names none of its own, and an IP crate's tests may not reach the node
/// crate (the layer rule), so they wire the blocks with the node's values from here. The trials'
/// `tests/tests/node_wiring.rs` holds the two tables equal.
pub mod wiring {
    use crate::accif::{AccifConfig, AccifNets, IrServed};
    use crate::brain::BrainConfig;
    use crate::mdi::sm::MdiSmConfig;
    use crate::mdi::{MdiConfig, MdiNets};
    use crate::pll::{self, PllConfig};
    use crate::simif::SimifConfig;
    use crate::uif::UifConfig;
    use crate::uif::cbus::{self, CbusConfig};
    use ngfxe_emu_core::{CallbackId, Leaf, MasterId, NetId, Place, Sections};

    use alloc::string::{String, ToString};

    /// A block's section as the UPP node of a one-node board names it: the block's leaf under `upp.`, with its
    /// instance where the node holds several copies (`upp.ctsi`, `upp.pll.MCUPLL`). The node's rule
    /// (`ngfxe_node_upp::sections`), restated as the wiring is.
    pub fn section(leaf: &Leaf, instance: &'static str) -> String {
        Sections::of_record("upp", &[])
            .name(Place::instance(instance), leaf)
            .expect("a section's name")
            .to_string()
    }

    /// The DSP agent's bus master (`ngfxe_node_upp::masters::DSP`), as the DSP-side tests drive a block with it.
    pub const DSP: MasterId = MasterId(2);
    /// The CBUS master's completion barrier.
    pub const CB_CBUS: CallbackId = CallbackId(0x10);
    /// SIMIF's events.
    pub const CB_SIMIF: CallbackId = CallbackId(0x12);
    /// ACCIF's nets (FIQ ids).
    pub const ACCIF_NETS: AccifNets = AccifNets {
        wake: NetId(0x15),
        tx: NetId(0x16),
        rx: NetId(0x17),
        ir_frame_end: NetId(0x0F),
        ir_rx: NetId(0x14),
    };
    /// The nets of an infrared ring served from interrupts (FIQ ids).
    pub const IR_SERVED: IrServed = IrServed {
        tx: NetId(0x13),
        heard: NetId(0x12),
    };
    /// BRAIN's DMA channel 0's completion.
    pub const BRAIN_DMA_CH0: NetId = NetId(0x409);
    /// BRAIN's DMA channel 1's (FIQ 0).
    pub const BRAIN_DMA_CH1: NetId = NetId(0x000);
    /// SIMIF's FIQ.
    pub const SIMIF_FIQ: NetId = NetId(9);
    /// UIF's keypad.
    pub const UIF_KBD: NetId = NetId(0x40D);
    /// UIF's camera port.
    pub const UIF_CAM: NetId = NetId(0x40B);
    /// PUP's GenIO interrupt lines: line n is CTSI `0x418` - n.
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
    /// The MDI's nets (`HW_D2MInt`, `HW_M2DInt`).
    pub const MDI: MdiNets = MdiNets {
        d2m: NetId(0x405),
        m2d: NetId(0x406),
    };
    /// The MDI state machines' nets (`HW_D2MSMInt`, `HW_M2DSMInt`).
    pub const MDI_SM: MdiNets = MdiNets {
        d2m: NetId(0x427),
        m2d: NetId(0x428),
    };

    /// The MDI's window with IRQ delivery `raise_irqs`.
    pub const fn mdi(raise_irqs: bool) -> MdiConfig {
        MdiConfig::machine(raise_irqs, MDI)
    }

    /// The MDI's state machines, v14's source on.
    pub const fn mdi_sm() -> MdiSmConfig {
        MdiSmConfig::new(MDI_SM)
    }

    /// BRAIN.
    pub const fn brain() -> BrainConfig {
        BrainConfig {
            irq_ch0: BRAIN_DMA_CH0,
            fiq_ch1: BRAIN_DMA_CH1,
        }
    }

    /// ACCIF at `machine_hz`.
    pub const fn accif(machine_hz: u64) -> AccifConfig {
        AccifConfig {
            machine_hz,
            uart_hz: machine_hz as u32,
            nets: ACCIF_NETS,
        }
    }

    /// SIMIF at `machine_hz`, a card fitted.
    pub const fn simif(machine_hz: u64) -> SimifConfig {
        SimifConfig {
            machine_hz,
            instant: false,
            card_fitted: true,
            fiq: SIMIF_FIQ,
            cb: CB_SIMIF,
        }
    }

    /// The CBUS master at `machine_hz`, its CBUSCLK `cbus_hz`.
    pub const fn cbus(machine_hz: u64, cbus_hz: u32) -> CbusConfig {
        CbusConfig {
            cb: CB_CBUS,
            inst_id: 0,
            bit_ticks: cbus::bit_ticks(machine_hz, cbus_hz),
            form: cbus::CbusForm::Upp,
        }
    }

    /// UIF at `machine_hz`, its CBUSCLK `cbus_hz`.
    pub const fn uif(machine_hz: u64, cbus_hz: u32) -> UifConfig {
        UifConfig {
            cbus: cbus(machine_hz, cbus_hz),
            kbd_irq: UIF_KBD,
            cam_irq: UIF_CAM,
        }
    }

    /// The three PLLs in the node's order (DSPPLL, MCUPLL, ACCPLL), with `settle_ticks`.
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
}
