// SPDX-License-Identifier: MPL-2.0

//! RM-30 (Nokia 6020): one board and the pairing its builds run under, written from the 3220's literals with the
//! 6020's parts and citations (the product catalog's folder `dct4/6020-rm30`).
//!
//! **The 3220's phone in another case** (`super::rh37`): the same power chip, kind of combo memory, radio, display and
//! camera on the same lines, one key-code table but for a key, one self-test wiring. New: the die after v3.5, volume
//! and push-to-talk keys, infrared on the 5140's lines. Without: the grips' lights and the cover's contacts.
//!
//! | Position | Part | Model |
//! |---|---|---|
//! | D2800, the die | UPP8M v4.3, 173 balls (the drawing says v4.2E) | `upp8m-v4.3-pbga173`: v3.5's blocks |
//! | D2200, the power chip | UEMEK v2.0, lead-free | `uemek` |
//! | N7500, the RF die | Helgo86 (the system module chapter says Helgo85) | `helgo`, the HELGO85's row |
//! | D3000, the combo memory | 128 Mbit NOR + 16 Mbit UtRAM | the 3220's combo \[S\] |
//! | I008, the display | the Amazon active-matrix module | `amazon` |
//! | D1470, the camera accelerator | STV0900BE | `stv0900-3` \[S\] |
//! | I011, the camera module | VGA, 640 × 480 | a sensor's size behind the accelerator |
//! | N2600, the IrDA transceiver | CIM-51M5-T or RPM960F-H7 | the UPP's IR lines, SD on GenIO 10 |
//!
//! **Absent**: FM receiver, Bluetooth, USB and a memory card; their options are left out. The system module chapter's
//! feature list repeats the 3220's illuminated grips and cover interface: the board has neither (the schematics).
//!
//! **One board**: the documents print no hardware id (PWB 1GQ, 1gqa_50a), so it is `rm30-r1`.

use ngfxe_desc::companion::uem::{LightOutput, SoundOutput, UemSetup, VolumeRef};
use ngfxe_desc::light::{self, Light, LightKind, LightPin, LightPlace, LightSource, PmicLight};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Band, Board, Build, BuildIdentity, BuildKind, BuildPins, BuildStatus, Companion, CompanionSetup,
    Digest, DspDefaults, DspImpl, Ev, Fact, FilePin, FirmwarePairing, Fitment, ImageIdentity, ImageRole, ImageVersion,
    LcdView, NetProgram, Node, PackageForm, PackageRule, Part, PartRef, PmSource, PmSourceUse, ProcedureId, Product,
    RadioSystem, SetKey, Variant, VariantBy,
};
use ngfxe_parts::{camera, combo, ir, panels, power, rf, uem, upp};

use crate::shared;
use crate::shared::volume;

pub mod accessory_ids;
pub mod connectors;
pub mod content;
pub mod keypad;

/// Cites a cell of the 6020's catalog folder.
macro_rules! folder {
    ($cell:literal) => {
        concat!("the product catalog, its folder dct4/6020-rm30, ", $cell)
    };
}

/// Cites a page of the 6020's schematics.
macro_rules! schematics {
    ($what:literal) => {
        concat!("doc:rm30/Schematics 2.0 2005-02-11, ", $what)
    };
}

/// Cites a page of the 6020's system module chapter.
macro_rules! sysmod {
    ($what:literal) => {
        concat!("doc:rm30/L3 L4 Issue 1 2005-01/07-rm30-sysmod ", $what)
    };
}

/// D3000, the combo: 128 Mbit NOR and 16 Mbit UtRAM in 44 balls; the builds' RAM areas end in its 2 MiB window. The
/// schematic draws a K5N28168TA-DE90 and the board's photo shows a K5U2817BTM: two parts of one size, answered by the
/// 3220's literal \[S\], whose identity (00EC, 22F8, 701D) the builds accept \[C:run\].
static COMBO: Part = Part {
    refdes: Fact::c(
        "D3000",
        folder!("memory.nand_combo (the system module chapter p.15, p.17)"),
    ),
    fit: Fitment::One(PartRef::Mem(&combo::COMBO_4347043)),
    attach: &[
        Attach::Upp(UppPoint::FlashCs0),
        Attach::Upp(UppPoint::ExtRam {
            base: Fact::c(0x0300_0000, "prior:work; survey:boards"),
            window: Fact::c(
                0x0020_0000,
                folder!("firmware.ram (the builds' RAM areas end at 0x03200000: the 16 Mbit UtRAM's 2 MiB window)"),
            ),
        }),
    ],
    ev: Ev::c(folder!("memory.nand_combo: 128M NOR + 16M UtRAM, 44-ball FBGA, D3000")),
};

