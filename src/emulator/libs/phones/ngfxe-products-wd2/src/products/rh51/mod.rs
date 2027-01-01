// SPDX-License-Identifier: MPL-2.0

//! The Nokia 7610 (RH-51) as data: one node, UPP_WD2 v3.2E (TI's TI915T and one Lead3), its UEME, 40 MiB of NOR on
//! three chip selects, 16 MiB of SDRAM and an RS-MMC card, on the board its launch build shipped on.
//!
//! - The first board ([`RH51_R1`]): the PWB 1BZ_060 boards before HWID 7019, which the parts list's first column
//!   gives: the UEME v2.0, the Helgo85G, D460 (two 128 Mbit dies on chip selects 0 and 1), D462 (64 Mbit, the C: drive,
//!   on chip select 2), D461 (128 Mbit of SDRAM) and the TJA4 Bluetooth chip. The later boards are not written: HWID
//!   7019 (UEMEK v2.0, software from 4.0437.4), 7023 (Helgo86), 7027 (PWB 1BZ_083), 7029 (one 256 Mbit die, from
//!   6.0522.0) and 7035 (BC313143E11).
//! - The pairing: cores spelling RH-51, read from a Data Package whose product folder names a core and a variant per
//!   product code; laid by `dct4-wd2` with no product file, the receive tuning its DSP asks for made and written
//!   through the phone; the DSP runs its own code.
//! - The launch build V 4.0421.4 ([`V4_0421_4`]), `Bringup`: its pins (the EA 1.0 installer, its core and the
//!   variant `.02`, Euro-A), its key and its DSP program. The other seventeen builds are not written yet.
//! - Two of its installer's variants: Euro-A ([`EURO_A`]), the reference one, and Russia ([`RUSSIA`]), the one the
//!   measured unit runs.
//! - The keys ([`keypad::KEYPAD_RH51`]): the matrix, the five-way key and the power key, as its keyboard driver
//!   reads them, and the plugs.
//! - The connectors ([`connectors::CONNECTORS_RH51`]): the charging jack, the Pop-Port and the SIM holder, each on the
//!   UEME's inputs, the Pop-Port's USB lines on the USB controller.
//! - The display module on the display port, and the lights ([`LIGHTS`]): the display's LEDs, lit while the UEME's
//!   DLIGHT is low, and the keypad's, lit while its CALLED1 is high.
//!
//! Not written: the amplifier, for which `Wd2Point` has no point yet. The USB device controller sits on chip select 3
//! with its lines on GenIO, the RF die on the RF control bus, the current gauge on the CBUS beside the UEME, the
//! Bluetooth chip on its pins and the camera module on the camera port; the node crate has a model of each. The node's
//! links are the nets the power-up loop tests close between the die and the UEME, and the UEME's setup gives the A/D
//! inputs with nothing plugged in and with a charger or a headset, the backup cell's bits and the lights' outputs.
//!
//! Sources: the product catalog's folder dct4/7610-rh51 (the level 3/4 pack, issue 3; the schematics 5.0; the
//! bulletins), ngfxe's reading of the 7610's builds with the register census of its retail build (`survey:wd2-7610`),
//! and one retail unit measured with a probe (`survey:rh51-handset`).

use ngfxe_desc::companion::uem::{
    AdcReading, AdcScale, ChargerLevels, HeadsetLevels, LightOutput, LightRouting, MicGain, SoundOutput, StatusBits,
    UemSetup, VolumeRef,
};
use ngfxe_desc::light::{self, Light, LightKind, LightPlace, LightSource, PmicLight};
use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::tiku::PinUse;
use ngfxe_desc::soc::wd2::{Wd2Pin, Wd2Point};
use ngfxe_desc::{
    Abilities, Attach, Band, BluetoothPart, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, Clock,
    ClockGraph, ClockRole, ClockSource, CodeId, Companion, CompanionSetup, Digest, DspDefaults, DspImpl, DspPlace,
    DspProgram, Endpoint, Ev, Fact, FilePin, FirmwarePairing, Fitment, ImageIdentity, ImageRole, ImageVersion, LcdView,
    Link, LinkKind, MailboxLayout, ModelKey, NetProgram, NetRole, Node, PackageForm, PackageRule, Part, PartRef,
    ProcedureId, Product, RadioSystem, SlotPath, SwVersion, Variant, VariantBy,
};
use ngfxe_parts::{camera, nor, panels, power, ram, rf, rx_tuning, uem, usb, wd2, wireless};

/// Cites ngfxe's static reading of the 7610's builds and the register census of its retail build V 4.0421.4 (the
/// catalog's `survey:wd2-7610`): `$rest` names the part read. The id is spelled here once.
macro_rules! builds {
    ($($rest:expr),+ $(,)?) => {
        concat!("survey:wd2-7610 ", $($rest),+)
    };
}

/// Cites ngfxe's measurements of one retail RH-51 on V 4.0421.4 with a probe (the catalog's `survey:rh51-handset`):
/// `$rest` names the reading. The id is spelled here once.
macro_rules! unit {
    ($($rest:expr),+ $(,)?) => {
        concat!("survey:rh51-handset ", $($rest),+)
    };
}

pub mod connectors;
pub mod content;
pub mod keypad;

/// A citation of this product's catalog folder at the cell `$cell`.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/7610-rh51, ", $cell)
    };
}

/// The parts list's page of the main parts.
const PARTS: &str = "doc:rh51/Iss3/02-rh51-partslist p. 19";

/// Where each NOR die and the SDRAM decode: the boot code's memory map and the unit's live tables.
const BANKS: &str = concat!(
    builds!(
        "(the boot code's memory map at 0x64C, 17 rows: flash rows from 0 and from 0x02000000, the C: die's at ",
        "0x04000000, the SDRAM's at 0x0A000000, 16 MiB) [C:fw]; "
    ),
    unit!(
        "(the live page tables: the ROM on physical 0 and 0x02000000, the page directory in SDRAM at 0x0A124000; C: ",
        "8,388,608 bytes) [C:hw]; "
    ),
    "the product catalog, its folder dct4/7610-rh51, memory.flash and memory.ram (survey:tiku-wd2)"
);

// --- the parts the first board fits ---------------------------------------------------------------------------------

/// D460, the 2 x 128 Mbit NOR stack: its first die on chip select 0 at 0, its second on chip select 1 at
/// `0x02000000`. Die 0 holds the core's boot code, its enciphered window (the DSP program, then the cellular
/// software) and the Symbian ROM; die 1 the ROM's rest and the variant's extension ROM, and from `0x02FC0000` an area
/// no package writes. The factory lays both dies byte for byte from the core and the variant (plaintext: the boot's
/// MD5 check reads the window deciphered).
static D460: Part = Part {
    refdes: Fact::c("D460", PARTS),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_4347173)),
    attach: &[
        Attach::Wd2(Wd2Point::FlashBank {
            base: Fact::c(0x0000_0000, BANKS),
        }),
        Attach::Wd2(Wd2Point::FlashBank {
            base: Fact::c(0x0200_0000, BANKS),
        }),
    ],
    ev: Ev::c(concat!(
        "doc:rh51/Iss3/02-rh51-partslist p. 19 (D460 4347173 'NOR 128M+128M 1.8/1.8V FBGA44'); doc:rh51/Schematics 5.0 ",
        "sheet A-5 (its two dies' enables on FlCS0X and FlCS1X)"
    )),
};

