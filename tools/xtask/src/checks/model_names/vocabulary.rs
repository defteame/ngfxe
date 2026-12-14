// SPDX-License-Identifier: MPL-2.0

//! The product-name vocabulary of `cargo xtask check-no-model-names`
//! (`docs/architecture/overview.md#model-names-rule`): the model numbers, series names, type designators, model names
//! and HWIDs model-agnostic code must not name. Only the lint reads [`entries`]; it is no fact source.
//!
//! **Two halves**. The catalog's (`model_names/catalog.rs`, **generated** by `cargo xtask catalog gen` from all three
//! generations): every designator's and alias's stem, every four-digit model number, series name (`N95`, `C7-00`) and
//! name of letters (`N-Gage`) of its names, and the HWIDs its `boards.hwid` cells name, so any product filed is in the
//! vocabulary. And [`BEYOND_CATALOG`], kept by hand: what the DCT-4 hardware matrix names that the catalog does not,
//! each entry with its sources; the tests hold it to what the catalog lacks, and the whole to the kb's product table.
//!
//! Left out on purpose: two- and three-digit models (`610`, `616`); the PT/HS/SU prefixes (accessories, but for
//! `PT-6`, a product type of the catalog). A HWID is a model name only in context (`crate::checks::model_names`).

use Kind::{ModelNumber, TypeDesignator};
use Source::{FamilySurvey, MatrixModel, MatrixType};

/// What a vocabulary entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    /// A hardware id, four hex digits (`0913`); matched on a line that names a HWID (`hwid` in an identifier, a field
    /// or a string, case ignored) — as a hex literal's value or as a delimited token —, and as a decimal literal
    /// written with its leading zero.
    Hwid,
    /// A model name of letters, whole (`N-Gage`, `N-Gage QD`); matched case-insensitively, each `-` or space in it
    /// optional, `-`, `_` or a space.
    ModelName,
    /// A four-digit marketing number (`6220`); matched with digit boundaries, and as a decimal literal's value only
    /// around `==`, `!=` or before `=>`.
    ModelNumber,
    /// A series name: a capital letter, two digits (`N95`, `E90`), or one digit and `-NN` (`C7-00`); matched
    /// case-insensitively with an alphanumeric left guard and a digit right guard (`n95_board`, `E90Board`), the
    /// one-digit form only with its `-` or `_` (`c7-00`, `c7_00`: a bare `c7` is a coprocessor register).
    SeriesName,
    /// A type designator, `PREFIX-digits` (`RH-20`); matched with an alphanumeric left guard, a digit right guard and
    /// an optional `-`/`_` (required for a two-letter prefix with one digit).
    TypeDesignator,
}

/// Where a vocabulary entry was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Source {
    /// The product catalog, all three generations: the generated half.
    Catalog,
    /// The DCT-4 hardware matrix, the `model` column, the rows whose generation starts with DCT (DCT2, DCT3, DCT4,
    /// DCT4.5): 736 rows read from 446 Nokia service archives.
    MatrixModel,
    /// The same matrix's `product_type` column, every generation (a type designator has an alphabetic prefix, so the
    /// wider coverage costs almost nothing in false positives).
    MatrixType,
    /// The family variation survey; used to corroborate names already present, so an entry carrying it was seen twice,
    /// independently.
    FamilySurvey,
}

/// One vocabulary entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The token as written (`6220`, `N95`, `RH-20`, `N-Gage`, `0913`).
    pub(crate) token: &'static str,
    /// What it is.
    pub(crate) kind: Kind,
    /// Where it was read: the tests hold the hand half's provenance, the lint reads the tokens alone.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) sources: &'static [Source],
}

pub(super) const fn n(token: &'static str, kind: Kind, sources: &'static [Source]) -> Entry {
    Entry { token, kind, sources }
}

/// The catalog's source, for the generated half.
pub(super) const CATALOG_SOURCE: &[Source] = &[Source::Catalog];

const MATRIX_MODEL: &[Source] = &[MatrixModel];
const MATRIX_TYPE: &[Source] = &[MatrixType];
const MATRIX_TYPE_FAMILY_SURVEY: &[Source] = &[MatrixType, FamilySurvey];

