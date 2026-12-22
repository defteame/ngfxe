// SPDX-License-Identifier: MPL-2.0

//! The catalogue held to the product catalog: every registered product, and every sketch, against its product catalog
//! folder. The folder exists under its designator; its aliases are the folder's; its names are among the folder's (the
//! listed exceptions apart); its label is one the folder's `identity.label` cell spells; its boards' nodes are the
//! folder's nodes, and its boards' **modem node** (the step node, which owns the reference clock and the power) is
//! built around a die of the folder's family; and each of its builds the product catalog lists (a verified build by its
//! pinned digest, the decrypted main image's SHA-256; a sketch's by its version) is a build of the folder's
//! `builds.yaml`, of that version, with the DSP programs that row states (each slot's `CodeId` and length: the library
//! census's, which the product file copies). **Every other node** is checked against its own descriptor: a further
//! node is never a family (an OMAP1 application engine, an auxiliary part), and every die's facts are its SoC line's.
//! And **whether a die needs a product file**: the folder's cell `firmware.product_file` says `optional` exactly where
//! a pairing's package rule lists `PmSource::Bare`, `needed` where the rule's fact is known without it, and nothing
//! where the fact is unknown.
//!
//! The catalogue reads no document and no knowledge table: the product catalog reaches this test through the lists `cargo
//! xtask catalog gen` writes (`product_catalog/<generation>.rs`, `product_catalog/dct4_builds.rs`) and `cargo xtask gen
//! emulation` writes (`product_catalog/product_file.rs`); each `--check` keeps them current.

#![cfg(feature = "upp")]

use std::collections::BTreeSet;

use ngfxe_catalogue::CATALOGUE;
// a row's version in either identity form (`MM.mm`, or the wd2 family's dotted form)
use ngfxe_catalogue::catalogue::version_spelled;
use ngfxe_desc::{Board, Build, Node, PmSource, Product, SiliconRev, SocFacts, SocKind};
use ngfxe_products_sketches as sketches;

#[path = "product_catalog/bb5.rs"]
mod bb5;
#[path = "product_catalog/dct3.rs"]
mod dct3;
#[path = "product_catalog/dct4.rs"]
mod dct4;
#[path = "product_catalog/dct4_builds.rs"]
mod dct4_builds;
#[path = "product_catalog/product_file.rs"]
mod product_file;

/// One product type of the product catalog, as the generated lists state it.
pub(crate) struct CatalogFolder {
    /// Its folder under the product catalog's root (`dct4/6220-rh20`).
    pub(crate) folder: &'static str,
    /// Its designator, as the product catalog spells it.
    pub(crate) designator: &'static str,
    /// Its other spellings.
    pub(crate) aliases: &'static [&'static str],
    /// Its names, the model first.
    pub(crate) names: &'static [&'static str],
    /// The label tokens its `identity.label` cell spells (`DCT-4`, `BB5.0`).
    pub(crate) labels: &'static [&'static str],
    /// Its family's slug, or `unknown`.
    pub(crate) family: &'static str,
    /// Its board's nodes, the cellular node first: SoC lines and auxiliary parts (`upp`, `omap1`, `da250`).
    pub(crate) nodes: &'static [&'static str],
}

/// One build as the product catalog lists it: the version as its image spells it, the build's digest, and its DSP
/// programs (`(slot, length in bytes, CodeId)`).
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

/// A product name the product catalog's names do not carry, and why: (designator, name, reason).
const NAME_EXCEPTIONS: &[(&str, &str, &str)] = &[(
    "RA-2",
    "Nokia 9500 Communicator",
    "its marketing name whole; the product catalog's model is the 9500",
)];

/// Every product type of the product catalog.
fn catalog_folders() -> impl Iterator<Item = &'static CatalogFolder> {
    dct3::PRODUCTS.iter().chain(dct4::PRODUCTS).chain(bb5::PRODUCTS)
}

