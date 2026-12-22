// SPDX-License-Identifier: MPL-2.0

//! The id rules, over every id the catalogue and the sketches spell: **one slug function** ([`ids::slug`]) names every
//! product's ids; every build id reads by the per-form grammar ([`ids::parse_build_id`], [`IdForm`]): a new one is
//! `<slug>-v<fragment>` in its identity form's spelling or `<slug>-p<8 hex>`, and the six tested builds' ids are
//! frozen. **No build id equals a board id**, and no board id reads as a build id; a new product's board ids are
//! revision keys; and **the aliases are covered**: an alias's slug is never another product's, so an id names one
//! product whichever spelling the images carry.
//!
//! The grammar is also held to **every build of the product catalog's `dct4/` product types**, not only the six
//! registered: `product_catalog/dct4_builds.rs` lists them (`cargo xtask catalog gen` writes it from the product
//! catalog's `builds.yaml`; `--check` keeps it current), and each must take an id unique among its product's, by its
//! version in its product's identity form, by **the collision rule** where two builds of a product spell one version,
//! or by its digest where no version is read. Nothing is registered by it.

#![cfg(feature = "upp")]

use std::collections::{BTreeMap, BTreeSet};

use ngfxe_catalogue::ids::{self, BuildIdTail, FROZEN_BUILDS, IdForm, slug};
use ngfxe_catalogue::{CATALOGUE, REFERENCE_BOARDS};
use ngfxe_desc::{Product, SwVersion};
use ngfxe_products_sketches as sketches;

#[path = "product_catalog/dct4_builds.rs"]
mod dct4_builds;

/// One build as the product catalog lists it: the version as its image spells it (`None`: none read), the build's digest,
/// and its DSP programs (`(slot, length in bytes, CodeId)`, as `tests/product_catalog.rs` reads them).
pub(crate) type CatalogFolderBuild = (
    Option<&'static str>,
    &'static str,
    &'static [(&'static str, u32, &'static str)],
);

/// The builds of one product type of the product catalog (`product_catalog/dct4_builds.rs`).
pub(crate) struct CatalogFolderBuilds {
    /// Its designator.
    pub(crate) designator: &'static str,
    /// Its family's slug, or `unknown`.
    pub(crate) family: &'static str,
    /// Its board's nodes, the cellular node first.
    pub(crate) nodes: &'static [&'static str],
    /// Its builds in the product catalog's order.
    pub(crate) builds: &'static [CatalogFolderBuild],
}

/// The products of a family this build does not register: the `tiku`, `wd2` and `upp-omap1` families' where their
/// features are off (each holds the registered products' rules all the same).
fn unregistered_families() -> impl Iterator<Item = &'static Product> {
    ngfxe_products_tiku::PRODUCTS
        .iter()
        .chain(ngfxe_products_wd2::PRODUCTS)
        .chain(ngfxe_products_upp_omap1::PRODUCTS)
        .copied()
        .filter(|p| !CATALOGUE.products().any(|r| std::ptr::eq(r, *p)))
}

/// The registered products, the products of a family this build does not register, then the sketches (their boards
/// and slugs follow the same rules; they have no builds).
fn all_products() -> Vec<&'static Product> {
    CATALOGUE
        .products()
        .chain(unregistered_families())
        .chain(sketches::PRODUCTS.iter().copied())
        .collect()
}

fn fail(failures: &[String]) {
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Whether `id` is `<slug>` or `<slug>-<something>`.
fn stems_from(id: &str, slug: &str) -> bool {
    id == slug || id.strip_prefix(slug).is_some_and(|rest| rest.starts_with('-'))
}

#[test]
fn one_slug_names_every_id() {
    let mut failures = Vec::new();
    for p in all_products() {
        let s = slug(p.designator);
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
            failures.push(format!("{}: slug `{s}`", p.designator));
        }
        for b in p.boards {
            if !stems_from(b.id, &s) {
                failures.push(format!("{}: board `{}` is not spelled from `{s}`", p.designator, b.id));
            }
        }
        for b in p.builds {
            if !stems_from(b.id, &s) {
                failures.push(format!("{}: build `{}` is not spelled from `{s}`", p.designator, b.id));
            }
        }
    }
    // a family's products are listed by module name (`gen products`), and a module is named by its slug (`gen
    // products` checks the file): the list is in slug order
    for f in CATALOGUE.families {
        let slugs: Vec<String> = f.products.iter().map(|p| slug(p.designator)).collect();
        let mut sorted = slugs.clone();
        sorted.sort();
        if slugs != sorted {
            failures.push(format!("family `{}`: products {slugs:?} not in slug order", f.name));
        }
    }
    fail(&failures);
}

