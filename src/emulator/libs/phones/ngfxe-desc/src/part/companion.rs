// SPDX-License-Identifier: MPL-2.0

//! Companion parts (L5): the PMIC dies beside a SoC, each with its register model.

use crate::companion::ccont::CcontFacts;
use crate::companion::retu::RetuFacts;
use crate::companion::tahvo::TahvoFacts;
use crate::companion::uem::UemFacts;
use crate::digest::{DigestRecord, DigestWriter, digest_fields, digest_record};
use crate::fact::Fact;
use crate::part::ModelKey;

/// A companion part's facts, one variant per register-map lineage (the chip-names rule). A chip beside the PMIC outside
/// every lineage is a part of the node (DCT-3's COBBA, a [`CodecPart`](crate::part::CodecPart), and CHAPS, a
/// [`ChargerPart`](crate::part::ChargerPart)).
#[derive(Clone, Copy, Debug)]
pub enum CompanionFacts {
    /// A UEM-lineage part.
    Uem(UemFacts),
    /// DCT-3's CCONT.
    Ccont(CcontFacts),
    /// BB5's Retu.
    Retu(RetuFacts),
    /// BB5's Tahvo, Retu's partner.
    Tahvo(TahvoFacts),
}

impl CompanionFacts {
    /// The part's lineage.
    pub const fn lineage(&self) -> CompanionLineage {
        match self {
            CompanionFacts::Uem(_) => CompanionLineage::Uem,
            CompanionFacts::Ccont(_) => CompanionLineage::Ccont,
            CompanionFacts::Retu(_) => CompanionLineage::Retu,
            CompanionFacts::Tahvo(_) => CompanionLineage::Tahvo,
        }
    }
}

/// A companion lineage by name, one per [`CompanionFacts`] variant: what a family's
/// [`Capabilities`](crate::product::Capabilities) list PMIC models for, and what [`CompanionFacts::lineage`] returns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompanionLineage {
    /// The UEM lineage.
    Uem,
    /// DCT-3's CCONT.
    Ccont,
    /// BB5's Retu.
    Retu,
    /// BB5's Tahvo.
    Tahvo,
}

impl CompanionLineage {
    /// The lineage as a refusal names it (`"UEM"`).
    pub const fn name(self) -> &'static str {
        match self {
            CompanionLineage::Uem => "UEM",
            CompanionLineage::Ccont => "CCONT",
            CompanionLineage::Retu => "Retu",
            CompanionLineage::Tahvo => "Tahvo",
        }
    }
}

/// A companion part: a Nokia code on a parts list, and its register model.
///
/// Parts share a model unless their register maps differ; each part's literal gives the evidence for its model.
#[derive(Clone, Copy, Debug)]
pub struct CompanionPart {
    /// The id a board names, part of the machine configuration hash (`"uemk-edge"`); it must not change.
    pub id: &'static str,
    /// A one-line title.
    pub title: &'static str,
    /// The Nokia part code.
    pub nokia_code: Fact<u32>,
    /// Its register model.
    pub model: Fact<ModelKey>,
    /// Its facts, in its lineage's shape.
    pub facts: CompanionFacts,
}

impl CompanionPart {
    /// The UEM facts, when this is a UEM-family part.
    pub const fn uem(&self) -> Option<&UemFacts> {
        match &self.facts {
            CompanionFacts::Uem(f) => Some(f),
            _ => None,
        }
    }
}

// The machine digest's entries (`crate::digest`).

/// The lineage's key and the part's facts.
impl DigestRecord for CompanionFacts {
    fn entries(&self, w: &mut DigestWriter<'_>) {
        match self {
            CompanionFacts::Uem(f) => {
                w.variant("uem");
                f.entries(w);
            }
            CompanionFacts::Ccont(f) => {
                w.variant("ccont");
                f.entries(w);
            }
            CompanionFacts::Retu(f) => {
                w.variant("retu");
                f.entries(w);
            }
            CompanionFacts::Tahvo(f) => {
                w.variant("tahvo");
                f.entries(w);
            }
        }
    }
}

digest_fields!(CompanionPart {
    id => "id",
    nokia_code => "nokia-code",
    model => "model",
    facts => "facts",
} skip { title });

digest_record!(CompanionFacts);
