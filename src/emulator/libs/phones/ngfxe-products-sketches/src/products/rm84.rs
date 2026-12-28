// SPDX-License-Identifier: MPL-2.0

//! A two-node BB5 sketch: the Nokia N70 (RM-84); the 6630 is of the same class. Two nodes: the modem (CMT: a RAP3G
//! V2.20E with Retu and Tahvo, its NOR and SDRAM) and the application engine (APE: a HELEN3, an OMAP1710, its DDR + NAND
//! package, the display, the keys and a card). They are joined by the eight wires of the modem link (`MESSI_CMT`: flag,
//! ready, data and wake each way, the RAP3G's GENIO16-23 to the OMAP's modem pins), a general control line and the
//! `PUSL` nets (one PURX for both from Retu, the sleep lines). The 32.768 kHz sleep clock and the APE's 19.2 MHz SysClk
//! come from the CMT. NOR is on the CMT and NAND on the APE: a build has one core image, its table of contents on both
//! stores.
//!
//! Written from the product catalog's folder `bb5/n70-rm84` (depth full: the L3/L4 manual's issue 1 with the system
//! chapter read whole, the parts lists and the troubleshooting chapters; the schematics 1.0, the L1/L2 manuals, the
//! bulletins and the census of its 16 builds), each fact citing its cell. Who owns what (the folder's silicon.family):
//! the display, the key matrix, the cameras, the card, the Bluetooth UART and the USB controller are the APE's; the SIM,
//! the audio codec, the RF, the FM radio's control and, through Retu and Tahvo on the modem's CBUS, the backlight, the
//! vibra, charging and the ADC are the CMT's.
//!
//! **What the types could not say**:
//! - The modem link as one link of a kind: here eight `GenIo` wires; no `LinkKind` names an SSI frame link.
//! - The 19.2 MHz SysClk the APE takes from the RAP3G on request: no clock role names a system clock between dies, and
//!   a clock has no consumer, so it is only in the evidence text.
//! - Parts with pins on both nodes, since a part belongs to one node: the Bluetooth/FM module (its UART on the APE, its
//!   PCM and the FM's I²C on the CMT) and Tahvo's USB/FBUS transceiver (lines to both dies).
//! - The DDR + NAND package: two records at one position.
//! - The single core image feeding both stores, laid by role: no image role names it, so both slots say `Mcu`.
//! - Where the table of contents sits (CMT 0x400, APE 0x0): that is the layout's to say.
//! - The keys: the matrix on HELEN3 ("six rows and four columns", the connector's seven row lines) and the power key on
//!   Retu's PWRONX; their positions are not read.
//! - The two cameras and the flash: no part kind the sketches fit (the front camera is on the OMAP's ETM pins through
//!   a level shifter).
//! - Retu's and Tahvo's setups: no Retu or Tahvo model exists.
//!
//! Nothing of BB5's security is written, a partition's name at most.

use ngfxe_desc::media::{MediaKind, MediaSlot, MediaSource};
use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::soc::rap::RapPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Clock, ClockGraph, ClockRole, ClockSource, Companion, CompanionSetup, Endpoint, Ev,
    Fact, Fitment, ImageRole, Keypad, Link, LinkKind, NetRole, Node, Part, PartRef, Product, RadioSystem,
};
use ngfxe_parts::sketches::{omap1, rap};

/// A citation of this product's catalog folder at the cell `$cell`.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder bb5/n70-rm84, ", $cell)
    };
}

/// Why no setup of a BB5 companion is recorded.
const NO_SETUP: Ev = Ev::u(
    "no BB5 companion backend exists (ngfxe-pmic-retu and ngfxe-pmic-tahvo, at BB5's start), so no setup of it has a \
     shape yet: design:architecture",
);

// --- the CMT --------------------------------------------------------------------------------------------------------

