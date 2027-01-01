// SPDX-License-Identifier: MPL-2.0

//! A variant other than the product's reference one: the language pack and content a person chooses from their package
//! (a region's, a language's or an operator's edition of the same phone software). The factory lays any variant with
//! the same stages and checks, the content held to the chosen content pack file by file; this module adds the choice
//! and the die's name.
//!
//! - A package's own table, read by the tools ([`ngfxe_fw_facade::package::variants`]), has one entry for the product
//!   codes that lay the same files. [`reference_entry`] finds the reference variant's entry, [`pick`] the entry a
//!   person names, [`by_language`] the one that carries a language.
//! - A [`Variant`] is what a recipe lays and names. A reference variant's recipe has none: it is the build's own
//!   ([`crate::recipe::for_variant`]).
//! - [`VariantStamp`] holds the variant and its two pack files' size and SHA-256, so two kept images of one variant,
//!   one from an installer (named by its code) and one from loose files (named by its letter), are known as the same
//!   phone. A reference die's stamp has none.
//! - The marks: [`NOT_TRIALLED`] for another variant of a tested version, [`NOT_TESTED`] for a version no build
//!   registers (`crate::unlisted`), [`NOT_FULLY_TESTED`] for a build being brought up. [`mark`] gives a die's mark by
//!   the catalogue's rule.

use ngfxe_desc::{Build, ImageRole, Product};
/// A package's table of variants as the tools read it (`ngfxe_fw_facade::package`), for the factory's hosts.
pub use ngfxe_fw_facade::package::{LanguageFacts, PackageVariant, VariantRow};
use serde::{Deserialize, Serialize};

use crate::stamp::Fingerprint;

/// The mark of an untested variant, another variant of a tested version: the second line of its name wherever it
/// shows.
pub const NOT_TRIALLED: &str = "untested variant";

/// What [`NOT_TRIALLED`] means for a build of version `firmware` (`06.34`), in `ngfxe factory`'s words (the app's twin
/// is `model/library/variants.ts`).
#[must_use]
pub fn not_trialled(firmware: &str) -> String {
    format!("Untested variant: the same phone software as V {firmware}, with another language pack and content.")
}

/// The mark of an untested version, one no build registers, whatever its variant: the second line of its name wherever
/// it shows.
pub const NOT_TESTED: &str = "untested version";

/// What [`NOT_TESTED`] means for a build of version `firmware` (`05.15`) of the model `model` (`6220`), in
/// `ngfxe factory`'s words (the app's twin is `model/library/variants.ts`).
#[must_use]
pub fn not_tested(model: &str, firmware: &str) -> String {
    format!(
        "Untested version: ngfxe's tests do not run the {model}'s V {firmware}. Its display, calls or sound may not work."
    )
}

/// The mark of a build being brought up, whatever its variant: the second line of its name wherever it shows.
pub const NOT_FULLY_TESTED: &str = "not fully tested";

/// What [`NOT_FULLY_TESTED`] means for a build of version `firmware` (`03.52`) of the model `model` (`6020`), in
/// `ngfxe factory`'s words (the app's twin is `model/library/variants.ts`).
#[must_use]
pub fn not_fully_tested(model: &str, firmware: &str) -> String {
    format!("Not fully tested: ngfxe's tests cover only part of the {model}'s V {firmware}.")
}

/// The mark of the die `die` (its die id): [`NOT_TRIALLED`], [`NOT_TESTED`], [`NOT_FULLY_TESTED`], or none for a
/// tested image (the catalogue's rule, `ngfxe_catalogue::support::trial`).
#[must_use]
pub fn mark(die: &str) -> Option<&'static str> {
    ngfxe_catalogue::support::trial(die).map(|t| match t {
        ngfxe_catalogue::support::Trial::NotTrialled => NOT_TRIALLED,
        ngfxe_catalogue::support::Trial::NotTested => NOT_TESTED,
        ngfxe_catalogue::support::Trial::NotFullyTested => NOT_FULLY_TESTED,
    })
}

