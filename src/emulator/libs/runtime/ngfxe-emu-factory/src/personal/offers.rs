// SPDX-License-Identifier: MPL-2.0

//! The variants a person's files offer: a package's table of variants per build it holds, and the list a host's
//! picker shows.

use ngfxe_desc::{PackageRule, PmSource};

use super::engine;
use super::identify::{base, is_product_file};
use super::installers::{installer_builds, installers_of, table_of};
use crate::recipe::only_by_name;
use crate::unlisted::Unlisted;
use crate::variant::{LanguageFacts, Named, VariantRow};

/// The variants of a package a person gives: per registered build whose main image it holds, the package's table
/// ([`ngfxe_fw_facade::package::variants`], by the product's designator) and the entry that is the product's reference
/// variant ([`crate::variant::reference_entry`]); then per build no product lists, its table and the entry holding the
/// product's reference code. Empty for a file that is no installer of a build the factory makes, or a package without
/// its product-type file.
#[must_use]
pub fn variants(name: &str, bytes: &[u8]) -> Vec<Offered> {
    let name = base(name);
    let by_engine = engine::tables(&[(name.to_owned(), bytes.to_vec())]);
    let others = installer_builds(name, bytes)
        .into_iter()
        .filter(|id| !engine::is_one(id));
    let registered = others.filter_map(|id| {
        let (product, build) = crate::recipe::pinned(&id)?;
        let (entries, reference) = table_of(name, bytes, product, build).ok()?;
        Some(Offered {
            build: id,
            own: entries.len(),
            entries,
            reference,
        })
    });
    let unlisted = crate::unlisted::in_installer(name, bytes).into_iter().filter_map(|u| {
        let (u, _, entries) = crate::unlisted::table(name, bytes, &u.id(), None).ok()?;
        let reference = u.reference_entry(&entries);
        Some(Offered {
            build: u.id(),
            own: entries.len(),
            entries,
            reference,
        })
    });
    registered.chain(unlisted).chain(by_engine).collect()
}

/// The variants of `build` (a registered build's id, or one no product lists) in the installers among `files`: the
/// table of the one that holds it ([`variants`]), of a build of two the first one's and the second's
/// ([`super::Installers::variants`]). `None` where none of them holds the build, or its package names no variant (it is
/// read as a set of files).
///
/// # Errors
/// Of a build of two installers, in words: the one with the main image is not among them, or a table does not read.
#[must_use]
pub fn variants_of(build: &str, files: &[(String, Vec<u8>)]) -> Option<Result<Offered, String>> {
    if engine::is_one(build) {
        return engine::tables(files).into_iter().find(|o| o.build == build).map(Ok);
    }
    if let Some(given) = installers_of(build, files).filter(|i| !i.is_unpacked()) {
        return match given.variants() {
            Err(_) if !given.of_two() => None,
            table => Some(table),
        };
    }
    let found = |(name, bytes): &(String, Vec<u8>)| variants(name, bytes).into_iter().find(|o| o.build == build);
    files.iter().find_map(found).map(Ok)
}

/// A build's variants in a package ([`variants`]).
#[derive(Clone, Debug)]
pub struct Offered {
    /// The build's id.
    pub build: String,
    /// The package's table: its entries, then those of a build's second installer ([`super::Installers::variants`]).
    pub entries: Vec<ngfxe_fw_facade::package::PackageVariant>,
    /// The reference variant's entry, by index.
    pub reference: Option<usize>,
    /// How many of the entries, the first ones, are the package's with the main image; those after lie in the second
    /// installer.
    pub own: usize,
}

/// A variant the files given offer for a build: one entry of the list a person chooses from (the package's table's, by
/// product codes, or a set's, by its packs' letters), named as the factory names its die.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// Its slug in a die id (`0510960`, `pack-e`); `None` for an entry with neither a code nor a letter.
    pub slug: Option<String>,
    /// Its lowest product code.
    pub code: Option<String>,
    /// Its rows: each product code and the group its file names, ascending.
    pub rows: Vec<VariantRow>,
    /// Its language pack's letter.
    pub letter: Option<String>,
    /// Its languages, in the pack's order, with the tools' table's names for them.
    pub languages: Vec<LanguageFacts>,
    /// It is the product's reference variant, the one ngfxe's tests run.
    pub reference: bool,
    /// The id of its die laid from the product file (`rh20-0634`, `rh20-0634-0510960`).
    pub die: String,
    /// The files given hold every file it flashes.
    pub complete: bool,
    /// The file they lack, where its name is known: the NAI file its language pack goes with (`rh640_nai7.02ed`).
    pub lacks: Option<String>,
    /// Which of the list's three groups it is of ([`OfferKind`]).
    pub kind: OfferKind,
}