/// D3000, the modem's NOR, on the RAP3G's multiplexed address/data bus with its chip select FlsCSX.
static D3000: Part = Part {
    refdes: Fact::c("D3000", folder!("memory.flash: the parts list's D3000")),
    fit: Fitment::One(PartRef::Mem(&rap::NOR_4347113)),
    attach: &[Attach::Rap(RapPoint::MemNor)],
    ev: Ev::c(folder!(
        "memory.flash: 'multiplexed address/data on RAP3G ExtAdDa0-15 plus ExtAdDa16-22, chip select FlsCSX (FlsCS2X not \
         taken to it), FlsClk, FlsADVX, FlsWaitX' (schematics 1.0 p. 6); its contents 'ISA SW code and PM data and CDSP \
         SW code' (the system chapter p. 30)"
    )),
};

/// D3001, the modem's SDRAM, beside the RAM on the die.
static D3001: Part = Part {
    refdes: Fact::c("D3001", folder!("memory.ram: the parts list's D3001")),
    fit: Fitment::One(PartRef::Mem(&rap::SDRAM_4MX16_WBGA60)),
    attach: &[Attach::Rap(RapPoint::MemDram)],
    ev: Ev::c(folder!(
        "memory.ram: 'on RAP3G SDRAd / SDRDa0-15 / SDRCLK pins; core from Retu VDRAM, I/O from VIO' (schematics 1.0 p. 6; \
         the system chapter p. 30)"
    )),
};

/// The modem node: RAP3G V2.20E with Retu 3.02 (the PMIC, first) and Tahvo V4.1, both on its CBUS.
pub static CMT: Node = Node {
    id: "cmt",
    silicon: &rap::RAP3G_V2_20E,
    companions: &[
        Companion {
            part: &rap::RETU_3_02,
            setup: CompanionSetup::Unrecorded(NO_SETUP),
        },
        Companion {
            part: &rap::TAHVO_4_1,
            setup: CompanionSetup::Unrecorded(NO_SETUP),
        },
    ],
    parts: &[&D3000, &D3001],
    links: &[],
    lights: &[],
};

// --- the APE --------------------------------------------------------------------------------------------------------

/// D5000's DDR die, on the OMAP's EMIFF.
static D5000_DDR: Part = Part {
    refdes: Fact::c("D5000", folder!("memory.nand_combo: the parts list's D5000")),
    fit: Fitment::One(PartRef::Mem(&omap1::COMBO_4347767_DDR)),
    attach: &[Attach::Omap1(Omap1Point::Emiff)],
    ev: Ev::c(folder!(
        "memory.ram: 'APE: 512 Mbit DDR (32Mx16) die inside combo D5000 on the 16-bit EMIFF interface of the OMAP \
         (SDRMDa0-15, SDRMAd0-13, cs_sdram)' (schematics 1.0 p. 7) -- one package, two records: its NAND die the next"
    )),
};

/// D5000's NAND die, on HELEN3's NAND controller: the application engine's store.
static D5000_NAND: Part = Part {
    refdes: Fact::c("D5000", folder!("memory.nand_combo: the parts list's D5000")),
    fit: Fitment::One(PartRef::Nand(&omap1::COMBO_4347767_NAND)),
    attach: &[Attach::Omap1(Omap1Point::Nand)],
    ev: Ev::c(folder!(
        "memory.flash: 'APE NAND: ... on the 8-bit NAND flash controller of Helen3 (NFlsFD0-7, NFlsCE1/CE2, CLE, ALE, WE, \
         RE, WP, RDY; CE test point J5001)' (the system chapter p. 31; schematics 1.0 p. 7)"
    )),
};