/// D462, the 64 Mbit NOR on chip select 2 at `0x04000000`: the user's C: drive, "8 MByte internal user memory", which
/// no package writes; the phone formats it.
static D462: Part = Part {
    refdes: Fact::c("D462", PARTS),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_4347113)),
    attach: &[Attach::Wd2(Wd2Point::FlashBank {
        base: Fact::c(0x0400_0000, BANKS),
    })],
    ev: Ev::c(concat!(
        "doc:rh51/Iss3/02-rh51-partslist p. 19 (D462 4347113); doc:rh51/Schematics 5.0 sheet A-5 (its enable on ",
        "FlCS2X); doc:rh51/Iss3/01-rh51-gen p. 6 ('8 MByte internal user memory')"
    )),
};

/// D461, the 128 Mbit SDRAM at `0x0A000000`.
static D461: Part = Part {
    refdes: Fact::c("D461", PARTS),
    fit: Fitment::One(PartRef::Mem(&ram::SDRAM_4347179)),
    attach: &[Attach::Wd2(Wd2Point::Sdram {
        base: Fact::c(0x0A00_0000, BANKS),
    })],
    ev: Ev::c("doc:rh51/Iss3/02-rh51-partslist p. 19 (D461 4347179); doc:rh51/Iss3/07-rh51-sysmod p. 7-8"),
};

/// The USB controller's lines on the die's pins: the schematics' sheet, and the driver's own use of each.
const USB_LINES: &str = concat!(
    "doc:rh51/Schematics 5.0 sheets A-3 and A-2 (D440's _INT, _RESET, SUSPEND, WAKEUP and _VBUSON on GenIO16, 27, 13, 28 ",
    "and 2, its A0 on the address line 16) [C]; ",
    builds!(
        "(eusbcc.dll sets GenIO2 and 13 as inputs and 27 and 28 as outputs at 0x503F4190, routes GenIO interrupt line 2 to ",
        "GenIO16, falling, and line 6 to GenIO2, both edges, and pulses GenIO27 low at 0x503F4B5C) [C:fw]"
    )
);

/// D440, the USB device controller "KAEDE", an ISP1182, on chip select 3 at `0x06000000`: its data port there, its
/// command port with A0 high at `0x06020000`. A 6 MHz resonator clocks it.
static D440: Part = Part {
    refdes: Fact::c(
        "D440",
        "doc:rh51/Iss3/02-rh51-partslist p. 19 (D440 'KAEDE V1.0 ISP1182 HVQFN32', 4342163)",
    ),
    fit: Fitment::One(PartRef::UsbController(&usb::ISP1182_4342163)),
    attach: &[Attach::Wd2(Wd2Point::FlashUsb {
        base: Fact::c(
            0x0600_0000,
            builds!(
                "(the boot code's memory map at 0x64C: 256 KiB at 0x06000000, mapped at 0x5A300000, where eusbcc.dll ",
                "reaches the data port and, 0x20000 on, the command port) [C:fw]"
            ),
        ),
        interrupt: Fact::c(Wd2Pin::genio(16), USB_LINES),
        reset: Fact::c(Wd2Pin::genio(27), USB_LINES),
        suspend: Fact::c(Wd2Pin::genio(13), USB_LINES),
        wakeup: Fact::c(Wd2Pin::genio(28), USB_LINES),
        vbus: Fact::c(Wd2Pin::genio(2), USB_LINES),
    })],
    ev: Ev::c(
        "doc:rh51/Iss3/02-rh51-partslist p. 19 (D440 4342163); doc:rh51/Iss3/07-rh51-sysmod p. 14 (the USB interface \
         device on the flash memory interface, its 6 MHz resonator); doc:rh51/Schematics 5.0 sheet A-3",
    ),
};

/// Where the RF die's control lines land: the schematics' sheet of the RF die.
const RF_LINES: &str = "doc:rh51/Schematics 5.0 sheet A-8 (Helgo's reset on GenIO6, its TXP on GenIO5)";

/// N500, the Helgo85G, the 3220's RF die under the same code, on the RF control bus: its reset on GenIO6, its TXP on
/// GenIO5. Its version register answers 4, as a unit's does; the 3220's row still answers the family's 10.
static N500: Part = Part {
    refdes: Fact::c(
        "N500",
        "doc:rh51/Iss3/02-rh51-partslist p. 22 (N500 HELGO85 PBFREE TFBGA88, 4371005)",
    ),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO85_V4_4371005)),
    attach: &[Attach::Wd2(Wd2Point::RfBus {
        reset: Fact::c(Wd2Pin::genio(6), RF_LINES),
        txp: Fact::c(Wd2Pin::genio(5), RF_LINES),
    })],
    ev: Ev::c(folder!(
        "silicon.rf: 'N500 HELGO85 (Helgo85G) PBFREE TFBGA88, Nokia 4371005' (doc:rh51/Iss3/02-rh51-partslist p. 22); \
         Helgo86 from HWID 7023, a later board"
    )),
};

/// N130, ZOCUS, the 6230's current gauge ("CURRENT SENS LM3820", the same part code), on the UEME's CBUS lines at
/// device 4. cbus.dll's start reads its register 0 and writes and reads back its register `0x0D`, and faults the
/// kernel if either test fails; the board's software accepts an identity whose high byte is 4. Its interrupt, Zint, is
/// member 19 of the board's GPIO bus, the die's GPIO8, whose interrupt the software binds (the 6230's is not connected
/// at all, and its software polls the part instead).
static N130: Part = Part {
    refdes: Fact::c(
        "N130",
        "doc:rh51/Iss3/02-rh51-partslist p. 21 (N130 'CURRENT SENS LM3820', 4341705)",
    ),
    fit: Fitment::One(PartRef::CurrentGauge(&power::ZOCUS_C_4341705)),
    attach: &[Attach::Wd2(Wd2Point::Cbus {
        device: Fact::c(
            4,
            builds!(
                "(cbus.dll's register table at 0x5036AEA4: the gauge's registers 0x00-0x18 as logical 0x40-0x58, each ",
                "row naming device 4, the ten the 6230's driver names with their widths and accesses; its check at ",
                "0x5036A968 reads device 4's register 0 and writes and reads back its register 0x0D) [C:fw]; ",
                "doc:rh51/Iss3/07-rh51-sysmod p. 13 (ZOCUS on CBUS)"
            ),
        ),
        id: Fact::s(
            0x0400,
            builds!(
                "(cbus.dll's check at 0x5036A9BC wants register 0's high byte 4, else its start faults the kernel ",
                "('CBus:', 0x19 at 0x5036A90C); the cellular software's self-test at 0x52A87414 wants it non-zero) ",
                "[C:fw]; so the part answers high byte 4 on a unit that starts [D]; the low byte 0 is chosen, no code ",
                "read tests it [S]"
            ),
        ),
        interrupt: Some(Fact::d(
            Wd2Pin::gpio(8),
            builds!(
                "(cbus.dll binds the kernel's IrqGPIO8High by name, 0x5036AE88, at 0x5036A91C; the cellular ",
                "software's gauge driver binds its interrupt 0x474, whose row at 0x52ABACA4 is source 46, ",
                "IrqGPIO8High, and its handler at 0x52996B2C reads the part's register 1) [C:fw]; ",
                "doc:rh51/Schematics 5.0 sheet A-4 (Zint on member 19 of the bus GPIO(37:0)) and sheet A-5 (the camera ",
                "module's Vctrl on member 21, the enable its driver sets on GPIO10): the bus numbers the die's lines ",
                "from 11 [D]"
            ),
        )),
    })],
    ev: Ev::c(concat!(
        "doc:rh51/Iss3/02-rh51-partslist p. 21; doc:rh51/Iss3/07-rh51-sysmod p. 13 (a current gauge reporting over ",
        "CBUS); doc:rh51/Schematics 5.0 sheet A-4 (Zint on member 19 of GPIO(37:0), the CBUS lines, the sleep clock); ",
        "the product ",
        "catalog, its folder dct4/7610-rh51, silicon.companions"
    )),
};