impl Named for Offer {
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

/// The group of the list a variant is of: its content and its rows' groups say which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OfferKind {
    /// A retail edition: its content pack is the one its language pack's letter names (`Euro E`, `APAC S`), or its
    /// package flashes none; the replacement units' and country editions' rows that lay the same files are folded into
    /// it.
    Standard,
    /// A retail edition every row of which names a country (`Country Variant …`).
    Country,
    /// An operator's or a retailer's edition, with its own content (`ucp_VOD_C`): the operator's pictures, tones and
    /// applications, not its settings.
    Operator,
}

/// An entry's content, for its kind ([`kind_of`]).
#[derive(Clone, Copy)]
enum Content<'a> {
    /// Its package flashes none.
    None,
    /// Its flash file, where the files given hold it.
    File(Option<&'a str>),
}

/// The kind of an entry whose content is `content`, its language pack's letter `letter`, its rows' groups `groups`
/// ([`OfferKind`]): an operator's where the content goes with no letter, or another, by its name and the package rule
/// `rule` (`crate::set::content_pack`).
fn kind_of(
    rule: Option<&PackageRule>,
    content: Content<'_>,
    letter: Option<&str>,
    groups: &[Option<String>],
) -> OfferKind {
    let retail = match content {
        Content::None => true,
        Content::File(name) => name
            .and_then(|n| crate::set::content_pack(rule, n))
            .zip(letter)
            .is_some_and(|(c, l)| c.eq_ignore_ascii_case(l)),
    };
    if !retail {
        return OfferKind::Operator;
    }
    let country = |g: &Option<String>| {
        g.as_deref()
            .is_some_and(|g| g.to_ascii_lowercase().starts_with("country variant"))
    };
    if !groups.is_empty() && groups.iter().all(country) {
        OfferKind::Country
    } else {
        OfferKind::Standard
    }
}

impl Offer {
    /// Its group (`Euro E`): its lowest code's.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        self.rows.first().and_then(|r| r.group.as_deref())
    }
}

