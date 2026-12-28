// SPDX-License-Identifier: MPL-2.0

//! RA-2 (Nokia 9500 Communicator): one board of two nodes and the pairing its modem's builds run under.
//!
//! The modem ([`CMT`]) is a UPP8M v3.5 with its UEMK_EDGE, as on a DCT-4 phone, its NOR and its RF die. The application
//! engine ([`APE`]) is an OMAP1510 with SDRAM, a DiskOnChip and a card. XBUS (a UART), XABUS (PCM) and the modem's
//! PURX, which reaches the application engine about 130 ms late, join them; the sleep clock comes from the modem too.
//! Both displays are on the application engine (the PDA panel on the LCD controller; the cover panel, Nokia's "CMT
//! display", on the uWire's chip select 0), and so are the keys except the power key. The lights, the vibra and the
//! headset are on the modem's UEM: its Dlight and Klight outputs enable the LED driver "under APE control", and the
//! accessory's lines reach its Pop-Port inputs.
//!
//! **What runs**: the modem alone. No crate models the OMAP1510, so the pairing declares the application engine absent:
//! no display, no key but the power key, and no answer on XBUS. The board's links end at that node, so none is built.
//!
//! Written from the product catalog's folder `dct4/9500-ra2` (the L3/L4 manual's issue 1: the baseband chapter, the
//! parts list; SB-018 and the census of its builds), the hardware matrix's 9500 row and ngfxe's reading of its images
//! (`survey:9500`). This board is the parts list's, HWIDs below 6004. From 6004 SB-018 lets UEMC v4.4 replace the
//! UEMK_EDGE and, from 6600, UPP8M v4.2 replace v3.5; a pull-up (R2701) is fitted only with the UEMK_EDGE.
//!
//! **Borrowed for the modem**: no run or reading of this board gives the power chip's analogue levels, the self-test
//! nets or the RF die's reset line. They are the 6220's, whose UPP8M and UEMK generation the modem has \[S, D\].
//!
//! **Not written**:
//! - The SB-018 boards.
//! - Which node consumes the sleep clock: a clock names its source, not its sink.
//! - The application engine's 12 MHz crystal, read but with no role to write it in (a node's own reference is none of
//!   `ClockRole`'s).
//! - The application engine's keys: the cover keypad on the OMAP's 6 × 5 matrix and the QWERTY keyboard behind a COP8
//!   controller on I²C. The matrix's positions are not read, and no `KeyWire` names a key behind a controller.
//! - The COP8, the WLAN, the Bluetooth chip and the camera, all on the application engine.
//! - The vibra, which the folder leaves unread.

use ngfxe_desc::companion::uem::{
    AdcReading, ChargerLevels, HeadsetLevels, LightOutput, LightRouting, StatusBits, UemPin, UemSetup,
};
use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Accessory, AccessoryKind, Attach, Band, Board, BusKind, Clock, ClockGraph, ClockRole, ClockSource,
    Companion, CompanionPin, CompanionSetup, Connector, ConnectorKind, ConnectorPoint, DspDefaults, DspImpl, Endpoint,
    Ev, Fact, FirmwarePairing, Fitment, ImageIdentity, ImageRole, Key, KeyFunction, KeyWire, Keypad, Link, LinkKind,
    NavKey, NetRole, Node, Part, PartRef, PmicInput, PointAt, Product, RadioSystem,
};
use ngfxe_parts::upp::UPP8M_V3_5_PBGA173;
use ngfxe_parts::{audio, nor, omap1, power, rf, uem};

/// The matrix row every board fact below was read from.
const ROW: &str = "survey:boards (the hardware matrix's 9500 RA-2 row: the parts list pp.6-7, 27, 28, 31, \
                   32; SB-018 v3)";

/// A citation of this product's catalog folder at the cell `$cell`.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/9500-ra2, ", $cell)
    };
}

