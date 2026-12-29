// SPDX-License-Identifier: MPL-2.0

//! Camera parts (L6): the STV0900 hardware accelerator the UPP talks to over the UIF camera port, and the CIF camera
//! module behind it.

use ngfxe_desc::{CameraHwaPart, CameraModulePart, CellSize, Fact, ModelKey};

/// STV0900 v3.2 in a 6×6 BGA (D970). A later spare-parts list carries 4371103, "STV0900 V4.0"; no document says the
/// two are register-compatible.
pub static STV0900_V3_2: CameraHwaPart = CameraHwaPart {
    id: "stv0900-v3.2",
    title: "HW ACCELERATOR STV0900V3.2",
    nokia_code: Fact::c(4_370_955, "survey:boards (D970: the parts grid list and the schematic)"),
    model: Fact::c(
        ModelKey("stv0900-3"),
        "survey:boards (the host side of its command set)",
    ),
};

/// STV0900 v3.1, from a level 3/4 parts list.
///
/// Answered by the v3.2 model, measured: the firmware's camera pin struct (RAM `0xC754`, from flash
/// `0x015F3C84`) is byte-identical to the v3.2 board's, and the 03.10 build probes the revision itself (a status
/// byte, bit 3).
pub static STV0900_V3_1: CameraHwaPart = CameraHwaPart {
    id: "stv0900-v3.1",
    title: "HW ACCELERATOR STV0900V3_1",
    nokia_code: Fact::Unknown("the level 3/4 parts list's code for this row is not read here"),
    model: Fact::c(
        ModelKey("stv0900-3"),
        "survey:boards (the pin struct byte-identical; 03.10 probes the revision)",
    ),
};

/// The CIF camera module: a VV6450 sensor, 352 × 288, 5.6 µm pixels. Bulletins declare 4858021 interchangeable with
/// it; the host never talks to the sensor directly, so a sensor change is invisible above the accelerator.
pub static CIF_4858003: CameraModulePart = CameraModulePart {
    title: "CIF CAMERA MODULE, CCP/CCI",
    nokia_code: Fact::c(4_858_003, "survey:boards (I012)"),
    sensor: Fact::c("VV6450", "survey:boards (the system module manual p.30)"),
    size: Fact::c(CellSize { w: 352, h: 288 }, "survey:boards"),
};

/// The STV0900BE (D1470), the VGA boards' camera accelerator, answered by the v3.x model \[S\]: its control lines are
/// the v3.2 board's (GenIO 26, 27, 28 and 3), and RH-37's builds up to 04.94 carry only the v3.x driver \[C:fw\]. 06.22
/// also carries a register-level protocol a later substitute part may speak \[D\].
pub static STV0900BE: CameraHwaPart = CameraHwaPart {
    id: "stv0900be",
    title: "HW ACCELERATOR STV0900BE",
    nokia_code: Fact::c(
        4_377_033,
        "survey:dossiers (the catalog's silicon.companions cells: D1470, the parts list p.15)",
    ),
    model: Fact::s(
        ModelKey("stv0900-3"),
        "survey:dossiers (the v3.x model until the part's own protocol is settled); survey:dossiers (the v3.2 \
         board's control lines); survey:boards (06.22's register-level driver beside the v3.x one)",
    ),
};

/// The VGA camera module (I011), 640 × 480, behind the STV0900BE. Another product's parts list names the same code
/// "CAMERA MODULE SMOP1.5 VGA VS6560".
pub static VGA_4858023: CameraModulePart = CameraModulePart {
    title: "VGA CAMERA MODULE",
    nokia_code: Fact::c(
        4_858_023,
        "survey:dossiers (the catalog's parts.camera cells: I011, the parts list p.6)",
    ),
    sensor: Fact::c(
        "VS6560", // not-a-model-name: the sensor's own name
        "the product catalog, the parts.camera cells of two later products' folders: 'CAMERA MODULE \
         SMOP1.5 VGA VS6560', code 4858023 (the same code)", // not-a-model-name: the sensor's own name
    ),
    size: Fact::c(
        CellSize { w: 640, h: 480 },
        "survey:dossiers (the catalog's parts.camera: 480 x 640; the system module chapter pp.24-27)",
    ),
};

