// SPDX-License-Identifier: MPL-2.0

//! RM-37 (Nokia 6610i): one board, and the pairing its builds run under.
//!
//! The 6610i is a 7250i derivative (its 03.10 build expects SW type "7250i") on the TB3 board: UPP8M v2, UEMK,
//! HLGA618A, a 128 Mbit NOR + 8 Mbit SRAM combo, a 130×130 "JAMES" CSTN module, FM radio, IrDA and a CIF camera behind
//! an STV0900 accelerator (its system module manual pp.8-10).
//!
//! **Shared with the RH-20 board, each measured** ([`crate::shared`]): the keypad (03.10's key-code table is RH-20's
//! entry for entry), the self-test wiring (the `hw_st` connection and function tables are byte-identical; every
//! power-up loop test passes unforced), the FM receiver on GenIO 8/11/12, the clock tree, the ADC scenario, the panels'
//! drivers and reset line, and the RF die's reset on GenIO 6 (03.10's boot pulses it as 04.08's does).
//!
//! **One revision.** The service documents name no HWID: neither the L3/L4 manual (2004-04; radio module "TB3", PWB
//! TB3_18), the level 1/2 manual, nor the 27 bulletins SB-001..SB-027. They name alternate parts: the L3/L4 parts list
//! is overprinted in a second font with "4370931" and "v2.6" on the D400 row (UPP8M v2.2, 4370873) and "4341501" on
//! the D450 row (4341445), and SB-011 (10.09.04) swaps the camera module 4858003 for 4858021, "interchangeable". The
//! NHL-4J bulletins call v2.6 "backwards compatible with the old UPP version 2.2" and 4341501/4341445
//! interchangeable. None is a board revision or changes anything the firmware is known to observe (a v2.6 die answers
//! an id from 03.10's 0xD4 list, and either combo passes the only gate 03.10 applies), so the board is one literal.
//! The 7250i's HWIDs (1040/1455/1465, and its combo change to 4347029 with a G4.63 minimum, SB-019) belong to NHL-4JX
//! and do not name RM-37.

use ngfxe_desc::companion::uem::{SoundOutput, UemSetup, VolumeRef};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Board, Build, BuildPins, Companion, CompanionSetup, Digest, DspDefaults, DspImpl, Ev, Fact,
    FilePin, FirmwarePairing, Fitment, ImageIdentity, ImageRole, ImageVersion, LcdView, NetProgram, Node, PackageForm,
    PackageRule, Part, PartRef, PmSource, PmSourceUse, ProcedureId, Product, RadioSystem, SetKey, SwTypeRule, Variant,
    VariantBy,
};
use ngfxe_parts::{camera, combo, fm, ir, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::builds::{self, Verified};
use crate::shared::volume;

pub mod content;

/// D450: combo 4341445. The SRAM window is exactly the part: 03.10 on a decode of `0x00100000` touches nothing past it
/// (`unmapped none` over 1.3e9 steps).
static COMBO: Part = Part {
    refdes: Fact::c("D450", "survey:boards (the L3/L4 parts list)"),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4341445)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: Fact::c(0x0300_0000, "prior:work; survey:boards"),
            window: Fact::c(0x0010_0000, "survey:boards"),
        }),
    ],
    ev: Ev::c("survey:boards"),
};