/// Evidence for the CMT-APE interface, from the baseband chapter.
const LINKS: &str = folder!(
    "silicon.family: 'XBUS (6 pins: OMAP UART2 <-> the UPP's LPRF UART + 2 GPIO each side), XABUS (PCM between the two \
     DSPs: UPP DSPSIO <-> OMAP MCSI2 + 1 UPP GenIO + 2 OMAP pins); PURX (delayed about 130 ms) and SleepClk go from \
     the CMT to the APE' (the baseband chapter pp. 7-8, 10-13); prior:work"
);

// --- the CMT --------------------------------------------------------------------------------------------------------

/// D3000, the modem's NOR, on the UPP's chip select 0.
static D3000: Part = Part {
    refdes: Fact::c("D3000", ROW),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_4341575)),
    attach: &[Attach::Upp(UppPoint::FlashCs0)],
    ev: Ev::c(ROW),
};

/// N7500, the HELGO86G on the UPP's RF control bus, its reset line the family's GenIO 6.
static N7500: Part = Part {
    refdes: Fact::c("N7500", folder!("silicon.rf (the parts list pp. 28, 32)")),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO86G_4380053)),
    attach: &[Attach::Upp(UppPoint::RfBus {
        reset_genio: Fact::s(6, RESET_LINE),
        reset_active_high: Fact::s(true, RESET_LINE),
    })],
    ev: Ev::c(folder!(
        "silicon.rf: 'RF control from the UPP (RFIC control bus + GenIO), converters in the UEM' (the baseband chapter \
         pp. 10-11)"
    )),
};

/// Why the RF die's reset line is GenIO 6.
const RESET_LINE: &str = "survey:dsp (GenIO 6 on every other GSM UPP8M board, high to reset); this board's GenIO is \
                          not named";

/// N2070, ZOCUS-C, the battery-current gauge on the UEM's CBUS lines.
static N2070: Part = Part {
    refdes: Fact::c(
        "N2070",
        folder!("parts.power: 'CMT: N2070 current gauge on CBUS' (the parts list p. 31)"),
    ),
    fit: Fitment::One(PartRef::CurrentGauge(&power::ZOCUS_C_4341705)),
    attach: &[Attach::Upp(UppPoint::Gauge {
        device: Fact::c(
            4,
            "survey:9500 (the modem software, V 4.55.01: its gauge accessors address CBUS device 4, `0x011A17B0`) \
             [C:fw]",
        ),
        id: Fact::s(
            0x0400,
            "survey:9500 (the modem's self-test ST_CURRENT_GAUGE_IF_TEST, `0x01191CDA`, passes on 4 in bits 11 to 8 \
             [C:fw]; the other bits, which nothing tests, read 0)",
        ),
    })],
    ev: Ev::c(folder!(
        "parts.power: 'N2070 current gauge on CBUS (text \"LM3819 (= Zocus-C)\", parts list \"CURRENT SENS LM3820\", \
         4341705)'"
    )),
};

/// What stands in for the levels of this board's power chip: the 6220's, whose UEMK generation it fits.
const LEVELS: &str = "survey:boards (the 6220's levels, on the same power chip generation): this board's are not read";

/// The default scenario's readings: a charged battery and nothing in the Pop-Port. The other channels keep the model's
/// defaults.
static ADC: [AdcReading; 2] = [
    AdcReading {
        channel: 12,
        value: 0x0300,
        ev: Ev::s(LEVELS),
    },
    AdcReading {
        channel: 5,
        value: 0x03FF,
        ev: Ev::s(LEVELS),
    },
];

