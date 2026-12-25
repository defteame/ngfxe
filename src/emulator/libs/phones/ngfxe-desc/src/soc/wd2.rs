// SPDX-License-Identifier: MPL-2.0

//! The WD2 line ([`SocKind::Wd2`](crate::silicon::SocKind::Wd2)): the revision facts, attachment points and pins
//! ([`Wd2Pin`]) of its boards, the 7610's (`ngfxe-products-wd2`, behind the family `wd2`) and the 6600 sketch's.
//! `ngfxe-node-wd2` builds a v3.2E board's machine and holds the die's SoC table; the catalogue refuses a board whose
//! die has no revision row (the 6600's v3.2).
//!
//! UPP_WD2 is "a PDA version of the DCT4 UPP ASIC": the UPP's IP blocks at new bases (`0x0600X000` → `0x0C14X000`)
//! under a little-endian ARM9 with an MMU (TI925T-class: the v2.x dies' builds load the TI925T's control value \[D\],
//! and the 7610's v3.2E is TI's TI915T, read on a retail unit \[C:hw\], though its boot code also tests for an
//! ARM926EJ-S's part \[C:fw\]; v3.2's core is unread), plus Nokia's PDA generation: a system controller with its
//! interrupt banks, an SDRAM controller and an MMC host (measured on the images). Where blocks sit is the node crate's
//! code (L3); what differs between dies is here (L4), reached only through enum variants
//! ([`SocFacts::Wd2`](crate::silicon::SocFacts::Wd2), [`Attach::Wd2`](crate::part::Attach::Wd2); the chip-names rule).

use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_keys, digest_record};
use crate::fact::{Fact, FactValue};
use crate::part::{FlashBase, LcdView, Role};
use crate::soc::tiku::PinUse;

/// A UPP_WD2 revision's facts.
#[derive(Clone, Copy, Debug)]
pub struct Wd2RevFacts {
    /// Its ASIC id. Nokia's flashing engine names `0x0082` "UPP_WD2 v2.x" and `0x1080` "UPP_WD2 v3.0"; the 7610's
    /// containers accept `0x0082` and `0x1081`. No die's whole id is on record; one 7610's is above `0x107F`
    /// \[C:hw\].
    pub asic_id: Fact<u16>,
    /// The core supply the die wants, in mV. The board sets it with a strap (R263/R264 on one product); a strap that
    /// disagrees with the die is a board fault the legality rules must catch.
    pub core_mv: Fact<u16>,
    /// The connection-test lines of the die's TESTIF (the UPP's lines, at this die's own registers): each line's GenIO
    /// data bit and interface pin, the power-up loop tests' wiring on the die.
    pub testif_lines: Fact<&'static [crate::soc::upp::TestifLine]>,
    /// The level an input pad reads with nothing driving it.
    pub genio_float_level: Fact<u8>,
}

/// A bank of a UPP_WD2 node's pins.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wd2Bank {
    /// The 2G body's general I/O pins (GenIO).
    Genio,
    /// The PDA generation's general-purpose pins (GPIO).
    Gpio,
}

/// One pin of a UPP_WD2 node, numbered as the schematics number it (`GenIO6`, `GPIO1`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Wd2Pin {
    /// Its bank.
    pub bank: Wd2Bank,
    /// Its number in the bank.
    pub line: u8,
}

impl Wd2Pin {
    /// The GenIO pin `line`.
    pub const fn genio(line: u8) -> Wd2Pin {
        Wd2Pin {
            bank: Wd2Bank::Genio,
            line,
        }
    }

    /// The GPIO pin `line`.
    pub const fn gpio(line: u8) -> Wd2Pin {
        Wd2Pin {
            bank: Wd2Bank::Gpio,
            line,
        }
    }
}

impl FactValue for Wd2Pin {}