/// The catalog's half: generated (`model_names/catalog.rs`).
pub(crate) const CATALOG: &[Entry] = super::catalog::CATALOG;

/// What the hardware matrix names that the catalog does not: kept by hand, in its order of record (by kind, then by
/// the sources, each group by token).
#[rustfmt::skip]
pub(crate) const BEYOND_CATALOG: &[Entry] = &[
    // ---- model-number, MATRIX-MODEL ----
    n("1610", ModelNumber, MATRIX_MODEL),
    n("1611", ModelNumber, MATRIX_MODEL),
    n("1620", ModelNumber, MATRIX_MODEL),
    n("3280", ModelNumber, MATRIX_MODEL),
    n("3285", ModelNumber, MATRIX_MODEL),
    n("3340", ModelNumber, MATRIX_MODEL),
    n("3810", ModelNumber, MATRIX_MODEL),
    n("5160", ModelNumber, MATRIX_MODEL),
    n("6185", ModelNumber, MATRIX_MODEL),
    n("6366", ModelNumber, MATRIX_MODEL),
    n("7160", ModelNumber, MATRIX_MODEL),
    n("7190", ModelNumber, MATRIX_MODEL),
    n("8110", ModelNumber, MATRIX_MODEL),
    n("8146", ModelNumber, MATRIX_MODEL),
    n("8260", ModelNumber, MATRIX_MODEL),
    n("8265", ModelNumber, MATRIX_MODEL),
    n("8860", ModelNumber, MATRIX_MODEL),
    n("9210", ModelNumber, MATRIX_MODEL),
    // ---- type-designator, MATRIX-TYPE ----
    n("DTX-1", TypeDesignator, MATRIX_TYPE),
    n("NAM-1", TypeDesignator, MATRIX_TYPE),
    n("NHA-2", TypeDesignator, MATRIX_TYPE),
    n("NHA-3", TypeDesignator, MATRIX_TYPE),
    n("NHA-5", TypeDesignator, MATRIX_TYPE),
    n("NHA-9", TypeDesignator, MATRIX_TYPE),
    n("NHB-3", TypeDesignator, MATRIX_TYPE),
    n("NHC-4", TypeDesignator, MATRIX_TYPE),
    n("NHD-4", TypeDesignator, MATRIX_TYPE),
    n("NHE-3", TypeDesignator, MATRIX_TYPE),
    n("NHE-4", TypeDesignator, MATRIX_TYPE),
    n("NHE-5", TypeDesignator, MATRIX_TYPE),
    n("NHE-6", TypeDesignator, MATRIX_TYPE),
    n("NHE-8", TypeDesignator, MATRIX_TYPE),
    n("NHE-9", TypeDesignator, MATRIX_TYPE),
    n("NHK-1", TypeDesignator, MATRIX_TYPE),
    n("NHK-3", TypeDesignator, MATRIX_TYPE),
    n("NHK-4", TypeDesignator, MATRIX_TYPE),
    n("NHK-6", TypeDesignator, MATRIX_TYPE),
    n("NHN-3", TypeDesignator, MATRIX_TYPE),
    n("NHN-4", TypeDesignator, MATRIX_TYPE),
    n("NHN-5", TypeDesignator, MATRIX_TYPE),
    n("NHN-6", TypeDesignator, MATRIX_TYPE),
    n("NHP-4", TypeDesignator, MATRIX_TYPE),
    n("NHX-4", TypeDesignator, MATRIX_TYPE),
    n("NHX-7", TypeDesignator, MATRIX_TYPE),
    n("NME-2", TypeDesignator, MATRIX_TYPE),
    n("NPW-3", TypeDesignator, MATRIX_TYPE),
    n("NSB-5", TypeDesignator, MATRIX_TYPE),
    n("NSD-3", TypeDesignator, MATRIX_TYPE),
    n("NSD-6", TypeDesignator, MATRIX_TYPE),
    n("NSE-9", TypeDesignator, MATRIX_TYPE),
    n("NSW-1", TypeDesignator, MATRIX_TYPE),
    n("NSW-4", TypeDesignator, MATRIX_TYPE),
    n("NSW-5", TypeDesignator, MATRIX_TYPE),
    n("NSW-6", TypeDesignator, MATRIX_TYPE),
    n("RAE-1", TypeDesignator, MATRIX_TYPE),
    n("RAE-3", TypeDesignator, MATRIX_TYPE),
    n("RAE-5", TypeDesignator, MATRIX_TYPE),
    n("RAK-1", TypeDesignator, MATRIX_TYPE),
    n("RH-103", TypeDesignator, MATRIX_TYPE),
    n("RH-104", TypeDesignator, MATRIX_TYPE),
    n("RH-108", TypeDesignator, MATRIX_TYPE),
    n("RH-109", TypeDesignator, MATRIX_TYPE),
    n("RH-113", TypeDesignator, MATRIX_TYPE),
    n("RH-125", TypeDesignator, MATRIX_TYPE),
    n("RH-126", TypeDesignator, MATRIX_TYPE),
    n("RH-128", TypeDesignator, MATRIX_TYPE),
    n("RH-130", TypeDesignator, MATRIX_TYPE),
    n("RH-131", TypeDesignator, MATRIX_TYPE),
    n("RH-79", TypeDesignator, MATRIX_TYPE),
    n("RH-96", TypeDesignator, MATRIX_TYPE),
    n("RM-124", TypeDesignator, MATRIX_TYPE),
    n("RM-126", TypeDesignator, MATRIX_TYPE),
    n("RM-195", TypeDesignator, MATRIX_TYPE),
    n("RM-218", TypeDesignator, MATRIX_TYPE),
    n("RM-219", TypeDesignator, MATRIX_TYPE),
    n("RM-236", TypeDesignator, MATRIX_TYPE),
    n("RM-24", TypeDesignator, MATRIX_TYPE),
    n("RM-256", TypeDesignator, MATRIX_TYPE),
    n("RM-270", TypeDesignator, MATRIX_TYPE),
    n("RM-276", TypeDesignator, MATRIX_TYPE),
    n("RM-297", TypeDesignator, MATRIX_TYPE),
    n("RM-307", TypeDesignator, MATRIX_TYPE),
    n("RM-314", TypeDesignator, MATRIX_TYPE),
    n("RM-321", TypeDesignator, MATRIX_TYPE),
    n("RM-335", TypeDesignator, MATRIX_TYPE),
    n("RM-347", TypeDesignator, MATRIX_TYPE),
    n("RM-349", TypeDesignator, MATRIX_TYPE),
    n("RM-350", TypeDesignator, MATRIX_TYPE),
    n("RM-376", TypeDesignator, MATRIX_TYPE),
    n("RM-377", TypeDesignator, MATRIX_TYPE),
    n("RM-384", TypeDesignator, MATRIX_TYPE),
    n("RM-386", TypeDesignator, MATRIX_TYPE),
    n("RM-387", TypeDesignator, MATRIX_TYPE),
    n("RM-388", TypeDesignator, MATRIX_TYPE),
    n("RM-399", TypeDesignator, MATRIX_TYPE),
    n("RM-408", TypeDesignator, MATRIX_TYPE),
    n("RM-419", TypeDesignator, MATRIX_TYPE),
    n("RM-427", TypeDesignator, MATRIX_TYPE),
    n("RM-428", TypeDesignator, MATRIX_TYPE),
    n("RM-430", TypeDesignator, MATRIX_TYPE),
    n("RM-432", TypeDesignator, MATRIX_TYPE),
    n("RM-448", TypeDesignator, MATRIX_TYPE),
    n("RM-449", TypeDesignator, MATRIX_TYPE),
    n("RM-450", TypeDesignator, MATRIX_TYPE),
    n("RM-458", TypeDesignator, MATRIX_TYPE),
    n("RM-483", TypeDesignator, MATRIX_TYPE),
    n("RM-485", TypeDesignator, MATRIX_TYPE),
    n("RM-486", TypeDesignator, MATRIX_TYPE),
    n("RM-492", TypeDesignator, MATRIX_TYPE),
    n("RM-493", TypeDesignator, MATRIX_TYPE),
    n("RM-496", TypeDesignator, MATRIX_TYPE),
    n("RM-506", TypeDesignator, MATRIX_TYPE),
    n("RM-507", TypeDesignator, MATRIX_TYPE),
    n("RM-511", TypeDesignator, MATRIX_TYPE),
    n("RM-525", TypeDesignator, MATRIX_TYPE),
    n("RM-531", TypeDesignator, MATRIX_TYPE),
    n("RM-552", TypeDesignator, MATRIX_TYPE),
    n("RM-583", TypeDesignator, MATRIX_TYPE),
    n("RM-584", TypeDesignator, MATRIX_TYPE),
    n("RM-593", TypeDesignator, MATRIX_TYPE),
    n("RM-594", TypeDesignator, MATRIX_TYPE),
    n("RM-595", TypeDesignator, MATRIX_TYPE),
    n("RM-599", TypeDesignator, MATRIX_TYPE),
    n("RM-600", TypeDesignator, MATRIX_TYPE),
    n("RM-601", TypeDesignator, MATRIX_TYPE),
    n("RM-602", TypeDesignator, MATRIX_TYPE),
    n("RM-607", TypeDesignator, MATRIX_TYPE),
    n("RM-608", TypeDesignator, MATRIX_TYPE),
    n("RM-624", TypeDesignator, MATRIX_TYPE),
    n("RM-625", TypeDesignator, MATRIX_TYPE),
    n("RM-627", TypeDesignator, MATRIX_TYPE),
    n("RM-629", TypeDesignator, MATRIX_TYPE),
    n("RM-636", TypeDesignator, MATRIX_TYPE),
    n("RM-643", TypeDesignator, MATRIX_TYPE),
    n("RM-644", TypeDesignator, MATRIX_TYPE),
    n("RM-647", TypeDesignator, MATRIX_TYPE),
    n("RM-648", TypeDesignator, MATRIX_TYPE),
    n("RM-653", TypeDesignator, MATRIX_TYPE),
    n("RM-658", TypeDesignator, MATRIX_TYPE),
    n("RM-659", TypeDesignator, MATRIX_TYPE),
    n("RM-662", TypeDesignator, MATRIX_TYPE),
    n("RM-669", TypeDesignator, MATRIX_TYPE),
    n("RM-670", TypeDesignator, MATRIX_TYPE),
    n("RM-678", TypeDesignator, MATRIX_TYPE),
    n("RM-682", TypeDesignator, MATRIX_TYPE),
    n("RM-685", TypeDesignator, MATRIX_TYPE),
    n("RM-687", TypeDesignator, MATRIX_TYPE),
    n("RM-688", TypeDesignator, MATRIX_TYPE),
    n("RM-689", TypeDesignator, MATRIX_TYPE),
    n("RM-691", TypeDesignator, MATRIX_TYPE),
    n("RM-692", TypeDesignator, MATRIX_TYPE),
    n("RM-693", TypeDesignator, MATRIX_TYPE),
    n("RM-694", TypeDesignator, MATRIX_TYPE),
    n("RM-695", TypeDesignator, MATRIX_TYPE),
    n("RM-696", TypeDesignator, MATRIX_TYPE),
    n("RM-699", TypeDesignator, MATRIX_TYPE),
    n("RM-701", TypeDesignator, MATRIX_TYPE),
    n("RM-702", TypeDesignator, MATRIX_TYPE),
    n("RM-704", TypeDesignator, MATRIX_TYPE),
    n("RM-713", TypeDesignator, MATRIX_TYPE),
    n("RM-714", TypeDesignator, MATRIX_TYPE),
    n("RM-717", TypeDesignator, MATRIX_TYPE),
    n("RM-724", TypeDesignator, MATRIX_TYPE),
    n("RM-725", TypeDesignator, MATRIX_TYPE),
    n("RM-732", TypeDesignator, MATRIX_TYPE),
    n("RM-733", TypeDesignator, MATRIX_TYPE),
    n("RM-745", TypeDesignator, MATRIX_TYPE),
    n("RM-749", TypeDesignator, MATRIX_TYPE),
    n("RM-750", TypeDesignator, MATRIX_TYPE),
    n("RM-761", TypeDesignator, MATRIX_TYPE),
    n("RM-763", TypeDesignator, MATRIX_TYPE),
    n("RM-766", TypeDesignator, MATRIX_TYPE),
    n("RM-767", TypeDesignator, MATRIX_TYPE),
    n("RM-768", TypeDesignator, MATRIX_TYPE),
    n("RM-769", TypeDesignator, MATRIX_TYPE),
    n("RM-772", TypeDesignator, MATRIX_TYPE),
    n("RM-774", TypeDesignator, MATRIX_TYPE),
    n("RM-779", TypeDesignator, MATRIX_TYPE),
    n("RM-781", TypeDesignator, MATRIX_TYPE),
    n("RM-799", TypeDesignator, MATRIX_TYPE),
    n("RM-800", TypeDesignator, MATRIX_TYPE),
    n("RM-801", TypeDesignator, MATRIX_TYPE),
    n("RM-803", TypeDesignator, MATRIX_TYPE),
    n("RM-807", TypeDesignator, MATRIX_TYPE),
    n("RM-808", TypeDesignator, MATRIX_TYPE),
    n("RM-809", TypeDesignator, MATRIX_TYPE),
    n("RM-810", TypeDesignator, MATRIX_TYPE),
    n("RM-811", TypeDesignator, MATRIX_TYPE),
    n("RM-813", TypeDesignator, MATRIX_TYPE),
    n("RM-815", TypeDesignator, MATRIX_TYPE),
    n("RM-816", TypeDesignator, MATRIX_TYPE),
    n("RM-819", TypeDesignator, MATRIX_TYPE),
    n("RM-820", TypeDesignator, MATRIX_TYPE),
    n("RM-821", TypeDesignator, MATRIX_TYPE),
    n("RM-822", TypeDesignator, MATRIX_TYPE),
    n("RM-823", TypeDesignator, MATRIX_TYPE),
    n("RM-824", TypeDesignator, MATRIX_TYPE),
    n("RM-825", TypeDesignator, MATRIX_TYPE),
    n("RM-826", TypeDesignator, MATRIX_TYPE),
    n("RM-827", TypeDesignator, MATRIX_TYPE),
    n("RM-832", TypeDesignator, MATRIX_TYPE),
    n("RM-833", TypeDesignator, MATRIX_TYPE),
    n("RM-834", TypeDesignator, MATRIX_TYPE),
    n("RM-835", TypeDesignator, MATRIX_TYPE),
    n("RM-836", TypeDesignator, MATRIX_TYPE),
    n("RM-837", TypeDesignator, MATRIX_TYPE),
    n("RM-838", TypeDesignator, MATRIX_TYPE),
    n("RM-839", TypeDesignator, MATRIX_TYPE),
    n("RM-840", TypeDesignator, MATRIX_TYPE),
    n("RM-841", TypeDesignator, MATRIX_TYPE),
    n("RM-843", TypeDesignator, MATRIX_TYPE),
    n("RM-844", TypeDesignator, MATRIX_TYPE),
    n("RM-846", TypeDesignator, MATRIX_TYPE),
    n("RM-849", TypeDesignator, MATRIX_TYPE),
    n("RM-852", TypeDesignator, MATRIX_TYPE),
    n("RM-860", TypeDesignator, MATRIX_TYPE),
    n("RM-862", TypeDesignator, MATRIX_TYPE),
    n("RM-863", TypeDesignator, MATRIX_TYPE),
    n("RM-864", TypeDesignator, MATRIX_TYPE),
    n("RM-871", TypeDesignator, MATRIX_TYPE),
    n("RM-872", TypeDesignator, MATRIX_TYPE),
    n("RM-873", TypeDesignator, MATRIX_TYPE),
    n("RM-877", TypeDesignator, MATRIX_TYPE),
    n("RM-885", TypeDesignator, MATRIX_TYPE),
    n("RM-889", TypeDesignator, MATRIX_TYPE),
    n("RM-892", TypeDesignator, MATRIX_TYPE),
    n("RM-893", TypeDesignator, MATRIX_TYPE),
    n("RM-898", TypeDesignator, MATRIX_TYPE),
    n("RM-899", TypeDesignator, MATRIX_TYPE),
    n("RM-900", TypeDesignator, MATRIX_TYPE),
    n("RM-902", TypeDesignator, MATRIX_TYPE),
    n("RM-907", TypeDesignator, MATRIX_TYPE),
    n("RM-910", TypeDesignator, MATRIX_TYPE),
    n("RM-911", TypeDesignator, MATRIX_TYPE),
    n("RM-914", TypeDesignator, MATRIX_TYPE),
    n("RM-915", TypeDesignator, MATRIX_TYPE),
    n("RM-920", TypeDesignator, MATRIX_TYPE),
    n("RM-921", TypeDesignator, MATRIX_TYPE),
    n("RM-922", TypeDesignator, MATRIX_TYPE),
    n("RM-924", TypeDesignator, MATRIX_TYPE),
    n("RM-925", TypeDesignator, MATRIX_TYPE),
    n("RM-926", TypeDesignator, MATRIX_TYPE),
    n("RM-928", TypeDesignator, MATRIX_TYPE),
    n("RM-929", TypeDesignator, MATRIX_TYPE),
    n("RM-934", TypeDesignator, MATRIX_TYPE),
    n("RM-937", TypeDesignator, MATRIX_TYPE),
    n("RM-938", TypeDesignator, MATRIX_TYPE),
    n("RM-939", TypeDesignator, MATRIX_TYPE),
    n("RM-940", TypeDesignator, MATRIX_TYPE),
    n("RM-941", TypeDesignator, MATRIX_TYPE),
    n("RM-942", TypeDesignator, MATRIX_TYPE),
    n("RM-943", TypeDesignator, MATRIX_TYPE),
    n("RM-944", TypeDesignator, MATRIX_TYPE),
    n("RM-945", TypeDesignator, MATRIX_TYPE),
    n("RM-947", TypeDesignator, MATRIX_TYPE),
    n("RM-948", TypeDesignator, MATRIX_TYPE),
    n("RM-949", TypeDesignator, MATRIX_TYPE),
    n("RM-950", TypeDesignator, MATRIX_TYPE),
    n("RM-952", TypeDesignator, MATRIX_TYPE),
    n("RM-953", TypeDesignator, MATRIX_TYPE),
    n("RM-954", TypeDesignator, MATRIX_TYPE),
    n("RM-956", TypeDesignator, MATRIX_TYPE),
    n("RM-957", TypeDesignator, MATRIX_TYPE),
    n("RM-958", TypeDesignator, MATRIX_TYPE),
    n("RM-959", TypeDesignator, MATRIX_TYPE),
    n("RM-969", TypeDesignator, MATRIX_TYPE),
    n("RM-970", TypeDesignator, MATRIX_TYPE),
    n("RM-971", TypeDesignator, MATRIX_TYPE),
    n("RM-972", TypeDesignator, MATRIX_TYPE),
    n("RM-973", TypeDesignator, MATRIX_TYPE),
    n("RM-976", TypeDesignator, MATRIX_TYPE),
    n("RM-977", TypeDesignator, MATRIX_TYPE),
    n("RM-978", TypeDesignator, MATRIX_TYPE),
    n("RM-980", TypeDesignator, MATRIX_TYPE),
    n("RM-981", TypeDesignator, MATRIX_TYPE),
    n("RM-986", TypeDesignator, MATRIX_TYPE),
    n("RM-987", TypeDesignator, MATRIX_TYPE),
    n("RM-994", TypeDesignator, MATRIX_TYPE),
    n("RM-995", TypeDesignator, MATRIX_TYPE),
    n("RM-996", TypeDesignator, MATRIX_TYPE),
    n("RM-998", TypeDesignator, MATRIX_TYPE),
    n("RPE-1", TypeDesignator, MATRIX_TYPE),
    n("RX-34", TypeDesignator, MATRIX_TYPE),
    n("RX-44", TypeDesignator, MATRIX_TYPE),
    n("RX-48", TypeDesignator, MATRIX_TYPE),
    n("RX-51", TypeDesignator, MATRIX_TYPE),
    n("TFE-1", TypeDesignator, MATRIX_TYPE),
    n("TFE-2", TypeDesignator, MATRIX_TYPE),
    n("TFF-3", TypeDesignator, MATRIX_TYPE),
    n("TFK-1", TypeDesignator, MATRIX_TYPE),
    n("TFK-2", TypeDesignator, MATRIX_TYPE),
    n("THA-4", TypeDesignator, MATRIX_TYPE),
    n("THF-10", TypeDesignator, MATRIX_TYPE),
    n("THF-11", TypeDesignator, MATRIX_TYPE),
    n("THF-12", TypeDesignator, MATRIX_TYPE),
    n("THF-13", TypeDesignator, MATRIX_TYPE),
    n("THF-9", TypeDesignator, MATRIX_TYPE),
    n("THX-4", TypeDesignator, MATRIX_TYPE),
    n("THX-41", TypeDesignator, MATRIX_TYPE),
    n("THX-42", TypeDesignator, MATRIX_TYPE),
    n("THX-43", TypeDesignator, MATRIX_TYPE),
    n("TME-1", TypeDesignator, MATRIX_TYPE),
    // ---- type-designator, MATRIX-TYPE,FAMILY-SURVEY ----
    n("NHE-1", TypeDesignator, MATRIX_TYPE_FAMILY_SURVEY),
];