/// The board's setup of the modem's UEMK_EDGE: its light outputs read, its levels borrowed ([`LEVELS`]).
static CMT_UEM_SETUP: UemSetup = UemSetup {
    adc: &ADC,
    charger: ChargerLevels {
        vchar_in: Fact::s(0x0174, LEVELS),
        vchar_out: Fact::s(0x0002, LEVELS),
        ichar_on: Fact::s(0x0180, LEVELS),
        ichar_off: Fact::s(0x0004, LEVELS),
    },
    headset: HeadsetLevels {
        detect_in: Fact::s(0x0000, LEVELS),
        detect_out: Fact::s(0x03F0, LEVELS),
        hook_open: Fact::s(0x03F5, LEVELS),
        hook_up: Fact::s(0x0296, LEVELS),
        hook_down: Fact::s(0x0195, LEVELS),
    },
    backup: Fact::s(
        StatusBits {
            set: 0x0800,
            clear: 0x0020,
        },
        LEVELS,
    ),
    lights: Fact::d(
        LightRouting {
            display: LightOutput::Dlight,
            keypad: LightOutput::Klight,
        },
        folder!(
            "parts.lights: 'one TK11851L white-LED driver for the PDA display (2x3 LEDs) or the cover display (3 LEDs) \
             + cover keypad (3 LEDs) -- not both at once; enabled by the UEM's Dlight/Klight PWM outputs and CALLED1 \
             under APE control' (the baseband chapter pp. 30, 45) [C:fw]; the display's LEDs on Dlight, the keypad's \
             on Klight, by the outputs' names [D]"
        ),
    ),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &[],
    scale: None,
    radio: &[],
};

/// Why a net joins a UPP pin to a UEM pin here.
const NET_EV: Ev = Ev::d(
    "survey:boards (the 6220's schematic: the UPP-UEM interface the UPP8M and UEMK boards share); survey:9500 (the \
     modem software's own self-tests name these loops: EAR_DATA, TX_IDP, TX_IQ_DP, AUX_DA, SIM_CLK, SIM_IO_CTRL, \
     SLEEP_X, SLEEPCLK_FREQ, MBUS_RX_TX) [C:fw]",
);

/// A net of `kind` from a UPP pin to a pin of the node's UEM.
const fn net(kind: NetRole, upp: &'static str, uem: &'static str) -> Link {
    Link {
        kind: LinkKind::Net(kind),
        a: Endpoint::Soc(upp),
        b: Endpoint::Companion(0, uem),
        ev: NET_EV,
    }
}

/// The nets the power-up self-tests close, the last two MBUS's.
static SELFTEST_NETS: [Link; 15] = [
    net(NetRole::Signal, "EARDATA", "EARDATA"),
    net(NetRole::Signal, "MICDATA", "MICDATA"),
    net(NetRole::Signal, "TXID", "TXID"),
    net(NetRole::Signal, "RXID", "RXID"),
    net(NetRole::Signal, "TXQD", "TXQD"),
    net(NetRole::Signal, "RXQD", "RXQD"),
    net(NetRole::Signal, "AUXDA", "AUXD"),
    net(NetRole::Signal, "UEMINT", "UEMINT"),
    net(NetRole::Signal, "SLEEPX", "SLEEPX"),
    net(NetRole::Signal, "SLEEPCLK", "SLEEPCLK"),
    net(NetRole::Signal, "GENIO29", "SIMCLKI"),
    net(NetRole::Signal, "GENIO31", "SIMIODAI"),
    net(NetRole::Signal, "GENIO30", "SIMIOCTRL"),
    net(NetRole::MbusTx, "MBUSTX", "MBUSTX"),
    net(NetRole::MbusRx, "MBUSRX", "MBUSRX"),
];

/// The modem node: UPP8M v3.5 LF (173-ball) with UEMK_EDGE LF, the "RH-20 chipset pair" in die family and companion
/// model (the registered 173-ball die; the companion's lead-free respin). It has no display and only the power key:
/// "radio, SIM, power key, charging, FBUS/MBUS, master reset and power logic" (the folder's silicon.family).
pub static CMT: Node = Node {
    id: "cmt",
    silicon: &UPP8M_V3_5_PBGA173,
    companions: &[Companion {
        part: &uem::UEMK_EDGE_LF,
        setup: CompanionSetup::Uem(&CMT_UEM_SETUP),
    }],
    parts: &[&D3000, &N7500, &N2070],
    links: &SELFTEST_NETS,
    lights: &[],
};

// --- the APE --------------------------------------------------------------------------------------------------------