/// ST's TJA4 as the 7610 fits it: the part `ngfxe_parts::wireless::TJA4_4376355` names, at the interface the 7610's own
/// software drives.
static TJA4_4376355: BluetoothPart = BluetoothPart {
    model: Fact::c(
        ModelKey("bluecore2"),
        "survey:wd2-7610: 7.0642.0's BC02.ldd, BC02_UART1.pdd and H4PlusHci.dll, whose link, start and vendor commands \
         are CSR's BlueCore2's with Nokia's two packet types (ngfxe-part-wireless's bluecore2)", // not-a-model-name: the survey's id
    ),
    ..wireless::TJA4_4376355
};

/// D190, ST's TJA4 Bluetooth chip, labelled "BC02 ROM", on its pins: reset, UART, PCM and two wake lines on GenIO.
/// Which PCM line is which is not read, so the list ends before them.
static D190: Part = Part {
    refdes: Fact::c(
        "D190",
        "doc:rh51/Iss3/02-rh51-partslist p. 19 (D190 'TJA4 BLUETOOTH DEVICE' TFBGA84, 4376355)",
    ),
    fit: Fitment::One(PartRef::Bluetooth(&TJA4_4376355)),
    attach: &[Attach::Wd2(Wd2Point::Pins {
        carries: PinUse::Bluetooth,
        pins: Fact::c(
            &[
                Wd2Pin::genio(22),
                Wd2Pin::genio(25),
                Wd2Pin::genio(1),
                Wd2Pin::genio(10),
                Wd2Pin::genio(20),
                Wd2Pin::genio(19),
                Wd2Pin::genio(21),
            ],
            "doc:rh51/Schematics 5.0 sheet A-6: GenIO1 (reset), GenIO19 and 20 (UART TX and RX, by the chip's names), \
             GenIO10 and 21 (the chip's RTS and CTS), GenIO11, 12, 14 and 15 (PCM) and GenIO22 and 25 (the wake lines); \
             7.0642.0's BC02_UART1.pdd sends with GenIO10 low, holds the chip off with GenIO21, raises GenIO25 before \
             it sends and takes GenIO22's edges",
        ),
    })],
    ev: Ev::c(folder!(
        "parts.bluetooth: D190 TJA4 (4376355), 'BC02 ROM' on the schematic; BC313143E11 from HWID 7035, a later board \
         (doc:rh51/Iss3/02-rh51-partslist p. 19; doc:rh51/Schematics 5.0 sheet A-6)"
    )),
};

/// I005, the display module: a 176 x 208 colour TFT (spare part 4850831) on the die's 8-bit display port through the
/// connector X401, its controller's cells all shown. Its reset input is on GenIO4, which the node does not wire; its
/// tearing line is joined to nothing.
static I005: Part = Part {
    refdes: Fact::c(
        "I005",
        "doc:rh51/Iss3/02-rh51-partslist p. 6 (I005 'LCD_MODULE_176X208_', 4850831)",
    ),
    fit: Fitment::One(PartRef::Panel(&panels::TFT_4850831)),
    attach: &[Attach::Wd2(Wd2Point::Dif {
        view: Fact::c(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 208,
                cols: 176,
            },
            builds!(
                "(the boot code fills columns 0 to 175 of rows 0 to 207) [C:fw]; doc:rh51/Iss3/07-rh51-sysmod p. 14 ",
                "('The colour display resolution is 176 x 208')"
            ),
        ),
        reset: Fact::c(
            Wd2Pin::genio(4),
            "doc:rh51/Schematics 5.0 sheet A-7 (X401's reset line on GenIO4, pulled up by R400)",
        ),
    })],
    ev: Ev::c(concat!(
        "doc:rh51/Iss3/02-rh51-partslist p. 6 (I005 4850831 'LCD_MODULE_176X208_'); doc:rh51/Schematics 5.0 sheets ",
        "A-5 and A-7 (the connector X401: the module's data 2 to 7 on LCDDa0-5, 0 and 1 on GPIO27 and GPIO26, its ",
        "tearing line joined to nothing)"
    )),
};

/// I012, the camera module (4858045) on the die's camera port through the socket X420: its registers on GenIO23 and
/// 24, which its driver works by hand as an I²C bus, and its enable on GPIO10.
static I012: Part = Part {
    refdes: Fact::c(
        "I012",
        "doc:rh51/Iss3/02-rh51-partslist p. 6 (I012 'CAMERA MODULE', 4858045)",
    ),
    fit: Fitment::One(PartRef::CameraModule(&camera::MX_4858045)),
    attach: &[Attach::Wd2(Wd2Point::Ccp {
        clock: Fact::s(
            Wd2Pin::genio(3),
            builds!(
                "(the camera driver leaves GenIO3 an output, low, at its power-down: camxpdd.pdd 0x503E25B0); ",
                "doc:rh51/Schematics 5.0 sheet A-9 (test point 14, 'Camera clock at R426')"
            ),
        ),
        i2c: Fact::c(
            [Wd2Pin::genio(23), Wd2Pin::genio(24)],
            builds!(
                "(the camera driver works PUP's second port's bits 7 and 8 by hand as SCL and SDA: camxpdd.pdd ",
                "0x503E3EC0 to 0x503E42E0); doc:rh51/Schematics 5.0 sheet A-9 (test points 15 and 16, 'SCLK at R424' ",
                "and 'SDA at R425')"
            ),
        ),
        enable: Fact::c(
            Wd2Pin::gpio(10),
            builds!(
                "(the camera driver sets GPIO10 at its power-up and clears it at its power-down: camxpdd.pdd ",
                "0x503E2498, 0x503E25B0)"
            ),
        ),
    })],
    ev: Ev::c(concat!(
        "doc:rh51/Iss3/02-rh51-partslist pp. 6 and 27 (I012 4858045 'CAMERA MODULE'; X420 5409297 'CAMERA MOD.SOCKET ",
        "2X7POL')"
    )),
};

// --- the node ---------------------------------------------------------------------------------------------------------

/// The schematics' sheets of the die and of its UEME, where each self-test net is one member of a bus both symbols'
/// pins reach: AUDIODATA(1:0), RFCONVDA(5:0), UEM_INT, PUSL(2:0), I_SIMIF(3:0) and I_MBUS(1:0).
const NET_EV: Ev = Ev::c(concat!(
    "doc:rh51/Schematics 5.0 sheets A-4 and A-5 (by bus member, the die's pin to the UEME's: AUDIODATA 0 EarData W10 to ",
    "EARDATA A11, 1 MicData Y10 from MICDATA B10; RFCONVDA 1 RxID W19 from RXID A17, 2 RxQD W20 from RXQD C16, 3 TxID W18 ",
    "to TXID B16, 4 TxQD Y21 to TXQD A16, 5 AuxDa W21 to AUXD C15; UEM_INT UEMInt AA21 from UEMINT B14; PUSL 1 SleepX R14 ",
    "to SLEEPX B18, 2 SleepClk R12 from SLEEPCLK C13; I_SIMIF 0 SIMIODa AA15 to and from SIMIODAI A9, 1 SIMCLK Y15 to ",
    "SIMCLKI C8, 2 SIMIOCTRL Y16 to SIMIOCTRL B8; I_MBUS 0 MBusTx W13 to MBUSTX C9, 1 MBusRx Y14 from MBUSRX B9; the ",
    "UEME's MBUS pad U8 on the test pad J300 pin 5 alone)"
));

