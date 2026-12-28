// SPDX-License-Identifier: MPL-2.0

//! The part catalogue: dies, companions, memories, panels, cameras and the other parts boards fit — never products.
//!
//! Each literal is an `ngfxe-desc` descriptor whose hardware facts are `Fact`s citing their source by its id in the
//! product catalog's `sources.yaml`. A literal shared between parts (two companions answered by one register model, one
//! sector map for three NOR dies) says why, with the measurement.
//!
//! No product is named in code (the model-names rule; a comment may name one as provenance). The boards that fit these
//! parts are in `ngfxe-products-*`.
//!
//! Feature `sketches` adds the parts only the descriptor sketches fit.

#![no_std]

// The citations whose source ids spell a product's designator or model number, each spelled once here (the
// model-names rule allows them in a citation alone): a renamed id changes one line.

/// Cites ngfxe's static reading of the first WD2 product's builds and the register census of its retail build (a
/// `survey:` id of the catalog's sources): `$rest`, literals or citations, names the part read.
macro_rules! wd2_builds {
    ($($rest:expr),+ $(,)?) => {
        concat!("survey:wd2-7610 ", $($rest),+) // not-a-model-name: the source's id
    };
}

/// Cites ngfxe's measurements of one retail unit of the first WD2 product with a probe (a `survey:` id of the
/// catalog's sources): `$rest`, literals or citations, names the reading.
macro_rules! wd2_unit {
    ($($rest:expr),+ $(,)?) => {
        concat!("survey:rh51-handset ", $($rest),+) // not-a-model-name: the source's id
    };
}

/// Cites a chapter of the level 3/4 service manual (issue 3) of the product type whose main ASIC is UPP_WD2 v3.2E
/// (4377007): `$nn` its number, `$rest` its name and the page (`wd2_manual!("02", "partslist p. 19")`).
macro_rules! wd2_manual {
    ($nn:literal, $rest:literal) => {
        concat!("doc:rh51/Iss3/", $nn, "-rh51-", $rest) // not-a-model-name: the document set's id
    };
}

/// Cites the schematics (version 5.0) of the same product type: `$rest` names the sheet (`"sheet A-5"`).
macro_rules! wd2_schematics {
    ($rest:literal) => {
        concat!("doc:rh51/Schematics 5.0 ", $rest) // not-a-model-name: the document set's id
    };
}

/// The new parts on the RoHS NH4_055 (SB-054, issue 2).
macro_rules! wd2_rohs {
    ($rest:literal) => {
        concat!(
            "doc:nhl10/SB/RoHS_compliant_components_for_NHL-10_version_2 p. 2 ", // not-a-model-name: the bulletin's id
            $rest
        )
    };
}

/// Cites ngfxe's reading of the first two-node DCT-4 Communicator's builds (a `survey:` id of the catalog's sources):
/// `$rest` names the part read.
macro_rules! ape_cmt_builds {
    ($rest:literal) => {
        concat!("survey:9500 ", $rest) // not-a-model-name: the source's id
    };
}

/// Cites a chapter of the same product type's level 3/4 service manual (issue 1): `$nn` its number, `$rest` its name
/// and the page (`ape_cmt_manual!("02", "parts p. 28")`).
macro_rules! ape_cmt_manual {
    ($nn:literal, $rest:literal) => {
        concat!("doc:ra2/Iss1/", $nn, "-ra2-", $rest) // not-a-model-name: the document set's id
    };
}

/// Cites the bulletin on special components (SB-009) of the second two-node DCT-4 Communicator, whose cover display is
/// the first's: `$rest` the page.
macro_rules! ape_cmt_second_parts {
    ($rest:literal) => {
        concat!("doc:rae6/SB-009_Special_component_handling_for_RAE-6 ", $rest) // not-a-model-name: the bulletin's id
    };
}

/// Cites ngfxe's reading of the builds of the two-node DCT-4 phone with a touch screen (a `survey:` id of the catalog's
/// sources): `$rest` names the part read.
macro_rules! ape_touch_builds {
    ($rest:literal) => {
        concat!("survey:7710 ", $rest) // not-a-model-name: the source's id
    };
}

/// Cites a chapter of the level 3/4 service manual (issue 1) of the two-node DCT-4 phone with a touch screen: `$nn` its
/// number, `$rest` its name and the page (`ape_touch_manual!("02", "partslist p. 21")`).
macro_rules! ape_touch_manual {
    ($nn:literal, $rest:literal) => {
        concat!("doc:rm12/Iss1/", $nn, "-rm-12-", $rest) // not-a-model-name: the document set's id
    };
}

/// Cites the schematics (version 4.0) of the same product type: `$rest` names the page.
macro_rules! ape_touch_schematics {
    ($rest:literal) => {
        concat!("doc:rm12/Schematics_4.0 ", $rest) // not-a-model-name: the document set's id
    };
}

/// Cites the bulletin on spare parts (SB-005) of the same product type: `$rest` names the part.
macro_rules! ape_touch_spares {
    ($rest:literal) => {
        concat!(
            "doc:rm12/Service_Bulletins/Spare_parts_and_SWAP_packages_", // not-a-model-name: the bulletin's id
            "levels_3_and_4_version_14.doc SB-005 ",
            $rest
        )
    };
}

pub mod audio;
pub mod camera;
pub mod combo;
pub mod fm;
pub mod ir;
pub mod nand;
pub mod nor;
pub mod omap1;
pub mod panels;
pub mod power;
pub mod ram;
pub mod rf;
pub mod rx_tuning;
pub mod sensor;
#[cfg(feature = "sketches")]
pub mod sketches;
pub mod tiku;
pub mod uem;
pub mod upp;
pub mod usb;
pub mod wd2;
pub mod wireless;