/// The NAI file the entry `e` of the package `name`'s table lays for the build `build`; `None` for a build that lays
/// none.
///
/// # Errors
/// The build lays one and the package lacks it: named as the package's rule names it.
pub(crate) fn nai_of_entry(name: &str, build: &str, e: &PackageVariant) -> Result<Option<String>, String> {
    let letters = e.letter.as_deref().unwrap_or("?");
    match crate::set::nai_file(build, letters) {
        Some(wanted) if e.nai.is_none() => Err(format!(
            "{name} lacks {wanted}, the NAI file of {}",
            e.group().unwrap_or(letters)
        )),
        Some(_) => Ok(e.nai.clone()),
        None => Ok(None),
    }
}

/// A variant a recipe lays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    /// Its lowest product code (`0510960`); `None` for a language pack no product code names.
    pub code: Option<String>,
    /// Its group, as the package's table names it (`Euro E`); `None` where no product code names it.
    pub group: Option<String>,
    /// Its language pack's letter (`E`).
    pub letter: Option<String>,
    /// Its languages, by the pack's names, in the pack's order (`EN00`, …, `UK00`).
    pub languages: Vec<String>,
    /// The main image's flash file, where the package names it per product code (RM-37's 04.40).
    pub mcu: Option<String>,
    /// The core of a phone's application engine, whose variant is [`Variant::ppm`] and user disk [`Variant::content`];
    /// `None` for every other phone's.
    pub core: Option<String>,
    /// The language pack's flash file (a WD2 variant's: the variant, its language and operator pack).
    pub ppm: String,
    /// The content's flash file: a content pack, or a content image. Empty for a package that flashes none, and for a
    /// variant that is the whole pack.
    pub content: String,
    /// The NAI file, where the package names one (a Series 30 package's `NaiFile1`).
    pub nai: Option<String>,
}

impl Variant {
    /// The variant an entry of a package's table makes; `None` for an entry that lacks a pack. An entry that is
    /// complete without a content is a package's that flashes none; one whose pack states its own id (a WD2 variant, an
    /// extension ROM: `PackageVariant::pack_id`, its `lang.txt`) is the whole pack, with no content to lack.
    #[must_use]
    pub fn of_entry(e: &PackageVariant) -> Option<Variant> {
        Some(Variant {
            code: e.code.clone(),
            group: e.group().map(str::to_owned),
            letter: e.letter.clone(),
            languages: e.languages.iter().map(|l| l.name.clone()).collect(),
            mcu: e.mcu.clone(),
            core: e.core.clone(),
            ppm: e.ppm.clone()?,
            content: e
                .content
                .clone()
                .or_else(|| (e.complete || e.pack_id.is_some()).then(String::new))?,
            nai: e.nai.clone(),
        })
    }

    /// The files of a phone's application engine it lays, by name, in the order a flash loader writes them: the core,
    /// the variant and, where it has one, the user disk. Empty for every other phone's.
    #[must_use]
    pub fn engine(&self) -> Vec<String> {
        let files = self.core.iter().flat_map(|core| [core, &self.ppm, &self.content]);
        files.filter(|f| !f.is_empty()).cloned().collect()
    }

    /// Its slug in a die id: its lowest product code (`0510960`), else `pack-<letter>` (`pack-e`)
    /// (`ngfxe_catalogue::ids::variant_slug`).
    #[must_use]
    pub fn slug(&self) -> Option<String> {
        ngfxe_catalogue::ids::variant_slug(self.code.as_deref(), self.letter.as_deref())
    }

    /// Its name for people: its group (`Euro E`), else its languages in English (a name the tools' table lacks as the
    /// pack spells it), else its language pack's letter.
    #[must_use]
    pub fn name(&self) -> String {
        if let Some(g) = &self.group {
            return g.clone();
        }
        if !self.languages.is_empty() {
            return languages_in_english(&self.languages).join(", ");
        }
        self.letter
            .as_deref()
            .map_or_else(|| String::from("another variant"), |l| format!("language pack {l}"))
    }

    /// Its stamp, the two pack files' fingerprints given.
    #[must_use]
    pub fn stamp(&self, ppm: Fingerprint, content: Fingerprint) -> VariantStamp {
        VariantStamp {
            name: self.name(),
            code: self.code.clone(),
            group: self.group.clone(),
            letter: self.letter.clone(),
            languages: self.languages.clone(),
            ppm,
            content,
        }
    }
}

