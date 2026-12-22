// SPDX-License-Identifier: MPL-2.0

//! The enabled families' flat caps indexes (`ngfxe_desc::content`): every registered build's [`ContentCaps`], made
//! from each family's builds when its crate is compiled. They hold no product, so a reader (the PC module, the install
//! flow's tests) links no catalogue.

use ngfxe_desc::SwVersion;
use ngfxe_desc::content::ContentCaps;

/// Each enabled family's index, in the catalogue's order.
const INDEXES: &[&[&ContentCaps]] = &[
    #[cfg(feature = "upp")]
    ngfxe_products_upp::content::CAPS,
    #[cfg(feature = "tiku")]
    ngfxe_products_tiku::content::CAPS,
    #[cfg(feature = "wd2")]
    ngfxe_products_wd2::content::CAPS,
    #[cfg(feature = "upp-omap1")]
    ngfxe_products_upp_omap1::content::CAPS,
];

/// Every registered build's caps, in the catalogue's order.
pub fn all() -> impl Iterator<Item = &'static &'static ContentCaps> {
    INDEXES.iter().flat_map(|i| i.iter())
}

/// The caps of the build the factory names `id` (`"rh20-0408"`).
#[must_use]
pub fn by_id(id: &str) -> Option<&'static ContentCaps> {
    all().copied().find(|c| c.id == id)
}

/// The caps of the build whose product carries `designator` and whose MCU software is `sw`.
#[must_use]
pub fn for_build(designator: &str, sw: SwVersion) -> Option<&'static ContentCaps> {
    INDEXES
        .iter()
        .find_map(|i| ngfxe_desc::content::for_build(i, designator, sw))
}