/// I014, the display, on HELEN3's LCD interface as an 8-bit parallel bus.
static I014: Part = Part {
    refdes: Fact::c(
        "I014",
        folder!("parts.display: the parts list's 'LCD AM 176X208' (I014)"),
    ),
    fit: Fitment::One(PartRef::Panel(&omap1::LCD_AM_176X208)),
    attach: &[Attach::Omap1(Omap1Point::Lcd {
        view: Fact::Unknown("which of the module's cells the 176 x 208 glass shows is not read"),
        cs: Fact::Unknown("no uWire port: the module takes its commands on the parallel bus"),
        reset_gpio: Fact::c(60, folder!("parts.display: 'reset on Gpio_60'")),
    })],
    ev: Ev::c(folder!(
        "parts.display: 'driven by Helen3 over MeSSi-8: Lcdda0-7 (D0-D7), Lcdwrx, Lcdrdx, Lcdcsx, Lcdcmd (D/CX), Te, \
         reset on Gpio_60' (the system chapter pp. 26, 44-45; schematics 1.0 pp. 7, 9); the second display: none"
    )),
};

/// The application-engine node: HELEN3 PS1.1E. Its supplies are Retu's, Tahvo's and discrete regulators (the APE core
/// SMPS N4200, enabled by Retu's RSTX), so it lists no companion; the type cannot tell that from "none read".
pub static APE: Node = Node {
    id: "ape",
    silicon: &omap1::HELEN3_PS1_1E,
    companions: &[],
    parts: &[&D5000_DDR, &D5000_NAND, &I014],
    links: &[],
    lights: &[],
};

// --- the board --------------------------------------------------------------------------------------------------------

/// The modem link's wires and the shared nets, as the schematics draw them.
const MESSI_CMT: Ev = Ev::c(folder!(
    "silicon.family: 'schematic bus MESSI_CMT(25:0), bits 0-7 = RAP3G GENIO16..GENIO23 to OMAP pins caflag(0), \
     acready(1), cadata(2), gpio_12(3), acflag(4), caready(5), acdata(6), acwake(7)' (schematics 1.0 pp. 6, 7); the \
     protocol over them is named nowhere"
));

/// One wire of the modem link: a RAP3G GenIO to an OMAP pin.
const fn wire(genio: &'static str, pin: &'static str) -> Link {
    Link {
        kind: LinkKind::GenIo,
        a: Endpoint::Node(&CMT, genio),
        b: Endpoint::Node(&APE, pin),
        ev: MESSI_CMT,
    }
}

/// The board links between the two nodes, in the order a machine builds them.
static BOARD_LINKS: [Link; 11] = [
    // MESSI_CMT: flag, ready, data and wake each way -- the CMT-to-APE half on caflag, cadata, caready, the
    // APE-to-CMT half on acready, acflag, acdata, acwake
    wire("GENIO16", "caflag"),
    wire("GENIO17", "acready"),
    wire("GENIO18", "cadata"),
    wire("GENIO19", "gpio_12"),
    wire("GENIO20", "acflag"),
    wire("GENIO21", "caready"),
    wire("GENIO22", "acdata"),
    wire("GENIO23", "acwake"),
    // GEN_CTRL bit 0: a general control line through R4809
    Link {
        kind: LinkKind::GenIo,
        a: Endpoint::Node(&CMT, "GENIO47"),
        b: Endpoint::Node(&APE, "nfcs_2b"),
        ev: Ev::c(folder!(
            "silicon.family: 'GEN_CTRL_CMT / GEN_CTRL_APE(20:0) bit 0: RAP3G GENIO47 - R4809 1k - OMAP nfcs_2b (P3)', \
             named BATTERYDET on a sibling's sheet (schematics 1.0 pp. 6, 7)"
        )),
    },
    // PUSL(0): PURX, one reset for both, from Retu
    Link {
        kind: LinkKind::Net(NetRole::Signal),
        a: Endpoint::Node(&CMT, "PURX"),
        b: Endpoint::Node(&APE, "PURX"),
        ev: Ev::c(folder!(
            "silicon.family: 'PUSL(7:0) nets shared by both nodes: PURX(0) from Retu to RAP3G and OMAP (one reset)' \
             (schematics 1.0 pp. 4-7); 'PURX released about 16 ms after power-up' (silicon.pmic)"
        )),
    },
    // PUSL(4): APESleepX, between the OMAP's W4 and the RAP3G's B2
    Link {
        kind: LinkKind::Net(NetRole::Signal),
        a: Endpoint::Node(&CMT, "APESleepX"),
        b: Endpoint::Node(&APE, "APESleepX"),
        ev: Ev::c(folder!(
            "silicon.family: 'APESleepX(4) OMAP W4 <-> RAP3G B2 and VSEL of N4200 (J4818)' (schematics 1.0 pp. 4-7)"
        )),
    },
];