/// The id of `build`'s image of the variant of slug `variant`, laid from the product file
/// (`ngfxe_catalogue::ids::variant_die_id`): `<build id>-<slug>`, or the build's own id for `None` (the reference
/// variant). A host asks `crate::personal::build_given` for it, which builds without a product file (`-bare`) where
/// none is given.
#[must_use]
pub fn die_id_of(build: &str, variant: Option<&str>) -> String {
    ngfxe_catalogue::ids::variant_die_id(build, variant, ngfxe_desc::PmSource::ProductFile)
}

/// Languages named by a pack (`EN00`, `UKRA`) in English (the tools' table); a name the table lacks as the pack spells
/// it.
#[must_use]
pub fn languages_in_english(names: &[String]) -> Vec<String> {
    names
        .iter()
        .map(|n| ngfxe_fw_facade::window::pack_language(n).map_or_else(|| n.clone(), |l| String::from(l.english)))
        .collect()
}

/// A variant's stamp, beside the die's; absent for the reference variant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VariantStamp {
    /// Its name for people ([`Variant::name`]), for a host that does not link the tools' names table.
    #[serde(default)]
    pub name: String,
    /// Its lowest product code; absent for a language pack no product code names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// Its group, as the package names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Its language pack's letter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub letter: Option<String>,
    /// Its languages, by the pack's names, in its order.
    pub languages: Vec<String>,
    /// The language pack's flash file as given: its size and SHA-256.
    pub ppm: Fingerprint,
    /// The content's flash file as given; of no bytes for a package that flashes none.
    pub content: Fingerprint,
}

/// Whether `a` names the flash file `b` (ASCII case-insensitive: a package's names are Windows').
fn same_file(a: Option<&str>, b: Option<&str>) -> bool {
    a.zip(b).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))
}

/// The entry of `entries` (a package of `build`'s, [`ngfxe_fw_facade::package::variants`]) that is `product`'s
/// reference variant: the one whose rows hold the catalogue's reference code (`Product.reference_variant`; RH-20's is
/// not its entry's lowest), else the one that lays the build's pinned members (for a build that pins no content, a
/// whole pack's: an entry with no content). A build that pins no language pack, that of a phone with an application
/// engine, is found by its code alone: no entry names the engine's files.
#[must_use]
pub fn reference_entry(product: &Product, build: &Build, entries: &[PackageVariant]) -> Option<usize> {
    if let Some(code) = product.reference_variant.and_then(|v| v.code.value())
        && let Some(i) = entries.iter().position(|e| e.codes().any(|c| c == code))
    {
        return Some(i);
    }
    let pins = build.pins?;
    let content = pins
        .member(ImageRole::Ucp)
        .or_else(|| pins.member(ImageRole::ContentImage));
    entries.iter().position(|e| {
        same_file(e.ppm.as_deref(), pins.member(ImageRole::Ppm))
            && (same_file(e.content.as_deref(), content) || (e.content.is_none() && content.is_none()))
            && e.mcu
                .as_deref()
                .is_none_or(|m| same_file(Some(m), pins.member(ImageRole::Mcu)))
    })
}

/// The entry of `entries` laid where nobody chooses one: the tested or reference variant's, `reference`; for a package
/// of `product` without it (another region's, an operator's), the first whole entry with the reference variant's
/// language pack, else the first whole one with English, else the first whole one.
#[must_use]
pub fn default_entry(product: &Product, reference: Option<usize>, entries: &[PackageVariant]) -> Option<usize> {
    let first = |fits: &dyn Fn(&PackageVariant) -> bool| entries.iter().position(|e| e.complete && fits(e));
    let letter = product.reference_variant.and_then(|v| v.pack(ImageRole::Ppm));
    let same_pack =
        |e: &PackageVariant| letter.is_some_and(|l| e.letter.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(l)));
    let english = |e: &PackageVariant| {
        e.languages
            .iter()
            .any(|l| l.tag.as_deref().is_some_and(|t| t == "en" || t.starts_with("en-")))
    };
    reference
        .or_else(|| first(&same_pack))
        .or_else(|| first(&english))
        .or_else(|| first(&|_| true))
}