/// A plain net from a pin of the die to a pin of the node's UEME.
const fn net(die: &'static str, uem: &'static str) -> Link {
    Link {
        kind: LinkKind::Net(NetRole::Signal),
        a: Endpoint::Soc(die),
        b: Endpoint::Companion(0, uem),
        ev: NET_EV,
    }
}

/// The fifteen nets the power-up loop tests close between the die and its UEME, the MBUS pad's last: the die's pins by
/// their names on its symbol, the UEME's by theirs.
static SELFTEST_NETS: [Link; 15] = [
    net("EarData", "EARDATA"),
    net("MicData", "MICDATA"),
    net("TxID", "TXID"),
    net("RxID", "RXID"),
    net("TxQD", "TXQD"),
    net("RxQD", "RXQD"),
    net("AuxDa", "AUXD"),
    net("UEMInt", "UEMINT"),
    net("SleepX", "SLEEPX"),
    net("SleepClk", "SLEEPCLK"),
    net("SIMCLK", "SIMCLKI"),
    net("SIMIODa", "SIMIODAI"),
    net("SIMIOCTRL", "SIMIOCTRL"),
    Link {
        kind: LinkKind::Net(NetRole::MbusTx),
        a: Endpoint::Soc("MBusTx"),
        b: Endpoint::Companion(0, "MBUSTX"),
        ev: NET_EV,
    },
    Link {
        kind: LinkKind::Net(NetRole::MbusRx),
        a: Endpoint::Soc("MBusRx"),
        b: Endpoint::Companion(0, "MBUSRX"),
        ev: NET_EV,
    },
];

/// The default scenario's A/D inputs: a charged BL-5C at room temperature, nothing plugged into the Pop-Port, HeadInt at
/// its pull-up and HookInt at ground. VCHAR and ICHAR read [`UEM_SETUP`]'s charger levels, every other input the
/// model's default. The cellular software numbers the inputs its own way: its channels 1, 4, 5, 6 and 7 are the UEME's
/// inputs 12, 6, 1, 5 and 13 by its table at `0x52996F9C` \[C:fw\].
static UEM_ADC: [AdcReading; 5] = [
    // VBAT, the UEME's input 12: 4.10 V by the software's own scale; at the model's default it reads 3.61 V, an almost
    // empty cell, and S60's battery sign stands without bars [C:run]
    AdcReading {
        channel: 12,
        value: 0x0228,
        ev: Ev::s(concat!(
            "doc:rh51/Iss3/07-rh51-sysmod (the BL-5C, 3.7 V nominal, 4.2 V at most) [C]; ",
            builds!(
                "(the converter's scale, with no calibration in the permanent memory: 0x52997420 makes 8 mV + 2.7469 mV ",
                "a count of a reading and 2,500 mV + 1.0490 times that of VBAT, the words at 0x8001D2F0 and 0x8001D2F8; ",
                "0x0228 is 4,099 mV) [C:fw]; "
            ),
            "how full the battery is, is the scenario's choice [S]"
        )),
    },
    // BSI, the UEME's input 6: the BL-5C's 75 kOhm
    AdcReading {
        channel: 6,
        value: 0x01B6,
        ev: Ev::d(concat!(
            "doc:rh51/Schematics 5.0 sheet A-4 (BSI pulled up to VFLASH1, 2.8 V, by R252, 100 kOhm; 1.2 V printed beside ",
            "it); doc:rh51/Iss3/06a-rh51-bb-trouble p. 19 (75 kOhm, the BL-5C) [C]; 75/175 of the converter's 1,023 counts ",
            "[D]; ",
            builds!(
                "(0x529A50C4 takes 54.4 to 141.2 kOhm for a battery whose capacity it knows by its resistor and reads ",
                "77 kOhm here) [C:fw]"
            )
        )),
    },
    // BTEMP, the UEME's input 1: the board's own thermistor at 25 C
    AdcReading {
        channel: 1,
        value: 0x0147,
        ev: Ev::d(concat!(
            "doc:rh51/Schematics 5.0 sheet A-4 (BTEMP pulled up to VANA, 2.8 V, by R253, 100 kOhm, the thermistor R133, ",
            "47 kOhm, to ground) [C]; 47/147 of the converter's 1,023 counts [D]; ",
            builds!(
                "(0x52997420 makes 296 K of it, with a B value of 4,000 K at 298 K, the words at 0x8001D330) [C:fw]"
            )
        )),
    },
    // HeadInt, the UEME's input 5: above the accessory server's 0x27F, so no accessory is found
    AdcReading {
        channel: 5,
        value: 0x03FF,
        ev: Ev::d(concat!(
            "doc:rh51/Schematics 5.0 sheet A-3 (X132 pin 3, HEADINT, pulled up to VFLASH1, 2.8 V, by R134, 100 kOhm, ",
            "on to the UEME's HEADINT) [C]; ",
            builds!(
                "(the accessory server's check of the ACI pin at 0x52A2999C reads its A/D channel 6, the UEME's input 5 by ",
                "the table at 0x52996F9C, and takes a reading above 0x27F for no accessory) [C:fw]; "
            ),
            "the line at its pull-up's rail reads the converter's top code, its full scale taken as VFLASH1 as on the UEM ",
            "family's boards (survey:boards) [D]; doc:rh51/Iss3/07-rh51-sysmod p. 17 says the reverse in words (the line ",
            "high with an accessory in), which the sheet and the code do not bear out"
        )),
    },
    // HookInt, the UEME's input 13: read only once an accessory is found, its button's window 0xFC to 0x1B0
    AdcReading {
        channel: 13,
        value: 0x0000,
        ev: Ev::s(concat!(
            "doc:rh51/Schematics 5.0 sheet A-3 (HOOK=INT, on to the UEME's HOOKINT, held to ground by R631, 100 kOhm, ",
            "the microphone bias MICB2 reaching it through R628 and the BGF100's measuring pin) [C]; ",
            builds!(
                "(the accessory server reads its A/D channel 7, the UEME's input 13, only once it has found an accessory, ",
                "at 0x5299F5F2, 0x5299FA44 and 0x5299FCE6, and takes 0xFC to 0x1B0 for the button down) [C:fw]; "
            ),
            "with nothing plugged in and the bias off the line reads ground [S]"
        )),
    },
];

/// What feeds the LEDs: the schematics' sheets of the UEME and of the user interface, with the voltages printed beside
/// the nets.
const LIGHT_LINES: &str = concat!(
    "doc:rh51/Schematics 5.0 sheets A-4 and A-7 (the UEME's UIDRV bus: DLIGHT on the base of V401, a PNP ",
    "transistor, '0V if display backlight enabled', its collector on D400's enable, '~4V if display backlight ",
    "enabled'; CALLED1 on N400's enable, held down by R405, '~4V if keyboard lights active'; KLIGHT and CALLED2 go ",
    "nowhere)"
);

/// A charger's readings: another board's, which this software's windows accept.
const CHARGER_READINGS: &str = concat!(
    "doc:rh51/Iss3/01-rh51-gen p. 10 and 07-rh51-sysmod p. 12 (the ACP-12, in the phone's box, and the LCH-12), its ",
    "plate 5.7 V and 800 mA [W], which charges a BL-5C in an hour and a half by Nokia's user guides [W]; ",
    builds!(
        "(the conversion at 0x52997420, with the constants of a started phone, 6.0251 times a reading's mV for VCHAR ",
        "and 0.51 mA a mV for ICHAR, makes 0x0155 5,692 mV and 0x0238 800 mA; the charger's identification wants an ",
        "average VCHAR of 5250 to 9550 mV, at 0x529A2238, and an ICHAR of 170 to 930 mA, at 0x529A2290 and ",
        "0x529A22D6) [C:fw]"
    )
);
/// The charger's inputs with none in, or its switch open.
const NO_CHARGER: &str = concat!(
    "survey:boards (a UEM board's readings of VCHAR with no charger and of ICHAR with the charge switch open); ",
    builds!("(0x0002 is 81 mV and 0x0004 10 mA by its conversion) [C:fw]; "),
    "this board's own readings are not taken [S]"
);