/// G7501, the 38.4 MHz VCTCXO: BB5's system clock, buffered to the RAP3G by Hinku; the RAP3G halves it to the APE's
/// 19.2 MHz SysClk (only in the evidence text: no clock role names a system clock between dies).
static VCTCXO: Clock = Clock {
    id: "vctcxo",
    role: ClockRole::Reference,
    hz: Fact::c(
        38_400_000,
        folder!(
            "silicon.clocks: '38.4 MHz VCTCXO G7501 (RF section), supplied by Retu VR1 2.5 V'; 'RAP3G divides by two \
             and gives SysClk 19.2 MHz to the OMAP (J4819)'; 'the APE has no clock of its own: OMAP osc1_in is \
             grounded' (the system chapter pp. 8, 16, 57; schematics 1.0 p. 7)"
        ),
    ),
    source: ClockSource::Crystal,
};

/// The sleep clock: Retu's 32.768 kHz on the CMT, which reaches the APE too.
static SLEEPCLK: Clock = Clock {
    id: "sleepclk",
    role: ClockRole::Sleep,
    hz: Fact::c(
        32_768,
        folder!(
            "silicon.clocks: '32.768 kHz sleep clock from Retu with crystal B2200, to RAP3G, OMAP, Tahvo and the BTFM \
             module' (the system chapter p. 16; schematics 1.0 pp. 4, 8)"
        ),
    ),
    source: ClockSource::Node(&CMT),
};

/// The clock graph: BB5's master base.
static CLOCKS: ClockGraph = ClockGraph {
    master_hz: Fact::d(
        2_496_000_000,
        "design:architecture (the TimeBase row, its base-clock rules): a BB5 board's base is 2.496 GHz, LCM(26 MHz, \
         38.4 MHz) -- the 38.4 MHz reference 65 ticks, the APE's 19.2 MHz SysClk 130, the radio frame clocks whole [D]",
    ),
    clocks: &[&VCTCXO, &SLEEPCLK],
};