/// A variant as a person names it ([`pick`], [`by_language`]): a package's table's, or one the files given offer
/// ([`crate::personal::Offer`]).
pub trait Named {
    /// Its rows: each product code and the group its file names, ascending.
    fn rows(&self) -> &[VariantRow];
    /// Its language pack's letter.
    fn letter(&self) -> Option<&str>;
    /// Its languages.
    fn languages(&self) -> &[LanguageFacts];
}

impl Named for PackageVariant {
    fn rows(&self) -> &[VariantRow] {
        &self.rows
    }

    fn letter(&self) -> Option<&str> {
        self.letter.as_deref()
    }

    fn languages(&self) -> &[LanguageFacts] {
        &self.languages
    }
}

/// The entry of `entries` a person names by `what`: a product code of its rows (`0510960`), a die id's slug (`pack-e`),
/// its group's name (`Euro E`, any case), or its language pack's letter (`E`).
///
/// # Errors
/// No entry is so named, or the name fits several (each listed by its code).
pub fn pick<E: Named>(entries: &[E], what: &str) -> Result<usize, String> {
    let what = what.trim();
    if let Some(i) = entries.iter().position(|e| e.rows().iter().any(|r| r.code == what)) {
        return Ok(i);
    }
    let code = |e: &E| e.rows().first().map(|r| r.code.clone());
    let slug = |e: &E| ngfxe_catalogue::ids::variant_slug(code(e).as_deref(), e.letter());
    if let Some(i) = entries.iter().position(|e| slug(e).as_deref() == Some(what)) {
        return Ok(i);
    }
    let by = |hit: &dyn Fn(&E) -> bool| -> Vec<usize> {
        (0..entries.len())
            .filter(|&i| entries.get(i).is_some_and(hit))
            .collect()
    };
    for found in [
        by(&|e| {
            e.rows()
                .iter()
                .any(|r| r.group.as_deref().is_some_and(|g| g.eq_ignore_ascii_case(what)))
        }),
        by(&|e| e.letter().is_some_and(|l| l.eq_ignore_ascii_case(what))),
    ] {
        match found.as_slice() {
            [] => {}
            [one] => return Ok(*one),
            many => return Err(several(entries, what, many)),
        }
    }
    Err(format!(
        "no variant of this package is named {what:?}: give a product code, a group's name or a language"
    ))
}

/// The entry of `entries` that carries the language `what`: its tag (`uk`), its English name (`Ukrainian`) or its own
/// name by the tools' table, or a pack's name for it (`UK00`).
///
/// # Errors
/// No entry carries it, or several do (each listed by its code and group; Russian: Euro E and Euro F).
pub fn by_language<E: Named>(entries: &[E], what: &str) -> Result<usize, String> {
    let what = what.trim();
    let carries = |e: &E| {
        e.languages().iter().any(|l| {
            l.name.eq_ignore_ascii_case(what)
                || [&l.tag, &l.english, &l.own]
                    .iter()
                    .any(|v| v.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(what)))
        })
    };
    let found: Vec<usize> = (0..entries.len())
        .filter(|&i| entries.get(i).is_some_and(carries))
        .collect();
    match found.as_slice() {
        [] => Err(format!("no variant of this package carries the language {what:?}")),
        [one] => Ok(*one),
        many => Err(several(entries, what, many)),
    }
}