/// I008, the display module on the UIF's 9-bit link: the 3220's, by the name its driver prints ("AMAZON (ELBE, NAXOS)
/// LCD recognized") \[C:run\]. The view is the 3220's: the whole 130 × 130 glass, cells 1..130.
static PANEL: Part = Part {
    refdes: Fact::c("I008", "doc:rm30/L3 L4 Issue 1 2005-01/02-rm30-parts p.6"),
    fit: Fitment::One(PartRef::Panel(&panels::AMAZON_4850833)),
    attach: &[Attach::Upp(UppPoint::Lcd {
        reset_genio: Fact::c(
            4,
            schematics!("p.7: the display connector's reset on GENIO(31:0) member 4"),
        ),
        view: Fact::d(
            LcdView {
                org_row: 1,
                org_col: 1,
                rows: 130,
                cols: 130,
            },
            folder!(
                "parts.display (130 x 130 physical, 128 x 128 used: the system module chapter p.27); the 3220's view"
            ),
        ),
    })],
    ev: Ev::c(folder!(
        "parts.display: the builds' drivers lcd_color and lcd_color_amazon; the run's \"AMAZON (ELBE, NAXOS) LCD \
         recognized\" [C:run]"
    )),
};

/// D1470, the camera accelerator STV0900BE on the UIF camera port: its CE on GenIO 26, its other control lines on GenIO
/// 27, 28 and 3, GenIO 1 enabling the camera's regulator N1470: the 3220's lines.
static CAMERA_HWA: Part = Part {
    refdes: Fact::c(
        "D1470",
        folder!("silicon.companions (the system module chapter p.15, p.25-26)"),
    ),
    fit: Fitment::One(PartRef::CameraHwa(&camera::STV0900BE)),
    attach: &[Attach::Upp(UppPoint::Camera {
        ce_genio: Fact::c(
            26,
            schematics!("p.6: GENIO 26 the accelerator's CE, 27, 28 and 3 its port, GENIO 1 the regulator N1470"),
        ),
    })],
    ev: Ev::c(folder!(
        "silicon.companions: camera hardware accelerator STV0900BE (D1470)"
    )),
};

/// I011, the VGA camera module behind the accelerator's v3.x model: the 3220's by its size, its maker not read.
static CAMERA_MODULE: Part = Part {
    refdes: Fact::c("I011", "doc:rm30/L3 L4 Issue 1 2005-01/02-rm30-parts p.6"),
    fit: Fitment::One(PartRef::CameraModule(&camera::VGA_4858023)),
    attach: &[Attach::Upp(UppPoint::CameraSensor)],
    ev: Ev::d(folder!(
        "parts.camera (an integrated VGA module, CCP and CCI, behind the STV0900); the 3220's module by its size"
    )),
};

/// N7500, the RF die on the family's RF control bus and reset line ([`shared::rf`]). The parts list prints HELGO86, the
/// system module chapter Helgo85; the builds' DSP programs are the later generation's, which drives the HELGO85's row.
static RF: Part = Part {
    refdes: Fact::c("N7500", folder!("silicon.rf (the parts list p.20)")),
    fit: Fitment::One(PartRef::Rf(&rf::HELGO85_4371005)),
    attach: &[shared::rf::RF_BUS],
    ev: Ev::d(folder!(
        "silicon.rf: HELGO86 TFBGA88 (the parts list p.20), Helgo85 in the system module chapter p.44; one register map"
    )),
};