/// A headset's readings on the button's line: another board's, on the right side of this software's window.
const BUTTON_READINGS: &str = concat!(
    "survey:boards (a UEM board's HookInt with a headset in, its button up and down, by the microphone's bias); ",
    builds!(
        "(the accessory server takes a reading of 0xFC to 0x1B0 for the button down and any other for up, at 0x5299F5F2 ",
        "and 0x5299FA44, its own texts for them 'Hook Info' and 'Hook Button Up Info') [C:fw]; "
    ),
    "this board's own readings are not taken [S]"
);

/// The board's UEME setup: the default scenario's A/D inputs (nothing plugged in), the levels of a charger and of a
/// headset, the backup cell's bits and the lights' outputs; the other A/D inputs keep the model's defaults.
static UEM_SETUP: UemSetup = UemSetup {
    adc: &UEM_ADC,
    charger: ChargerLevels {
        vchar_in: Fact::d(0x0155, CHARGER_READINGS),
        vchar_out: Fact::s(0x0002, NO_CHARGER),
        ichar_on: Fact::d(0x0238, CHARGER_READINGS),
        ichar_off: Fact::s(0x0004, NO_CHARGER),
    },
    headset: HeadsetLevels {
        detect_in: Fact::d(
            0x0000,
            concat!(
                "survey:boards (a headset that does not identify itself pulls the accessory line to about 0 V); ",
                builds!("(the check at 0x52A2999C takes a reading of 0x27F or less for an accessory) [C:fw]")
            ),
        ),
        detect_out: Fact::d(
            0x03FF,
            "doc:rh51/Schematics 5.0 sheet A-3 (R134 pulls HEADINT up to VFLASH1 with nothing in), as the default \
             scenario's input 5 (UEM_ADC)",
        ),
        hook_open: Fact::s(
            0x0000,
            "doc:rh51/Schematics 5.0 sheet A-3 (R631 holds HOOK=INT down with the microphone's bias off), as the \
             default scenario's input 13 (UEM_ADC)",
        ),
        hook_up: Fact::s(0x0296, BUTTON_READINGS),
        hook_down: Fact::s(0x0195, BUTTON_READINGS),
    },
    backup: Fact::s(
        StatusBits {
            set: 0x0800,
            clear: 0x0020,
        },
        concat!(
            "doc:rh51/Schematics 5.0 sheet A-4 (G250, the backup cell, on the UEME's VBACK); ",
            builds!(
                "(4.0421.4's ST_BACKUP_BATT_TEST at 0x52A87DCC passes where UEMStatusR, slot 0x1F, reads bit 11 set and ",
                "bit 5 clear, as the UEM family's builds test it) [C:fw]; "
            ),
            "survey:boards (a charged cell's bits on the UEM family's boards); this board's own reading is not taken [S]"
        ),
    ),
    lights: Fact::c(
        LightRouting {
            display: LightOutput::Dlight,
            keypad: LightOutput::Called1,
        },
        LIGHT_LINES,
    ),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: Some(MicGain {
        call: Fact::c(13, SOUND_RUN),
        clip: None,
    }),
    earpiece_below_db: Some(Fact::s(6, EARPIECE)),
    volume: &VOLUME,
    scale: Some(Fact::c(
        AdcScale {
            vbat_uv: 2_508_392,
            vbat_uv_per_count: 2_881,
            ichar_ua: 4_080,
            ichar_ua_per_count: 1_401,
        },
        builds!(
            "(the cellular software's own values, laid at 0x8001D2F0 from 0x52ACF2D8 and used with no calibration in ",
            "the permanent memory: 0x52997420 makes 8 mV + 2.7469 mV a count of a reading, then 2,500 mV + 1.0490 ",
            "times that of VBAT and 0.5100 mA a mV of ICHAR) [C:fw]"
        ),
    )),
    radio: &[],
};

/// Where the board's gains and volumes were read.
const SOUND_RUN: &str = "ngfxe:src/emulator/apps/ngfxe-cli (`ngfxe run --uem-log 0x15-0x18` on 4.0421.4 from its \
                         idle screen, device 2's audio registers: a key, a call answered at the defaults on the phone, \
                         on its loudspeaker and through a headset; the recorder recording and playing, with the \
                         headset and without). The microphone's gain code is 13 in a call on the phone's own \
                         microphone and while it records, 10 on the headset's; the software lowers it while the \
                         other side is loud [C:run]";

/// Why the earpiece is heard below the other outputs.
const EARPIECE: &str = "ngfxe:src/emulator/libs/hardware/ngfxe-pmic-uem/src/level.rs (chosen as the 6230's: a \
                        call on the loudspeaker is to stand out from one at the ear; the levels of the 7610's earpiece \
                        and loudspeaker are in no document read, and the codes set two different amplifiers) [S]";

/// The 7610's sounds at their defaults (`ngfxe_pmic_uem::level`), as 4.0421.4 writes them: device 2's `0x16` output
/// select and left attenuator for the earpiece and a headset, its `0x17` for the loudspeaker's amplifier (the gain in
/// bits 5:1). It writes both registers at each change, the amplifier's code 23 less the attenuator's. The recorder
/// plays on the amplifier at 22, a step above the ringing tone \[C:run\].
static VOLUME: [VolumeRef; 6] = [
    VolumeRef {
        name: "key tones",
        output: SoundOutput::Ear,
        mic: Fact::c(false, SOUND_RUN),
        code: Fact::c(8, SOUND_RUN),
    },
    VolumeRef {
        name: "ringing tone",
        output: SoundOutput::Pa,
        mic: Fact::c(false, SOUND_RUN),
        code: Fact::c(21, SOUND_RUN),
    },
    VolumeRef {
        name: "a call",
        output: SoundOutput::Ear,
        mic: Fact::c(true, SOUND_RUN),
        code: Fact::c(9, SOUND_RUN),
    },
    VolumeRef {
        name: "a call on the loudspeaker",
        output: SoundOutput::Pa,
        mic: Fact::c(true, SOUND_RUN),
        code: Fact::c(17, SOUND_RUN),
    },
    VolumeRef {
        name: "a call through a headset",
        output: SoundOutput::Hf,
        mic: Fact::c(true, SOUND_RUN),
        code: Fact::c(13, SOUND_RUN),
    },
    VolumeRef {
        name: "a recording through a headset",
        output: SoundOutput::Hf,
        mic: Fact::c(false, SOUND_RUN),
        code: Fact::c(10, SOUND_RUN),
    },
];

/// D250, the UEME v2.0 in its lead-free order code, with the board's setup.
const UEME: Companion = Companion {
    part: &uem::UEME_4376347,
    setup: CompanionSetup::Uem(&UEM_SETUP),
};