/// The display module. 03.10 has RH-20's three drivers (lds172, sed15g10ITO, x4), walks the 2004 builds' 16-entry id
/// table and recognises the LDS172 model ("LDS172 LCD recognized"). Which vendor's JAMES module a phone carries is
/// \[U\], as on RH-20. Reset is GenIO 4, which 03.10 pulses low then high just before each LDS172 probe. The view is the
/// whole 130 × 130 glass, cells 1..130: a whole 03.10 frame paints the 16,384 cells 2..129 and the power-on clear leaves
/// the glass's edge white, a one-pixel border round the frame \[C:run\]. On the four builds the camera's photo screen
/// paints the border black, and the screens after keep it \[C:run: the camera scenario's frames\].
static PANELS: Part = Part {
    refdes: Fact::Unknown("no source read here names the display module's position on this board"),
    fit: Fitment::Alternatives {
        parts: &[
            PartRef::Panel(&panels::LDS172),
            PartRef::Panel(&panels::X4),
            PartRef::Panel(&panels::SED15G10ITO),
        ],
        default: 0,
        ev: Ev::c(
            "survey:boards (03.10's three drivers; it recognises the LDS172, survey:boards; the vendor \
             of a given unit's module [U])",
        ),
    },
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::c(4, "survey:boards (pulsed before each LDS172 probe)"),
        view: Fact::c(
            LcdView {
                org_row: 1,
                org_col: 1,
                rows: 130,
                cols: 130,
            },
            "survey:boards (a whole frame paints the 16,384 cells 2..129 of a 130 x 130 glass); the controller's whole \
             RAM over the four builds' start-up screens, idle screens and main menus: the edge rows and columns 1 and 130 \
             white from the power-on clear on [C:run]",
        ),
    })],
    ev: Ev::c("survey:boards"),
};

/// The camera accelerator ("HW ACCELERATOR STV0900V3_1" in the L3/L4 parts list) on the UIF-mode camera interface
/// (its system module manual pp.38-39). The camera pin struct at RAM `0xC754` (flash `0x015F3C84`) is RH-20's byte for
/// byte: CE is GenIO 26.
static CAMERA_HWA: Part = Part {
    refdes: Fact::Unknown("the L3/L4 parts list row is not read here for its position"),
    fit: Fitment::One(PartRef::CameraHwa(&camera::STV0900_V3_1)),
    attach: &[Attach::Upp(UppPoint::Camera {
        ce_genio: Fact::c(26, "survey:boards (the pin struct at RAM 0xC754)"),
    })],
    ev: Ev::c("survey:boards"),
};

/// The camera module, "CIF CAMERA MODULE, CCP/CCI" in the L3/L4 parts list: 4858003, the code SB-011 swaps for
/// 4858021, "interchangeable".
static CAMERA_MODULE: Part = Part {
    refdes: Fact::Unknown("the L3/L4 parts list row is not read here for its position"),
    fit: Fitment::One(PartRef::CameraModule(&camera::CIF_4858003)),
    attach: &[Attach::Upp(UppPoint::CameraSensor)],
    ev: Ev::c("survey:boards (SB-011: 4858003 -> 4858021)"),
};

/// N500, the HLGA618A the parts list names, on the family's RF control bus ([`shared::rf`]).
static RF: Part = Part {
    refdes: Fact::c("N500", "survey:dsp; survey:boards (the L3/L4 parts list p.9)"),
    fit: Fitment::One(PartRef::Rf(&rf::HLGA618A_4370895)),
    attach: &[shared::rf::RF_BUS],
    ev: Ev::c("survey:dsp; survey:boards (N500 HLGA618A TFA3F, the RM-37 L3/L4 parts list p.9)"),
};

/// The IrDA transceiver on the UPP's IR lines, its SD on GENIO10, active high.
static IRDA: Part = Part {
    refdes: Fact::Unknown("its parts list is not read here"),
    fit: Fitment::One(PartRef::Ir(&ir::SD_ON_GENIO10)),
    attach: &[Attach::Upp(UppPoint::Ir {
        sd_genio: Fact::c(10, "survey:boards (03.10 0x013A5ED8, 0x013A5F20)"),
        sd_active_high: Fact::c(true, "survey:boards"),
    })],
    ev: Ev::d("survey:boards (named for what the firmware drives)"),
};