/// The product catalog's folder of a designator.
fn folder_of(designator: &str) -> Option<&'static CatalogFolder> {
    catalog_folders().find(|r| r.designator == designator)
}

/// The product catalog's builds of a designator, where its generation's builds are listed.
fn builds_of(designator: &str) -> Option<&'static CatalogFolderBuilds> {
    dct4_builds::BUILDS.iter().find(|b| b.designator == designator)
}

/// The family a SoC line's die makes its board's when it is the modem node's: the family is the main (modem) ASIC's
/// line. `None`: a line that is never a family (the OMAP1 application engine, a further node).
fn family_of(kind: SocKind) -> Option<&'static str> {
    match kind {
        SocKind::Upp => Some("upp"),
        SocKind::Wd2 => Some("wd2"),
        SocKind::Tiku => Some("tiku"),
        SocKind::Rap => Some("rap"),
        SocKind::Mad => Some("mad"),
        SocKind::Omap1 => None,
    }
}

/// A node as the product catalog's `nodes` name it: its SoC line.
fn catalog_node(n: &Node) -> &'static str {
    match n.silicon.soc {
        SocKind::Upp => "upp",
        SocKind::Wd2 => "wd2",
        SocKind::Tiku => "tiku",
        SocKind::Omap1 => "omap1",
        SocKind::Rap => "rap",
        SocKind::Mad => "mad",
    }
}

/// Whether a die's facts are its SoC line's.
fn facts_match(s: &SiliconRev) -> bool {
    matches!(
        (s.soc, &s.facts),
        (SocKind::Upp, SocFacts::Upp(_))
            | (SocKind::Wd2, SocFacts::Wd2(_))
            | (SocKind::Tiku, SocFacts::Tiku(_))
            | (SocKind::Omap1, SocFacts::Omap1(_))
            | (SocKind::Mad, SocFacts::Mad(_))
            | (SocKind::Rap, SocFacts::Rap(_))
    )
}

/// The board's nodes against their descriptors, and its modem node's family (`None` with a failure where it has none).
fn board_family(b: &Board, failures: &mut Vec<String>) -> Option<&'static str> {
    let mut family = None;
    for n in b.nodes {
        let modem = core::ptr::eq(*n, b.step_node);
        let s = n.silicon;
        if !facts_match(s) {
            failures.push(format!(
                "{}.{}: the die `{}` carries another line's facts",
                b.id, n.id, s.id
            ));
        }
        if modem {
            family = family_of(s.soc);
            if family.is_none() {
                failures.push(format!(
                    "{}.{}: the modem node's die `{}` is of no family",
                    b.id, n.id, s.id
                ));
            }
        } else if family_of(s.soc).is_some() {
            failures.push(format!(
                "{}.{}: a further node built around a family's die `{}`",
                b.id, n.id, s.id
            ));
        }
    }
    family
}