/// The whole vocabulary: the catalog's half, then the entries beyond it.
pub(crate) fn entries() -> impl Iterator<Item = &'static Entry> {
    CATALOG.iter().chain(BEYOND_CATALOG)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ngfxe_fw_kb::products::PRODUCTS;

    use super::{BEYOND_CATALOG, CATALOG, Entry, Kind, Source, entries};

    #[test]
    fn the_vocabulary() {
        // the hand half, kept by hand: its count of record (the catalog's half grows with the catalog)
        assert_eq!(BEYOND_CATALOG.len(), 303, "the vocabulary beyond the catalog");
        let mut tokens = BTreeSet::new();
        for e in entries() {
            // a token may be of two kinds (`6100`: a model and a HWID), never twice of one
            assert!(tokens.insert((e.token, format!("{:?}", e.kind))), "`{}` twice", e.token);
            assert!(!e.sources.is_empty(), "`{}`: no source", e.token);
            let mut sources = BTreeSet::new();
            for s in e.sources {
                assert!(sources.insert(format!("{s:?}")), "`{}`: source {s:?} twice", e.token);
            }
            let ok = match e.kind {
                Kind::Hwid => e.token.len() == 4 && e.token.bytes().all(|b| b.is_ascii_hexdigit()),
                Kind::ModelNumber => e.token.len() == 4 && e.token.bytes().all(|b| b.is_ascii_digit()),
                Kind::TypeDesignator => e.token.split_once('-').is_some_and(|(p, n)| {
                    (2..=4).contains(&p.len())
                        && p.bytes().all(|b| b.is_ascii_uppercase())
                        && !n.is_empty()
                        && n.bytes().all(|b| b.is_ascii_digit())
                }),
                Kind::ModelName => e.token.bytes().any(|b| b.is_ascii_alphabetic()),
                Kind::SeriesName => series_name(e.token) == Some(e.token),
            };
            assert!(ok, "`{}` is not a {:?}", e.token, e.kind);
        }
    }

    /// A name's series token (`N95` of `N95 8GB`, `E61` of `E61i`, `C7-00`), as the generator reads one.
    fn series_name(name: &str) -> Option<&str> {
        let b = name.as_bytes();
        let digits = b.iter().skip(1).take_while(|c| c.is_ascii_digit()).count();
        let end = match digits {
            1 if b.get(2) == Some(&b'-') && b.get(3..5).is_some_and(|x| x.iter().all(u8::is_ascii_digit)) => 5,
            2 => 3,
            _ => return None,
        };
        (b.first().is_some_and(u8::is_ascii_uppercase) && !b.get(end).is_some_and(u8::is_ascii_digit))
            .then(|| name.get(..end))
            .flatten()
    }

    /// The vocabulary names every product of the product table: each designator's and alias's `PREFIX-digits` stem and
    /// each four-digit model number and series name of its names (the lint matches a designator by its digits, so
    /// `NHL-4` covers `NHL-4U`); and its hand half holds only what the catalog's half lacks, each entry of its kind's
    /// form.
    #[test]
    fn the_vocabulary_covers_the_products() {
        let of = |kind: Kind| -> BTreeSet<&str> { entries().filter(|e| e.kind == kind).map(|e| e.token).collect() };
        let (designators, numbers, series) = (of(Kind::TypeDesignator), of(Kind::ModelNumber), of(Kind::SeriesName));
        for p in PRODUCTS {
            for d in std::iter::once(&p.designator).chain(p.aliases) {
                let (prefix, rest) = d.split_once('-').expect("a designator");
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                let stem = format!("{prefix}-{digits}");
                assert!(
                    designators.contains(stem.as_str()),
                    "{}: `{stem}` is not in the vocabulary",
                    p.designator
                );
            }
            for name in p.names {
                let m = name.as_bytes();
                for (i, w) in m.windows(4).enumerate() {
                    let bounded = !i.checked_sub(1).is_some_and(|j| m[j].is_ascii_digit())
                        && !m.get(i + 4).is_some_and(u8::is_ascii_digit);
                    if bounded && w.iter().all(u8::is_ascii_digit) {
                        let n = std::str::from_utf8(w).expect("ASCII");
                        assert!(
                            numbers.contains(n),
                            "{}: model number {n} is not in the vocabulary",
                            p.designator
                        );
                    }
                }
                if let Some(t) = series_name(name) {
                    assert!(
                        series.contains(t),
                        "{}: the series name `{t}` is not in the vocabulary",
                        p.designator
                    );
                }
            }
        }
        // the hand half beyond the catalog's
        let key = |e: &Entry| (e.token, format!("{:?}", e.kind));
        let catalog: BTreeSet<(&str, String)> = CATALOG.iter().map(key).collect();
        for e in BEYOND_CATALOG {
            assert!(
                !catalog.contains(&key(e)),
                "`{}` ({:?}) is the catalog's: drop it from BEYOND_CATALOG",
                e.token,
                e.kind
            );
            assert!(!e.sources.is_empty(), "`{}`: no source", e.token);
            assert!(
                !e.sources.contains(&Source::Catalog),
                "`{}`: the catalog's entries are generated",
                e.token
            );
        }
        for e in CATALOG {
            assert_eq!(e.sources, [Source::Catalog], "`{}`", e.token);
            let ok = match e.kind {
                Kind::Hwid => e.token.len() == 4 && e.token.bytes().all(|c| c.is_ascii_hexdigit()),
                Kind::ModelNumber => e.token.len() == 4 && e.token.bytes().all(|c| c.is_ascii_digit()),
                Kind::TypeDesignator => e.token.split_once('-').is_some_and(|(p, d)| {
                    p.bytes().all(|c| c.is_ascii_uppercase()) && !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit())
                }),
                Kind::SeriesName => e.token.len() == 3 || e.token.len() == 5,
                Kind::ModelName => !e.token.bytes().any(|c| c.is_ascii_digit()),
            };
            assert!(ok, "`{}` is no {:?}", e.token, e.kind);
        }
    }

    /// The release phones' HWIDs and designators are in the vocabulary — generated from their catalog folders, so
    /// registering one edits no hand list (the 7250i's 1040, 1455 and 1465; the 5100's 1001, 1002, 1005 and 1006).
    #[test]
    fn the_release_phones_hwids_are_in_the_vocabulary() {
        let has = |kind: Kind, token: &str| entries().any(|e| e.kind == kind && e.token == token);
        for h in ["1040", "1455", "1465", "1001", "1002", "1005", "1006"] {
            assert!(has(Kind::Hwid, h), "HWID {h}");
        }
        assert!(has(Kind::TypeDesignator, "NPM-6"));
    }
}