#[test]
fn every_build_id_reads_by_its_form_s_grammar() {
    let mut failures = Vec::new();
    let mut frozen = 0;
    for (p, b) in CATALOGUE.builds() {
        let s = slug(p.designator);
        match ids::parse_build_id(b.id) {
            None => failures.push(format!("build `{}`: no build id", b.id)),
            Some((got, _)) if got != s => failures.push(format!("build `{}`: slug `{got}`, its product's `{s}`", b.id)),
            Some((_, BuildIdTail::Frozen)) => {
                // frozen as `<slug>-<fragment>`: the pinned spelling of the same version
                frozen += 1;
                let own = b.mcu_version().map(|v| format!("{s}-{}", v.id_fragment()));
                if own.as_deref() != Some(b.id) {
                    failures.push(format!("build `{}`: frozen, yet not its version's ({own:?})", b.id));
                }
            }
            Some((_, BuildIdTail::Version { fragment: f, digest })) => {
                // Every registered build names its version as `MM.mm` or a dotted version from Symbian's `sw.txt`.
                let form = match b.mcu_version() {
                    Some(SwVersion::Dotted { .. } | SwVersion::ShortDotted { .. }) => IdForm::Dotted,
                    Some(SwVersion::MajorMinor { .. }) | None => IdForm::MajorMinor,
                };
                let own = b.mcu_version().map(|v| v.id_fragment().to_string());
                if !form.admits(f) || own.as_deref() != Some(f) {
                    failures.push(format!("build `{}`: fragment `{f}`, its version's {own:?}", b.id));
                }
                // `ids::build_id`'s spelling; a later build of the same version adds its digest (the collision rule)
                let plain = b.mcu_version().map(|v| ids::build_id(p.designator, v));
                let spelled = plain.map(|id| digest.map_or(id.clone(), |d| format!("{id}-p{d}")));
                if spelled.as_deref() != Some(b.id) {
                    failures.push(format!("build `{}`: not `ids::build_id`'s spelling", b.id));
                }
            }
            Some((_, BuildIdTail::Package(_))) => {
                if b.mcu_version().is_some() {
                    failures.push(format!("build `{}`: a versioned build named by its package", b.id));
                }
            }
        }
    }
    assert_eq!(frozen, FROZEN_BUILDS.len(), "the six builds of record keep their ids");
    // an id names one build
    let mut seen = BTreeSet::new();
    for (_, b) in CATALOGUE.builds() {
        if !seen.insert(b.id) {
            failures.push(format!("build `{}`: registered twice", b.id));
        }
    }
    fail(&failures);
    // the grammar on the forms whatever is registered (the Symbian version whole is registered only with the wd2
    // family)
    for (id, form) in [
        ("rh51-v4.0421.4", IdForm::Dotted),
        ("rh51-v7.0642.0ch", IdForm::Dotted),
        ("rm86-v30.0.011", IdForm::Dotted),
        ("npl2-v0510", IdForm::MajorMinor),
    ] {
        match ids::parse_build_id(id) {
            Some((_, BuildIdTail::Version { fragment: f, .. })) => assert!(form.admits(f), "{id} in {form:?}"),
            other => panic!("{id}: {other:?}"),
        }
    }
    assert_eq!(
        ids::build_id("NPL-2", SwVersion::MajorMinor { major: 5, minor: 10 }),
        "npl2-v0510"
    );
}

#[test]
fn no_build_id_equals_a_board_id() {
    let mut failures = Vec::new();
    let mut boards: BTreeMap<&str, &str> = BTreeMap::new();
    for p in all_products() {
        for b in p.boards {
            if let Some(other) = boards.insert(b.id, p.designator) {
                failures.push(format!("board `{}`: in {other} and {}", b.id, p.designator));
            }
            // a board id never reads as a new build id (`v` or `p` after the slug)
            if let Some((_, tail)) = ids::parse_build_id(b.id) {
                failures.push(format!("board `{}` reads as a build id ({tail:?})", b.id));
            }
        }
    }
    for (_, b) in CATALOGUE.builds() {
        if let Some(p) = boards.get(b.id) {
            failures.push(format!("build `{}` is a board of {p}", b.id));
        }
    }
    for id in FROZEN_BUILDS {
        if boards.contains_key(id) {
            failures.push(format!("the frozen build `{id}` is a board id"));
        }
    }
    fail(&failures);
}

/// A new product's board is a revision key (`<slug>-<hwid>`, `<slug>-<pwb>`, `<slug>-r1`), never the bare slug; `rm37`
/// is frozen as it was hashed. The four reference boards are frozen and must stay registered; every other board,
/// registered or of a family this build leaves out, meets the rule.
#[test]
fn a_new_product_s_boards_are_revision_keys() {
    let mut failures = Vec::new();
    let registered: Vec<&str> = CATALOGUE.boards().map(|b| b.id).collect();
    for id in REFERENCE_BOARDS {
        if !registered.contains(&id) {
            failures.push(format!("the frozen board `{id}` is not registered"));
        }
    }
    for p in CATALOGUE.products().chain(unregistered_families()) {
        let s = slug(p.designator);
        for b in p.boards.iter().filter(|b| !REFERENCE_BOARDS.contains(&b.id)) {
            let key = b.id.strip_prefix(&s).and_then(|k| k.strip_prefix('-'));
            if key.is_none_or(str::is_empty) {
                failures.push(format!(
                    "{}: board `{}` is no revision key of `{s}`",
                    p.designator, b.id
                ));
            }
        }
    }
    fail(&failures);
}

