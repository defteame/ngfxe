// SPDX-License-Identifier: MPL-2.0

//! Sensors (L6) a phone's software reads: a compass's converter on the power chip's control bus.

use ngfxe_desc::{CompassPart, Fact, ModelKey};

/// Nokia's MagIC 1.01 reading a Honeywell HMC1052L two-axis magnetoresistive sensor (a 5140's N302 and N303), at CBUS
/// device 7 beside the power chip.
pub static MAGIC_1_01: CompassPart = CompassPart {
    name: "MagIC 1.01",
    nokia_code: Fact::c(
        4_376_003,
        "survey:dossiers (the parts list: N302, MAGIC 1.01, TFBGA64) [C:fw]",
    ),
    sensor: Fact::c(
        "HMC1052L",
        "survey:dossiers (the parts list: N303, 2-axis magnetic sensor HMC1052L) [C:fw]",
    ),
    sensor_code: Fact::c(
        4_342_161,
        "survey:dossiers (the parts list: N303, 2-axis magnetic sensor HMC1052L) [C:fw]",
    ),
    id: Fact::s(
        0x0010,
        "survey:dossiers (3.17's presence test takes register 0's bits 7-4 equal to 1, 0x010EE246; a probe \
         answering 0x10 found and the compass run, 0xF0 not) [C:run]; the low nibble and the high byte chosen 0",
    ),
    counts_per_mgauss: Fact::c(
        2,
        "survey:dossiers (the system module chapter: 0.5 mGauss a digit) [C:fw]",
    ),
    model: Fact::s(
        ModelKey("magic"),
        "ngfxe-part-sensor's magic: the register file 3.17's driver works and a measurement from the field a person \
         sets (survey:dossiers)",
    ),
};
