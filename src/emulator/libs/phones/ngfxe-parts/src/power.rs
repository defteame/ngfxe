// SPDX-License-Identifier: MPL-2.0

//! Battery packs, a current gauge and a memory card interface.

use ngfxe_desc::{BatteryPack, CurrentGaugePart, Ev, Fact, MmcInterfacePart, ModelKey};

/// Lester, the 2.85 V card supply and level shifter. The two enables are the board's.
pub static LP3928_4341761: MmcInterfacePart = MmcInterfacePart {
    name: "LP3928TLX-1828",
    nokia_code: Fact::c(4_341_761, wd2_rohs!("N470")),
};

/// A 3.0 V regulator with one enable, the first two-node Communicators' card supply.
pub static LP3985_4341715: MmcInterfacePart = MmcInterfacePart {
    name: "LP3985ITLX-3.0",
    nokia_code: Fact::c(4_341_715, ape_cmt_manual!("02", "parts p. 32")),
};

/// The internal resistance the battery scenario assumes for a pack (\[S\]: nothing measures it).
const R_INT_150: Fact<u32> = Fact::s(150, "survey:boards (the scenario needs it and nothing measures it)");

/// BLB-2 Li-ion pack, using the 750 mAh rating in Nokia's 8310 specification.
pub static BLB2_750MAH: BatteryPack = BatteryPack {
    name: "BLB-2",
    capacity_mah: Fact::c(750, "ngfxe:docs/architecture/families/upp.md#early-upp-bring-up"),
    r_int_mohm: R_INT_150,
};

/// A BLD-3 Li-ion pack rated 780 mAh (cut-off 3.1 V, charged to 4.2 V), as one system module manual rates it.
pub static BLD3_780MAH: BatteryPack = BatteryPack {
    name: "BLD-3",
    capacity_mah: Fact::c(780, "survey:boards"),
    r_int_mohm: R_INT_150,
};

/// A BLD-3 Li-ion pack rated 720 mAh, as another system module manual rates it. Two literals: the manuals disagree,
/// and each board keeps its own manual's figure.
pub static BLD3_720MAH: BatteryPack = BatteryPack {
    name: "BLD-3",
    capacity_mah: Fact::c(720, "survey:boards (that product's system module manual)"),
    r_int_mohm: R_INT_150,
};

/// A BL-5B Li-ion pack: 760 mAh as Nokia published it and one table of its level 1–2 manual gives it, 850 mAh in
/// another table of that manual. Candidates, the published figure chosen.
pub static BL5B: BatteryPack = BatteryPack {
    name: "BL-5B",
    capacity_mah: Fact::Candidates {
        values: &[
            (
                760,
                Ev::c(
                    "survey:dossiers (the general chapter's parts table; the level 1-2 manual's one table); \
                     the catalog's spec.battery cell (Nokia's page) [W]",
                ),
            ),
            (850, Ev::c("survey:dossiers (the level 1-2 manual's other table)")),
        ],
        chosen: 0,
    },
    r_int_mohm: R_INT_150,
};

/// ZOCUS-C, the TIKU EDGE boards' current gauge: it counts the battery's current through a 3 mΩ sense resistor, on the
/// power companion's CBUS at device 4, clocked by the sleep clock. No document describes its registers; its interrupt
/// pin is not connected.
pub static ZOCUS_C_4341705: CurrentGaugePart = CurrentGaugePart {
    name: "ZOCUS-C (LM3820)",
    nokia_code: Fact::c(
        4_341_705,
        "survey:tiku-wd2: the parts list's N120, 'ZOCUS-C LM3820', 4341705",
    ),
    model: Fact::c(
        ModelKey("zocus"),
        "survey:firmware: the TIKU EDGE builds' gauge driver (05.50's register table at 0x7323B8: ten rows, eight \
         registers named by its callers), answered by ngfxe-part-power's register file",
    ),
};

/// BL-5C, the TIKU EDGE boards' battery: 850 mAh, three contacts and no temperature pin (the thermistor is on the
/// board).
pub static BL5C: BatteryPack = BatteryPack {
    name: "BL-5C",
    capacity_mah: Fact::c(850, "survey:tiku-wd2: BL-5C 850 mAh"),
    r_int_mohm: R_INT_150,
};

/// BL-5C on a UPP board: the same 850 mAh pack, with the internal resistance the battery scenario assumes, which the
/// UPP node's battery model needs (\[S\], as every other pack's). Two literals: the TIKU boards' leaves it unknown, as
/// their node reads none, and keeps their digests.
pub static BL5C_UPP: BatteryPack = BatteryPack {
    name: "BL-5C",
    capacity_mah: Fact::c(850, "survey:tiku-wd2: BL-5C 850 mAh"),
    r_int_mohm: R_INT_150,
};

/// BL-5C in the 900 mAh issue the Nokia 1600's manual gives (`doc:rh64/1600_rh-64_service_manual` p. 18, 182), with
/// the internal resistance the battery scenario assumes.
pub static BL5C_900MAH: BatteryPack = BatteryPack {
    name: "BL-5C",
    capacity_mah: Fact::c(900, "survey:boards (the board's service manual p. 18, 182)"),
    r_int_mohm: R_INT_150,
};

/// BP-5L Li-polymer pack, 1300 mAh.
pub static BP5L_1300MAH: BatteryPack = BatteryPack {
    name: "BP-5L",
    capacity_mah: Fact::c(1300, ape_cmt_manual!("06", "BB p. 29-30, and 01, general, p. 6")),
    r_int_mohm: R_INT_150,
};