/// The FM receiver: a TEA5767 in 3-wire mode on GenIO 8/11/12. 03.10's radio application tunes 87.5 MHz through it
/// (`29 D4 39 90 00`), and the schematic names the same four FM signals (FMWrEn, FMCtrlClk, FMCtrlDa, FMClk). Its Nokia
/// code on this board is not read; the part literal is RH-20's N356.
static FM: Part = Part {
    refdes: Fact::Unknown("no source read here names its position on this board"),
    fit: Fitment::One(PartRef::Fm(&fm::TEA5767HN)),
    attach: &[Attach::Upp(UppPoint::Genio3Wire {
        wr: Fact::c(8, "survey:boards"),
        clk: Fact::c(11, "survey:boards"),
        data: Fact::c(12, "survey:boards"),
    })],
    ev: Ev::c("survey:boards (a TEA5767: the radio tunes 87.5 MHz)"),
};

/// The 6610i's sounds at their defaults ([`volume`]).
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 7),
    volume::ringing(SoundOutput::Xear, 3),
    volume::call(0xC),
];

/// The board's UEMK 4.4 setup: the shared scenario and levels ([`shared::uem`]) and DLIGHT on both LED groups. The
/// manual's figure draws DLIGHT on the LED driver's En with the LCD and keyboard lights behind it, and 03.10 drives
/// DLIGHT alone (DriverR bit 0, DriverPWMR 3:0; its keypad setting never sets bit 1). The manual's sentence "Both LEDs
/// are controlled by KLight output of the UEM" disagrees with both and is not followed.
static UEM_SETUP: UemSetup = UemSetup {
    adc: &shared::uem::ADC_CHARGED_NOTHING_PLUGGED,
    charger: shared::uem::CHARGER_LEVELS,
    headset: shared::uem::HEADSET_LEVELS,
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::d(shared::uem::DLIGHT_LIGHTS_BOTH, "survey:boards"),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &volume::RADIO_BY_XEAR,
};

/// The UPP node: UPP8M v2.2 with UEMK 4.4.
static NODE: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V2_2,
    companions: &[Companion {
        part: &uem::UEMK_4_4,
        setup: CompanionSetup::Uem(&UEM_SETUP),
    }],
    parts: &[
        &COMBO,
        &PANELS,
        &CAMERA_HWA,
        &CAMERA_MODULE,
        &IRDA,
        &FM,
        &RF,
        &shared::audio::HEADSET_AMP,
    ],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &[],
};

/// The TB3 board.
pub static RM37: Board = Board {
    id: "rm37",
    title: "Nokia 6610i (RM-37), TB3",
    hwid: Fact::Unknown(
        "the service documents name no HWID: the L3/L4 manual (radio module TB3, PWB TB3_18), the level 1/2 manual \
         and bulletins SB-001..SB-027 (survey:boards)",
    ),
    nodes: &[&NODE],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: Fact::Unknown(
        "the RM-37 documents read name its RF die (HLGA618A) but no band (survey:boards); it camps \
         on the virtual cell's P-GSM 900 ARFCN 62 [C:run]",
    ),
    step_node: &NODE,
    ui_node: &NODE,
    // RH-20's key set; the matrix is copper on the PWB (no source read names a keymat item)
    keys: &shared::keypad::KEYPAD_22,
    // 720 mAh, as its manual rates it
    battery: Some(&power::BLD3_720MAH),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &shared::connectors::CONNECTORS,
    poses: &[],
};

