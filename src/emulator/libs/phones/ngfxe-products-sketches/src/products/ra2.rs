// SPDX-License-Identifier: MPL-2.0

//! The Communicator sketch: the Nokia 9500 (RA-2). Two nodes: the modem (CMT: a UPP8M v3.5 with its UEMK_EDGE, as on a
//! DCT-4 phone, and its NOR) and the application engine (APE: an OMAP1510, SDRAM, a DiskOnChip and a card), joined by
//! XBUS (a UART), XABUS (PCM) and the CMT's PURX, which reaches the APE about 130 ms late; the sleep clock comes from
//! the CMT too. Both displays are on the APE (the PDA panel on the LCD controller; the cover panel, Nokia's "CMT
//! display", on the uWire's chip select 0), and so are the keys except the power key. The lights, the vibra and the
//! headset are on the CMT's UEM: its Dlight and Klight outputs enable the LED driver "under APE control", and the
//! accessory's lines reach its Pop-Port inputs.
//!
//! Written from the product catalog's folder `dct4/9500-ra2` (the L3/L4 manual's issue 1: the baseband chapter, the
//! parts list; SB-018 and the census of its builds), the hardware matrix's 9500 row and a reading of its image. This
//! board is the parts list's, HWIDs below 6004. From 6004 SB-018 lets UEMC v4.4 replace the UEMK_EDGE and, from 6600,
//! UPP8M v4.2 replace v3.5; a pull-up (R2701) is fitted only with the UEMK_EDGE.
//!
//! **What the types could not say**:
//! - The SB-018 boards, whose companion and die are each one of two parts: a node's silicon and a companion's part are
//!   single references.
//! - R2701's rule: there is no resistor part kind.
//! - Which node consumes the sleep clock: a clock names its source, not its sink.
//! - The APE's 12 MHz crystal, read but with no role to write it in (a node's own reference is none of `ClockRole`'s).
//! - The XBUS's two GPIOs per side, whose pins the documents do not name (an endpoint's pin is a bare label).
//! - The keys: the cover keypad on the OMAP's 6 × 5 matrix, the QWERTY keyboard behind a COP8 controller on I²C and the
//!   power key on the UEM's PWRONX. The matrix's positions are not read, and no `KeyWire` names a key behind a
//!   controller.
//! - The COP8, the WLAN, the Bluetooth chip and the camera, all on the APE: no part kind the sketches fit has a role for
//!   them.
//! - The vibra, which the folder leaves unread.
//!
//! The CMT's die is the registered 173-ball UPP8M v3.5 (`ngfxe_parts::upp`'s `UPP8M_V3_5_PBGA173`, the 3220 board's
//! part); its companion and NOR belong to no modelled board (`ngfxe_parts::sketches::upp` says why).

use ngfxe_desc::companion::uem::{ChargerLevels, HeadsetLevels, LightOutput, LightRouting, UemSetup};
use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Board, Clock, ClockGraph, ClockRole, ClockSource, Companion, CompanionSetup, Endpoint, Ev, Fact,
    Fitment, ImageRole, Link, LinkKind, Node, Part, PartRef, Product,
};
use ngfxe_parts::sketches::{omap1, upp};
use ngfxe_parts::upp::UPP8M_V3_5_PBGA173;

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
     DSPs: UPP DSPSIO <-> OMAP MCSI2 + 1 UPP GenIO + 2 OMAP pins); PURX (delayed about 130 ms) and SleepClk go from the \
     CMT to the APE' (the baseband chapter pp. 7-8, 10-13); prior:work"
);

// --- the CMT --------------------------------------------------------------------------------------------------------

/// D3000, the modem's NOR, on the UPP's chip select 0.
static D3000: Part = Part {
    refdes: Fact::c("D3000", ROW),
    fit: Fitment::One(PartRef::Mem(&upp::NOR_4341575)),
    attach: &[Attach::Upp(UppPoint::FlashCs0)],
    ev: Ev::c(ROW),
};

