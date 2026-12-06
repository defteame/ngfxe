// SPDX-License-Identifier: MPL-2.0

//! The companion lineages' vocabulary (L5): one module per power-management register-map lineage, named like its
//! backend crate (`ngfxe-pmic-uem`), with a part's facts and the setup a board gives it. One lineage is one module and
//! one [`CompanionFacts`](crate::part::CompanionFacts) variant: BB5's Retu and Tahvo are two, CCONT one. DCT-3's COBBA
//! and CHAPS sit beside CCONT but are node parts ([`CodecPart`](crate::part::CodecPart),
//! [`ChargerPart`](crate::part::ChargerPart)), not lineages.
//!
//! Generic descriptor structs reach these only through enum variants ([`CompanionFacts`](crate::part::CompanionFacts),
//! [`CompanionSetup`](crate::node::CompanionSetup)), so no other lineage's literal carries a lineage's field (the
//! chip-names rule).

pub mod ccont;
pub mod retu;
pub mod tahvo;
pub mod uem;