/// How an RM-37 build's package is read: a Data Package (the EMEA/APAC 9.x ones with their members in a solid `.dpc`)
/// whose members Phoenix's resolver names for the product code of the person's `.pm`, laid by the DCT-4 procedure. The
/// product file's SW-type record is written from the image's own test: 03.10 expects "7250i", which 6610i.pm does not
/// carry. Without a product file that record is laid alone, and the phone writes the rest at its first start.
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: Some(SwTypeRule::FromImage),
    pm_sources: Fact::c(
        &[
            PmSourceUse {
                source: PmSource::ProductFile,
                dsp: &[DspImpl::Hle, DspImpl::Lle],
            },
            PmSourceUse {
                source: PmSource::Bare,
                dsp: &[DspImpl::Hle, DspImpl::Lle],
            },
        ],
        "survey:dossiers (every RM-37 build laid without a product file -- the one record the SW-type rule \
         derives from the image, laid alone -- passes the factory's three stage checks and starts to the idle \
         screen; with nothing laid it does not); tests/tests/factory.rs (built_bare: each build laid from its \
         installer alone, held to its pinned digest); survey:firmware (the scenario tiers on those dies \
         run for run the reference dies' verdicts, with the DSP stand-in and under --dsp lle) [C:run]",
    ),
    made: Fact::c(
        &[],
        "survey:firmware; survey:dossiers: RM-37's DSP asks \
         PM record 1 for 15 of the subs RH-20's asks for, of the same lengths, and laid without the record keeps \
         zero gain tables too; its receiver locks nonetheless, after a longer search, and its dies meet the scenario \
         goldens: nothing is made [C:run]",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4"),
    content_id: None,
    ev: Ev::c(
        "survey:boards (the packages, the SW type 7250i, ngfxe-fw pm import --sw-type auto; the factory's \
         recipe fields)",
    ),
};

/// Euro-C Black, the reference variant: the product code `6610i.pm` carries, language and content packs `c`.
pub static EURO_C_BLACK: Variant = Variant {
    code: Fact::c("0516165", "survey:boards (6610i.pm's product code)"),
    group: Fact::c("Euro-C Black", "survey:boards (0516165.ini)"),
    operator: None,
    packs: &[
        (ImageRole::Ppm, Fact::c("c", "survey:boards (0516165.ini's PpmId)")),
        (
            ImageRole::Ucp,
            Fact::c("c", "survey:boards (0516165.ini's ContentPackageId)"),
        ),
    ],
    version: None,
    ev: Ev::c("survey:boards (the variant letter of the six recipes)"),
};

/// The product file every RM-37 reference die is written from.
const PM: FilePin = FilePin {
    name: "6610i.pm",
    digest: Digest {
        size: 5622,
        sha256: "952cae91c30a3aa6fe01e6675197a49255d697444ecbaeae3ce4cd3b7ba50051",
    },
};

/// 03.10's decrypted MCU image, by its SHA-256: the library census's key for the build.
const MCU_0310: &str = "40daf36f7ba98e8e32187878619200127a69bc9815a3c9dbe8b57c4818607809";
/// 04.10's.
const MCU_0410: &str = "e16e81d68f5e10a2b8b0d110b200b70c2bb01e7e70d1b9f4b236689f13feb039";
/// 04.20's.
const MCU_0420: &str = "4977e6fcc011f5ecb2ee192bd5e89084f9d4853ec7358909c76037ce867e510d";
/// 04.40's.
const MCU_0440: &str = "02c75a50292859fd9fdbd0228c2be29714b0b1f04bff2956eaad7936191fe77e";

/// 03.10's DSP program identity, the library census's, as the catalog's row states it (`dct4/6610i-rm37`'s
/// `builds.yaml`; the catalog test holds them equal).
const DSP_0310: &str = "442fbe0994023db9919b1f0a3ec260876574db3620098213507d305c444ffeb4";
/// 04.10's.
const DSP_0410: &str = "cd967d7dc0fdbb5554bcc6b477357fe29da2ac3333d893d52ee0cc463fc54048";
/// 04.20's.
const DSP_0420: &str = "1d9196237e2e27a98865e002eecdaffdfc5f3eb513b058e70b5be771716ba437";
/// 04.40's.
const DSP_0440: &str = "89a74a2eef9e83d918d7192b1e0ff5c48acdf0ccef73f60951e7086184325a5d";
/// The length of each, in bytes: the region from `0x104` to the byte before the MCU's entry at `0x80000`.
const DSP_BYTES: u32 = 524_028;