/// N2600, the IrDA transceiver on the UPP's IR lines, SD on GenIO 10, active high: the 5140's wiring. The schematic
/// draws a CIM-51M5-T, which the special handling bulletin also lists; the parts list names an RPM960F-H7.
static IRDA: Part = Part {
    refdes: Fact::c("N2600", folder!("parts.irda")),
    fit: Fitment::One(PartRef::Ir(&ir::CIM_51M5_T)),
    attach: &[Attach::Upp(UppPoint::Ir {
        sd_genio: Fact::c(10, schematics!("p.5: N2600's SD on GENIO 10")),
        sd_active_high: Fact::c(true, sysmod!("p.32: shutdown by setting the SD pin to logic 1")),
    })],
    ev: Ev::c(schematics!("p.5: CIM-51M5-T at N2600")),
};

/// The 6020's sounds at their defaults ([`volume`]), as 05.22 writes them. 03.52 writes the same codes but for a call,
/// which it opens at code 2, 12 dB above 05.22's 8, and so plays 12 dB louder \[C:run\].
static VOLUME: [VolumeRef; 3] = [
    volume::key_tones(SoundOutput::Ear, 7),
    volume::ringing(SoundOutput::Pa, 19),
    volume::call(8),
];

/// The board's UEMEK setup: the family's scenario and levels ([`shared::uem`]), as on the 3220; DLIGHT lights both LED
/// groups ([`LIGHTS`]). Its backup cell is charged (G2400, 3.3 V).
static UEM_SETUP: UemSetup = UemSetup {
    adc: &shared::uem::ADC_CHARGED_NOTHING_PLUGGED,
    charger: shared::uem::CHARGER_LEVELS,
    headset: shared::uem::HEADSET_LEVELS,
    backup: shared::uem::BACKUP_CHARGED,
    lights: Fact::c(
        shared::uem::DLIGHT_LIGHTS_BOTH,
        sysmod!("p.30: three white LEDs for the display and two for the keypad on one step-up converter, DLIGHT's"),
    ),
    thermometer: None,
    buzzer: None,
    fm_input: None,
    mic_gain: None,
    earpiece_below_db: None,
    volume: &VOLUME,
    scale: None,
    radio: &[],
};

/// The board's lights: the display's three white LEDs on DLIGHT, and the keypad's two, switched by GenIO 19 and lit
/// only with the display's light (they hang on its step-up converter): the 3220's first two, without its grips.
pub static LIGHTS: [Light; 2] = [
    Light {
        id: light::DISPLAY,
        kind: LightKind::Display,
        group: light::DISPLAY,
        leds: 3,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Output(PmicLight::Uem(LightOutput::Dlight)),
        ev: Ev::c(sysmod!(
            "p.30: three white LEDs in the LCD module on the step-up converter N2400, which DLIGHT switches"
        )),
    },
    Light {
        id: light::KEYPAD,
        kind: LightKind::Keypad,
        group: light::KEYPAD,
        leds: 2,
        rgb: None,
        place: LightPlace::FRONT,
        signals: false,
        source: LightSource::Gated {
            pin: LightPin::genio(19),
            output: PmicLight::Uem(LightOutput::Dlight),
        },
        ev: Ev::c(schematics!(
            "p.7: GENIO 19 switches the two keypad LEDs, which hang on the display's converter"
        )),
    },
];

/// D2200, UEMEK v2.0.
const UEMEK: Companion = Companion {
    part: &uem::UEMEK_2_0,
    setup: CompanionSetup::Uem(&UEM_SETUP),
};

/// The board's UPP node: UPP8M v4.3 with the UEMEK, the radio and the 16 Mbit UtRAM combo. The self-test wiring is the
/// 6220's: the `hw_st` connection and function tables are 04.08's byte for byte in seven builds, 03.52 to 05.22
/// \[C:fw\].
static NODE: Node = Node {
    id: "upp",
    silicon: &upp::UPP8M_V4_3_PBGA173,
    companions: &[UEMEK],
    parts: &[&COMBO, &PANEL, &CAMERA_HWA, &CAMERA_MODULE, &IRDA, &RF],
    links: &shared::selftest::SELFTEST_NETS,
    lights: &LIGHTS,
};

/// The three bands.
const BANDS: Fact<&[Band]> = Fact::c(
    &[Band::Egsm900, Band::Dcs1800, Band::Pcs1900],
    folder!("identity.radio: EGSM 900 / GSM 1800 / GSM 1900 triple band"),
);