/// The TIKU EDGE boards' VGA camera module: Toshiba's TCM8100MD raw sensor on the die's camera port, controlled by I²C
/// on two pins. Its successor is 4858025.
pub static TCM8100MD_4858009: CameraModulePart = CameraModulePart {
    title: "VGA module TCM8100MD",
    nokia_code: Fact::c(
        4_858_009,
        "survey:tiku-wd2: VGA module TCM8100MD 4858009 (4858025 its successor)",
    ),
    sensor: Fact::c("TCM8100MD", "survey:tiku-wd2: VGA module TCM8100MD, raw on CCP"),
    size: Fact::c(CellSize { w: 640, h: 480 }, "survey:tiku-wd2: a VGA sensor"),
};

/// The lead-free successor to [`TCM8100MD_4858009`], carrying the same VGA sensor \[C:fw\].
pub static TCM8100MD_4858025: CameraModulePart = CameraModulePart {
    title: "Lead-free VGA module TCM8100MD",
    nokia_code: Fact::c(4_858_025, wd2_rohs!("I015")),
    sensor: Fact::c(
        "TCM8100MD",
        wd2_rohs!("I015, also named in the level 1–3 spare parts list"),
    ),
    size: Fact::c(CellSize { w: 640, h: 480 }, wd2_rohs!("I015, VGA")),
};

/// The first two-node DCT-4 Communicator's camera module: the VGA sensor of [`TCM8100MD_4858009`] on eight parallel
/// lines. No document names the sensor.
pub static TCM8100MD_4858041: CameraModulePart = CameraModulePart {
    title: "CAMERA MODULE",
    nokia_code: Fact::c(
        4_858_041,
        ape_cmt_manual!("02", "parts p. 7 (I210 'CAMERA MODULE', 4858041)"),
    ),
    sensor: Fact::d(
        "TCM8100MD",
        ape_cmt_builds!(
            "(the software, 05.22: its CamPdd.pdd has the I²C address, the registers, the size codes and the start of the \
             drivers of 4858009 and 4858025) [C:fw]"
        ),
    ),
    size: Fact::c(
        CellSize { w: 640, h: 480 },
        ape_cmt_manual!(
            "06",
            "BB pp. 7, 16 (VGA, 15 pictures a second, 30 at a quarter of it and below)"
        ),
    ),
};

/// The 7610's camera module: a sensor with a JPEG coder of its own on WD2's camera port, controlled by I²C on two pins.
/// Its driver names it "TSB" "M-X"; the maker's part number is not known.
pub static MX_4858045: CameraModulePart = CameraModulePart {
    title: "CAMERA MODULE",
    nokia_code: Fact::c(
        4_858_045,
        wd2_manual!("02", "partslist p. 6 (I012 'CAMERA MODULE', 4858045)"),
    ),
    sensor: Fact::c(
        "M-X",
        wd2_builds!(
            "4.0421.4's camera driver (camxpdd.pdd) names its sensor 'TSB' 'M-X', and nothing else in the image ",
            "names a sensor"
        ),
    ),
    size: Fact::c(
        CellSize { w: 1152, h: 864 },
        wd2_builds!("the camera driver's largest picture, size 0 of the sensor's picture register"),
    ),
};

/// The 7710's camera module: the sensor of [`MX_4858045`] with its JPEG coder, its pictures sent on a serial line to a
/// converter (N4434, an STCCP27) that puts them on the eight lines of the OMAP's camera interface.
pub static TCM8112MD_4858067: CameraModulePart = CameraModulePart {
    title: "1.3M CAMERA MOD. FLEX CON TCM8112MD",
    nokia_code: Fact::c(4_858_067, ape_touch_spares!("('1.3M CAMERA MOD. FLEX CON TCM8112MD')")),
    sensor: Fact::c(
        "M-X",
        ape_touch_builds!(
            "(the software, 4.10.0: its campdd.pdd names its sensor 'TSB' 'M-X', with the registers, the picture lengths \
             and the zoom steps of 4858045's driver) [C:fw]"
        ),
    ),
    size: Fact::c(
        CellSize { w: 1152, h: 864 },
        ape_touch_manual!("06", "troubleshooting p. 74 (1152 x 864)"),
    ),
};