/// D5000, the DiskOnChip ("a boot device and mass memory"), on EMIFS chip select 0, shared with the WLAN chip.
static D5000: Part = Part {
    refdes: Fact::c("D5000", ROW),
    fit: Fitment::One(PartRef::Nand(&omap1::MDOC_4347077)),
    attach: &[Attach::Omap1(Omap1Point::DiskOnChip {
        cs: Fact::s(
            0,
            folder!(
                "memory.nand_combo: 'on EMIFS chip select 0, the boot device' [W] (arch-review2:P3 row 5); 'on the \
                 OMAP's EMIFS flash interface, which it shares with the WLAN chip' [C:fw]"
            ),
        ),
        irq_gpio: Fact::c(
            9,
            "survey:9500 (the software, 05.22: its DiskOnChip.dll binds GPIO 9's interrupt) [C:fw]",
        ),
    })],
    ev: Ev::c("survey:boards (9500 RA-2, D5000); prior:work (on EMIFS)"),
};

/// D5080, the SDRAM, on EMIFF.
static D5080: Part = Part {
    refdes: Fact::c("D5080", ROW),
    fit: Fitment::One(PartRef::Mem(&omap1::SDRAM_4347183)),
    attach: &[Attach::Omap1(Omap1Point::Emiff)],
    ev: Ev::c("survey:boards (9500 RA-2, D5080); prior:work (64 MB SDRAM on EMIFF)"),
};

/// I013, the PDA display, on the OMAP's LCD controller: the APE's main display.
static I013: Part = Part {
    refdes: Fact::c("I013", ROW),
    fit: Fitment::One(PartRef::Panel(&omap1::PDA_LCD_4850839)),
    attach: &[Attach::Omap1(Omap1Point::Lcd)],
    ev: Ev::c(folder!(
        "parts.display: 'PDA: S80L 640x200 ... on the OMAP1510's 16-bit synchronous LCD interface (RGB 5-6-5, \
         PCLK/HSYNC/VSYNC/DE) + uWire CS3 for commands (3-wire 9-bit), reset GPIO13' (the baseband chapter pp. 14-16, \
         38-43); survey:boards (I013)"
    )),
};

/// I006, the cover display ("CMT display"), on the OMAP's uWire chip select 0: written, never read back.
static I006: Part = Part {
    refdes: Fact::c("I006", ROW),
    fit: Fitment::One(PartRef::Panel(&omap1::CMT_LCD_4850827)),
    attach: &[Attach::Omap1(Omap1Point::UwireLcd {
        cs: Fact::c(
            0,
            folder!(
                "parts.display: 'a 9-bit serial interface on the OMAP's uWire CS0 through one-way level shifters \
                 (write only)' (the baseband chapter pp. 14-16)"
            ),
        ),
        reset_gpio: Fact::c(12, folder!("parts.display: the cover display's 'reset GPIO12'")),
        view: Fact::Unknown("which of the controller's 132 x 132 cells the 128 x 128 glass shows is not read"),
    })],
    ev: Ev::c(folder!(
        "parts.display: 'two, both on the APE ... Cover (\"CMT display\"): 128x128 ... module 4850827' (the baseband \
         chapter pp. 14-16, 38-43); survey:boards (I006)"
    )),
};

/// N4100, the stereo codec, on the OMAP's I²C and McBSP1; McBSP3 gives it its master clock.
static N4100: Part = Part {
    refdes: Fact::c("N4100", ROW),
    fit: Fitment::One(PartRef::Codec(&audio::TLV320AIC23B)),
    attach: &[Attach::Omap1(Omap1Point::Codec {
        address: Fact::c(
            0x1A,
            "survey:9500 (the software, 05.22: its Aic23.ldd asks Ei2c.dll for address 0x1A, the chip's with its CS \
             pin low) [C:fw]; doc:TI TLV320AIC23B data manual (SLWS106H) §3.1.2",
        ),
    })],
    ev: Ev::c(folder!(
        "parts.audio: 'audio DAC TLV320AIC23B (the parts list's N4100 ...) on McBSP1 (I2S) + I2C, master clock from \
         McBSP3'"
    )),
};

