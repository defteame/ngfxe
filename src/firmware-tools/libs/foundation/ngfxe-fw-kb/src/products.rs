// SPDX-License-Identifier: MPL-2.0

//! Type designator → its aliases, model names, generation, family, image platform, main ASICs and scope, for every
//! product type of the product catalog (all three generations). A hint for cross-checks and display: generation facts
//! come from the flash tokens, which win a disagreement.
//!
//! Generated from the catalog. `cargo xtask catalog gen` writes the rows ([`PRODUCTS`], `products/table.rs`), one
//! per catalog folder, as the catalog spells them; its `--check` (in `validate`'s fast tier) holds the file to the
//! catalog. No row is kept by hand: a correction is made in the catalog, with its evidence. This file keeps the row
//! type, the lookups and the rules the generator follows; `tests/tables.rs` holds the rows to the rules.
//!
//! Derived by the generator, not stated by the catalog: a row's [`KbProduct::platform`], from its family
//! ([`FamilySlug::image_platforms`]), `dct4-ape` where a `upp` board carries an application node beside its modem, and
//! its generation's (`dct4`, `bb5`, `dct3`) where the family is unknown. Product types whose builds one image names
//! (`RH-30`/`RH-31`, `RM-72`/`RM-73`) get one family and one platform.
//!
//! A row's family is the product's fact ([`KbProduct::family`]), not its platform's: the catalog's `summary.family`,
//! held by `tests/tables.rs` to the main ASIC's line, the generation and the image platform. A designator normalises by
//! either grammar of [`crate::designator`] (general or DCT-3), and [`resolve`] takes either.

use ngfxe_fw_core::{FamilySlug, Generation, ImagePlatform};

mod table;

pub use table::PRODUCTS;

/// One product row: a product type of the catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KbProduct {
    /// The normalised type designator (`RH-20`), as the catalog settled it.
    pub designator: &'static str,
    /// Other spellings of the designator (`NHM-8NX` for `NHM-8`), each normalised; [`resolve`] finds the row by them.
    pub aliases: &'static [&'static str],
    /// The model names, the model first (`["2125", "2125i", "2126", …]`), as the catalog spells them.
    pub names: &'static [&'static str],
    /// The generation the catalog files it under (its generation folder).
    pub generation: Generation,
    /// Its family (its main modem ASIC's line); `None` where nothing settles it (the catalog's `unknown`).
    pub family: Option<FamilySlug>,
    /// The image platform its images are of (derived by the generator; see the module docs).
    pub platform: ImagePlatform,
    /// The main ASICs as the catalog spells them: the modem's die first, alternatives by hardware revision, then the
    /// further nodes' dies (an OMAP application engine); empty where none is named.
    pub main_asic: &'static [&'static str],
    /// In or out of the implementation scope, and why out.
    pub scope: Scope,
    /// Its folder under the catalog's root (`dct4/6220-rh20`), where every value of the row is stated with evidence.
    pub src: &'static str,
}

/// Whether a product type is in the implementation scope (the catalog's `summary.scope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// In the scope.
    In,
    /// Out, and why.
    Out(OutOfScope),
}

/// Why a product type is out of the implementation scope (the catalog's `summary.scope_reason`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutOfScope {
    /// Its radio system: CDMA.
    Cdma,
    /// Its radio system: TDMA.
    Tdma,
    /// Its class: a fixed or data terminal.
    Terminal,
    /// Its class: a car phone.
    Car,
    /// Its family, `juno`: listed and not asked for.
    Juno,
}

impl OutOfScope {
    /// Every reason, in the catalog schema's order.
    pub const ALL: [OutOfScope; 5] = [
        OutOfScope::Cdma,
        OutOfScope::Tdma,
        OutOfScope::Terminal,
        OutOfScope::Car,
        OutOfScope::Juno,
    ];

    /// The catalog's spelling (`cdma`, `tdma`, `terminal`, `car`, `juno`).
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            OutOfScope::Cdma => "cdma",
            OutOfScope::Tdma => "tdma",
            OutOfScope::Terminal => "terminal",
            OutOfScope::Car => "car",
            OutOfScope::Juno => "juno",
        }
    }

    /// The reason the catalog spells `slug`.
    #[must_use]
    pub fn from_slug(slug: &str) -> Option<OutOfScope> {
        OutOfScope::ALL.into_iter().find(|r| r.slug() == slug)
    }
}

/// The row of an already normalised designator.
#[must_use]
pub fn find(designator: &str) -> Option<&'static KbProduct> {
    PRODUCTS
        .binary_search_by(|p| p.designator.cmp(designator))
        .ok()
        .and_then(|i| PRODUCTS.get(i))
}

/// The row of a designator in any accepted spelling (by either grammar, [`crate::normalise_any`]: `rh20` finds
/// `RH-20`, `nse1` finds `NSE-1`), or of one of its aliases (`NHM-8NX` finds `NHM-8`).
#[must_use]
pub fn resolve(spelling: &str) -> Option<&'static KbProduct> {
    let d = crate::normalise_any(spelling)?;
    find(d.as_str()).or_else(|| PRODUCTS.iter().find(|p| p.aliases.contains(&d.as_str())))
}
