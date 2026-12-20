// SPDX-License-Identifier: MPL-2.0

//! The TIKU line ([`SocKind::Tiku`](crate::silicon::SocKind::Tiku)): its revision facts, its attachment points and its
//! pins ([`TikuPin`]: the 2G body's GENIO and the PDA generation's GPIO, numbered as the schematics number them). A
//! point is **the block a part attaches to** (flash interface, SDRAM bus, card, display and camera ports, USB, CBUS
//! master, RF bus) or **pins**, for a part only pins reach (tuner, infrared, Bluetooth, loudspeaker amplifier). A
//! part's control lines (reset, shutdown, interrupt) are its point's fields. `ngfxe-node-tiku` models the die in a
//! build with the `tiku` family; without it, the catalogue refuses a board that fits one.
//!
//! TIKU, "Successor of the UPP", is one node with three processors: a TI925T
//! ([`CoreKind::Ti925t`](crate::silicon::CoreKind::Ti925t)) and two Lead3 mega-modules, the C-DSP and the A-DSP, each
//! with its own API RAM, DSP interface and RHEA window (one 2G body, the UPP's, seen through both), and a dual-port RAM
//! between the two DSPs (measured on the decrypted images). The node crate needs the C-DSP first in
//! [`SiliconRev::dsps`](crate::silicon::SiliconRev::dsps). Each DSP's own RAM is its megacell's
//! ([`Lead3MegacellFacts`](crate::silicon::Lead3MegacellFacts)), so the die's facts here are the PDRAM, the boot ROM
//! and the shared dual-port RAM.

use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_keys, digest_record};
use crate::fact::{Fact, FactValue};
use crate::part::{FlashBase, LcdView, Role};

/// A TIKU revision's facts: its memories, its id and its blocks' revisions, by which the node crate configures its
/// blocks.
#[derive(Clone, Copy, Debug)]
pub struct TikuRevFacts {
    /// The PDRAM, in bytes.
    pub pdram_bytes: Fact<u32>,
    /// The internal boot ROM, in bytes.
    pub boot_rom_bytes: Fact<u32>,
    /// The dual-port RAM the A-DSP and the C-DSP share, in bytes.
    pub dsp_dpram_bytes: Fact<u32>,
    /// The die's id in the DSP interface's id register (`DMIFIDR`), which the firmware tests.
    pub asic_id: Fact<u16>,
    /// The 2G body's CTSI: its MCU interrupt mask banks (the UPP has seven).
    pub ctsi_mcu_banks: Fact<u8>,
    /// The 2G body's CTSI: whether it has the A-DSP's mask half (the second DSP's set and clear register pair).
    pub ctsi_adsp_bank: Fact<bool>,
    /// The connection-test lines (`FIFCTLR`; the UPP's TESTIF lines, in TIKU's pin-function block): each line's GenIO
    /// data bit and interface pin, the power-up loop tests' wiring on the die.
    pub testif_lines: Fact<&'static [crate::soc::upp::TestifLine]>,
    /// The level an input pad reads with nothing driving it.
    pub genio_float_level: Fact<u8>,
}

/// A bank of a TIKU node's pins.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TikuBank {
    /// The 2G body's general I/O pins (GENIO).
    Genio,
    /// The PDA generation's general-purpose pins (GPIO).
    Gpio,
}

/// One pin of a TIKU node, numbered as the schematics number it (`GENIO28`, `GPIO6`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TikuPin {
    /// Its bank.
    pub bank: TikuBank,
    /// Its number in the bank.
    pub line: u8,
}

impl TikuPin {
    /// The GENIO pin `line`.
    pub const fn genio(line: u8) -> TikuPin {
        TikuPin {
            bank: TikuBank::Genio,
            line,
        }
    }

    /// The GPIO pin `line`.
    pub const fn gpio(line: u8) -> TikuPin {
        TikuPin {
            bank: TikuBank::Gpio,
            line,
        }
    }
}

impl FactValue for TikuPin {}

/// What a part's pins on a TIKU or UPP_WD2 node carry ([`TikuPoint::Pins`],
/// [`Wd2Point::Pins`](crate::soc::wd2::Wd2Point::Pins)): the point's role and its pins' order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PinUse {
    /// An FM tuner on a three-wire bus: write enable, clock, data, the bus's enable, the tuner's reference clock.
    Fm,
    /// An infrared transceiver: receive, transmit, shutdown.
    Ir,
    /// A Bluetooth chip: the host's wake line, the chip's wake line, reset, the UART's CTS, receive, transmit and RTS,
    /// then the PCM's clock, out, in and sync.
    Bluetooth,
    /// A loudspeaker amplifier: its shutdown.
    Amplifier,
}

impl PinUse {
    /// The point's role.
    pub const fn role(self) -> Role {
        match self {
            PinUse::Fm => Role::Fm,
            PinUse::Ir => Role::Ir,
            PinUse::Bluetooth => Role::Bluetooth,
            PinUse::Amplifier => Role::Amplifier,
        }
    }
}