/// The 6020's board: PWB 1GQ.
pub static RM30_R1: Board = Board {
    id: "rm30-r1",
    title: "Nokia 6020 (RM-30)",
    hwid: Fact::Unknown("the documents read print none (the catalog's boards.hwid)"),
    nodes: &[&NODE],
    links: &[],
    clocks: &shared::clocks::GSM_26MHZ,
    bands: BANDS,
    step_node: &NODE,
    ui_node: &NODE,
    keys: &keypad::KEYPAD_RM30,
    // 760 mAh, as the system module chapter rates it (p.21)
    battery: Some(&power::BL5B),
    draw_ma: shared::uem::DRAW_MA,
    legality: &[],
    bulletins: &[],
    connectors: &connectors::CONNECTORS_RM30,
    poses: &[],
};

/// How an RM-30 build's package is read: a Data Package whose members Phoenix's resolver names for a product code, laid
/// by `dct4-image` as the 3220's is (the language pack in the window the image's header names, the content image at its
/// own address). No product file is known for the 6020, so every build's die is laid from its package alone, the
/// factory making PM record 1's receive tuning for the DSP's own code ([`shared::tuning`]).
static PACKAGE: PackageRule = PackageRule {
    form: PackageForm::DataPackage,
    variant: VariantBy::ProductFile,
    sw_type: None,
    pm_sources: Fact::d(
        &[PmSourceUse {
            source: PmSource::Bare,
            dsp: &[DspImpl::Lle],
        }],
        "survey:boards (the 3220's rule: one package form, one lay, one DSP generation; no product file is known)",
    ),
    made: Fact::d(
        &shared::tuning::RX_TUNING,
        "survey:boards (the later DSP generation asks PM record 1 for its receive tuning, as the 3220's and the 5140's \
         builds do; made from the emulated board's model, shared::tuning)",
    ),
    settings: None,
    first_start: None,
    loader: None,
    procedure: ProcedureId("dct4-image"),
    content_id: None,
    ev: Ev::c(
        "survey:boards (the package rule: Data Package installers, a product code's .ini naming its packs; 05.22's \
         content image laid at its own address, 0x01A60000)",
    ),
};

/// EURO-A, graphite: product code 0520282, language pack and content image `a`. The reference variant \[S\]: a EURO-A
/// Latin code of the package, as the 3220's is.
pub static EURO_A: Variant = Variant {
    code: Fact::s(
        "0520282",
        "survey:boards (05.22's package, its 0520282.ini: ProductType RM-30, EURO-A); chosen: a EURO-A Latin code",
    ),
    group: Fact::c("RM-30 6020 EURO-A, LATIN, graphite-gray", "survey:boards (0520282.ini)"),
    operator: None,
    packs: &[
        (ImageRole::Ppm, Fact::c("a", "survey:boards (0520282.ini's PpmId)")),
        (
            ImageRole::ContentImage,
            Fact::c("a", "survey:boards (0520282.ini's ContentPackageId)"),
        ),
    ],
    version: None,
    ev: Ev::s("survey:boards (the variant of the reference die: no product file names one)"),
};

/// What 05.22's die is made from: DP 7.00's members for product code 0520282, no product file.
static PINS_0522: BuildPins = BuildPins {
    package: FilePin {
        name: "RM-30dp_v_7.00__mcu05.22.exe",
        digest: Digest {
            size: 32_909_272,
            sha256: "ce8f848d9f68b38d1d8ed6520495a276b10b15ad1fabeee97301ac06ccb73d77",
        },
    },
    variant_package: None,
    container: Some("archive.dpc"),
    members: &[
        (ImageRole::Mcu, "rm30__05.220"),
        (ImageRole::ContentImage, "rm30__05.22.image_a"),
        (ImageRole::Ppm, "rm30__05.22a"),
    ],
    pack_digests: &[
        Digest {
            size: 1_574_046,
            sha256: "648735797f366edfeb4f4f2eddf93575203b2977605957b47de2e26cdb1e9bfd",
        },
        Digest {
            size: 1_571_667,
            sha256: "eef122827ac24e3dd133b7c570acda0e120a1b36062eb4564c3f2836c6993e12",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 8_738_128,
        sha256: "3fbf7efcaae87916b079cfc07dc850d242909ae2bcb175d4953663a8cd891d82",
    }),
    board: &RM30_R1,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_12, shared::settings::AUTO_UPDATE_WHY),
    ev: Ev::c("survey:boards (the package, its MCU image decrypted and verifying, its members)"),
};

