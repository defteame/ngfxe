// SPDX-License-Identifier: MPL-2.0

//! RM-12 (Nokia 7710): one board of two nodes, on the 9500's base, and the pairing its modem's builds run under.
//!
//! The modem ([`CMT`]) is a UPP8M v3.5 with its UEMK_EDGE, its NOR, its RF die, a current gauge and the FM radio's
//! tuner. The application engine ([`APE`]) is an OMAP1510 with SDRAM, a DiskOnChip and a card. The two are joined as on
//! the 9500: XBUS (a UART), its two wake lines, XABUS (PCM), the modem's PURX about 130 ms late, and the modem's sleep
//! clock; and by the radio's left and right, from the tuner to the engine's codec.
//!
//! What a person faces is all the application engine's: one display of 640 × 320 on the LCD controller, whose commands
//! go over the uWire's chip select 3, a touch film over it with its controller on chip select 0, and thirteen keys on
//! the keyboard matrix (`keypad`). The power key, the vibra, the SIM card, the charger and the headset's line are the
//! modem's, and so is the light: its UEM's Dlight output enables the one driver behind the display's LEDs and the
//! keys'.
//!
//! Every fact here is from Nokia's documents or from the phone's own software (4.10.0 with its modem's V2.300): the
//! product catalog's folder `dct4/7710-rm12`, the service documents (`doc:rm12`) and ngfxe's reading of the images
//! (`survey:7710`). No unit was measured. This board is the parts list's (2004). By 2007 the spare parts have UPP8M
//! v4.2 or v4.3 beside v3.5, and the UEMC v4.4 in the UEMK_EDGE's place.
//!
//! **Borrowed for the modem**: no run or reading of this board gives the power chip's analogue levels or the RF die's
//! reset line. They are the 6220's, whose UPP8M and UEMK generation the modem has \[S, D\].
//!
//! **Not written**:
//! - Its boards with the later chips.
//! - The Bluetooth chip's voice link (the engine's MCSI1) and the switch of its 12 MHz, GPIO 0.
//! - The engine's 12 MHz crystal, read but with no role to write it in (a node's own reference is none of `ClockRole`'s).
//! - Who listens to the engine's GPIO 4, which the loader drives high once the display has started: no sheet names it,
//!   and nothing in the running software drives or reads it \[C:fw: 4.10.0, every use of the GPIO block\].
//! - The vibra.

use ngfxe_desc::companion::uem::{
    AdcReading, ChargerLevels, HeadsetLevels, LightOutput, LightRouting, StatusBits, UemPin, UemSetup,
};
use ngfxe_desc::light::LightKind;
use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Accessory, AccessoryKind, Attach, Band, Board, BusKind, Clock, ClockGraph, ClockRole, ClockSource,
    Companion, CompanionPin, CompanionSetup, Connector, ConnectorKind, ConnectorPoint, DspDefaults, DspImpl, Endpoint,
    Ev, Fact, FirmwarePairing, Fitment, Hold, ImageIdentity, ImageRole, KeyFunction, LcdView, Link, LinkKind, NetRole,
    Node, Part, PartRef, PenPace, PointAt, Pose, PoseLight, Product, RadioSystem, TouchFilm,
};
use ngfxe_parts::upp::UPP8M_V3_5_LF;
use ngfxe_parts::{audio, camera, fm, nor, omap1, power, rf, uem, usb, wireless};

/// A citation of this product's catalog folder at the cell `$cell`.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/7710-rm12, ", $cell)
    };
}

/// The parts list, page `$page`.
macro_rules! parts_list {
    ($page:literal) => {
        concat!("doc:rm12/Iss1/02-rm-12-partslist p. ", $page)
    };
}

/// The runs that opened its browser.
const BROWSER: &str = "survey:7710: 04.10.0's Web program on the network's GPRS cell: the operator's home page, asked of \
                       its HTTP proxy [C:run]";

mod build;
mod content;
mod first_start;
mod first_use;
mod keypad;
mod profile;

pub use build::{EURO_1, V2_300};

// --- the modem ------------------------------------------------------------------------------------------------------

/// D3000, the modem's NOR, on the UPP's chip select 0.
static D3000: Part = Part {
    refdes: Fact::c("D3000", parts_list!("17")),
    fit: Fitment::One(PartRef::Mem(&nor::NOR_S29NS032J)),
    attach: &[Attach::Upp(UppPoint::FlashCs0)],
    ev: Ev::c("doc:rm12/Schematics_4.0 p. 5"),
};

/// N7300, the HELGO86G on the UPP's RF control bus, its reset line the family's GenIO 6. The parts list and the spare
/// parts have a HELGO86G; the schematics print HELGO85G.
static N7300: Part = Part {
    refdes: Fact::c("N7300", parts_list!("21")),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO86G_4380053)),
    attach: &[Attach::Upp(UppPoint::RfBus {
        reset_genio: Fact::s(6, RESET_LINE),
        reset_active_high: Fact::s(true, RESET_LINE),
    })],
    ev: Ev::c(folder!(
        "silicon.rf: 'RFBus Data/Clk/Ena1 plus Reset from the UPP to the Helgo' (doc:rm12/Iss1/\
         06-rm-12-troubleshooting p. 34)"
    )),
};

