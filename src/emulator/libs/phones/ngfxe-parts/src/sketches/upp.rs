// SPDX-License-Identifier: MPL-2.0

//! UPP-family parts only a sketch fits: the modem (CMT) side of a DCT-4 Communicator, its UEMK_EDGE and its NOR. Its
//! die is the registered [`crate::upp::UPP8M_V3_5_PBGA173`]; its cover panel is in `omap1`.
//!
//! The family survey calls the Communicators' CMT "the RH-20 chipset pair": by one Communicator's parts list (the
//! matrix row whose main ASIC is 4371105) it is the same die family and companion model, not the same parts. Its UPP8M
//! is the 173-ball v3.5 LF (as on the 3220's board) and its UEMK_EDGE the lead-free 4377029, whose facts are borrowed
//! from 4370959 \[D\].

use ngfxe_desc::companion::uem::UemFacts;
use ngfxe_desc::{CompanionFacts, CompanionPart, Fact, MemPackage, ModelKey, NorDie, NorGeometry};

use super::TIMING_UNREAD;
use crate::uem::SELFTEST_LOOPS_UEMK;

/// The matrix row the facts below are read from.
const ROW: &str = "survey:boards (the matrix row whose main ASIC is 4371105: the \
                   parts list pp.6-7, 27-32, the CMT side; SB-018 v3)";

/// UEMK_EDGE LF: the lead-free respin of 4370959 (the same WDENA name and TO25 package), so the same register model
/// and part facts, borrowed \[D\].
pub static UEMK_EDGE_LF: CompanionPart = CompanionPart {
    id: "uemk-edge-lf",
    title: "UEMK_EDGE LF (4377029)",
    nokia_code: Fact::c(4_377_029, ROW),
    model: Fact::d(
        ModelKey("uemk-edge"),
        "the lead-free respin of 4370959 (WDENA, TO25, TFBGA168: survey:boards; the model's part, \
         survey:boards); no firmware of a board fitting it has run against the model",
    ),
    facts: CompanionFacts::Uem(UemFacts {
        cbus_device: Fact::d(1, "4370959's (survey:boards), borrowed: the same part"),
        adc_channels: Fact::d(14, "4370959's (survey:boards), borrowed: the same part"),
        adc_bits: Fact::d(10, "4370959's (survey:boards), borrowed: the same part"),
        loops: Fact::d(
            &SELFTEST_LOOPS_UEMK,
            "4370959's (survey:boards), borrowed: the same part; unmeasured on this board",
        ),
    }),
};

/// The geometry of [`NOR_32M_DIE`]; only its size is read.
pub static NOR_32M_GEOMETRY: NorGeometry = NorGeometry {
    title: "32 Mbit x16 NOR (sector map not read)",
    regions: Fact::Unknown("no datasheet of the die is read"),
    total_bytes: Fact::c(0x0040_0000, ROW),
    bank_bytes: Fact::Unknown("no datasheet of the die is read"),
};

/// The NOR die of [`NOR_4341575`].
pub static NOR_32M_DIE: NorDie = NorDie {
    title: "32 Mbit 54 MHz NOR flash die (2M x 16)",
    jedec: Fact::Unknown("no identity read; the modem firmware's accept table is not read"),
    geometry: &NOR_32M_GEOMETRY,
    timing: &TIMING_UNREAD,
};

/// Flash 4341575, the modem's NOR, laid from the modem's image.
pub static NOR_4341575: MemPackage = MemPackage {
    nokia_code: Fact::c(4_341_575, ROW),
    desc: Fact::c("FLASH NMP DCT4 32MBIT 54MHZ PBFREE, 2Mx16", ROW),
    vendor_die: Fact::Unknown("the parts list names no vendor part"),
    nor: Some(&NOR_32M_DIE),
    ram: None,
};