/// The variants `files` offer for `build` (a registered build's id, or one no product lists), the files as
/// [`build_given`](super::build_given) takes them: from the installers among them that hold the build, their tables
/// ([`super::Installers::variants`], [`variants`]); else from their set, its packs ([`crate::set::variants`]). The
/// reference variant is marked.
///
/// # Errors
/// A build this ngfxe does not make; files that hold neither its table nor its main image with a language pack (an
/// installer whose package names no variant, RH-37's); a build's second installer without the one with its main image.
pub fn offers(build: &str, files: &[(String, Vec<u8>)]) -> Result<Vec<Offer>, String> {
    if crate::recipe::pinned(build).is_none() && Unlisted::by_id(build).is_none() {
        return Err(crate::unlisted::no_build(build));
    }
    let rest: Vec<(String, Vec<u8>)> = files.iter().filter(|(n, b)| !is_product_file(n, b)).cloned().collect();
    if engine::is_one(build)
        && let Some(offers) = engine::offers(build, &rest)
    {
        return Ok(offers);
    }
    if let Some(o) = variants_of(build, &rest).transpose()? {
        // without the reference variant, the one laid where nobody chooses comes first
        let product = crate::recipe::pinned(build)
            .map(|(p, _)| p)
            .or_else(|| Unlisted::by_id(build).map(|u| u.product));
        let leads = product
            .filter(|_| o.reference.is_none())
            .and_then(|p| crate::variant::default_entry(p, None, &o.entries));
        let others = (0..o.entries.len()).filter(|i| leads != Some(*i));
        return Ok(leads
            .into_iter()
            .chain(others)
            .filter_map(|i| o.entries.get(i).map(|e| (i, e)))
            .map(|(i, e)| {
                let reference = o.reference == Some(i);
                let slug = ngfxe_catalogue::ids::variant_slug(e.code.as_deref(), e.letter.as_deref());
                Offer {
                    die: if reference {
                        String::from(build)
                    } else {
                        ngfxe_catalogue::ids::variant_die_id(build, slug.as_deref(), PmSource::ProductFile)
                    },
                    slug,
                    code: e.code.clone(),
                    rows: e.rows.clone(),
                    letter: e.letter.clone(),
                    languages: e.languages.clone(),
                    reference,
                    complete: e.complete,
                    lacks: e
                        .letter
                        .as_deref()
                        .filter(|_| e.nai.is_none())
                        .and_then(|l| crate::set::nai_file(build, l)),
                    kind: kind_of(
                        crate::set::rule_of_build(build),
                        match &e.content {
                            None if e.complete => Content::None,
                            c => Content::File(c.as_deref()),
                        },
                        e.letter.as_deref(),
                        &e.rows.iter().map(|r| r.group.clone()).collect::<Vec<_>>(),
                    ),
                }
            })
            .collect());
    }
    // a package taken by its files' names is its reference variant alone: nothing to choose
    if crate::recipe::pinned(build).is_some_and(|(p, b)| only_by_name(p, b).is_some()) {
        return Ok(Vec::new());
    }
    let set = crate::unpack::set(rest).map_err(|e| format!("the files given: {e}"))?;
    let found = crate::set::found(&set);
    let f = found
        .iter()
        .find(|f| f.builds.iter().any(|(_, b)| b.id == build) || f.unlisted.is_some_and(|u| u.id() == build))
        .ok_or_else(|| {
            // an installer whose package names no variant (no product-type file: RH-37's) comes here too
            format!(
                "{build}: no variant among these files (no package's table names one, no language pack of it is here)"
            )
        })?;
    let with_content = crate::set::lays_content(f);
    Ok(crate::set::variants(&set, f)
        .into_iter()
        .map(|v| {
            let languages = v
                .languages(&set)
                .iter()
                .map(|n| {
                    let row = ngfxe_fw_facade::window::pack_language(n);
                    LanguageFacts {
                        name: n.clone(),
                        id: row.map_or(0, |r| r.id),
                        tag: row.map(|r| String::from(r.tag)),
                        english: row.map(|r| String::from(r.english)),
                        own: row.map(|r| String::from(r.own)),
                    }
                })
                .collect();
            let code = v.code();
            let name = v.content.and_then(|c| set.members.get(c)).map(|m| m.name.as_str());
            let content = if with_content {
                Content::File(name)
            } else {
                Content::None
            };
            let kind = kind_of(
                crate::set::rule_of(f),
                content,
                Some(&v.id),
                std::slice::from_ref(&v.group),
            );
            Offer {
                kind,
                die: if v.reference {
                    String::from(build)
                } else {
                    ngfxe_catalogue::ids::variant_die_id(build, v.slug.as_deref(), PmSource::ProductFile)
                },
                rows: code
                    .iter()
                    .map(|c| VariantRow {
                        code: c.clone(),
                        group: v.group.clone(),
                    })
                    .collect(),
                code,
                slug: v.slug,
                letter: Some(v.id),
                languages,
                reference: v.reference,
                complete: (v.content.is_some() || !with_content) && v.lacks.is_none(),
                lacks: v.lacks,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use ngfxe_catalogue::CATALOGUE;

    use super::*;

    /// An offered variant's kind: operator where its content is not its letter's, country where every row names a
    /// country edition, else standard.
    #[test]
    fn an_offer_s_kind_is_its_content_s_and_its_rows_groups() {
        let g = |v: &[&str]| v.iter().map(|x| Some((*x).to_owned())).collect::<Vec<_>>();
        let file = |name| Content::File(Some(name));
        assert_eq!(
            kind_of(
                None,
                file("rh2040_06.34.ucp_e"),
                Some("E"),
                &g(&["Euro E", "SWAP Euro E", "CTV Estonia"])
            ),
            OfferKind::Standard,
            "a retail content, an operator's row folded in"
        );
        assert_eq!(
            kind_of(None, file("rh2040_06.34.ucp_VOD_C"), Some("C"), &g(&["Vodafone UK"])),
            OfferKind::Operator,
            "an operator's own content"
        );
        assert_eq!(
            kind_of(
                None,
                file("rh2040_06.34.ucp_a"),
                Some("A"),
                &g(&["Country Variant Finland", "Country Variant Sweden"])
            ),
            OfferKind::Country,
            "every row a country edition's"
        );
        assert_eq!(
            kind_of(
                None,
                file("rh2040_06.34.ucp_a"),
                Some("A"),
                &g(&["Euro A", "Country Variant Finland"])
            ),
            OfferKind::Standard,
            "a country edition's row beside a retail one's"
        );
        assert_eq!(
            kind_of(None, file("rh2040_06.34.ucp_i"), Some("I"), &[]),
            OfferKind::Standard,
            "a pack by its letter"
        );
        assert_eq!(
            kind_of(None, Content::File(None), Some("I"), &[]),
            OfferKind::Operator,
            "no content: not retail"
        );
        assert_eq!(
            kind_of(None, Content::None, Some("C"), &g(&["Euro-C Dark", "An Operator"])),
            OfferKind::Standard,
            "a package that flashes no content: its language packs"
        );
        // a package rule whose contents' ids hold more than their language pack's letter: `x`, the letter, `1`
        let rule = CATALOGUE
            .products()
            .flat_map(|p| p.pairings)
            .filter_map(|f| f.package)
            .find(|r| r.content_letters("xb1") == Some("b"));
        assert!(rule.is_some(), "a package names its contents so");
        for (name, kind) in [
            ("main_01.00.ucp_xb1", OfferKind::Standard),
            ("main_01.00.ucp_xd1", OfferKind::Operator),
            ("main_01.00.ucp_b", OfferKind::Operator),
        ] {
            assert_eq!(kind_of(rule, file(name), Some("b"), &[]), kind, "{name}");
        }
    }
}