/// The product catalog's row of a build: by its pinned digest (the decrypted main image's SHA-256, the product
/// catalog's key), else (a sketch's build, never laid) by its version, where one row of the folder spells it.
fn catalog_build(b: &Build, builds: &'static CatalogFolderBuilds) -> Result<&'static CatalogFolderBuild, String> {
    if let Some(digest) = b.pins.and_then(|p| p.mcu).map(|d| d.sha256) {
        return builds
            .builds
            .iter()
            .find(|(_, key, _)| *key == digest)
            .ok_or_else(|| format!("its pinned digest `{digest}` is no build of the product catalog's"));
    }
    let version = b.mcu_version().ok_or("it names no version and pins no digest")?;
    let mut rows = builds
        .builds
        .iter()
        .filter(|(spelled, ..)| spelled.and_then(version_spelled) == Some(version));
    match (rows.next(), rows.next()) {
        (Some(row), None) => Ok(row),
        (None, _) => Err(format!(
            "no build of the product catalog's is of its version {version:?}"
        )),
        (Some(_), Some(_)) => Err(format!(
            "two builds of the product catalog's are of its version {version:?}"
        )),
    }
}

/// A product against its product catalog folder, by the rules above.
fn agrees(p: &Product, failures: &mut Vec<String>) {
    let Some(r) = folder_of(p.designator) else {
        failures.push(format!(
            "{}: no product catalog folder under this designator",
            p.designator
        ));
        return;
    };
    let at = format!("{} ({})", p.designator, r.folder);
    let names: Vec<String> = r.names.iter().map(|n| n.to_ascii_lowercase()).collect();
    for name in p.names {
        let model = name.strip_prefix("Nokia ").unwrap_or(name).to_ascii_lowercase();
        let excepted = NAME_EXCEPTIONS.iter().any(|(d, n, _)| *d == p.designator && n == name);
        if !names.contains(&model) && !excepted {
            failures.push(format!(
                "{at}: the name `{name}` is not the product catalog's ({:?})",
                r.names
            ));
        }
    }
    let aliases: BTreeSet<&str> = p.aliases.iter().map(|a| a.designator).collect();
    if aliases != r.aliases.iter().copied().collect() {
        failures.push(format!(
            "{at}: aliases {aliases:?}, the product catalog's {:?}",
            r.aliases
        ));
    }
    if let Some(label) = p.label.value()
        && !r.labels.contains(&label)
    {
        failures.push(format!(
            "{at}: the label `{label}` is none the product catalog's cell spells ({:?})",
            r.labels
        ));
    }
    for b in p.boards {
        let family = board_family(b, failures);
        if family.is_some_and(|f| f != r.family) {
            failures.push(format!(
                "{at}: board `{}`'s modem die is {family:?}, the product catalog's family `{}`",
                b.id, r.family
            ));
        }
        let nodes: BTreeSet<&str> = b.nodes.iter().map(|n| catalog_node(n)).collect();
        if nodes != r.nodes.iter().copied().collect() || r.nodes.first() != Some(&catalog_node(b.step_node)) {
            failures.push(format!(
                "{at}: board `{}`'s nodes {nodes:?} (modem `{}`), the product catalog's {:?}",
                b.id,
                catalog_node(b.step_node),
                r.nodes
            ));
        }
    }
    if p.builds.is_empty() {
        return;
    }
    let Some(builds) = builds_of(p.designator) else {
        failures.push(format!(
            "{at}: its builds have no product catalog list: the generator lists its generation's builds (`lists.rs`, \
             `BUILD_GENERATIONS`)"
        ));
        return;
    };
    for b in p.builds {
        let row = match catalog_build(b, builds) {
            Ok(row) => row,
            Err(e) => {
                failures.push(format!("{at}: build `{}`: {e}", b.id));
                continue;
            }
        };
        let (spelled, _, programs) = row;
        if spelled.and_then(version_spelled) != b.mcu_version() {
            failures.push(format!(
                "{at}: build `{}` names {:?}, the product catalog's row {spelled:?}",
                b.id,
                b.mcu_version()
            ));
        }
        for d in b.dsp_programs {
            let agent = d.slot.0.rsplit('.').next().unwrap_or_default();
            let Some((_, bytes, code)) = programs.iter().find(|(slot, ..)| *slot == agent) else {
                failures.push(format!(
                    "{at}: build `{}`: the product catalog's row has no `{agent}` program",
                    b.id
                ));
                continue;
            };
            if let Some(c) = d.code.value()
                && c.to_string() != *code
            {
                failures.push(format!(
                    "{at}: build `{}` slot `{}`: CodeId `{c}`, the product catalog's `{code}`",
                    b.id, d.slot.0
                ));
            }
            if let Some(place) = d.place.value()
                && place.bytes.is_some_and(|n| n != *bytes)
            {
                failures.push(format!(
                    "{at}: build `{}` slot `{}`: {:?} bytes, the product catalog's {bytes}",
                    b.id, d.slot.0, place.bytes
                ));
            }
        }
    }
}

fn fail(failures: &[String]) {
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_registered_product_is_its_catalog_folder_s() {
    let mut failures = Vec::new();
    let mut n = 0;
    for p in CATALOGUE.products() {
        n += 1;
        agrees(p, &mut failures);
        // a registered product is measured: its label is known, and every build it lists is in the product catalog
        if !p.label.is_known() {
            failures.push(format!("{}: a registered product's label is known", p.designator));
        }
    }
    assert!(n >= 2, "the 6220 and the 6610i are registered");
    fail(&failures);
}

/// What a package rule's fact says in the product catalog cell's words: `optional` where it lists [`PmSource::Bare`],
/// `needed` where it is known and does not, nothing where it is unknown.
fn product_file_word(rule: &ngfxe_desc::PackageRule) -> Option<&'static str> {
    rule.pm_sources.value().map(|_| {
        if rule.lays_from(PmSource::Bare) {
            "optional"
        } else {
            "needed"
        }
    })
}

/// **Whether a die needs a product file**: every registered product's package rule against its folder's cell
/// `firmware.product_file`, both ways. A cell is stated only for a registered product, since only the factory's tests
/// can set it.
#[test]
fn the_product_file_cell_is_the_package_rule_s_fact() {
    let mut failures = Vec::new();
    let cell = |designator: &str| {
        product_file::PRODUCT_FILE
            .iter()
            .find(|(d, _)| *d == designator)
            .map(|(_, word)| *word)
    };
    let mut registered = BTreeSet::new();
    for p in CATALOGUE.products() {
        registered.insert(p.designator);
        for pairing in p.pairings {
            let Some(rule) = pairing.package else { continue };
            let word = product_file_word(rule);
            if word != cell(p.designator) {
                failures.push(format!(
                    "{}: its package rule's pm_sources says {word:?}, the product catalog's cell firmware.product_file {:?}",
                    p.designator,
                    cell(p.designator)
                ));
            }
            // a product file is a source of every rule that states its sources where a build's reference die is laid
            // from one (a build whose pins name none lays its one die without one), and a listed source is one a die
            // runs with at least under the stand-in
            let from_a_file = p
                .builds
                .iter()
                .any(|b| b.pins.is_some_and(|x| x.product_file.is_some()));
            if rule.pm_sources.value().is_some() && from_a_file && !rule.lays_from(PmSource::ProductFile) {
                failures.push(format!(
                    "{}: its package rule does not list the product file its reference dies are laid from",
                    p.designator
                ));
            }
            for u in rule.pm_sources.value().unwrap_or_default() {
                if u.dsp.is_empty() {
                    failures.push(format!(
                        "{}: the source {:?} is listed with no DSP implementation it runs fully with",
                        p.designator, u.source
                    ));
                }
            }
        }
    }
    for (d, word) in product_file::PRODUCT_FILE {
        if !registered.contains(d) {
            failures.push(format!(
                "{d}: the product catalog states firmware.product_file `{word}` of a product nothing registers: only the \
                 factory's trial sets the cell"
            ));
        }
    }
    assert!(
        product_file::PRODUCT_FILE.len() >= 2,
        "the 6220 and the 6610i state theirs"
    );
    fail(&failures);
}

#[test]
fn the_sketches_are_their_catalog_folders() {
    let mut failures = Vec::new();
    let mut generations = BTreeSet::new();
    for p in sketches::PRODUCTS {
        agrees(p, &mut failures);
        if let Some(r) = folder_of(p.designator) {
            generations.insert(r.folder.split('/').next().unwrap_or_default());
        }
    }
    // every sketch has its folder (`agrees` fails without one), of the three generations: the WD2 sketch is `dct4/`'s,
    // the RAP sketch `bb5/`'s, the MAD sketches `dct3/`'s (written from their folders, the MAD line the family `mad`);
    // no count of sketches is pinned
    assert!(
        ["dct3", "dct4", "bb5"].iter().all(|g| generations.contains(g)),
        "{generations:?}"
    );
    fail(&failures);
}

/// The `tiku` family's products (registered only under feature `tiku`) match their product catalog folders as a
/// registered product does, whatever this build enables: names, label, family, nodes, builds and DSP programs.
#[test]
fn the_tiku_family_s_products_are_their_catalog_folders() {
    let mut failures = Vec::new();
    for p in ngfxe_products_tiku::PRODUCTS {
        agrees(p, &mut failures);
        if !p.label.is_known() {
            failures.push(format!("{}: a registered product's label is known", p.designator));
        }
    }
    fail(&failures);
}

/// The `wd2` family's products (registered only under feature `wd2`) match their product catalog folders as a
/// registered product does, whatever this build enables: names, label, family, nodes, builds (their versions in the
/// dotted form) and DSP programs.
#[test]
fn the_wd2_family_s_products_are_their_catalog_folders() {
    let mut failures = Vec::new();
    for p in ngfxe_products_wd2::PRODUCTS {
        agrees(p, &mut failures);
        if !p.label.is_known() {
            failures.push(format!("{}: a registered product's label is known", p.designator));
        }
    }
    fail(&failures);
}

/// The `upp-omap1` family's products (registered only under feature `upp-omap1`) match their product catalog folders as
/// a registered product does, whatever this build enables: names, label, family and nodes, the modem's first.
#[test]
fn the_upp_omap1_family_s_products_are_their_catalog_folders() {
    let mut failures = Vec::new();
    for p in ngfxe_products_upp_omap1::PRODUCTS {
        agrees(p, &mut failures);
        if !p.label.is_known() {
            failures.push(format!("{}: a registered product's label is known", p.designator));
        }
    }
    fail(&failures);
}

#[test]
fn the_name_exceptions_are_live() {
    for (d, name, why) in NAME_EXCEPTIONS {
        assert!(!why.is_empty());
        let p = CATALOGUE
            .products()
            .chain(sketches::PRODUCTS.iter().copied())
            .chain(ngfxe_products_upp_omap1::PRODUCTS.iter().copied())
            .find(|p| p.designator == *d)
            .unwrap_or_else(|| panic!("{d}: an exception for no product"));
        assert!(p.names.contains(name), "{d}: `{name}` is no name of it");
        let model = name.strip_prefix("Nokia ").unwrap_or(name).to_ascii_lowercase();
        assert!(
            !folder_of(d).is_some_and(|r| r.names.iter().any(|n| n.to_ascii_lowercase() == model)),
            "{d}: `{name}` is the product catalog's now: drop the exception"
        );
    }
}

/// The generated lists agree with each other: one row per folder, sorted, every designator in one folder; the builds'
/// list names product types of the `dct4/` list, with their family and nodes.
#[test]
fn the_lists_are_the_catalog_s() {
    for list in [dct3::PRODUCTS, dct4::PRODUCTS, bb5::PRODUCTS] {
        for w in list.windows(2) {
            assert!(w[0].folder < w[1].folder, "{} then {}", w[0].folder, w[1].folder);
        }
    }
    let mut seen = BTreeSet::new();
    for r in catalog_folders() {
        for d in std::iter::once(&r.designator).chain(r.aliases) {
            assert!(seen.insert(*d), "`{d}` in two folders");
        }
    }
    assert!(
        seen.len() >= 467,
        "the product catalog's 467 product types and their aliases"
    );
    for b in dct4_builds::BUILDS {
        let r = dct4::PRODUCTS
            .iter()
            .find(|r| r.designator == b.designator)
            .unwrap_or_else(|| panic!("{}: builds of no dct4/ product type", b.designator));
        assert_eq!((b.family, b.nodes), (r.family, r.nodes), "{}", b.designator);
    }
}