/// The pins' evidence.
const PINS_EV: Ev = Ev::c(
    "survey:boards; the factory's recipes of record (once tests/scenarios/builds.toml's); \
     the stamps of ngfxe factory build \
     (their inputs' sizes and SHA-256s, the MCU image's) [C:run]",
);

/// What 03.10's reference die is made of.
static PINS_0310: BuildPins = BuildPins {
    package: FilePin {
        name: "RM-37_DP_ver_1_0_mcusw_03_10.exe",
        digest: Digest {
            size: 29_044_240,
            sha256: "75ced707fecc4d7aec12475b1dacc47ceec7ecf3684d6e167396a4e521383d7f",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "rm-3703.100"),
        (ImageRole::Ucp, "rm-3703.10.ucp_c"),
        (ImageRole::Ppm, "rm-3703.10c"),
    ],
    pack_digests: &[
        Digest {
            size: 438_161,
            sha256: "37e5616db6d9237254e78d108b763115ab4f3ef9a5de9022ddd1a572a6fdec5b",
        },
        Digest {
            size: 1_309_015,
            sha256: "8810421f63489ad88ab6a29221577fb627b9f85819f8471b65272f9fd3bf9640",
        },
    ],
    product_file: Some(PM),
    mcu: Some(Digest {
        size: 6_242_588,
        sha256: MCU_0310,
    }),
    board: &RM37,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_10, shared::settings::AUTO_UPDATE_WHY),
    ev: PINS_EV,
};

/// What 04.10's reference die is made of.
static PINS_0410: BuildPins = BuildPins {
    package: FilePin {
        name: "RM-37_DP_ver_6_0_mcusw_04_10.exe",
        digest: Digest {
            size: 43_862_372,
            sha256: "91145f6124ba1b6281a9578b74e82295d7a601383d86bbe8640a699b16ba05ea",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "rm-3704.100"),
        (ImageRole::Ucp, "rm-3704.10.ucp_c"),
        (ImageRole::Ppm, "rm-3704.10c"),
    ],
    pack_digests: &[
        Digest {
            size: 437_925,
            sha256: "e37cbb9b9824eed8a799c82dc11a2a644757ded8dfc6dfa25d12f07afef3b06c",
        },
        Digest {
            size: 1_311_921,
            sha256: "d3f11cd5998c06ac4e054ad5ad681f1bd6a07841413197a51f288434148e12fa",
        },
    ],
    product_file: Some(PM),
    mcu: Some(Digest {
        size: 6_262_640,
        sha256: MCU_0410,
    }),
    board: &RM37,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_10, shared::settings::AUTO_UPDATE_WHY),
    ev: PINS_EV,
};

/// What 04.20's reference die is made of.
static PINS_0420: BuildPins = BuildPins {
    package: FilePin {
        name: "RM-37_DP_ver_7_0_mcusw_04_20.exe",
        digest: Digest {
            size: 47_197_398,
            sha256: "4dc06278cdc2ba20bd012bfb2cd4b4bb35e0d78578f6e940c1f6024c2fa4ca1d",
        },
    },
    variant_package: None,
    container: None,
    members: &[
        (ImageRole::Mcu, "rm-3704.200"),
        (ImageRole::Ucp, "rm-3704.20.ucp_c"),
        (ImageRole::Ppm, "rm-3704.20c"),
    ],
    pack_digests: &[
        Digest {
            size: 437_925,
            sha256: "99c65d1e48fdbea1fdfe193223a0da7473d33947b968111a27210d5d6a99fde8",
        },
        Digest {
            size: 1_312_473,
            sha256: "45e0123c2c0eb84f303e192b4806de38158faa21f3bec44ba96326f40f1e08e5",
        },
    ],
    product_file: Some(PM),
    mcu: Some(Digest {
        size: 6_275_396,
        sha256: MCU_0420,
    }),
    board: &RM37,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_10, shared::settings::AUTO_UPDATE_WHY),
    ev: PINS_EV,
};