/// The board's lights. The display's four white LEDs hang on D400, a step-up converter that a PNP transistor switches
/// on while DLIGHT is low, so they glow for the share of time it is low. The keypad's hang on N400, a charge pump that
/// CALLED1 enables: on or off, with no level. Neither signals, so the stage's default is Minimal.
pub static LIGHTS: [Light; 2] = [
    Light {
        id: light::DISPLAY,
        kind: LightKind::Display,
        group: light::DISPLAY,
        leds: 4,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::OutputLow(PmicLight::Uem(LightOutput::Dlight)),
        ev: Ev::c(concat!(
            "doc:rh51/Schematics 5.0 sheet A-7 (four LEDs in series on D400, V401 switching it on while DLIGHT is ",
            "low) [C]; doc:rh51/Iss3/07-rh51-sysmod p. 14 ('4 white LED's'); ",
            builds!(
                "(the light server writes the display's level as it is into the UEME's second device, register 0x09, ",
                "full at 0xFF, and never sets DriverR bit 0; the 3220's and the 5140's, whose displays the line's high ",
                "side lights, write it inverted and set the bit) [C:fw]; so the register holds the share of time the ",
                "line is low [D]"
            )
        )),
    },
    Light {
        id: light::KEYPAD,
        kind: LightKind::Keypad,
        group: light::KEYPAD,
        leds: 0,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::Called1)),
        ev: Ev::c(concat!(
            "doc:rh51/Schematics 5.0 sheet A-7 (the keypad's supply VKEYB from N400, which CALLED1 enables) [C]; ",
            "doc:rh51/Iss3/07-rh51-sysmod p. 11 ('the keyboard backlight is powered with a charge pump regulator'); ",
            builds!(
                "(the light server switches the keypad's lights by DriverR bit 2 with CBCRegR bit 5, at 0x52A5ED04 ",
                "and 0x52A5ED24; the boot code sets both at a start by the power key) [C:fw]; that the two bits are ",
                "CALLED1's is deduced from the net [D]"
            )
        )),
    },
];

/// The node: UPP_WD2 v3.2E (TI's TI915T and one Lead3), its UEME, the NOR stack, the C: die, the SDRAM, the RF die,
/// the current gauge, the Bluetooth chip, the display module and the camera module, with the display's and the keypad's
/// lights.
pub static NODE: Node = Node {
    id: "wd2",
    silicon: &wd2::UPP_WD2_V3_2E,
    companions: &[UEME],
    parts: &[&D460, &D462, &D461, &N500, &N130, &D190, &I005, &I012, &D440],
    links: &SELFTEST_NETS,
    lights: &LIGHTS,
};

/// The RS-MMC card slot on the die's MMC host. The node's other medium, the NOR, is found by its parts' roles
/// (`ngfxe_desc::media::of`); the card's socket is not one of the node's parts.
pub static MMC: MediaSlot = MediaSlot {
    name: "mmc",
    node: &NODE,
    kind: MediaKind::Card {
        at: Attach::Wd2(Wd2Point::Mmc),
    },
    source: MediaSource::Handset,
    ev: Ev::c(concat!(
        builds!("(the MMC host at 0x0C120600: nine registers EPBUSM.DLL reaches, its data moved by DMA) [C:fw]; "),
        "doc:rh51/Iss3/07-rh51-sysmod p. 14 (the RS-MMC on UPP_WD2's MMC block through the LP3928 level shifter, \
         enabled by GPIO1; no card-detect line)"
    )),
};

// --- the board --------------------------------------------------------------------------------------------------------

/// The reference oscillator: the 26 MHz VCXO, buffered by the RF die.
static REFERENCE: Clock = Clock {
    id: "reference",
    role: ClockRole::Reference,
    hz: Fact::c(
        26_000_000,
        "doc:rh51/Iss3/07-rh51-sysmod p. 10: the 26 MHz VCXO through the RF IC; at reset release the MCU runs on it",
    ),
    source: ClockSource::Crystal,
};

/// The clock graph: the MCU's 123.5 MHz (26 MHz x 19/4) and the DSP's 156 MHz at most are rational domains of the UPP
/// base.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::s(
        2_340_000_000,
        "design:architecture's UPP base kept; the MCU's 123.5 MHz is 360/19 ticks and the DSP's 156 MHz at most 15: \
         rational domains [D]",
    ),
    clocks: &[&REFERENCE],
};

/// The bands the board tunes.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: E-GSM 900 / GSM 1800 / GSM 1900 (doc:rh51/Iss3/01-rh51-gen p. 5-6)"),
);

/// The boards before HWID 7019: PWB 1BZ_060 with the UEME v2.0, the parts list's first column. The temporary HWID
/// 8001 (0.4 mm parts) changes nothing the firmware reads.
pub static RH51_R1: Board = Board {
    id: "rh51-r1",
    title: "Nokia 7610 (RH-51), the boards before HWID 7019",
    hwid: Fact::Unknown(
        "the bulletins number the later revisions from HWID 7019 (the UEMEK v2.0; 8001 a temporary one); the first \
         boards' HWIDs are not printed (the product catalog, its folder dct4/7610-rh51, boards.hwid)",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &CLOCKS,
    bands: BANDS,
    step_node: &NODE,
    ui_node: &NODE,
    keys: &keypad::KEYPAD_RH51,
    battery: Some(&power::BL5C),
    // the UPP boards' stand-in: an idle phone camped on a cell
    draw_ma: Fact::s(
        15,
        "survey:boards (an idle phone camped on a cell; nothing measures it)",
    ),
    legality: &[],
    bulletins: &[],
    connectors: &connectors::CONNECTORS_RH51,
    poses: &[],
};

// --- the pairing, its package and its variant -------------------------------------------------------------------------

/// Evidence from extracting the launch build's EA 1.0 installer.
const PACKAGE_READ: &str = "ngfxe:ngfxe-fw extract of the EA 1.0 installer of V 4.0421.4 (through its InstallShield \
                            set, @overlay!/@is): the product folder RH-51 with RH_51.ini (ImageFile empty, PPMFile=?), \
                            64 product codes' <code>.ini, each naming its core (ImageFile RH51_52PE404214.C1, \
                            ImageFileVersion 4.0421.4) and its variant by its whole file name ([ProductInfo] PpmId), \
                            the core and 33 variant files loose, 28 of them named by a product code [C:run]";

/// How an RH-51 build's package is read: a Data Package (Phoenix's installer, an InstallShield set) whose product folder
/// names a core and a variant per product code, the variant an EKA1 extension ROM. The variant is chosen by product
/// code (the code's INI names it; `VariantBy::ProductFile` is the form's one variant), and the die is laid by
/// `dct4-wd2` from the installer alone, then given the records the DSP's own code needs and the phone does not write
/// itself: the three bands' receive tuning, PM record 1's subs 0, 4 and 8, made from the emulated board
/// ([`rx_tuning`]).
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::Unknown(
        "dct4-wd2 lays its die from the installer alone and reads no product file: whether the phone would take one's \
         records is not tried",
    ),
    made: Fact::d(
        &rx_tuning::RX_TUNING,
        builds!(
            "(at its start 4.0421.4's DSP asks PM record 1 for fifteen subs; on a die laid without them each is 'not ",
            "there' and the AGC's three gain tables stay zero [C:run]; it reads subs 0, 4 and 8 as RH-20's does, 15 ",
            "gain words first, for the same 15 step words [C:fw]); RH-20's tables, made from the emulated board's ",
            "model (rx_tuning): the program's own level arithmetic, worked through on the model's signal, asks for a ",
            "constant of 5,047 where the UPP boards measure 5,028 and 5,044, and with zero tables would read the ",
            "model's noise at some +20 dBm [D]"
        ),
    ),
    settings: None,
    first_start: Some(Fact::c(
        crate::first_start::rule(&crate::first_start::RH51),
        crate::first_start::FIRST_START,
    )),
    loader: None,
    procedure: ProcedureId("dct4-wd2"),
    content_id: None,
    ev: Ev::c(concat!(
        "ngfxe:ngfxe-fw extract of the EA 1.0 installer (RH_51.ini's [Flashing]: ImageFile empty, PPMFile=?; a ",
        "<code>.ini per product code naming its core and its PpmId) [C:run]; census:dct4 (the containers: Phoenix A2, ",
        "role McuWd2, C2 'WD2 BT2', C3 'WD2 ALGORITHM'); the procedure by the image platform"
    )),
};