/// The board's setup of the CMT's UEMK_EDGE: its light outputs read, its levels not.
static CMT_UEM_SETUP: UemSetup = UemSetup {
    adc: &[],
    charger: ChargerLevels {
        vchar_in: Fact::Unknown("no modem firmware of this board has run: the charger thresholds are not read"),
        vchar_out: Fact::Unknown("no modem firmware of this board has run: the charger thresholds are not read"),
        ichar_on: Fact::Unknown("no modem firmware of this board has run: the charger thresholds are not read"),
        ichar_off: Fact::Unknown("no modem firmware of this board has run: the charger thresholds are not read"),
    },
    headset: HeadsetLevels {
        detect_in: Fact::Unknown(HEADSET_UNREAD),
        detect_out: Fact::Unknown(HEADSET_UNREAD),
        hook_open: Fact::Unknown(HEADSET_UNREAD),
        hook_up: Fact::Unknown(HEADSET_UNREAD),
        hook_down: Fact::Unknown(HEADSET_UNREAD),
    },
    backup: Fact::Unknown("the backup cell's status bits are not read"),
    lights: Fact::d(
        LightRouting {
            display: LightOutput::Dlight,
            keypad: LightOutput::Klight,
        },
        folder!(
            "parts.lights: 'one TK11851L white-LED driver for the PDA display (2x3 LEDs) or the cover display (3 LEDs) + \
             cover keypad (3 LEDs) -- not both at once; enabled by the UEM's Dlight/Klight PWM outputs and CALLED1 under \
             APE control' (the baseband chapter pp. 30, 45) [C:fw]; the display's LEDs on Dlight, the keypad's on \
             Klight, by the outputs' names [D]"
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

/// Why the accessory's levels are not recorded, though the lines are the CMT's.
const HEADSET_UNREAD: &str = "the accessory's levels are not read: the Pop-Port's ACI and the headset's lines reach the \
                              CMT's UEM (the folder's parts.connector and parts.audio, the call audio crossing from \
                              the UEM's XEAR; an aci driver in the CMT image, census:dct4)";

/// The modem node: UPP8M v3.5 LF (173-ball) with UEMK_EDGE LF, the "RH-20 chipset pair" in die family and companion
/// model (the registered 173-ball die; the companion's lead-free respin). It has no display and only the power key:
/// "radio, SIM, power key, charging, FBUS/MBUS, master reset and power logic" (the folder's silicon.family).
pub static CMT: Node = Node {
    id: "cmt",
    silicon: &UPP8M_V3_5_PBGA173,
    companions: &[Companion {
        part: &upp::UEMK_EDGE_LF,
        setup: CompanionSetup::Uem(&CMT_UEM_SETUP),
    }],
    parts: &[&D3000],
    links: &[],
    lights: &[],
};

// --- the APE --------------------------------------------------------------------------------------------------------

/// D5000, the DiskOnChip ("a boot device and mass memory"), on EMIFS chip select 0, shared with the WLAN chip.
static D5000: Part = Part {
    refdes: Fact::c("D5000", ROW),
    fit: Fitment::One(PartRef::Nand(&omap1::MDOC_4347077)),
    attach: &[Attach::Omap1(Omap1Point::Emifs {
        cs: Fact::s(
            0,
            folder!(
                "memory.nand_combo: 'on EMIFS chip select 0, the boot device' [W] (arch-review2:P3 row 5); 'on the \
                 OMAP's EMIFS flash interface, which it shares with the WLAN chip' [C:fw]"
            ),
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
                "parts.display: 'a 9-bit serial interface on the OMAP's uWire CS0 through one-way level shifters (write \
                 only)' (the baseband chapter pp. 14-16)"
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

/// The application-engine node: HELEN V1 OMAP1510. The documents name no PMIC for it ("PURX and SleepClk come from the
/// CMT"; its rails are discrete regulators), so it lists no companion; the type cannot tell that from "none read".
pub static APE: Node = Node {
    id: "ape",
    silicon: &omap1::HELEN1_OMAP1510,
    companions: &[],
    parts: &[&D5000, &D5080, &I013, &I006],
    links: &[],
    lights: &[],
};

// --- the board --------------------------------------------------------------------------------------------------------

/// The board links between the two nodes, in the order a machine builds them.
static BOARD_LINKS: [Link; 3] = [
    // XBUS: the CMT's LPRF UART (Bluetooth's on phones) to the APE's UART2, through a 1.8 V -> 2.8 V level shifter
    Link {
        kind: LinkKind::Xbus,
        a: Endpoint::Node(&CMT, "LPRF UART"),
        b: Endpoint::Node(&APE, "UART2"),
        ev: Ev::c(LINKS),
    },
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

/// The clock graph. The APE's own 12 MHz crystal, B4800 (4510423) into the OMAP's CLKM, is read (the folder's
/// silicon.clocks) but not written: a node's own reference is none of `ClockRole`'s.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::s(
        2_340_000_000,
        "design:architecture's UPP base for the CMT; the APE's clocks are rational domains of it until its PLLs are read [D]",
    ),
    clocks: &[&VCTCXO, &SLEEPCLK],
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
        "memory.card: 'MMC with hot swap, on the APE: the OMAP1510's MMC interface (MMC spec 3.1) at 3 V from an LP3985 \
         3.0 V regulator; connector X5200' (the baseband chapter pp. 15, 27-28)"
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

/// The parts list's board: HWIDs below 6004.
pub static RA2: Board = Board {
    id: "ra2",
    title: "Nokia 9500 Communicator (RA-2), before HWID 6004 (a sketch)",
    hwid: Fact::Unknown(
        "the parts list's HWID is not read; SB-018 v3 changes the chipset from HWID 6004, so this board's are below it",
    ),
    nodes: &[&CMT, &APE],
    links: &BOARD_LINKS,
    clocks: &CLOCKS,
    bands: Fact::Unknown("not read for this sketch: its PA/FEM part is not named here"),
    step_node: &CMT,
    ui_node: &APE,
    // no key set: the cover keypad's matrix positions are not read, and no key wire names the QWERTY keys behind their
    // controller
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("nothing measures it"),
    legality: &[],
    bulletins: &[SB_018],
    connectors: &[],
};

/// RA-2, the Nokia 9500 Communicator: one board sketched, never registered.
pub static PRODUCT: Product = Product {
    designator: "RA-2",
    names: &["Nokia 9500 Communicator"],
    label: Fact::c(
        "DCT4",
        "the product catalog, its folder dct4/9500-ra2, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RA2],
    pairings: &[],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::Unknown("not read for this sketch"),
    abilities: Abilities::unread("not read for this sketch"),
    legality: &[],
};