/// The refusal for a name that fits several entries, listing them.
fn several<E: Named>(entries: &[E], what: &str, many: &[usize]) -> String {
    let named: Vec<String> = many
        .iter()
        .filter_map(|&i| entries.get(i))
        .map(|e| match e.rows().first() {
            Some(VariantRow { code, group: Some(g) }) => format!("{code} ({g})"),
            Some(VariantRow { code, group: None }) => code.clone(),
            None => format!("language pack {}", e.letter().unwrap_or("?")),
        })
        .collect();
    format!(
        "{} variants of this package answer to {what:?}: {} — name one by its product code",
        many.len(),
        named.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use ngfxe_fw_facade::package::{LanguageFacts, PackageVariant, VariantRow};

    use super::*;

    fn lang(name: &str, english: &str, tag: &str) -> LanguageFacts {
        LanguageFacts {
            name: String::from(name),
            id: 0,
            tag: Some(String::from(tag)),
            english: Some(String::from(english)),
            own: None,
        }
    }

    fn entry(rows: &[(&str, &str)], letter: &str, langs: &[LanguageFacts], content: &str) -> PackageVariant {
        PackageVariant {
            code: rows.first().map(|(c, _)| String::from(*c)),
            rows: rows
                .iter()
                .map(|(c, g)| VariantRow {
                    code: String::from(*c),
                    group: Some(String::from(*g)),
                })
                .collect(),
            mcu: Some(String::from("main.000")),
            version: Some(String::from("01.00")),
            container: None,
            core: None,
            ppm: Some(format!("pack.{letter}")),
            content: Some(String::from(content)),
            letter: Some(String::from(letter)),
            pack_id: None,
            languages: langs.to_vec(),
            nai: None,
            content_files: Some(3),
            complete: true,
        }
    }

    /// A package's table: Euro E (Ukrainian, Russian), Euro F (Hebrew, Russian), Euro G, an operator's G, and a pack no
    /// code names.
    fn table() -> Vec<PackageVariant> {
        let (en, ru) = (lang("EN00", "English", "en"), lang("RU00", "Russian", "ru"));
        let mut by_letter = entry(&[], "X", &[en.clone(), lang("IN00", "Indonesian", "id")], "content.x");
        by_letter.code = None;
        vec![
            entry(
                &[("0510960", "Euro E"), ("0512275", "SWAP Euro E")],
                "E",
                &[en.clone(), ru.clone(), lang("UK00", "Ukrainian", "uk")],
                "content.e",
            ),
            entry(
                &[("0510964", "Euro F")],
                "F",
                &[en.clone(), lang("IW00", "Hebrew", "he"), ru],
                "content.f",
            ),
            entry(
                &[("0510965", "Euro G"), ("0510966", "Euro G")],
                "G",
                std::slice::from_ref(&en),
                "content.g",
            ),
            entry(&[("0513812", "An Operator")], "G", &[en], "content.op"),
            by_letter,
        ]
    }

    #[test]
    fn an_entry_is_picked_by_its_code_its_slug_its_group_or_its_letter() {
        let t = table();
        assert_eq!(pick(&t, "0510960"), Ok(0), "its lowest code");
        assert_eq!(pick(&t, "0512275"), Ok(0), "any code of its rows");
        assert_eq!(pick(&t, "0510966"), Ok(2));
        assert_eq!(pick(&t, "euro f"), Ok(1), "a group's name, any case");
        assert_eq!(pick(&t, "SWAP Euro E"), Ok(0), "any row's group");
        assert_eq!(pick(&t, "pack-x"), Ok(4), "a die id's slug");
        assert_eq!(pick(&t, "x"), Ok(4), "a letter one entry has");
        let several = pick(&t, "G").unwrap_err();
        assert!(
            several.contains("0510965 (Euro G)") && several.contains("0513812 (An Operator)"),
            "{several}"
        );
        assert!(pick(&t, "Euro Q").unwrap_err().contains("no variant"));
    }

    #[test]
    fn an_entry_is_found_by_a_language_it_carries() {
        let t = table();
        assert_eq!(by_language(&t, "uk"), Ok(0), "a tag");
        assert_eq!(by_language(&t, "Ukrainian"), Ok(0), "an English name");
        assert_eq!(by_language(&t, "UK00"), Ok(0), "the pack's name");
        assert_eq!(by_language(&t, "he"), Ok(1));
        let russian = by_language(&t, "Russian").unwrap_err();
        assert!(
            russian.contains("0510960 (Euro E)") && russian.contains("0510964 (Euro F)"),
            "several: {russian}"
        );
        assert!(by_language(&t, "Klingon").unwrap_err().contains("carries"));
    }

    #[test]
    fn a_variant_is_named_by_its_group_else_its_languages() {
        let t = table();
        let e = Variant::of_entry(&t[0]).unwrap();
        assert_eq!(
            (e.slug().as_deref(), e.name()),
            (Some("0510960"), String::from("Euro E"))
        );
        let x = Variant::of_entry(&t[4]).unwrap();
        assert_eq!(x.slug().as_deref(), Some("pack-x"));
        assert_eq!(x.name(), "English, Indonesian", "the tools' table's English names");
        let unknown = Variant {
            languages: vec![String::from("EN00"), String::from("ZZ99")],
            ..x.clone()
        };
        assert_eq!(
            unknown.name(),
            "English, ZZ99",
            "a name the table lacks, as the pack spells it"
        );
        let bare = Variant {
            languages: Vec::new(),
            ..x
        };
        assert_eq!(bare.name(), "language pack X");
        let incomplete = PackageVariant {
            content: None,
            complete: false,
            ..t[0].clone()
        };
        assert_eq!(
            Variant::of_entry(&incomplete),
            None,
            "an entry that lacks a pack makes none"
        );
        // a variant that states its own id is the whole pack: no content pack to lack
        let whole = PackageVariant {
            pack_id: Some(String::from("26")),
            letter: None,
            ..incomplete
        };
        let w = Variant::of_entry(&whole).expect("a whole pack's variant");
        assert_eq!((w.content.as_str(), w.letter.as_deref()), ("", None));
        assert_eq!(w.slug().as_deref(), Some("0510960"), "known by its product code");
        let early = PackageVariant {
            content: None,
            ..t[0].clone()
        };
        assert_eq!(
            Variant::of_entry(&early).map(|v| (v.ppm, v.content)),
            Some((String::from("pack.E"), String::new())),
            "a package that flashes no content"
        );
        assert_eq!(
            not_trialled("06.34"),
            "Untested variant: the same phone software as V 06.34, with another language pack and content."
        );
        assert_eq!(
            not_tested("Demo", "01.20"),
            "Untested version: ngfxe's tests do not run the Demo's V 01.20. Its display, calls or sound may not work."
        );
        assert_eq!(
            not_fully_tested("Demo", "01.10"),
            "Not fully tested: ngfxe's tests cover only part of the Demo's V 01.10."
        );
        // the marks by die id: none for a tested build's reference variant, untested variant for its others,
        // untested version for a version no build registers
        let (p, b) = ngfxe_catalogue::CATALOGUE
            .builds()
            .find(|(_, b)| b.reference_die().is_some())
            .expect("a registered build");
        assert_eq!(mark(b.id), None);
        assert_eq!(mark(&format!("{}-pack-e", b.id)), Some(NOT_TRIALLED));
        let unlisted = format!("{}-v9998", ngfxe_catalogue::ids::slug(p.designator));
        assert_eq!(mark(&unlisted), Some(NOT_TESTED));
        // and not fully tested for a build being brought up, its die pinned or not
        let (_, b) = ngfxe_catalogue::CATALOGUE
            .builds()
            .find(|(_, b)| matches!(b.status, ngfxe_desc::BuildStatus::Bringup { .. }))
            .expect("a build being brought up");
        assert_eq!(mark(b.id), Some(NOT_FULLY_TESTED));
    }

    #[test]
    fn the_reference_entry_is_the_one_whose_rows_hold_the_reference_code() {
        let t = table();
        for (p, b) in ngfxe_catalogue::CATALOGUE.builds() {
            let Some(code) = p.reference_variant.and_then(|v| v.code.value()) else {
                continue;
            };
            if code == "0510966" && b.pins.is_some() {
                assert_eq!(reference_entry(p, b, &t), Some(2), "{}: not by its lowest code", b.id);
            }
        }
        // the reference code in no row: the entry that lays the pins' members, and none for a build whose variant is no
        // language pack
        for (p, b) in ngfxe_catalogue::CATALOGUE.builds() {
            let Some(pins) = b.pins else { continue };
            let mut own = t[3].clone();
            own.rows.clear();
            own.code = None;
            own.ppm = pins.member(ImageRole::Ppm).map(str::to_ascii_uppercase);
            own.content = pins
                .member(ImageRole::Ucp)
                .or_else(|| pins.member(ImageRole::ContentImage))
                .map(String::from);
            own.mcu = None;
            let table = vec![t[0].clone(), own];
            let want = if pins.member(ImageRole::Ppm).is_none() {
                None
            } else if p.reference_variant.and_then(|v| v.code.value()) == Some("0510960") {
                Some(0)
            } else {
                Some(1)
            };
            assert_eq!(reference_entry(p, b, &table), want, "{}", b.id);
        }
    }
}