/// Euro-A: product codes 0511523, 0511524 and 0516053 (a SWAP code), the variant file `RH51PE404214.02`, with English,
/// French and German. The reference variant.
pub static EURO_A: Variant = Variant {
    code: Fact::s(
        "0511523",
        "ngfxe:ngfxe-fw extract of the EA 1.0 installer: 0511523.ini and 0511524.ini ('Euro-A') and 0516053.ini \
         ('Euro-A SWAP') name PpmId RH51PE404214.02 [C:run]; chosen: the lowest of the three [S]",
    ),
    group: Fact::c("Euro-A", PACKAGE_READ),
    operator: None,
    packs: &[(
        ImageRole::Ppm,
        Fact::c(
            "02",
            "ngfxe:ngfxe-fw extract of the EA 1.0 installer: 0511523.ini's PpmId RH51PE404214.02, the variant file's \
             suffix [C:run]",
        ),
    )],
    version: None,
    ev: Ev::s(
        "ngfxe:ngfxe-fw extract of the EA 1.0 installer: the resources of its extension ROM are in English, French and \
         German (.r01, .r02 and .r03), as are those of .01 (France) and .07 (Alps) alone among the installer's variants \
         [C:run]; chosen: a Euro variant, as the other phones' references are, the one of the three that names no \
         country and has the lowest product code",
    ),
};

/// Russia: product codes 0514486, 0514487 and 0516060 (a SWAP code), the variant file `RH51PE404214.26`, with English,
/// Russian and Ukrainian. The variant the measured unit runs.
pub static RUSSIA: Variant = Variant {
    code: Fact::s(
        "0514486",
        "ngfxe:ngfxe-fw extract of the EA 1.0 installer: 0514486.ini and 0514487.ini ('Russia') and 0516060.ini \
         ('Russia SWAP') name PpmId RH51PE404214.26 [C:run]; chosen: the lowest of the three [S]; the unit's own code \
         is its own and not read",
    ),
    group: Fact::c("Russia", PACKAGE_READ),
    operator: None,
    packs: &[(
        ImageRole::Ppm,
        Fact::c(
            "26",
            "ngfxe:ngfxe-fw extract of the EA 1.0 installer: 0514486.ini's PpmId RH51PE404214.26, the variant file's \
             suffix [C:run]",
        ),
    )],
    version: None,
    ev: Ev::c(unit!(
        "(E0006: the unit's ROM and its Z: files, read whole, are the core RH51_52PE404214.C1 with the variant ",
        "RH51PE404214.26, 2,495 files) [C:hw]"
    )),
};

/// What the launch build's die is made from: the EA 1.0 installer, its core and the reference variant's file, and no
/// product file.
static PINS_V4_0421_4: BuildPins = BuildPins {
    package: FilePin {
        name: "RH-51_dp_EA_v_1_0_MCU4_0421_4-Jun03-115058.exe",
        digest: Digest {
            size: 139_043_986,
            sha256: "5813976604e049d5b474017e74325887fd62cd2337c2db92864fddf5a557a86e",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "RH51_52PE404214.C1"),
        (ImageRole::Ppm, "RH51PE404214.02"),
    ],
    pack_digests: &[Digest {
        size: 2_042_461,
        sha256: "a5546459cfccf87a8b07ec0afe58a90800bf13eda6d38581b0682457b3a9a1af",
    }],
    product_file: None,
    mcu: Some(Digest {
        size: 2_703_360,
        sha256: "77f655a15db6f4f3c3c36e56ac370f25a35790d56c1e2e02c77a3260d14e17b1",
    }),
    board: &RH51_R1,
    settings: Fact::Unknown("nothing measures it: the factory writes no record of ngfxe's own on this build"),
    ev: Ev::c(concat!(
        "the product catalog, its folder dct4/7610-rh51, builds.yaml: the build ",
        "77f655a15db6f4f3c3c36e56ac370f25a35790d56c1e2e02c77a3260d14e17b1 (4.0421.4, 22-05-04), its package ",
        "RH-51_dp_EA_v_1_0_MCU4_0421_4-Jun03-115058.exe (139,043,986 bytes) and its core RH51_52PE404214.C1 ",
        "(26,193,271 bytes); ngfxe:ngfxe-fw decrypt of the core: the plaintext of flash [0, 0x294000), 2,703,360 bytes, ",
        "the build's key, the boot's two MD5 digests matching over the core and RH51PE404214.02, and over the core and ",
        "RH51PE404214.26 [C:run]"
    )),
};

// --- the builds -------------------------------------------------------------------------------------------------------

/// V 4.0421.4 (dated 22-05-04), the launch build the measured unit runs. `Bringup`; its pins name the installer, the
/// members and the key a die is laid from, on the first board, and the die `dct4-wd2` r6 makes from them is pinned
/// (`tests/tests/wd2_factory.rs`) \[C:run: behaviour 44\]: the core and `.02` laid, Nokia's two ROM digests matching
/// over them, then booted for its factory state (the factory set, the start-up reason and the receive tuning written,
/// the phone switched off, each answered by the phone) and its first boot, in which the phone formats its C: drive and
/// sets it up, switched off once the drive has settled. Its one DSP program runs its own code.
pub static V4_0421_4: Build = Build {
    id: "rh51-v4.0421.4",
    kind: BuildKind::Retail,
    title: "7610 RH-51, V 4.0421.4",
    identity: BuildIdentity::Images(&[ImageVersion {
        role: ImageRole::Mcu,
        designator: "RH-51",
        version: SwVersion::Dotted {
            major: 4,
            build: 421,
            patch: 4,
            china: false,
        },
    }]),
    variants: &[&EURO_A, &RUSSIA],
    content: Some(&content::RH51_4_0421_4),
    pins: Some(&PINS_V4_0421_4),
    landmarks: None,
    dsp: None,
    dsp_programs: &[DspProgram {
        slot: SlotPath("wd2.dsp"),
        place: Fact::d(
            DspPlace {
                flash: 0xA000,
                bytes: Some(454_624),
            },
            "census:dct4 DSP programs: the program at 0x0000A000, the start of the core's window, 454,624 bytes, its \
             end found by rule (the product catalog, its folder dct4/7610-rh51, builds.yaml) [D]",
        ),
        code: Fact::d(
            CodeId::of_hex("5e8a78ea60d4beac501c2eb45cf783e7ee5753c2e1e435a4bd99a84e8b5ac0fa"),
            "census:dct4: the library census's row of this build's decrypted core, the SHA-256 of the program's bytes, \
             its end found by rule [D]",
        ),
        ev: Ev::c(builds!(
            "(the cellular software's DSP start reads the program's head at flash 0xA000, copies its first two blocks ",
            "to the DSP's side and starts the die's one DSP) [C:fw]"
        )),
        mailbox: Fact::d(
            MailboxLayout {
                m2d_slots: 250,
                d2m_slots: 250,
                cursors: 0x3E8,
                frame_counter: 0x650,
                window: 0x1000,
            },
            builds!(
                "(the cellular software's MDI descriptor: the m2d ring at +0x000, the d2m ring at +0x1F4, 250 slots ",
                "each, the four cursors from +0x3E8, the frame counter at +0x650; the program's code writes the m2d ",
                "tail and the d2m head at data words 0x61F5 and 0x61F6, reads the m2d head and d2m tail at 0x61F4 and ",
                "0x61F7, and keeps the frame counter at 0x6328-0x6329, wrapping it at the GSM hyperframe's last ",
                "number) [C:fw]; the first layout's cells, its window the API RAM's 4 KiB page, which the cellular ",
                "software reaches to +0xFE0 [D]"
            ),
        ),
    }],
    accessory_ids: None,
    status: BuildStatus::Bringup {
        die: Some("39a63578539fad52a55ffcb7fe630a41a61bf5950e61b39c9b9aac636e06df23"),
        bare_die: None,
        media: &[],
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build 77f655a15db6f4f3c3c36e56ac370f25a35790d56c1e2e02c77a3260d14e17b1 (4.0421.4, 22-05-04, \
         its version from sw.txt)"
    )),
};

