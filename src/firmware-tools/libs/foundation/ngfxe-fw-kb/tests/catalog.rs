// SPDX-License-Identifier: MPL-2.0

//! The knowledge base's product table and the product catalog. `cargo xtask catalog gen` writes the table from the
//! catalog's folders and `--check` keeps it so. This test holds what the generator cannot: the catalog's families
//! against the tools' `FamilySlug` both ways (`catalog/families.rs`, generated), every generation present, a row for
//! every product type the library census rolled up, and the release phones' rows. (xtask's tests hold
//! `check-no-model-names`' vocabulary to this table.)

use std::collections::BTreeSet;

use ngfxe_fw_core::{FamilySlug, Generation};
use ngfxe_fw_kb::{census, products};

#[path = "catalog/families.rs"]
mod families;

/// Every family of the hardware inventory is a `FamilySlug` of its generation, and every `FamilySlug` a family of the
/// inventory: a family renamed on one side fails here.
#[test]
fn the_catalog_s_families_are_the_tools_families() {
    let mut named = BTreeSet::new();
    for (slug, generation) in families::FAMILIES {
        let f = FamilySlug::from_slug(slug).unwrap_or_else(|| panic!("the catalog's family `{slug}` is no FamilySlug"));
        assert_eq!(f.generation().slug(), *generation, "{slug}");
        assert!(named.insert(f), "{slug} twice");
    }
    for f in FamilySlug::ALL {
        assert!(named.contains(&f), "`{f}` is no family of the catalog's inventory");
    }
    // every row's family is one of them
    for p in products::PRODUCTS {
        if let Some(f) = p.family {
            assert!(named.contains(&f), "{}: `{f}`", p.designator);
        }
    }
}

/// The table holds the three generations; the catalog may grow, never lose a folder silently.
#[test]
fn the_table_holds_every_generation() {
    let count = |g: Generation| products::PRODUCTS.iter().filter(|p| p.generation == g).count();
    for (g, at_least) in [(Generation::Dct3, 40), (Generation::Dct4, 223), (Generation::Bb5, 204)] {
        assert!(count(g) >= at_least, "{g}: {} rows", count(g));
    }
    assert_eq!(
        products::PRODUCTS.len(),
        Generation::ALL.iter().map(|g| count(*g)).sum::<usize>()
    );
}

/// Every product type a library's census found a package or a build of has a row, under its designator or an alias. A
/// library folder named for a type with no package naming it (`RH-125`'s 49) says nothing of a product type. The DCT-4
/// library's product types are all `dct4`; other libraries keep some of their neighbours', so no generation rule holds
/// a shard in general.
#[test]
fn the_census_s_product_types_have_rows() {
    for shard in census::SHARDS {
        let mut shelf_only = 0;
        for c in shard.products {
            if c.packages == 0 && c.builds.is_empty() {
                shelf_only += 1;
                continue;
            }
            let row = products::resolve(c.designator)
                .unwrap_or_else(|| panic!("the {} library's `{}` has no row", shard.library, c.designator));
            if shard.library == Generation::Dct4 {
                assert_eq!(row.generation, Generation::Dct4, "{}", c.designator);
            }
        }
        assert!(
            shelf_only < shard.products.len() / 10,
            "{}: {shelf_only} shelf-only rows",
            shard.library
        );
    }
}

/// The release phones' designators are rows generated from their catalog folders, so registering one edits no
/// knowledge table (the 7250i's NHL-4JX and NHL-4J; the 5100's NPM-6 and NPM-6X).
#[test]
fn the_release_phones_are_rows() {
    for d in ["NHL-4JX", "NHL-4J", "NPM-6", "NPM-6X"] {
        assert!(
            products::PRODUCTS.iter().any(|p| p.designator == d),
            "{d}: a row of the table"
        );
    }
}