/// What 04.40's reference die is made of: the EMEA/APAC 9.0 package, its members in `flashfiles.dpc`.
static PINS_0440: BuildPins = BuildPins {
    package: FilePin {
        name: "RM-37_EMEA_APAC_9.0.exe",
        digest: Digest {
            size: 14_348_477,
            sha256: "abef2755c46d773bbc3599062270149f5c77d41479969a085ef4fcf0ee160ca4",
        },
    },
    variant_package: None,
    container: Some("flashfiles.dpc"),
    members: &[
        (ImageRole::Mcu, "rm-3704.400"),
        (ImageRole::Ucp, "rm-3704.40.ucp_c"),
        (ImageRole::Ppm, "rm-3704.40c"),
    ],
    pack_digests: &[
        Digest {
            size: 437_925,
            sha256: "fb9f25e8b6bf88869f1e03aaa6ee86f9ff8c308eb61c94888cb5af6326dc19ff",
        },
        Digest {
            size: 1_313_009,
            sha256: "56ad70c319cc2895cfbbe53c17ce42d7022bce4cb25df6a468013eb0232d71d6",
        },
    ],
    product_file: Some(PM),
    mcu: Some(Digest {
        size: 6_275_204,
        sha256: MCU_0440,
    }),
    board: &RM37,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_10, shared::settings::AUTO_UPDATE_WHY),
    ev: PINS_EV,
};

/// The variants held of each build: the reference one.
const VARIANTS: &[&Variant] = &[&EURO_C_BLACK];

/// The builds' evidence.
const BUILDS_EV: Ev = Ev::c(
    "survey:boards (the four builds' packages and identity blocks, RM-37); each die the goldens' \
     (tests/golden/scenarios/upp/rm37.json _dies)",
);

/// MCU SW 03.10.
pub static B0310: Build = Verified {
    id: "rm37-0310",
    title: "6610i RM-37, MCU 03.10",
    images: &[ImageVersion::mcu("RM-37", 3, 10)],
    variants: VARIANTS,
    content: &content::RM37_0310,
    pins: &PINS_0310,
    recorded_dsp: builds::STAND_IN,
    dsp_programs: &[shared::dsp::program(DSP_0310, DSP_BYTES)],
    accessory_ids: &shared::accessory_ids::RM37_NHL4,
    die: "ea05c202a977eb7f83aa20c93e5e3a179c5095591ac4bc5ba022eb502638874e",
    bare_die: Some("bcb0c231b79c129afea731fdceaaa6fafcf94c60d04f823045532acde103e8dd"),
    shard: builds::SHARD_RM37,
    ev: BUILDS_EV,
}
.build();

/// MCU SW 04.10.
pub static B0410: Build = Verified {
    id: "rm37-0410",
    title: "6610i RM-37, MCU 04.10",
    images: &[ImageVersion::mcu("RM-37", 4, 10)],
    variants: VARIANTS,
    content: &content::RM37_0410,
    pins: &PINS_0410,
    recorded_dsp: builds::STAND_IN,
    dsp_programs: &[shared::dsp::program(DSP_0410, DSP_BYTES)],
    accessory_ids: &shared::accessory_ids::RM37_NHL4,
    die: "6e0d79fb4751c274ce1003aaf8afd97917b0b7d579b3d49136b79e07f757177a",
    bare_die: Some("7eeab463fa41a170e7144d5685a056a68f014825e3a820b4816beb5d26dbbf44"),
    shard: builds::SHARD_RM37,
    ev: BUILDS_EV,
}
.build();