// --- the product ------------------------------------------------------------------------------------------------------

/// RH-51, the Nokia 7610: its first board, registered under the catalogue's feature `wd2`.
pub static PRODUCT: Product = Product {
    designator: "RH-51",
    names: &["Nokia 7610"],
    label: Fact::c("DCT-4", folder!("identity.label (its statements' label token)")),
    parent: None,
    aliases: &[],
    boards: &[&RH51_R1],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RH-51",
        }],
        boards: &[&RH51_R1],
        package: Some(&PACKAGE),
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(folder!(
            "builds.yaml: its builds' cores spell RH-51 (from 4.0437.4 one core serves RH-51, RH-52, RH-67 and RH-68); \
             its one board written; the DSP runs its own code, no stand-in answers a WD2 DSP (design:architecture); no \
             landmark set of a WD2 image exists yet"
        )),
    }],
    builds: &[&V4_0421_4],
    variants: &[&EURO_A, &RUSSIA],
    reference_variant: Some(&EURO_A),
    default_skin: Some("rh-51/black-red"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs],
        folder!("identity.radio: GPRS multislot class 6, class B, no EDGE (doc:rh51/Iss3/01-rh51-gen p. 5-6)"),
    ),
    abilities: Abilities {
        multimedia: Fact::c(
            true,
            "doc:rh51/Iss3/01-rh51-gen p. 7 ('Multimedia messaging with presentations')",
        ),
        java: Fact::c(
            true,
            folder!("firmware.java: MIDP 1.0 2.0, CLDC 1.0 [C:fw] (doc:rh51/Iss3/01-rh51-gen p. 7, 'MIDP2.0')"),
        ),
        browser: Fact::c(true, "doc:rh51/Iss3/01-rh51-gen p. 8 ('WAP 2.0 xHTML browser')"),
        html: Fact::c(true, "doc:rh51/Iss3/01-rh51-gen p. 8 ('WAP 2.0 xHTML browser')"),
        pages_end_browser: Fact::c(
            true,
            "survey:wd2-7610: 4.0421.4 in coding scheme CS-4 on one timeslot: a page as its site sends it, cut to 10, \
             20, 40 and 80 KB, ended its browser in 1, 7, 6 and 5 of 20 loads each, whole at 122 KB in 3 of 20; \
             loaded again after that, in 15 of 15; converted, those of 10 and 20 KB in none of 18 [C:run]",
        ),
        pages_slow: Fact::Unknown("not measured"),
        cache_menu: Fact::c(
            None,
            "survey:runs: a small WML page opened, the phone switched off and on, the same address opened again: its \
             browser asks the network for it again [C:run]",
        ),
        long_start_s: Fact::Unknown("no start of a minute was seen"),
        files: Fact::c(
            true,
            unit!(
                "(C: a drive of 8,388,608 bytes) [C:hw]; doc:rh51/Iss3/01-rh51-gen p. 6 ",
                "('8 MByte internal user memory')"
            ),
        ),
        lists: Fact::Unknown("its lists are read from its files, none was asked for over a cable"),
        contacts_in: Fact::Unknown("its lists are read from its files, none was asked for over a cable"),
        card_menu: Fact::c(
            "Menu › Tools › File mngr., then press right to reach the memory card",
            builds!("(V 4.0421.4's menus walked with a card of files in its slot) [C:run]"),
        ),
        card_apps_numbered: Fact::Unknown("no series of installs from its card was looked at for it"),
        broadcast_menu: Fact::c(
            "Messaging › Options › Cell broadcast",
            "survey:runs: V 4.0421.4's factory die: Menu, Messaging, Options, Cell broadcast lists the topics; its \
             Options have Subscribe, Topic and Settings, where Reception is off at first [C:run]",
        ),
        broadcast_topic_first: Fact::c(
            true,
            "survey:runs: V 4.0421.4's factory die never shows one sent before its topic was on [C:run]",
        ),
        mail: Fact::c(
            NetProgram::Sent,
            "survey:wd2-7610: 7.0642.0's message application has mailboxes by POP3 and IMAP4 and sends by SMTP; \
             WPEMailAdapter.dll makes a mailbox of client provisioning's applications 25 and 110 or 143 [C:fw]; with \
             the mailbox the operator's settings made 4.0421.4 fetched an e-mail and its picture, answered it, and \
             sent the picture on octet for octet the same [C:run]",
        ),
        stream: Fact::c(
            NetProgram::Sent,
            "survey:wd2-7610: 4.0421.4's RealPlayer plays the operator's stream from a link on a page once it has an \
             access point, None at first [C:run]; WPStreamingAdapter.dll gives it the one client provisioning's \
             application 554 names [C:fw]",
        ),
        special_texts: Fact::c(
            &["card", "entry", "tone", "picture", "bookmark"],
            "survey:runs: V 4.0421.4's factory die: each sent, opened, saved and found again in Contacts, Calendar, \
             Gallery and Bookmarks; a group's logo is refused (Message format not supported); an operator's logo is \
             saved but never shown on the network 001 01, as the idle screen looks for its file without the country \
             code's leading zeros [C:run]",
        ),
        // Twice what a new phone needs. Its start takes about twice as long with the memories' own waits, which the
        // machine leaves out: measure this again when they are switched on.
        port_wait_s: Fact::c(
            15,
            "survey:runs: the notice of a multimedia message, a business card and a service message are taken and \
             lost up to 20.0 s after the power key, 4 s after it registers, and kept from 23.8 s on [C:run]",
        ),
        first_settings_s: Fact::Unknown("no first start of a new one was seen to need longer than its later starts"),
        download_slots: Fact::c(
            1,
            "survey:wd2-7610: 4.0421.4, multislot class 6, in coding scheme CS-4: its browser now and then ends after a \
             page of 122 KB as its site sends it, on one timeslot in 3 of 20 trials, on three in 7 of the same 20; the \
             page came whole in all of them, in 68 s and in 20 s [C:run]",
        ),
        sync: Fact::c(
            NetProgram::Sent,
            "survey:wd2-7610: 7.0642.0's program Sync speaks SyncML 1.1 over HTTP; wpds.dll makes a profile of client \
             provisioning's application w5 [C:fw]; with the profile the operator's settings made 4.0421.4 exchanged \
             contacts, meetings and to-dos both ways, new, changed and deleted ones [C:run]",
        ),
        flash_texts: Fact::c(
            true,
            "survey:runs: a text of class 0 opens on the screen with its sender and its words as it comes, with no \
             key pressed; after Exit it isn't in the Inbox, and Options has Save [C:run]",
        ),
        upload_menu: Fact::c(
            "Gallery › Images › Options › Image uploader",
            "survey:wd2-7610: 4.0421.4 uploaded one picture and two marked ones to a server of the emulated network, whose \
             http:// address was typed into the program's settings [C:run]",
        ),
    },
    legality: &[],
};