/// What 03.52's die is made from: DP 1.00's members for product code 0520282, no product file.
static PINS_0352: BuildPins = BuildPins {
    package: FilePin {
        name: "RM-30dp_v_1.00__mcu03.52.exe",
        digest: Digest {
            size: 19_964_032,
            sha256: "ae9a9675e57587461c7fe0fd0a4c06358f2a720506a0f96a3d094341e5db19ec",
        },
    },
    variant_package: None,
    container: Some("archive.dpc"),
    members: &[
        (ImageRole::Mcu, "rm30__03.520"),
        (ImageRole::ContentImage, "rm30__03.52.image_a"),
        (ImageRole::Ppm, "rm30__03.52a"),
    ],
    pack_digests: &[
        Digest {
            size: 1_574_034,
            sha256: "0f79d9c65944d7e94ab60566569d09140296087d591d9cd5bc7db70f2a6597af",
        },
        Digest {
            size: 1_532_907,
            sha256: "8d96e40b6acd899933725404cc19042928c09ba180d67de69c7db2370d906570",
        },
    ],
    product_file: None,
    mcu: Some(Digest {
        size: 8_502_776,
        sha256: "9e2a9aee1af8055a9f3f96dd884b8f0626cb812cc0a02642e7e470b34f89f00e",
    }),
    board: &RM30_R1,
    settings: Fact::d(&shared::settings::AUTO_UPDATE_12, shared::settings::AUTO_UPDATE_WHY),
    ev: Ev::c("survey:boards (the package, its MCU image decrypted and verifying, its members)"),
};

/// The golden shard of the menu set `rm30` (the 6020's own menus: the five-way key's select opens the menu, Push to
/// talk is its seventh item, Web its tenth).
const SHARD: &str = "tests/golden/scenarios/upp/rm30.json";

/// MCU SW 05.22 (dated 23-05-07), the 6020's newest, verified on the DSP's own code. Its program uses the later MDI
/// layout and, as the 3220's 06.22, its assert handler and reset routine are the landmark set `dct4_0622`'s.
pub static V0522: Build = Build {
    // the 3220's 06.22's landmark set: the DCT-4 set's windows match neither its assert handler nor its reset routine
    landmarks: Some(SetKey("dct4_0622")),
    ..shared::builds::Verified {
        id: "rm30-v0522",
        title: "6020 RM-30, MCU 05.22",
        images: &[ImageVersion::mcu("RM-30", 5, 22)],
        variants: &[&EURO_A],
        content: &content::RM30_0522,
        pins: &PINS_0522,
        recorded_dsp: shared::builds::OWN_CODE,
        dsp_programs: &[shared::dsp::program_with(
            "2f262c88b36d49334bc289386843361fa884beec759603c9576534b0095a2afd",
            596_476,
            shared::dsp::MAILBOX_RINGS_250_500,
        )],
        accessory_ids: &accessory_ids::RM30_0522,
        die: "edea9c6abeb3340086400f0ddc922650d85b796c6ceb2ae875c361d151478357",
        bare_die: None,
        shard: SHARD,
        ev: Ev::c(folder!(
            "builds.yaml: the build 3fbf7efcaae87916b079cfc07dc850d242909ae2bcb175d4953663a8cd891d82 (MCU 5.22); \
             its scenarios recorded twice alike and their pictures looked at, on the DSP's own code [C:run]"
        )),
    }
    .build()
};