/// An attachment point of a TIKU node: where a board part meets the die, at a block (the part's control lines on pins)
/// or on pins alone.
#[derive(Clone, Copy, Debug)]
pub enum TikuPoint {
    /// The NOR on the flash interface's chip select 0, decoded at `base`; the NAND's adapter is on chip select 1
    /// (survey:tiku-wd2, the map the firmware links).
    Nor {
        /// Where the NOR decodes.
        base: Fact<u32>,
    },
    /// The NAND's adapter on the flash interface: a part beside the NOR, not an on-die NAND interface.
    Nand {
        /// Its chip select on the flash interface.
        cs: Fact<u8>,
        /// The pin its interrupt drives.
        interrupt: Fact<TikuPin>,
    },
    /// The SDRAM interface, decoded at `base`.
    Sdram {
        /// Where the SDRAM decodes.
        base: Fact<u32>,
    },
    /// The MMC host (the PDA block MMC001) with a card socket. It is not a second SIM interface: its card bus only runs
    /// through the companion's second SIM level shifters.
    Mmc {
        /// The pin that enables the card's supply.
        supply: Fact<TikuPin>,
    },
    /// The display port (DIF): the panel's parallel link.
    Dif {
        /// The controller cells the glass shows.
        view: Fact<LcdView>,
        /// The pin on the panel's reset input.
        reset: Fact<TikuPin>,
        /// The pin the panel's tearing output drives.
        tearing: Fact<TikuPin>,
    },
    /// The camera port (CCP): a sensor's frames.
    Ccp {
        /// The pin that clocks the sensor.
        clock: Fact<TikuPin>,
        /// The sensor's I²C control bus: its clock pin, then its data pin.
        i2c: Fact<[TikuPin; 2]>,
        /// The pin on the sensor's shutdown input.
        shutdown: Fact<TikuPin>,
    },
    /// The USB device block and its transceiver.
    Usb {
        /// The transceiver's mode, pull-up enable and suspend pins, in that order.
        control: Fact<&'static [TikuPin]>,
    },
    /// The 2G body's RF control bus to the RF die.
    RfBus {
        /// The pin on the RF die's reset input.
        reset: Fact<TikuPin>,
        /// The pin on the power amplifier's mode input (its EDGE mode), beside the RF die.
        pa_mode: Fact<TikuPin>,
    },
    /// A target of the CBUS master beside the power chip.
    Cbus {
        /// Its CBUS device number.
        device: Fact<u8>,
    },
    /// A part only pins reach.
    Pins {
        /// What the pins carry.
        carries: PinUse,
        /// The pins, in the order [`PinUse`] lists them.
        pins: Fact<&'static [TikuPin]>,
    },
}

impl TikuPoint {
    /// Where the point decodes a flash die ([`Attach::flash_base`](crate::part::Attach::flash_base)): the NOR's base,
    /// else none.
    pub const fn flash_base(&self) -> FlashBase {
        match self {
            TikuPoint::Nor { base } => FlashBase::At {
                base: *base,
                name: "the NOR interface",
            },
            _ => FlashBase::NotFlash,
        }
    }

    /// What the point does on the node ([`Attach::role`](crate::part::Attach::role)).
    pub const fn role(&self) -> Role {
        match self {
            TikuPoint::Nor { .. } => Role::Flash,
            TikuPoint::Nand { .. } => Role::Nand,
            TikuPoint::Sdram { .. } => Role::Ram,
            TikuPoint::Mmc { .. } => Role::Card,
            TikuPoint::Dif { view, .. } => Role::Display { view: Some(*view) },
            TikuPoint::Ccp { .. } => Role::CameraSensor,
            TikuPoint::Usb { .. } => Role::UsbDevice,
            TikuPoint::RfBus { .. } => Role::RfBus,
            TikuPoint::Cbus { .. } => Role::CbusSlave,
            TikuPoint::Pins { carries, .. } => carries.role(),
        }
    }
}

// The machine digest's entries (`crate::digest`).

digest_fields!(TikuRevFacts {
    pdram_bytes => "pdram-bytes",
    boot_rom_bytes => "boot-rom-bytes",
    dsp_dpram_bytes => "dsp-dpram-bytes",
    asic_id => "asic-id",
    ctsi_mcu_banks => "ctsi-mcu-banks",
    ctsi_adsp_bank => "ctsi-adsp-bank",
    testif_lines => "testif-lines",
    genio_float_level => "genio-float-level",
});

digest_keys!(TikuBank {
    Genio => "genio",
    Gpio => "gpio",
});

digest_fields!(TikuPin { bank => "bank", line => "line" });

digest_keys!(PinUse {
    Fm => "fm",
    Ir => "ir",
    Bluetooth => "bluetooth",
    Amplifier => "amplifier",
});

impl DigestRecord for TikuPoint {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            TikuPoint::Nor { base } => {
                w.variant("nor");
                w.field("base", base);
            }
            TikuPoint::Nand { cs, interrupt } => {
                w.variant("nand");
                w.field("cs", cs);
                w.field("interrupt", interrupt);
            }
            TikuPoint::Sdram { base } => {
                w.variant("sdram");
                w.field("base", base);
            }
            TikuPoint::Mmc { supply } => {
                w.variant("mmc");
                w.field("supply", supply);
            }
            TikuPoint::Dif { view, reset, tearing } => {
                w.variant("dif");
                w.field("view", view);
                w.field("reset", reset);
                w.field("tearing", tearing);
            }
            TikuPoint::Ccp { clock, i2c, shutdown } => {
                w.variant("ccp");
                w.field("clock", clock);
                w.field("i2c", i2c);
                w.field("shutdown", shutdown);
            }
            TikuPoint::Usb { control } => {
                w.variant("usb");
                w.field("control", control);
            }
            TikuPoint::RfBus { reset, pa_mode } => {
                w.variant("rf-bus");
                w.field("reset", reset);
                w.field("pa-mode", pa_mode);
            }
            TikuPoint::Cbus { device } => {
                w.variant("cbus");
                w.field("device", device);
            }
            TikuPoint::Pins { carries, pins } => {
                w.variant("pins");
                w.field("carries", carries);
                w.field("pins", pins);
            }
        }
    }
}

digest_record!(TikuPoint);