/// The application-engine node: HELEN V1 OMAP1510. The documents name no PMIC for it ("PURX and SleepClk come from the
/// CMT"; its rails are discrete regulators), so it lists no companion; the type cannot tell that from "none read".
pub static APE: Node = Node {
    id: "ape",
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[&D5000, &D5080, &I013, &I006, &N4100],
    links: &[],
    lights: &[],
};

// --- the board -------------------------------------------------------------------------------------------------------

/// One of XBUS's lines, driven at `a` and read at `b`.
const fn line(kind: LinkKind, a: (&'static Node, &'static str), b: (&'static Node, &'static str)) -> Link {
    Link {
        kind,
        a: Endpoint::Node(a.0, a.1),
        b: Endpoint::Node(b.0, b.1),
        ev: XBUS_LINES,
    }
}

/// Which pins XBUS's lines use: the documents count them, the two sides' drivers name them.
const XBUS_LINES: Ev = Ev::c(
    "survey:9500 (the modem software's xbus_drv.c, V 4.55.01: GenIO 21 low while its DMA waits for bytes, GenIO 18 on \
     GenIO interrupt line 3 at either edge, UIF port 1's line 1 pulsed high before a message, its line 3's rise the \
     wake-up; GenIO 19 and 20 are the UART's own; the application engine's XbusDma.pdd: GPIO8 pulsed low before a \
     message, MPUIO3's rise the wake-up, UART2's CTS in its modem status) [C:fw]",
);

/// The board links between the two nodes, in the order a machine builds them.
static BOARD_LINKS: [Link; 7] = [
    // XBUS: the CMT's LPRF UART (Bluetooth's on phones) to the APE's UART2, through a 1.8 V -> 2.8 V level shifter
    Link {
        kind: LinkKind::Xbus {
            baud: Fact::c(
                1_000_000,
                "survey:9500 (both drivers' divisors: the modem's 1.625 of 26 MHz over 16 (xbus_drv.c, V 4.55.01), the \
                 application engine's 3 of 48 MHz over 16 (XbusDma.pdd, 05.22)) [C:fw]",
            ),
        },
        a: Endpoint::Node(&CMT, "LPRF UART"),
        b: Endpoint::Node(&APE, "UART2"),
        ev: Ev::c(LINKS),
    },
    // its flow lines, each a request to send at the other side's clear to send, and its two wake lines
    line(LinkKind::Rts, (&CMT, "GENIO21"), (&APE, "UART2.CTS")),
    line(LinkKind::Rts, (&APE, "UART2.RTS"), (&CMT, "GENIO18")),
    line(LinkKind::Wake, (&CMT, "GENIO41"), (&APE, "MPUIO3")),
    line(LinkKind::Wake, (&APE, "GPIO8"), (&CMT, "GENIO43")),
    // XABUS: PCM audio, the UPP's DSPSIO to the OMAP's MCSI_2
    Link {
        kind: LinkKind::Xabus,
        a: Endpoint::Node(&CMT, "DSPSIO"),
        b: Endpoint::Node(&APE, "MCSI_2"),
        ev: Ev::c(LINKS),
    },
    // PURX, from the CMT's UEM, reaching the APE about 130 ms late
    Link {
        kind: LinkKind::NetDelay {
            ns: Fact::c(
                130_000_000,
                "prior:work: 'PURX to the APE delayed ≈130 ms' -- about 130 ms",
            ),
        },
        a: Endpoint::Node(&CMT, "PURX"),
        b: Endpoint::Node(&APE, "PURX"),
        ev: Ev::c(LINKS),
    },
];

/// The CMT's 26 MHz VCTCXO, G7501 (4510417): the reference, one period one public step.
static VCTCXO: Clock = Clock {
    id: "vctcxo",
    role: ClockRole::Reference,
    hz: Fact::c(
        26_000_000,
        "survey:boards (9500 RA-2: G7501 VCTCXO 26MHZ +-3PPM GSM 4510417)",
    ),
    source: ClockSource::Crystal,
};