/// An attachment point of a UPP_WD2 node: where a board part meets the die, at a block (the part's control lines on
/// pins) or on pins alone, as on TIKU (`crate::soc::tiku`).
#[derive(Clone, Copy, Debug)]
pub enum Wd2Point {
    /// A NOR die on the flash interface, decoded at `base` (the boot table's chip selects sit at `0`, `0x02000000`,
    /// `0x04000000` and `0x06000000`; the 7610's NOR dies take the first three, its USB device controller the fourth).
    FlashBank {
        /// Where the die decodes.
        base: Fact<u32>,
    },
    /// The SDRAM controller's chip select, decoded at `base`.
    Sdram {
        /// Where the SDRAM decodes.
        base: Fact<u32>,
    },
    /// The MMC/RS-MMC host: a card socket.
    Mmc,
    /// The MMC host through an LP3928 with separate enable pins and its latch clock tied to ground.
    MmcLp3928 {
        /// The first enable (EN1).
        en1: Fact<Wd2Pin>,
        /// The second enable (EN2).
        en2: Fact<Wd2Pin>,
    },
    /// The camera port (CCP): a camera module, its picture lines on the port and its control on pins.
    Ccp {
        /// The pin that clocks the sensor.
        clock: Fact<Wd2Pin>,
        /// The sensor's I²C control bus: its clock pin, then its data pin.
        i2c: Fact<[Wd2Pin; 2]>,
        /// The pin on the module's enable.
        enable: Fact<Wd2Pin>,
    },
    /// The display port (DIF): the panel's parallel link.
    Dif {
        /// The controller cells the glass shows.
        view: Fact<LcdView>,
        /// The pin on the panel's reset input.
        reset: Fact<Wd2Pin>,
    },
    /// The 2G body's RF control bus to the RF die.
    RfBus {
        /// The pin on the RF die's reset input.
        reset: Fact<Wd2Pin>,
        /// The pin on the RF die's transmit enable (TXP).
        txp: Fact<Wd2Pin>,
    },
    /// A target of the CBUS master beside the power chip (a current gauge).
    Cbus {
        /// Its CBUS device number.
        device: Fact<u8>,
        /// What its register 0, the part's identity, reads on this board: a value the board's software accepts, since
        /// the same part sits on boards whose software never reads it. Unknown where nothing reads it.
        id: Fact<u16>,
        /// The pin its interrupt output drives, where the board wires it and the node models it; none leaves the part
        /// without one.
        interrupt: Option<Fact<Wd2Pin>>,
    },
    /// A Bluetooth module whose host interface is registers on the CBUS.
    CbusBluetooth {
        /// Its CBUS device number.
        device: Fact<u8>,
        /// The pin its interrupt output drives.
        interrupt: Fact<Wd2Pin>,
    },
    /// A USB device controller on a chip select of the flash interface, with its control lines on pins.
    FlashUsb {
        /// Where its chip select decodes.
        base: Fact<u32>,
        /// The pin its interrupt output drives, active low.
        interrupt: Fact<Wd2Pin>,
        /// The pin on its reset input, active low.
        reset: Fact<Wd2Pin>,
        /// The pin its suspend output drives.
        suspend: Fact<Wd2Pin>,
        /// The pin on its wake-up input.
        wakeup: Fact<Wd2Pin>,
        /// The pin its cable detection drives, low with a cable in.
        vbus: Fact<Wd2Pin>,
    },
    /// The pins on a part, with what they carry ([`PinUse`], TIKU's list).
    Pins {
        /// What the pins carry.
        carries: PinUse,
        /// The pins, in the order [`PinUse`] lists them.
        pins: Fact<&'static [Wd2Pin]>,
    },
}

impl Wd2Point {
    /// Where the point decodes a flash die ([`Attach::flash_base`](crate::part::Attach::flash_base)): a flash bank's
    /// base, else none.
    pub const fn flash_base(&self) -> FlashBase {
        match self {
            Wd2Point::FlashBank { base } => FlashBase::At {
                base: *base,
                name: "a flash bank",
            },
            _ => FlashBase::NotFlash,
        }
    }

    /// What the point does on the node ([`Attach::role`](crate::part::Attach::role)).
    pub const fn role(&self) -> Role {
        match self {
            Wd2Point::FlashBank { .. } => Role::Flash,
            Wd2Point::Sdram { .. } => Role::Ram,
            Wd2Point::Mmc => Role::Card,
            Wd2Point::MmcLp3928 { .. } => Role::MmcInterface,
            Wd2Point::Ccp { .. } => Role::CameraSensor,
            Wd2Point::Dif { view, .. } => Role::Display { view: Some(*view) },
            Wd2Point::RfBus { .. } => Role::RfBus,
            Wd2Point::Cbus { .. } | Wd2Point::CbusBluetooth { .. } => Role::CbusSlave,
            Wd2Point::FlashUsb { .. } => Role::UsbDevice,
            Wd2Point::Pins { carries, .. } => carries.role(),
        }
    }
}

// The machine digest's entries (`crate::digest`).

digest_fields!(Wd2RevFacts {
    asic_id => "asic-id",
    core_mv => "core-mv",
    testif_lines => "testif-lines",
    genio_float_level => "genio-float-level",
});

digest_keys!(Wd2Bank {
    Genio => "genio",
    Gpio => "gpio",
});

digest_fields!(Wd2Pin { bank => "bank", line => "line" });

impl DigestRecord for Wd2Point {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            Wd2Point::FlashBank { base } => {
                w.variant("flash-bank");
                w.field("base", base);
            }
            Wd2Point::Sdram { base } => {
                w.variant("sdram");
                w.field("base", base);
            }
            Wd2Point::Mmc => w.variant("mmc"),
            Wd2Point::MmcLp3928 { en1, en2 } => {
                w.variant("mmc-lp3928");
                w.field("en1", en1);
                w.field("en2", en2);
            }
            Wd2Point::Ccp { clock, i2c, enable } => {
                w.variant("ccp");
                w.field("clock", clock);
                w.field("i2c", i2c);
                w.field("enable", enable);
            }
            Wd2Point::Dif { view, reset } => {
                w.variant("dif");
                w.field("view", view);
                w.field("reset", reset);
            }
            Wd2Point::RfBus { reset, txp } => {
                w.variant("rf-bus");
                w.field("reset", reset);
                w.field("txp", txp);
            }
            Wd2Point::Cbus { device, id, interrupt } => {
                w.variant("cbus");
                w.field("device", device);
                w.field("id", id);
                w.field("interrupt", interrupt);
            }
            Wd2Point::CbusBluetooth { device, interrupt } => {
                w.variant("cbus-bluetooth");
                w.field("device", device);
                w.field("interrupt", interrupt);
            }
            Wd2Point::FlashUsb {
                base,
                interrupt,
                reset,
                suspend,
                wakeup,
                vbus,
            } => {
                w.variant("flash-usb");
                w.field("base", base);
                w.field("interrupt", interrupt);
                w.field("reset", reset);
                w.field("suspend", suspend);
                w.field("wakeup", wakeup);
                w.field("vbus", vbus);
            }
            Wd2Point::Pins { carries, pins } => {
                w.variant("pins");
                w.field("carries", carries);
                w.field("pins", pins);
            }
        }
    }
}

digest_record!(Wd2Point);