/// MCU SW 04.20.
pub static B0420: Build = Verified {
    id: "rm37-0420",
    title: "6610i RM-37, MCU 04.20",
    images: &[ImageVersion::mcu("RM-37", 4, 20)],
    variants: VARIANTS,
    content: &content::RM37_0420,
    pins: &PINS_0420,
    recorded_dsp: builds::STAND_IN,
    dsp_programs: &[shared::dsp::program(DSP_0420, DSP_BYTES)],
    accessory_ids: &shared::accessory_ids::RM37_NHL4,
    die: "e3204aae329e7061601466232f9c4b1fe411f0a08afecdd7dabd65e426025398",
    bare_die: Some("64f9cf82dc1e45f0c0607a01e83e254904d6051761e36ce306b54f93ab0bca73"),
    shard: builds::SHARD_RM37,
    ev: BUILDS_EV,
}
.build();

/// MCU SW 04.40.
pub static B0440: Build = Verified {
    id: "rm37-0440",
    title: "6610i RM-37, MCU 04.40",
    images: &[ImageVersion::mcu("RM-37", 4, 40)],
    variants: VARIANTS,
    content: &content::RM37_0440,
    pins: &PINS_0440,
    recorded_dsp: builds::STAND_IN,
    dsp_programs: &[shared::dsp::program(DSP_0440, DSP_BYTES)],
    accessory_ids: &shared::accessory_ids::RM37_NHL4,
    die: "e93406ee505b1ba7db8a1888075847f49d1a0182dea3f3ab74f8e46411fd89ad",
    bare_die: Some("7bbe3be169550b40900210b10f9b3cff6e410d6d6c28b305bba4fc654f7794b2"),
    shard: builds::SHARD_RM37,
    ev: BUILDS_EV,
}
.build();

/// RM-37, the Nokia 6610i.
pub static PRODUCT: Product = Product {
    designator: "RM-37",
    names: &["Nokia 6610i"],
    label: Fact::c(
        "DCT-4",
        "the product catalog, its folder dct4/6610i-rm37, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RM37],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RM-37",
        }],
        boards: &[&RM37],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: Some("data/signatures/rh20.toml"),
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(
            "survey:boards: the 03.10 build names itself \"RM-37\" (identity \
             block 0x015E3B68, \"V 3.10 / 26-03-04\"); the same landmark set resolves 6/6 in it (assert_fail \
             0x01358BCA, hw_reset_generate 0x0134AE04); a build no product lists runs the DSP's own code",
        ),
    }],
    builds: &[&B0310, &B0410, &B0420, &B0440],
    variants: &[&EURO_C_BLACK],
    reference_variant: Some(&EURO_C_BLACK),
    default_skin: Some("rm-37/blue"),
    radio: Fact::d(
        &[RadioSystem::Gsm, RadioSystem::Gprs],
        "no EGPRS: the board fits UEMK 4.4 (4370825) where RH-20's EDGE board fits UEMK_EDGE; \
         GPRS: its builds are the 7250i line's, a GPRS phone (survey:boards)",
    ),
    abilities: Abilities {
        cache_menu: Fact::c(
            Some("Services › Clear the cache"),
            "survey:runs: 04.40: a small WML page opened, the phone switched off and on, the same address opened \
             again: its browser shows the page of before and asks the network for nothing, until Clear the cache, the \
             last line of Services [C:run]",
        ),
        ..shared::content::all_abilities(
            "the product catalog, its folder dct4/6610i-rm37, firmware.java: MIDP 1.0, CLDC 1.0 [C:fw]",
            "the product catalog, its folder dct4/6610i-rm37, spec.media: an XHTML browser [W]",
            3,
            Fact::c(
                NetProgram::No,
                "survey:firmware: 03.10, 04.10, 04.20 and 04.40's images name no protocol of an e-mail program (SMTP, \
                 POP3, IMAP4) and no Java suite for e-mail [C:fw]",
            ),
            Fact::c(
                NetProgram::Sent,
                "survey:runs: 04.40: Extras, Synchronisation: the operator's settings in the OTA settings format saved; \
                 contacts and calendar then the same as the service's, new ones in both directions, twice [C:run]",
            ),
        )
    },
    legality: &[],
};