/// Why the RF die's reset line is GenIO 6.
const RESET_LINE: &str = "survey:dsp (GenIO 6 on every other GSM UPP8M board, high to reset); doc:rm12/Schematics_4.0 \
                          p. 13 (the RF sheet takes GenIO 5, 6, 7 and 9, and does not say which is the reset)";

/// N2070, ZOCUS-C, the battery-current gauge on the UEM's CBUS lines.
static N2070: Part = Part {
    refdes: Fact::c("N2070", parts_list!("20")),
    fit: Fitment::One(PartRef::CurrentGauge(&power::ZOCUS_C_4341705)),
    attach: &[Attach::Upp(UppPoint::Gauge {
        device: Fact::c(
            4,
            "survey:7710 (the modem software, V2.300: its gauge accessors address CBUS device 4, `0x011A15DC`, \
             `0x011A1654`) [C:fw]",
        ),
        id: Fact::s(
            0x0400,
            "survey:7710 (the modem's self-test ST_CURRENT_GAUGE_IF_TEST, `0x01191EFA`, passes on 4 in bits 11 to 8 \
             [C:fw]; the other bits, which nothing tests, read 0)",
        ),
    })],
    ev: Ev::c(folder!(
        "silicon.companions: 'N2070 LM3820 (\"ZOCUS\") current gauge on CBUS (CBusClk, CBusEnX, CBusDa), read by CMT \
         SW' (doc:rm12/Iss1/07-rm-12-sysmod p. 13)"
    )),
};