/// An alias spells the designator another way (`NHM-8NX` for `NHM-8`): the product's ids stay its designator's, so an
/// alias's slug must name no other product. The sketches' and the registered products' designators and aliases are held
/// together.
#[test]
fn the_aliases_are_covered() {
    let mut failures = Vec::new();
    let mut owner: BTreeMap<String, &str> = BTreeMap::new();
    for p in all_products() {
        for spelling in std::iter::once(p.designator).chain(p.aliases.iter().map(|a| a.designator)) {
            if let Some(other) = owner.insert(slug(spelling), p.designator)
                && other != p.designator
            {
                failures.push(format!(
                    "`{spelling}` (slug `{}`) names {other} and {}",
                    slug(spelling),
                    p.designator
                ));
            }
        }
        for a in p.aliases {
            if slug(a.designator) == slug(p.designator) {
                failures.push(format!(
                    "{}: the alias `{}` is the designator",
                    p.designator, a.designator
                ));
            }
        }
    }
    fail(&failures);
}

/// The identity form the builds of a product catalog product type name their version in: the dotted form on the
/// single-processor Symbian phones (`wd2`), `MM.mm` on the others. The two-node phones' versions (`4.49.00`, their
/// application engine's image set) are not of the `MM.mm` form and take the version whole, the dotted form, as does
/// an early TDMA build on UPP whose identity block spells three numbers (the 6340's `8.01.2`).
fn fragment_of(p: &CatalogFolderBuilds, spelled: &str) -> Option<(IdForm, String)> {
    let forms: &[IdForm] = match p.family {
        "wd2" => &[IdForm::Dotted],
        "upp" => &[IdForm::MajorMinor, IdForm::Dotted],
        _ if p.nodes.len() > 1 => &[IdForm::MajorMinor, IdForm::Dotted],
        _ => &[IdForm::MajorMinor],
    };
    forms.iter().find_map(|f| f.fragment(spelled).map(|s| (*f, s)))
}

/// Every build of the product catalog's `dct4/` product types takes an id. The library shows what the grammar must
/// stand: two builds of one product and version (the collision rule), builds with no version read (CDMA and early TDMA
/// images, an image left encrypted), a version led by a letter, and one build listed under several product types, which
/// has an id under each from that type's slug.
#[test]
fn the_grammar_names_every_build_of_the_product_catalog() {
    let mut failures = Vec::new();
    let (mut rows, mut versionless, mut collided, mut lettered) = (0, 0, 0, 0);
    let mut by_build: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let boards: BTreeSet<&str> = all_products()
        .iter()
        .flat_map(|p| p.boards.iter().map(|b| b.id))
        .collect();
    for p in dct4_builds::BUILDS {
        let s = slug(p.designator);
        let mut fragments = Vec::new();
        for (version, digest, _) in p.builds {
            rows += 1;
            by_build.entry(digest).or_default().insert(p.designator);
            match version {
                None => {
                    versionless += 1;
                    fragments.push((None, *digest));
                }
                Some(v) => match fragment_of(p, v) {
                    Some((form, f)) => {
                        let led = v.starts_with(|c: char| c.is_ascii_alphabetic());
                        lettered += usize::from(form == IdForm::MajorMinor && led);
                        fragments.push((Some(f), *digest));
                    }
                    None => failures.push(format!("{}: version `{v}` reads in no identity form", p.designator)),
                },
            }
        }
        let Some(named) = ids::build_ids(p.designator, fragments.iter().map(|(f, d)| (f.as_deref(), *d))) else {
            failures.push(format!("{}: its builds do not take distinct ids", p.designator));
            continue;
        };
        let unique: BTreeSet<&String> = named.iter().collect();
        if unique.len() != named.len() {
            failures.push(format!("{}: two builds take one id", p.designator));
        }
        for (id, (fragment, digest)) in named.iter().zip(&fragments) {
            // each id reads back as what it was made from, is its product's, and is no board's
            let start = digest.get(..ids::DIGEST_HEX).unwrap_or_default();
            let want = match fragment {
                None => BuildIdTail::Package(start),
                Some(f) => {
                    let later = id.len() > s.len() + 2 + f.len();
                    collided += usize::from(later);
                    BuildIdTail::Version {
                        fragment: f,
                        digest: later.then_some(start),
                    }
                }
            };
            if ids::parse_build_id(id) != Some((s.as_str(), want)) {
                failures.push(format!("{}: `{id}` does not read back ({want:?})", p.designator));
            }
            if boards.contains(id.as_str()) {
                failures.push(format!("{}: `{id}` is a board's id", p.designator));
            }
        }
    }
    fail(&failures);
    // the list is the library's: at least the 1,039 rows and 785 builds the census read under `dct4/`
    let shared = by_build.values().filter(|types| types.len() > 1).count();
    assert!(
        rows >= 1039 && by_build.len() >= 785,
        "{rows} build rows, {} distinct builds",
        by_build.len()
    );
    // and it holds the cases the rules are for, so the rules are tested
    assert!(collided >= 1, "no two builds of one product and version");
    assert!(
        versionless >= 1 && lettered >= 1 && shared >= 1,
        "{versionless} versionless, {lettered} led by a letter, {shared} shared"
    );
}