/// The modem's NOR, laid from the build's core image: the modem's partitions behind the table of contents at its 0x400.
pub static CMT_NOR: MediaSlot = MediaSlot {
    name: "nor",
    node: &CMT,
    kind: MediaKind::Parts(&[&D3000]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: Ev::c(folder!(
        "firmware.layout: one core image a build, 'the table of contents at APE 0x0, CMT 0x400'; the modem's NOLO, DSP0, \
         MCUSW, ADL, VECTORS written on its NOR (census:bb5) -- the image's role is Mcu until a core image \
         that feeds two stores has a role of its own (ImageRole::Core, design:media and design:identity: design:architecture)"
    )),
};

/// The application engine's NAND, laid from the same core image: its partitions behind the table of contents at its
/// 0x0, through the flash algorithm's bad-block manager.
pub static APE_NAND: MediaSlot = MediaSlot {
    name: "nand",
    node: &APE,
    kind: MediaKind::Parts(&[&D5000_NAND]),
    source: MediaSource::Build(ImageRole::Mcu),
    ev: Ev::c(folder!(
        "firmware.layout: the APE's X-LOADER, SOS+LOADER, SOS+XZIP, SOS*CORE written on its NAND, the table of contents \
         at its 0x0; its flash algorithms 'OMAP1610 FORMAT ALG' and 'OMAP1610 GBBM-1.8.1 ALG' (census:bb5); \
         memory.user_drive, 'the application memory is the 512 Mbit NAND of combo D5000'"
    )),
};

/// The RS-MMC card, hot-swapped in X5200 on HELEN3's second MMC/SDIO host.
pub static APE_MMC: MediaSlot = MediaSlot {
    name: "mmc",
    node: &APE,
    kind: MediaKind::Card {
        at: Attach::Omap1(Omap1Point::Mmc {
            host: Fact::c(
                2,
                folder!(
                    "memory.card: 'host = Helen3 MMC/SDIO2 interface (MMC2_CMD, MMC2_CLK, MMC2_DAT0); one data line \
                     reaches the connector' (the system chapter pp. 18, 39-40; schematics 1.0 p. 7)"
                ),
            ),
        }),
    },
    source: MediaSource::Handset,
    ev: Ev::c(folder!(
        "memory.card: 'RS-MMC (reduced size 24 x 18 x 1.4 mm), slot X5200 under the battery, 1.8 V only'; 'hot swap by \
         the card cover switch S5200 (MMCDET / MMC_SW to OMAP pin P10)' (the system chapter pp. 15, 18-19, 36, 40)"
    )),
};

/// The media slots, the CMT's first.
pub static MEDIA: [&MediaSlot; 3] = [&CMT_NOR, &APE_NAND, &APE_MMC];

/// SB-054, Tahvo 5.2 for Tahvo 4.1: this board has the Tahvo it replaces.
const SB_054: Ev = Ev::c(folder!(
    "boards.engine: 'TAHVO 4.1 (4376383) replaced by TAHVO 5.2 (4376533) as spare; then R2301 (4K7) and R2302 (10K) not \
     assembled, R2303 1K0 -> 0R jumper, R2304 39R -> 33R' (SB-054, TAHVO 5.2 v3 p. 1)"
));

/// The engine PWB 1MV_15, with Tahvo V4.1.
pub static RM84: Board = Board {
    id: "rm84",
    title: "Nokia N70 (RM-84) (a sketch)",
    hwid: Fact::Unknown(
        "'HWID values: not stated in any document read' (the folder's boards.hwid); the engine PWB 1MV_15",
    ),
    nodes: &[&CMT, &APE],
    links: &BOARD_LINKS,
    clocks: &CLOCKS,
    bands: Fact::c(
        &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
        folder!(
            "identity.radio: 'EGSM900 / GSM1800 / GSM1900, power class 4 / 1 / 1' (the general chapter pp. 5, 9); the \
             quad-band PA's GSM850 is not in the band list"
        ),
    ),
    step_node: &CMT,
    ui_node: &APE,
    // no key set: the matrix's positions are not read; the power key is Retu's (parts.keypad)
    keys: &Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("nothing measures it"),
    legality: &[],
    bulletins: &[SB_054],
    connectors: &[],
    poses: &[],
};

/// RM-84, the Nokia N70: one board sketched, never registered.
pub static PRODUCT: Product = Product {
    designator: "RM-84",
    names: &["Nokia N70"],
    label: Fact::c(
        "BB5.0",
        "the product catalog, its folder bb5/n70-rm84, identity.label ('BB5.0 products': its statements' \
         label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RM84],
    pairings: &[],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::c(
        &[
            RadioSystem::Gsm,
            RadioSystem::Gprs,
            RadioSystem::Egprs,
            RadioSystem::Wcdma,
        ],
        folder!(
            "summary.radio, identity.radio: 'RAP3G protocols: WCDMA 3GPP R-4 and GSM EDGE class 10, GPRS phase2' (the \
             system chapter p. 8)"
        ),
    ),
    abilities: Abilities::unread("not read for this sketch"),
    legality: &[],
};