/// MCU SW 03.52 (dated 14-01-05), the 6020's first, being brought up: the check that the 6020 is not one firmware's.
/// Its program uses the later MDI layout as 05.22's does (the MCU's descriptor names the cells, at `0x017E1C2C`), and
/// its pairing's landmark set resolves its six landmarks. It walks its scenarios but those that begin with the
/// operator's settings, which it files as an unknown file, the soak, whose rounds its theme's screen saver interrupts,
/// and the alarm, whose power-up leaves its screen black (their `pending`) \[C:run\]. No content caps: what it takes is
/// not measured.
pub static V0352: Build = Build {
    id: "rm30-v0352",
    kind: BuildKind::Retail,
    title: "6020 RM-30, MCU 03.52",
    identity: BuildIdentity::Images(&[ImageVersion::mcu("RM-30", 3, 52)]),
    variants: &[&EURO_A],
    content: Some(&content::RM30_0352),
    pins: Some(&PINS_0352),
    landmarks: None,
    dsp: None,
    dsp_programs: &[shared::dsp::program_with(
        "66b54bcfd091285d7d06e3e4fca9be99b51689b4c245039fb9aae2863d1aac08",
        594_172,
        shared::dsp::MAILBOX_RINGS_250_500,
    )],
    accessory_ids: Some(&accessory_ids::RM30_0352),
    status: BuildStatus::Bringup {
        die: Some("7fb0534eb793c09b0b3e39eafd5d3b7523401c3b952d87e1db924eda6d72e6f1"),
        bare_die: None,
        media: &[],
    },
    ev: Ev::c(folder!(
        "builds.yaml: the build 9e2a9aee1af8055a9f3f96dd884b8f0626cb812cc0a02642e7e470b34f89f00e (MCU 3.52)"
    )),
};

/// RM-30, the Nokia 6020.
pub static PRODUCT: Product = Product {
    designator: "RM-30",
    names: &["Nokia 6020"],
    label: Fact::c(
        "DCT4.5",
        "the product catalog, its folder dct4/6020-rm30, identity.label (its statements' label token)",
    ),
    parent: None,
    aliases: &[],
    boards: &[&RM30_R1],
    pairings: &[FirmwarePairing {
        images: &[ImageIdentity {
            role: ImageRole::Mcu,
            designator: "RM-30",
        }],
        boards: &[&RM30_R1],
        package: Some(&PACKAGE),
        landmarks: Some(SetKey("dct4")),
        landmarks_path: None,
        absent: &[],
        dsp: DspDefaults::All(DspImpl::Lle),
        ev: Ev::c(
            "the product catalog, its folder dct4/6020-rm30, builds.yaml: its builds' images spell RM-30; the built-in \
             landmark set resolves its six landmarks in 03.52 and 03.92, and four of them from 04.50 on, whose builds \
             name their own set (survey:boards) [C:fw]; no stand-in serves its DSP programs: the DSP's own code",
        ),
    }],
    builds: &[&V0522, &V0352],
    variants: &[&EURO_A],
    reference_variant: Some(&EURO_A),
    default_skin: Some("rm-30/graphite"),
    radio: Fact::c(
        &[RadioSystem::Gsm, RadioSystem::Gprs, RadioSystem::Egprs],
        folder!("identity.radio: GPRS and EGPRS (EDGE)"),
    ),
    abilities: Abilities {
        cache_menu: Fact::c(
            None,
            "survey:runs: a small WML page opened, the phone switched off and on, the same address opened again: its \
             browser asks the network for it again [C:run]",
        ),
        ..shared::content::all_abilities(
            "the product catalog, its folder dct4/6020-rm30, firmware.java: MIDP 1.0 2.0, CLDC 1.1 [C:fw]",
            "the product catalog, its folder dct4/6020-rm30, spec.media: an XHTML browser [W]",
            3,
            Fact::c(
                NetProgram::SentWith(
                    "If E-mail says it is invalid, set the phone's date to 2015, open it once, then set the date back.",
                ),
                "survey:firmware: 03.52's and 05.22's preinstalled Java program E-mail 5.05, by POP3 and IMAP4, sending by \
                 SMTP, signed, its maker's certificate ended on 2 January 2016 [C:fw]; with a later date its first opening \
                 says \"Invalid application\" (05.22) or \"Invalid file\" (03.52), and opened once with an earlier one it \
                 opens with a later one too; with the operator's settings saved it fetches a mail by IMAP4, shows it and \
                 sends an answer by SMTP, on both versions [C:run]",
            ),
            Fact::c(
                NetProgram::SentAlone,
                "survey:runs: 05.22: Organiser, Synchronisation: the settings saved from the operator's message; contacts \
                 and calendar then the same as the service's, new ones in both directions, twice [C:run]; without a \
                 hardware version the phone starts again as a session begins, with one it goes through [C:run]",
            ),
        )
    },
    legality: &[],
};