/// The sleep clock: the 32 kHz of the CMT's UEM, which reaches the APE too.
static SLEEPCLK: Clock = Clock {
    id: "sleepclk",
    role: ClockRole::Sleep,
    hz: Fact::c(
        32_768,
        folder!(
            "silicon.clocks: '32.768 kHz crystal B2200 on the UEM ... the sleep clock level-shifted from the UEM' into \
             the APE, through one of the UEM's IR level shifters (silicon.pmic); prior:work"
        ),
    ),
    source: ClockSource::Node(&CMT),
};

/// CBUS at 1 MHz, divided from the system clock by the UIF's CBUS master.
static CBUS: Clock = Clock {
    id: "cbus",
    role: ClockRole::Bus(BusKind::Cbus),
    hz: Fact::d(
        1_000_000,
        "survey:boards (the UPP8M boards' system module manuals: 'CBUSCLK 1MHz')",
    ),
    source: ClockSource::Derived(&VCTCXO),
};

/// The clock graph. The APE's own 12 MHz crystal, B4800 (4510423) into the OMAP's CLKM, is read (the folder's
/// silicon.clocks) but not written: a node's own reference is none of `ClockRole`'s.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::s(
        2_340_000_000,
        "design:architecture's UPP base for the CMT; the APE's clocks are rational domains of it until its PLLs are \
         read [D]",
    ),
    clocks: &[&VCTCXO, &CBUS, &SLEEPCLK],
};