/// N6100, the FM radio's tuner in 3-wire mode on the other UPP phones' lines, its 32 kHz reference on GenIO 24. Its left
/// and right go to the application engine's codec, not to the modem.
static N6100: Part = Part {
    refdes: Fact::c("N6100", parts_list!("21")),
    fit: Fitment::One(PartRef::Fm(&fm::TEA5767HN)),
    attach: &[Attach::Upp(UppPoint::Genio3Wire {
        wr: Fact::c(8, "doc:rm12/Schematics_4.0 p. 9 (FMWrEn)"),
        clk: Fact::c(11, "doc:rm12/Schematics_4.0 p. 9 (FMCtrlClk)"),
        data: Fact::c(12, "doc:rm12/Schematics_4.0 p. 9 (FMCtrlDa)"),
    })],
    ev: Ev::c(folder!(
        "parts.fm: 'controlled from the CMT: 3-wire bus on UPP GENIO lines' (doc:rm12/Iss1/07-rm-12-sysmod p. 8)"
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

/// The board's setup of the modem's UEMK_EDGE: its light output read, its levels borrowed ([`LEVELS`]).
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
    lights: Fact::c(
        LightRouting {
            display: LightOutput::Dlight,
            keypad: LightOutput::Dlight,
        },
        folder!(
            "parts.lights: 'one LED supply for display backlight and key LEDs ... enabled by the UEM \"Dlight\" output' \
             (doc:rm12/Iss1/07-rm-12-sysmod p. 14; doc:rm12/Schematics_4.0 p. 10)"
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
    "survey:boards (the 6220's schematic: the UPP-UEM interface the UPP8M and UEMK boards share); survey:7710 (the \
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

/// The modem: UPP8M v3.5 LF (144 balls) with UEMK_EDGE LF. It has no display and only the power key.
pub static CMT: Node = Node {
    id: "cmt",
    silicon: &UPP8M_V3_5_LF,
    companions: &[Companion {
        part: &uem::UEMK_EDGE_LF,
        setup: CompanionSetup::Uem(&CMT_UEM_SETUP),
    }],
    parts: &[&D3000, &N7300, &N2070, &N6100],
    links: &SELFTEST_NETS,
    lights: &[],
};

// --- the application engine -----------------------------------------------------------------------------------------

/// D5000, the DiskOnChip ("boot device and mass memory"), alone on EMIFS chip select 0. Its interrupt output reaches no
/// pin of the engine: the sheet draws no net for it, and the software's driver binds no interrupt and touches no GPIO.
static D5000: Part = Part {
    refdes: Fact::c("D5000", parts_list!("17")),
    fit: Fitment::One(PartRef::Nand(&omap1::MDOC_4347397)),
    attach: &[Attach::Omap1(Omap1Point::DiskOnChip {
        cs: Fact::c(0, "doc:rm12/Schematics_4.0 p. 7 (the sheet's label CS0)"),
        irq_gpio: None,
    })],
    ev: Ev::c(
        "doc:rm12/Schematics_4.0 p. 7 (no net from its IRQ output); survey:7710 (the software, 4.10.0: its \
         DiskOnChip.dll) [C:fw]",
    ),
};

/// D5080, the SDRAM, on EMIFF.
static D5080: Part = Part {
    refdes: Fact::c("D5080", parts_list!("17")),
    fit: Fitment::One(PartRef::Mem(&omap1::SDRAM_4347183)),
    attach: &[Attach::Omap1(Omap1Point::Emiff)],
    ev: Ev::c("doc:rm12/Iss1/07-rm-12-sysmod p. 8 (64 Mbyte on EMIFF)"),
};

/// The display module, on the OMAP's LCD controller.
static LCD: Part = Part {
    refdes: Fact::Unknown(
        "the parts list names the module among the phone's assemblies, without a position of its own",
    ),
    fit: Fitment::One(PartRef::Panel(&omap1::LCD_4850371)),
    attach: &[Attach::Omap1(Omap1Point::Lcd {
        view: Fact::c(
            LcdView {
                org_row: 0,
                org_col: 0,
                rows: 320,
                cols: 640,
            },
            "doc:rm12/Iss1/06-rm-12-troubleshooting p. 67; survey:7710 (the software, 4.10.0: its Videodriver.dll sets \
             the controller to as many lines and pixels) [C:fw]",
        ),
        cs: Fact::c(
            3,
            "doc:rm12/Schematics_4.0 p. 7, 10 (WIRE_nSCS3, 'Control interface for displays')",
        ),
        reset_gpio: Fact::c(
            13,
            "survey:7710 (the software, 4.10.0: the driver's reset pulse is on GPIO 13, a constant 0x2000 at the \
             GPIO block) [C:fw]; doc:rm12/Schematics_4.0 p. 10 (the net's name, APE_GPIO13)",
        ),
    })],
    ev: Ev::c(folder!(
        "parts.display: 'the OMAP1510 LCD controller ... to the 30-pin connector X4423' (doc:rm12/Iss1/\
         07-rm-12-sysmod p. 18; doc:rm12/Schematics_4.0 p. 7, 10)"
    )),
};

/// N4400, the touch screen's controller, on the uWire's chip select 0, its pen output on MPUIO 4. Where the display lies
/// on the film is worked out from the calibration the software starts with, before a person makes one of their own.
static N4400: Part = Part {
    refdes: Fact::c("N4400", parts_list!("21")),
    fit: Fitment::One(PartRef::TouchController(&omap1::TSC2046_4346197)),
    attach: &[Attach::Omap1(Omap1Point::Touch {
        cs: Fact::c(0, "doc:rm12/Schematics_4.0 p. 10 (WIRE_nSCS0)"),
        irq_mpuio: Fact::c(
            4,
            "doc:rm12/Schematics_4.0 p. 10 (PENIRQ on ARMIO 4); survey:7710 (the software, 4.10.0: exyin.dll takes \
             MPUIO 4's falling edge) [C:fw]",
        ),
        film: Fact::d(
            TouchFilm {
                left: 206,
                right: 3865,
                top: 354,
                bottom: 3759,
            },
            "survey:7710 (the software, 4.10.0: the calibration exyin.dll starts with, solved for the display's edges) \
             [C:fw]",
        ),
        pace: Fact::d(
            PenPace {
                place_ms: 10,
                step: 90,
                stand_ms: 30,
                lifted_ms: 20,
            },
            "survey:7710 (the software, 4.10.0: exyin.dll measures again 10 ms after it has measured, and keeps a move of \
             more than 429 of the display's pixels across or 199 down to itself, between whose two measurements up to \
             two places fall; it tells a move one measurement late, and takes a first touch from two in a row; the \
             next touch it takes at once, so that pause is a margin) [C:fw]",
        ),
    })],
    ev: Ev::c(folder!(
        "parts.unusual: 'touch screen on the APE: 4-wire resistive panel, controller N4400' (doc:rm12/Iss1/\
         07-rm-12-sysmod p. 19)"
    )),
};

/// N4100, the stereo codec, on the OMAP's I²C and McBSP1. The FM radio plays into its line inputs, the modem's calls
/// into its microphone input.
static N4100: Part = Part {
    refdes: Fact::c("N4100", parts_list!("20")),
    fit: Fitment::One(PartRef::Codec(&audio::TLV320AIC23B)),
    attach: &[Attach::Omap1(Omap1Point::Codec {
        address: Fact::c(
            0x1A,
            "survey:7710 (the software, 4.10.0: its codec driver asks for address 0x1A, the chip's with its CS pin low) \
             [C:fw]; doc:TI TLV320AIC23B data manual (SLWS106H) §3.1.2",
        ),
    })],
    ev: Ev::c(folder!(
        "parts.audio: N4100, listed as 'ANALOG SN0404109ZQER'; 'the text and the schematic call it Texas Instruments \
         TLV320AIC23B'"
    )),
};

/// N2100, the LM4855 behind the codec, its words from McBSP2. The codec's left headphone output is on the loudspeaker's
/// input, its line outputs on the pair that goes to the Pop-Port \[C:doc: the schematics 4.0, p. 8\]. Last in the
/// engine's parts: the machine digest has nothing of it ([`Part::unseen`]).
static N2100: Part = Part {
    refdes: Fact::c("N2100", parts_list!("20")),
    fit: Fitment::One(PartRef::Amplifier(&audio::LM4855)),
    attach: &[Attach::Omap1(Omap1Point::Amplifier {
        port: Fact::c(
            2,
            folder!(
                "parts.audio: 'mode and gain over a 3-wire SPI bus = OMAP McBSP2' (doc:rm12/Iss1/07-rm-12-sysmod p. 15)"
            ),
        ),
    })],
    ev: Ev::c(folder!(
        "parts.audio: 'APE: N2100 AF amplifier LM4855ITLX: SPKRout -> IHF speaker B2120, LOut/ROut -> Pop-Port \
         (stereo), supply VBAT' (doc:rm12/Schematics_4.0 p. 8)"
    )),
};

/// N5200, the memory card's supply, 3.0 V at the socket X5200.
static N5200: Part = Part {
    refdes: Fact::c("N5200", parts_list!("21")),
    fit: Fitment::One(PartRef::MmcInterface(&power::LP3985_4341715)),
    attach: &[Attach::Omap1(Omap1Point::CardSupply {
        gpio: Fact::c(15, "doc:rm12/Iss1/07-rm-12-sysmod p. 13 (enabled by GPIO(15))"),
    })],
    ev: Ev::c(folder!(
        "memory.card: 'VMMC 3.0 V from N5200 enabled by GPIO(15), cut after about 5 s idle'"
    )),
};

/// Where the Pop-Port's USB lines go.
const USB: &str = "doc:rm12/Schematics_4.0 pp. 3, 7 (the Pop-Port X2021's pin 5, VBUS, to the input of N2001; its pins 6 \
                   and 7, D+ and D-, through R2003 to the OMAP's USB.DP and USB.DM); doc:rm12/Iss1/07-rm-12-sysmod \
                   p. 18 (full speed)";

/// N2001, the supply of the OMAP's USB pins, 3.3 V out of a cable's voltage: its enable input on ball P18, GPIO3.
static N2001: Part = Part {
    refdes: Fact::c("N2001", parts_list!("21")),
    fit: Fitment::One(PartRef::UsbSupply(&usb::LP2985A_4340663)),
    attach: &[Attach::Omap1(Omap1Point::UsbSupply {
        gpio: Fact::c(
            3,
            "doc:rm12/Schematics_4.0 pp. 3, 7 (ball P18, with R2004, 100 kOhm, to ground); run: 4.10.0's start raises \
             GPIO 3 and leaves it so",
        ),
    })],
    ev: Ev::c(USB),
};

/// N4423, the switch at the battery door, whose output is high while the door's magnet is at it: how the engine learns
/// that the card may go. The card itself has no detect line.
///
/// The schematics' note says the opposite, 0 V for a closed door. The switch's PRG input, which they draw at ground,
/// turns its output about.
static N4423: Part = Part {
    refdes: Fact::c("N4423", parts_list!("21")),
    fit: Fitment::One(PartRef::HallSwitch(&omap1::TLE4917)),
    attach: &[Attach::Omap1(Omap1Point::DoorSwitch {
        mpuio: Fact::c(
            7,
            "doc:rm12/Schematics_4.0 p. 7 (ball V10); survey:7710 (the software, 4.10.0: its bcs.dll reads MPUIO 7, \
             and its ECust.dll takes a card for present only while that is high) [C:fw]",
        ),
    })],
    ev: Ev::c(
        "doc:rm12/Iss1/06-rm-12-troubleshooting p. 72 (0 V at pin 3 with the battery cover removed, 2.78 V with the \
         magnet); doc:rm12/Schematics_4.0 p. 7 (R4449 to V28; PRG at ground)",
    ),
};

/// R4448, which pulls GPIO 11 up and is all the board has on that line: the software takes a low line for no card.
static R4448: Part = Part {
    refdes: Fact::c("R4448", parts_list!("24")),
    fit: Fitment::One(PartRef::Resistor(&omap1::RESISTOR_100K)),
    attach: &[Attach::Omap1(Omap1Point::PullUp {
        gpio: Fact::c(11, "doc:rm12/Schematics_4.0 p. 7"),
    })],
    ev: Ev::c(
        "doc:rm12/Schematics_4.0 p. 7 (GPIO11 to V28 through R4448); survey:7710 (the software, 4.10.0: its ECust.dll \
         takes a card for present only while GPIO 11 is high) [C:fw]",
    ),
};

/// The camera module, on a flex to the connector X4420. A converter (N4434, an STCCP27 without registers) puts its serial
/// pictures on the OMAP's camera interface, whose pins are its reset and its clock too, through the buffer D4405.
static CAMERA: Part = Part {
    refdes: Fact::Unknown("the parts list has the module's connector alone, X4420"),
    fit: Fitment::One(PartRef::CameraModule(&camera::TCM8112MD_4858067)),
    attach: &[Attach::Omap1(Omap1Point::Camera {
        address: Fact::c(
            0x3C,
            "survey:7710 (the software, 4.10.0: its campdd.pdd talks to address 0x3C) [C:fw]",
        ),
        identity: None,
        supplies: Some(Fact::c(
            [12, 6],
            "doc:rm12/Iss1/07-rm-12-sysmod p. 13 (V25_CAM from N4203 by GPIO(12), V15_CAM from N4204 by GPIO(6)); \
             survey:7710 (the software, 4.10.0: its campdd.pdd sets both, 12 first) [C:fw]",
        )),
    })],
    ev: Ev::c(folder!(
        "parts.camera: 'serial CCP out of the module ... -> N4434 CCP STCCP27 ... serial-to-parallel converter -> \
         OMAP1510 parallel camera port' (the baseband chapter p. 19; doc:rm12/Schematics_4.0 p. 11)"
    )),
};

/// Why the Bluetooth chip is on these lines.
const BLUETOOTH_LINES: &str = "doc:rm12/Schematics_4.0 pp. 7, 12 (APE_GPIO(1) to PIO4, APE_GPIO(2) to RESETB, PIO6 to \
                               ARMIO(11) 'Host wakeup for Bluetooth'); survey:7710 (the software, 4.10.0: its \
                               bc02_uart1.pdd drives them, UART1 with RTS and CTS) [C:fw]";

/// N6030, the Bluetooth chip, on the engine's UART1: GPIO 2 holds its reset, GPIO 1 wakes it, and it wakes the engine
/// on MPUIO11.
static N6030: Part = Part {
    refdes: Fact::c("N6030", parts_list!("21")),
    fit: Fitment::One(PartRef::Bluetooth(&wireless::BC313143A11)),
    attach: &[Attach::Omap1(Omap1Point::Bluetooth {
        uart: Fact::c(1, BLUETOOTH_LINES),
        reset_gpio: Fact::c(2, BLUETOOTH_LINES),
        wake_gpio: Fact::c(1, BLUETOOTH_LINES),
        host_wake_mpuio: Fact::c(11, BLUETOOTH_LINES),
    })],
    ev: Ev::c(folder!(
        "parts.bluetooth: 'on the APE: N6030 BC313143A11-RK-E4, TFBGA84 = CSR \"BC3\" single chip (radio, baseband, \
         MCU, on-chip ROM)'; 'host interface: OMAP UART1 (TX, RX, CTS, RTS // \"Bluetooth control interface\") + PCM \
         on OMAP MCSI1'"
    )),
};

/// The application engine: HELEN V1 OMAP1510. Its rails are discrete regulators the modem's UEM enables, so it lists no
/// companion.
pub static APE: Node = Node {
    id: "ape",
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[
        &D5000, &D5080, &LCD, &N4400, &N4100, &N5200, &N4423, &R4448, &CAMERA, &N6030, &N2001, &N2100,
    ],
    links: &[],
    lights: &[],
};

// --- the board ------------------------------------------------------------------------------------------------------

/// One of XBUS's lines, driven at `a` and read at `b`.
const fn line(kind: LinkKind, a: (&'static Node, &'static str), b: (&'static Node, &'static str)) -> Link {
    Link {
        kind,
        a: Endpoint::Node(a.0, a.1),
        b: Endpoint::Node(b.0, b.1),
        ev: XBUS_LINES,
    }
}

/// Which pins XBUS's lines use: the schematics colour them, the two sides' drivers give their directions.
const XBUS_LINES: Ev = Ev::c(
    "doc:rm12/Schematics_4.0 p. 5, 7 (GENIO 18 to 21 at UART2, the UPP's P11 and P13 at ARMIO 3 and GPIO 8); \
     survey:7710 (the modem software's xbus_drv.c, V2.300: UIF port 1's line 1 pulsed before a message, its line 3 the \
     wake-up; the application engine's xbusdma.pdd, 4.10.0: GPIO 8 pulsed low before a message, MPUIO 3's edge the \
     wake-up) [C:fw]",
);

/// Evidence for what joins the two nodes.
const LINKS: &str = folder!(
    "silicon.family: 'XBUS = main CMT<->APE channel', 'XABUS = synchronous serial bus for uncompressed PCM between the \
     DSPs', 'reset: UEM PURX -> N4800 -> MPU_nRESET' (doc:rm12/Iss1/07-rm-12-sysmod p. 9, 10, 15, 18)"
);

/// The board links between the two nodes, in the order a machine builds them.
static BOARD_LINKS: [Link; 9] = [
    // XBUS: the CMT's LPRF UART to the APE's UART2
    Link {
        kind: LinkKind::Xbus {
            baud: Fact::c(
                1_000_000,
                "survey:7710 (both drivers' divisors: the modem's 1.625 of 26 MHz over 16 (V2.300), the application \
                 engine's 3 of 48 MHz over 16 (4.10.0)) [C:fw]",
            ),
            start_ms: Some(crate::MODEM_START_MS),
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
    // PURX, from the CMT's UEM through N4800
    Link {
        kind: LinkKind::NetDelay {
            ns: Fact::c(
                130_000_000,
                "doc:rm12/Iss1/07-rm-12-sysmod p. 9, 10 (about 130 ms after PURX, 65 to 195 ms)",
            ),
        },
        a: Endpoint::Node(&CMT, "PURX"),
        b: Endpoint::Node(&APE, "PURX"),
        ev: Ev::c(LINKS),
    },
    // the radio's left and right, from the tuner N6100 to the codec N4100
    radio("VAFL", "LLINEIN"),
    radio("VAFR", "RLINEIN"),
];

/// One of the tuner's outputs at the codec's line input it plays into.
const fn radio(output: &'static str, input: &'static str) -> Link {
    Link {
        kind: LinkKind::Net(NetRole::Signal),
        a: Endpoint::Node(&CMT, output),
        b: Endpoint::Node(&APE, input),
        ev: Ev::c(folder!(
            "parts.audio: 'N4100 analogue inputs: ... LLINEIN/RLINEIN <- FM radio VAFL/VAFR' (doc:rm12/Schematics_4.0 \
             p. 8, 9)"
        )),
    }
}

/// The CMT's 26 MHz VCTCXO, G7200 (4510417): the reference, one period one public step.
static VCTCXO: Clock = Clock {
    id: "vctcxo",
    role: ClockRole::Reference,
    hz: Fact::c(26_000_000, parts_list!("17 (G7200, VCTCXO 26MHZ +-3PPM)")),
    source: ClockSource::Crystal,
};

/// The sleep clock: the 32 kHz of the CMT's UEM, which reaches the APE too.
static SLEEPCLK: Clock = Clock {
    id: "sleepclk",
    role: ClockRole::Sleep,
    hz: Fact::c(
        32_768,
        folder!(
            "silicon.family: 'sleep clock: UEM SleepClk 32.768 kHz -> UPP at 1.8 V, and through the UEM 1.8/2.8 V level \
             shifter (IRIF lines) -> OMAP CLK32K_IN' (doc:rm12/Iss1/07-rm-12-sysmod p. 7, 9)"
        ),
    ),
    source: ClockSource::Node(&CMT),
};

/// CBUS at 1 MHz, divided from the system clock by the UIF's CBUS master.
static CBUS: Clock = Clock {
    id: "cbus",
    role: ClockRole::Bus(BusKind::Cbus),
    hz: Fact::c(1_000_000, "doc:rm12/Iss1/07-rm-12-sysmod p. 9, 10 (CBUSClk 1 MHz)"),
    source: ClockSource::Derived(&VCTCXO),
};

/// The clock graph. The APE's own 12 MHz crystal, B4800, is read (the folder's silicon.clocks) but not written: a node's
/// own reference is none of `ClockRole`'s.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::s(
        2_340_000_000,
        "design:architecture's UPP base for the CMT; the APE's clocks are rational domains of it [D]",
    ),
    clocks: &[&VCTCXO, &CBUS, &SLEEPCLK],
};

/// The modem's NOR, laid from the modem's DCT-4 image.
pub static CMT_NOR: MediaSlot = MediaSlot {
    name: "nor",
    node: &CMT,
    kind: MediaKind::Parts(&[&D3000]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: Ev::c(folder!(
        "firmware.record: 'the cellular engine's is an ordinary DCT-4 MCU image'"
    )),
};

/// The DiskOnChip (`ape.nand`), laid from the APE's image set; the APE boots from it.
pub static APE_MDOC: MediaSlot = MediaSlot {
    name: "nand",
    node: &APE,
    kind: MediaKind::Parts(&[&D5000]),
    source: MediaSource::Build(ImageRole::Ape),
    ev: Ev::c(folder!(
        "firmware.record: 'APE: partition images for the MDOC, whose boot code is factory-programmed'"
    )),
};

/// The MMC card, in X5200 on the OMAP1510's MMC interface, one data line of it.
pub static APE_MMC: MediaSlot = MediaSlot {
    name: "mmc",
    node: &APE,
    kind: MediaKind::Card {
        at: Attach::Omap1(Omap1Point::Mmc {
            host: Fact::c(1, "doc:TI SPRU680 (the die has one MMC/SD host)"),
        }),
    },
    source: MediaSource::Handset,
    ev: Ev::c(folder!(
        "memory.card: 'MMC, on the APE: OMAP1510 MMC control block, three wires (MMC_CMD, MMC_CLK, MMC_DAT0 = 1-bit)' \
         (doc:rm12/Iss1/07-rm-12-sysmod p. 18)"
    )),
};

/// The media slots, the CMT's first.
pub static MEDIA: [&MediaSlot; 3] = [&CMT_NOR, &APE_MDOC, &APE_MMC];

// --- the connectors on the modem --------------------------------------------------------------------------------------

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

/// A line to the application engine's own USB pins.
const fn usb_line(line: &'static str) -> ConnectorPoint {
    ConnectorPoint {
        line,
        node: "ape",
        at: PointAt::Usb,
        ev: Ev::c(USB),
    }
}

/// A charger: the voltage on the UEM's VCHARIN.
static CHARGER: Accessory = Accessory {
    id: "charger",
    title: "Charger",
    kind: AccessoryKind::Pin(KeyFunction::Charger),
    drawn_lights: &[],
    ev: Ev::c(CHARGE),
};

/// A headset that does not identify itself: it pulls the accessory line to about 0 V.
static HEADSET: Accessory = Accessory {
    id: "headset",
    title: "Headset",
    kind: AccessoryKind::Pin(KeyFunction::Headset),
    drawn_lights: &[],
    ev: Ev::d(folder!(
        "parts.connector: 'HEADINT and HOOKINT to the UEM = CMT' (doc:rm12/Schematics_4.0 p. 3); survey:boards (an \
         accessory that does not identify itself pulls the line to about 0 V)"
    )),
};

/// The stereo headset sold for the phone (HDS-3), which names itself on the accessory line: class 1, type 1.
static STEREO_HEADSET: Accessory = Accessory {
    id: "stereo-headset",
    title: "Stereo headset",
    kind: AccessoryKind::Identified {
        class: 1,
        ty: 1,
        version: 1,
    },
    drawn_lights: &[],
    ev: Ev::c(
        "doc:rm12/Iss1/01-rm-12-gen p. 6 (the stereo headset HDS-3 among the phone's accessories); survey:7710 (the modem \
         software, V2.300: its accessory table's first row is 1.1 version 1, and its radio, told of class 1 type 1 at \
         `0x011DAA3E`, traces 'Tomahawk Stereo Headset connected') [C:fw]",
    ),
};

/// A USB cable to a PC: its voltage feeds the supply of the application engine's USB pins, its two data lines end in them.
static USB_CABLE: Accessory = Accessory {
    id: "usb-cable",
    title: "USB cable",
    kind: AccessoryKind::Pin(KeyFunction::UsbCable),
    drawn_lights: &[],
    ev: Ev::c(USB),
};

/// The SIM card in its holder: the `simout` key released.
static SIM_CARD: Accessory = Accessory {
    id: "sim-card",
    title: "SIM card",
    kind: AccessoryKind::Pin(KeyFunction::SimOut),
    drawn_lights: &[],
    ev: Ev::c(SIM),
};

/// Why the charging contacts of both connectors end in the UEM's charger input.
const CHARGE: &str = folder!(
    "parts.battery: 'charging: two-wire ... DC jack or Pop-Port charge pins, fuse F2020' (doc:rm12/Iss1/\
     07-rm-12-sysmod p. 10; doc:rm12/Schematics_4.0 p. 3)"
);

/// Whose the SIM card is, and how its going is seen.
const SIM: &str = folder!(
    "parts.battery: 'SIM on the CMT ... card detect derived from BSI', connector X2700 (doc:rm12/Iss1/\
     07-rm-12-sysmod p. 18; doc:rm12/Schematics_4.0 p. 4)"
);

/// The connectors, in a frontend's order: on the modem but for the Pop-Port's USB lines, which end in the application
/// engine. Its stereo audio does too, and is not written.
static CONNECTORS: [Connector; 3] = [
    Connector {
        id: "charger-jack",
        kind: ConnectorKind::DcJack,
        points: &[uem_line("VCHAR", UemPin::Vchar, Ev::c(CHARGE))],
        options: &[&CHARGER],
        default: None,
        ev: Ev::c(folder!("parts.connector: 'a 3.5 mm DC jack X2022'")),
    },
    Connector {
        id: "pop-port",
        kind: ConnectorKind::PopPort,
        points: &[
            uem_line("CHARGE", UemPin::Vchar, Ev::c(CHARGE)),
            uem_line(
                "ACI",
                UemPin::HeadInt,
                Ev::c(folder!(
                    "parts.connector: 'HEADINT and HOOKINT to the UEM = CMT' (doc:rm12/Schematics_4.0 p. 3)"
                )),
            ),
            ConnectorPoint {
                line: "VOUT",
                node: "cmt",
                at: PointAt::Pin { pin: 28 },
                ev: Ev::c(
                    "doc:rm12/Iss1/07-rm-12-sysmod p. 13 (N2000, 2.8 V for the Pop-Port, enabled by GENIO(28)); \
                     survey:7710 (the modem software, V2.300: its accessory driver sets GenIO 28 at `0x011BFAA0`) [C:fw]",
                ),
            },
            usb_line("VBUS"),
            usb_line("D+"),
            usb_line("D-"),
        ],
        options: &[&HEADSET, &STEREO_HEADSET, &USB_CABLE],
        default: None,
        ev: Ev::c(folder!(
            "parts.connector: 'Pop-Port system connector X2021 (14 pole)' (doc:rm12/Schematics_4.0 p. 3)"
        )),
    },
    Connector {
        id: "sim",
        kind: ConnectorKind::SimHolder,
        points: &[uem_line("SIMCardDet", UemPin::SimCardDet, Ev::c(SIM))],
        options: &[&SIM_CARD],
        default: Some(&SIM_CARD),
        ev: Ev::c(SIM),
    },
];

/// The three bands.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: 'EGSM 900 / GSM 1800 / GSM 1900' (doc:rm12/Iss1/07-rm-12-sysmod p. 6)"),
);

/// What the spare parts put in the place of this board's chips.
const SPARES: Ev = Ev::c(
    "doc:rm12/Service_Bulletins/Spare_parts_and_SWAP_packages_levels_3_and_4_version_14.doc SB-005 (01.03.07: D2800 \
     UPP8M v4.2/v4.3 4377013 or v3.5 LF 4377009; D2200 UEMC 4.4 LF 4376401)",
);

/// The keys a hand reaches: all of the set but its plugs.
static REACHED: [&str; 15] = {
    let mut names = [""; 15];
    let (mut i, mut n) = (0, 0);
    while i < keypad::KEYPAD.keys.len() {
        let key = &keypad::KEYPAD.keys[i];
        if !key.is_plug() {
            names[n] = key.name;
            n += 1;
        }
        i += 1;
    }
    assert!(n == names.len(), "a key more or fewer than the board has");
    names
};

/// The one position of a phone that does not open: held sideways, every key in reach.
static POSES: [Pose; 1] = [Pose {
    id: "front",
    title: "Front",
    at: None,
    hold: Hold::Right,
    displays: &[0],
    commands: None,
    light: Fact::c(
        PoseLight {
            of: LightKind::Display,
            usual: 100,
        },
        "survey:7710 (the software, 4.10.0, on a new phone: a key or a tap lights the display at 100 %, and about 30 s \
         later it goes out by itself) [C:run]",
    ),
    keys: &REACHED,
    unanswered: &[],
    ev: Ev::c(
        "web: Nokia's press photograph of the 7710, straight on (2004, 7710_01.zip): the display lies across the \
         phone, a hand's keys at either end [C:doc]",
    ),
}];

/// The parts list's board, 1EL_16.
pub static RM12_R1: Board = Board {
    id: "rm12-r1",
    title: "Nokia 7710 (RM-12), the parts list's board (1EL_16)",
    hwid: Fact::Unknown("no document of the type gives a HWID"),
    nodes: &[&CMT, &APE],
    links: &BOARD_LINKS,
    clocks: &CLOCKS,
    bands: BANDS,
    step_node: &CMT,
    ui_node: &APE,
    keys: &keypad::KEYPAD,
    battery: Some(&power::BP5L_1300MAH),
    draw_ma: Fact::s(
        15,
        "survey:boards (the UPP boards' stand-in for an idle phone's draw; nothing measures it)",
    ),
    legality: &[],
    bulletins: &[SPARES],
    connectors: &CONNECTORS,
    poses: &POSES,
};

/// RM-12, the Nokia 7710, registered under the catalogue's feature `upp-omap1`.
pub static PRODUCT: Product = Product {
    designator: "RM-12",
    names: &["Nokia 7710"],
    label: Fact::c("DCT4", folder!("identity.label (its statements' label token)")),
    parent: None,
    aliases: &[],
    boards: &[&RM12_R1],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RM-12",
        }],
        boards: &[&RM12_R1],
        package: Some(&build::PACKAGE),
        landmarks: None,
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(folder!(
            "firmware.versions: each modem image's identity block gives RM-12; both DSPs run their own code \
             (design:architecture)"
        )),
    }],
    builds: &[&V2_300],
    variants: &[&EURO_1],
    reference_variant: Some(&EURO_1),
    default_skin: Some("rm-12/silver"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs, RadioSystem::Egprs],
        folder!("identity.radio: 'HSCSD, GPRS multislot ... and EDGE multislot' (doc:rm12/Iss1/01-rm-12-gen p. 4)"),
    ),
    abilities: Abilities {
        java: Fact::c(
            true,
            "survey:7710: 04.10.0: a game sent over the USB cable was installed, stood on the Desk and opened with its \
             title and its menu [C:run]",
        ),
        browser: Fact::c(true, BROWSER),
        html: Fact::c(true, BROWSER),
        files: Fact::c(
            true,
            "survey:runs: its C: is a FAT16 volume on the DiskOnChip, read off a phone made from its package (04.10.0) \
             [C:run]",
        ),
        // both are times of runs: no real phone's are known. After a full restore the phone starts like a new one, though the
        // network has sent it its first settings: what is for its programs may then come before they are up
        port_wait_s: Fact::c(
            45,
            "survey:runs: on a phone used before, the push program first asked for a message 7.6 s after the \
             registration with a memory card in and 26.7 to 35.5 s without one, in four starts; settings that came \
             before it asked were never shown (4.10.0) [C:run]",
        ),
        first_settings_s: Fact::c(
            120,
            "survey:runs: on a new phone's first start the push program first asked for a message 79.0 to 99.6 s after \
             the registration, in six starts, the slowest with three programs opened as the desk came (4.10.0) [C:run]",
        ),
        pages_end_browser: Fact::c(
            true,
            "survey:runs: 4.10.0: a page of 16 lines with a style rule on an attribute name of 15 characters, behind \
             a picture with its own namespace (an svg with an xmlns), ended its browser in each of three loads, by a \
             read from address 0; with a name of 14 characters or without the namespace in none of three. \
             wikipedia.org's front page (122 KB) is such a page: as its site sends it, it ended the browser in every \
             load, converted in none of six [C:run]",
        ),
        pages_slow: Fact::c(
            true,
            "survey:runs: 4.10.0 in coding scheme CS-4 on four timeslots: a Wikipedia article (366 KB) as its site sends it \
             shows its first text after about 135 s, the front page of BBC News (401 KB) after 93 s; converted, each \
             after 9 s [C:run]",
        ),
        cache_menu: Fact::c(
            None,
            "survey:runs: a small WML page opened, the phone switched off and on, the same address opened again: its \
             browser asks the network for it again [C:run]",
        ),
        long_start_s: Fact::c(
            104,
            "survey:runs: 2.30.0: from switched on, its desk stands after 101 to 104 s at its first start and after 94 s \
             later [C:run]",
        ),
        download_slots: Fact::c(
            4,
            "survey:runs: 4.10.0 names GPRS multislot class 10 as it attaches; in coding scheme CS-4 a page of 122 KB \
             comes whole in 14.4 s on four timeslots, and on one 116 KB of it in 55.9 s [C:run]",
        ),
        ..Abilities::unread("the application engine's software gives them, and they are not read")
    },
    legality: &[],
};
