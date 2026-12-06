// SPDX-License-Identifier: MPL-2.0

//! The MAD line ([`SocKind::Mad`](crate::silicon::SocKind::Mad); die classes MAD2, MAD2PR1 and MAD2WD1): a revision's
//! facts and a MAD node's attachment points, written from the product catalog's DCT-3 folders by the two sketches
//! (`nhm5`, the 3310's MAD2WD1; `nse1`, the 5110's MAD2 on two boards). No node crate models the die, so the catalogue
//! refuses a board that fits one.
//!
//! MAD2 is DCT-3's one-die engine: a big-endian ARM7TDMI, a TI LEAD (C54x) DSP whose code is a **mask ROM on the die**
//! plus a run the MCU uploads through its API memory, and the system logic. Beside it are CCONT (the power companion),
//! COBBA (the radio's converters and the audio codec) and CHAPS (the charging switch), where DCT-4 has one UEM. The
//! mask ROM's generation (part of the die's name, "rom6") and size are the DSP's facts
//! ([`DspRom::Program`](crate::silicon::DspRom::Program)); its bytes are in no firmware image, so the person supplies
//! them.
//!
//! The keys need no point: the key set is the board's ([`KeyWire::Matrix`](crate::keys::KeyWire::Matrix) on the MAD's
//! rows and columns, a power key also on CCONT). The SIM (CCONT's interface, driven from the MAD) and the PWM outputs
//! (buzzer and vibra, through a UI switch no part kind holds) have no point.

use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_keys, digest_record};
use crate::fact::{Fact, FactValue};
use crate::part::{FlashBase, LcdView, Role};

/// A MAD revision's facts (the mask ROM is the DSP's: [`DspFacts::rom`](crate::silicon::DspFacts::rom)).
#[derive(Clone, Copy, Debug)]
pub struct MadRevFacts {
    /// The blocks beside its cores (bus controller, system logic), by its documents' names.
    pub blocks: Fact<&'static [&'static str]>,
    /// The MCU's external address space (what its address lines reach), in bytes.
    pub ext_bytes: Fact<u32>,
    /// The interrupt lines the CTSI takes.
    pub irq_lines: Fact<u8>,
}

/// How COBBA meets the MAD: a die class's codec interface.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodecBus {
    /// COBBA_GJ's: a parallel bus for the radio's data (an address, 12 data bits, read/write and data-available
    /// strobes), beside a serial PCM link for the audio.
    Parallel,
    /// COBBA_GJP's: one serial interface for the radio's data and the PCM audio.
    Serial,
}

impl FactValue for CodecBus {}

/// An attachment point of a MAD node: where a board part meets the die.
#[derive(Clone, Copy, Debug)]
pub enum MadPoint {
    /// The flash chip select (`ROM1SelX`), decoded at `base`.
    Flash {
        /// Where the flash decodes.
        base: Fact<u32>,
    },
    /// The SRAM chip select (`RAMSelX`), decoded at `base`.
    Sram {
        /// Where the SRAM decodes.
        base: Fact<u32>,
    },
    /// The display, on the MAD's serial bus with its own chip select (`LCDCSX`).
    Lcd {
        /// The MCU general-purpose line on the display's reset input.
        reset_genio: Fact<u8>,
        /// The die's pin on the display's command/data input, by the pin list's name.
        cd: Fact<&'static str>,
        /// The controller cells the glass shows.
        view: Fact<LcdView>,
    },
    /// COBBA's link: the radio's converters' data and the PCM audio.
    Codec {
        /// The die class's interface.
        bus: Fact<CodecBus>,
    },
    /// The RF die's control bus: the serial bus the MCU programs its PLL over.
    RfBus,
    /// The serial EEPROM's lines: MCU general-purpose pins the firmware drives bit by bit.
    Eeprom {
        /// The general-purpose lines, as the pin list numbers them.
        genio: Fact<&'static [u8]>,
    },
}

impl MadPoint {
    /// Where the point decodes a flash die ([`Attach::flash_base`](crate::part::Attach::flash_base)): the flash chip
    /// select's base, else none.
    pub const fn flash_base(&self) -> FlashBase {
        match self {
            MadPoint::Flash { base } => FlashBase::At {
                base: *base,
                name: "the flash chip select",
            },
            _ => FlashBase::NotFlash,
        }
    }

    /// What the point does on the node ([`Attach::role`](crate::part::Attach::role)).
    pub const fn role(&self) -> Role {
        match self {
            MadPoint::Flash { .. } => Role::Flash,
            MadPoint::Sram { .. } => Role::Ram,
            // the node's only display, on the serial bus
            MadPoint::Lcd { view, .. } => Role::Display { view: Some(*view) },
            MadPoint::Codec { .. } => Role::Codec,
            MadPoint::RfBus => Role::RfBus,
            MadPoint::Eeprom { .. } => Role::Eeprom,
        }
    }
}

// The machine digest's entries (`crate::digest`).

digest_fields!(MadRevFacts {
    blocks => "blocks",
    ext_bytes => "ext-bytes",
    irq_lines => "irq-lines",
});

digest_keys!(CodecBus {
    Parallel => "parallel",
    Serial => "serial",
});

impl DigestRecord for MadPoint {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            MadPoint::Flash { base } => {
                w.variant("flash");
                w.field("base", base);
            }
            MadPoint::Sram { base } => {
                w.variant("sram");
                w.field("base", base);
            }
            MadPoint::Lcd { reset_genio, cd, view } => {
                w.variant("lcd");
                w.field("reset-genio", reset_genio);
                w.field("cd", cd);
                w.field("view", view);
            }
            MadPoint::Codec { bus } => {
                w.variant("codec");
                w.field("bus", bus);
            }
            MadPoint::RfBus => w.variant("rf-bus"),
            MadPoint::Eeprom { genio } => {
                w.variant("eeprom");
                w.field("genio", genio);
            }
        }
    }
}

digest_record!(MadPoint);