/// The modem's NOR, laid from the modem's DCT-4 image.
pub static CMT_NOR: MediaSlot = MediaSlot {
    name: "nor",
    node: &CMT,
    kind: MediaKind::Parts(&[&D3000]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: Ev::c(
        "prior:work: the baseband is an ordinary DCT-4 A2 image (DCT4Crypt, 'MX/ORCA ALGORITHM', flash base \
         0x01000000; prior:work)",
    ),
};

/// The DiskOnChip (`ape.mdoc`), laid from the APE's image set; the APE boots from it.
pub static APE_MDOC: MediaSlot = MediaSlot {
    name: "mdoc",
    node: &APE,
    kind: MediaKind::Parts(&[&D5000]),
    source: MediaSource::Build(ImageRole::Ape),
    ev: Ev::c(
        "prior:work: the APE images are 0x28 partition records -- the EKA1 core ROM, ROFS/ROFx, FAT16 user \
         disks, boot loaders -- on the DiskOnChip, 'a boot device and mass memory' (prior:work)",
    ),
};

/// The MMC card, hot-swapped in X5200 on the OMAP1510's MMC interface.
pub static APE_MMC: MediaSlot = MediaSlot {
    name: "mmc",
    node: &APE,
    kind: MediaKind::Card {
        at: Attach::Omap1(Omap1Point::Mmc {
            host: Fact::Unknown(
                "the folder names the OMAP1510's MMC interface, not which host: TI's manuals of the die are not read",
            ),
        }),
    },
    source: MediaSource::Handset,
    ev: Ev::c(folder!(
        "memory.card: 'MMC with hot swap, on the APE: the OMAP1510's MMC interface (MMC spec 3.1) at 3 V from an \
         LP3985 3.0 V regulator; connector X5200' (the baseband chapter pp. 15, 27-28)"
    )),
};

/// The media slots, the CMT's first.
pub static MEDIA: [&MediaSlot; 3] = [&CMT_NOR, &APE_MDOC, &APE_MMC];

/// SB-018 v3, which bounds this board from above.
const SB_018: Ev = Ev::c(
    "survey:boards (SB-018 v3, 26.10.06: HWID 6004 fits UEMKEdge 4377029 or UEMC v4.4 4376401, \
     each with UPP8M v3.5 4371105; HWID 6600 fits UEMC v4.4 with UPP8M v4.2 4377011 or v3.5; the R2701 pull-up on SIM \
     I/O only with UEMKEdge)",
);

// --- the keys and connectors on the modem ----------------------------------------------------------------------------

/// An input of the modem's power chip named as a key.
macro_rules! input {
    ($name:literal, $function:ident, $input:ident, $cell:literal) => {
        Key {
            name: $name,
            functions: &[KeyFunction::$function],
            wires: &[("cmt", KeyWire::Pmic(PmicInput::$input))],
            ev: Ev::c(folder!($cell)),
        }
    };
}

/// The keys on the modem: the power key, the charger, a headset and its button, and the SIM card out of its holder. A
/// key's index is its id in replay logs.
static KEYPAD: Keypad = Keypad {
    keys: &[
        input!(
            "power",
            Power,
            Pwronx,
            "parts.keypad: 'power key on the UEM's PWRONX (CMT)' (the baseband chapter p. 36)"
        ),
        input!(
            "charger",
            Charger,
            Charger,
            "parts.battery: '2-wire charging' (the baseband chapter p. 30); silicon.pmic: the UEM's charger"
        ),
        input!(
            "headset",
            Headset,
            Headset,
            "parts.connector: 'Pop-Port: ... ACI' (the baseband chapter pp. 32-35); the modem's software has the \
             driver of that line (census:dct4), so it ends in the modem's UEM"
        ),
        input!(
            "hook",
            Hook,
            Hook,
            "parts.audio: the microphone for calls is the UEM's codec's (the baseband chapter pp. 12-14), whose \
             HOOKINT reads a headset's button on every phone with a UEM (survey:boards)"
        ),
        input!(
            "simout",
            SimOut,
            SimOut,
            "parts.battery: 'SIM 1.8/3 V on the CMT (UEM + UPP)' (the baseband chapter p. 10)"
        ),
    ],
    titles: &[],
    places: &[],
    nav: Fact::d(
        NavKey::Apart,
        "design:architecture: the modem has no key but the power key; the navigation keys are the application engine's, \
         and that node is absent",
    ),
    start_hold_ms: Keypad::START_HOLD_MS,
};

/// A line to a pin of the modem's power chip, its first companion.
const fn uem_line(line: &'static str, pin: UemPin, ev: Ev) -> ConnectorPoint {
    ConnectorPoint {
        line,
        node: "cmt",
        at: PointAt::Companion {
            index: 0,
            pin: CompanionPin::Uem(pin),
        },
        ev,
    }
}

/// A charger: the voltage on the UEM's VCHARIN.
static CHARGER: Accessory = Accessory {
    id: "charger",
    title: "Charger",
    kind: AccessoryKind::Pin(KeyFunction::Charger),
    drawn_lights: &[],
    ev: Ev::c(folder!(
        "parts.battery: '2-wire charging (3-wire chargers accepted)' (the baseband chapter p. 30)"
    )),
};

/// A headset that does not identify itself: it pulls the accessory line to about 0 V.
static HEADSET: Accessory = Accessory {
    id: "headset",
    title: "Headset",
    kind: AccessoryKind::Pin(KeyFunction::Headset),
    drawn_lights: &[],
    ev: Ev::d(folder!(
        "parts.connector: 'Pop-Port: ... 4-wire stereo audio, ... ACI' (the baseband chapter pp. 32-35) [C:fw]; \
         survey:boards (an accessory that does not identify itself pulls the line to about 0 V)"
    )),
};

/// The SIM card in its holder: the `simout` key released.
static SIM_CARD: Accessory = Accessory {
    id: "sim-card",
    title: "SIM card",
    kind: AccessoryKind::Pin(KeyFunction::SimOut),
    drawn_lights: &[],
    ev: Ev::c(folder!(
        "parts.battery: 'SIM 1.8/3 V on the CMT (UEM + UPP)' (the baseband chapter p. 10)"
    )),
};

/// Why the charging contacts of both connectors end in the UEM's charger input.
const CHARGE: &str = folder!(
    "parts.connector: 'Pop-Port: charging, ... 3.5 mm DC plug' (the baseband chapter pp. 30-35) [C:fw], into the UEM's \
     charger input"
);

/// The connectors on the modem, in a frontend's order. The Pop-Port's USB lines are not written: they end in the
/// application engine, as its stereo audio does.
static CONNECTORS: [Connector; 3] = [
    Connector {
        id: "charger-jack",
        kind: ConnectorKind::DcJack,
        points: &[uem_line("VCHAR", UemPin::Vchar, Ev::d(CHARGE))],
        options: &[&CHARGER],
        default: None,
        ev: Ev::c(folder!(
            "parts.connector: '3.5 mm DC plug' (the baseband chapter p. 32)"
        )),
    },
    Connector {
        id: "pop-port",
        kind: ConnectorKind::PopPort,
        points: &[
            uem_line("CHARGE", UemPin::Vchar, Ev::d(CHARGE)),
            uem_line(
                "ACI",
                UemPin::HeadInt,
                Ev::d(folder!(
                    "parts.connector: 'Pop-Port: ... ACI' (the baseband chapter pp. 32-35) [C:fw]; the modem's \
                     software has the driver of that line (census:dct4), the UEM's HEADINT on every phone with one \
                     (survey:boards)"
                )),
            ),
        ],
        options: &[&HEADSET],
        default: None,
        ev: Ev::c(folder!("parts.connector: 'Pop-Port' (the baseband chapter pp. 32-35)")),
    },
    Connector {
        id: "sim",
        kind: ConnectorKind::SimHolder,
        points: &[uem_line(
            "SIMCardDet",
            UemPin::SimCardDet,
            Ev::s(
                "survey:content (the SIM: card detect, derived from the BSI line on the UEM family's boards); this \
                 board's line is not read",
            ),
        )],
        options: &[&SIM_CARD],
        default: Some(&SIM_CARD),
        ev: Ev::c(folder!(
            "parts.battery: 'SIM 1.8/3 V on the CMT (UEM + UPP)' (the baseband chapter p. 10)"
        )),
    },
];

/// The three bands.
const BANDS: Fact<&[Band]> = Fact::d(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: 'GSM 900 / 1800 / 1900' (the general chapter pp. 5-6) [C:fw], the lowest taken as EGSM's"),
);

/// The parts list's board: HWIDs below 6004.
pub static RA2_R1: Board = Board {
    id: "ra2-r1",
    title: "Nokia 9500 Communicator (RA-2), the boards before HWID 6004",
    hwid: Fact::Unknown(
        "the parts list's HWID is not read; SB-018 v3 changes the chipset from HWID 6004, so this board's are below it",
    ),
    nodes: &[&CMT, &APE],
    links: &BOARD_LINKS,
    clocks: &CLOCKS,
    bands: BANDS,
    step_node: &CMT,
    ui_node: &APE,
    keys: &KEYPAD,
    battery: Some(&power::BP5L_1300MAH),
    draw_ma: Fact::s(
        15,
        "survey:boards (the UPP boards' stand-in for an idle phone's draw; nothing measures it)",
    ),
    legality: &[],
    bulletins: &[SB_018],
    connectors: &CONNECTORS,
};

/// RA-2, the Nokia 9500 Communicator: its first board, registered under the catalogue's feature `upp-omap1`.
pub static PRODUCT: Product = Product {
    designator: "RA-2",
    names: &["Nokia 9500 Communicator"],
    label: Fact::c("DCT4", folder!("identity.label (its statements' label token)")),
    parent: None,
    aliases: &[],
    boards: &[&RA2_R1],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RA-2",
        }],
        boards: &[&RA2_R1],
        package: None,
        landmarks: None,
        landmarks_path: None,
        absent: &["ape"],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(folder!(
            "builds.yaml: its eight modem images spell RA-2; the modem's DSP runs its own code (design:architecture), \
             and the application engine is absent, as no crate models its die"
        )),
    }],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs, RadioSystem::Egprs],
        folder!("identity.radio: 'GPRS multislot class 10 class B, EGPRS class 10' (the general chapter pp. 5-6)"),
    ),
    abilities: Abilities::unread("the application engine's software gives them, and that node is absent"),
    legality: &[],
};
