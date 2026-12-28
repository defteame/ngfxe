// SPDX-License-Identifier: MPL-2.0

//! The models the apps hold back until they are verified at real time (`ngfxe_catalogue::held::HELD_FROM_APPS`): each
//! is built in and modelled, so the command line and the gate run it, and the support table (what Home lists, the
//! quick guide names, the desktop's chooser offers and `gen ts` writes for the page) leaves it out; an image of it is
//! named by `held_back`. And the models a build may leave out (`HELD_BACK`), and the versions known not to start here
//! (`NOT_STARTING`).

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::held::{
    HELD_BACK, HELD_FROM_APPS, HeldBack, NOT_STARTING, UNRELEASED, held_back, held_back_of_family, held_from_apps,
    not_starting,
};
use ngfxe_catalogue::ids::build_id;
use ngfxe_catalogue::media::node_flash_dies;
use ngfxe_catalogue::support::{table, unlisted_rule};
use ngfxe_desc::{FamilyStatus, Node, Product, SwVersion};

/// The length of `p`'s flash image: its boards' NOR dies end to end, the same on each, without those of a node its
/// pairings declare absent.
fn image_bytes(p: &Product) -> u64 {
    let mut lengths = p.boards.iter().map(|b| {
        let here = |n: &&&Node| !p.pairings.iter().any(|f| f.absent.contains(&n.id));
        let mut bytes = 0;
        for n in b.nodes.iter().filter(here) {
            let dies = node_flash_dies(b, n).unwrap_or_else(|e| panic!("{}: {e}", b.id));
            bytes += dies.iter().map(|d| u64::from(d.bytes)).sum::<u64>();
        }
        bytes
    });
    let first = lengths.next().expect("a board");
    assert!(lengths.all(|n| n == first), "{}: boards of two lengths", p.designator);
    first
}

#[test]
fn a_model_the_apps_hold_back_runs_but_reaches_no_table() {
    let t = table();
    for h in HELD_FROM_APPS {
        let p = CATALOGUE
            .products()
            .find(|p| p.designator == h.product)
            .unwrap_or_else(|| panic!("{}: built in", h.product));
        assert_eq!(p.model_name(), h.model);
        assert_eq!(h.image_bytes, image_bytes(p), "{}", h.product);
        assert!(
            p.boards.iter().any(|b| CATALOGUE.modelled(b).is_ok()),
            "{}: a board this build models",
            h.product
        );
        assert!(
            !t.models.iter().any(|m| m.product == h.product),
            "{}: in the table",
            h.product
        );
        assert_eq!(held_back(h.product), Some(*h));
        assert!(held_from_apps(h.product));
        // never a model of a family in bring-up too
        assert!(!HELD_BACK.iter().any(|b| b.product == h.product), "{}", h.product);
    }
    // a model the table offers is held back by neither list
    assert!(t.models.iter().all(|m| held_back(&m.product).is_none()));
    assert!(!held_from_apps("RH-20"));
}

/// The models a build may leave out are those of the families being brought up, each by its product's own names, in the
/// catalogue's order: a build without the family says what an image of one is.
#[test]
fn every_model_of_a_family_in_bring_up_is_named() {
    let families = [
        &ngfxe_products_tiku::FAMILY,
        &ngfxe_products_wd2::FAMILY,
        &ngfxe_products_upp_omap1::FAMILY,
    ];
    assert!(families.iter().all(|f| f.status == FamilyStatus::Bringup));
    let products: Vec<HeldBack> = families
        .iter()
        .flat_map(|f| f.products.iter().map(move |p| (f.name, p)))
        .map(|(family, p)| HeldBack {
            product: p.designator,
            model: p.model_name(),
            family,
            image_bytes: image_bytes(p),
        })
        .collect();
    assert_eq!(HELD_BACK, products);
    // each is told from its family's others by its image's length, where no other's is as long
    let as_long = |h: &HeldBack| {
        let same = HELD_BACK
            .iter()
            .filter(|o| (o.family, o.image_bytes) == (h.family, h.image_bytes));
        same.count()
    };
    assert_eq!(
        HELD_BACK.iter().filter(|h| as_long(h) > 1).count(),
        2,
        "the two of one family's modems"
    );
    for h in HELD_BACK {
        assert_eq!(
            held_back_of_family(h.family, h.image_bytes),
            (as_long(h) == 1).then_some(*h)
        );
        assert_eq!(held_back_of_family(h.family, h.image_bytes - 1), None);
        assert_eq!(held_back_of_family("upp", h.image_bytes), None);
    }
    // a family without a released phone is one of them
    for u in UNRELEASED {
        assert!(families.iter().any(|f| f.name == *u), "{u}");
    }
}

/// A version known not to start here is one of a phone this build models that no build registers: the rule by which the
/// factory builds such a version reads no package of it, and the words name it.
#[test]
fn a_version_known_not_to_start_is_never_built() {
    for n in NOT_STARTING {
        assert!(CATALOGUE.build(n.build).is_none(), "{}: registered", n.build);
        assert_eq!(not_starting(n.build), Some(n.words));
        let v = n.words.split(' ').find_map(SwVersion::parse_major_minor);
        let v = v.unwrap_or_else(|| panic!("{}: its words name no version", n.build));
        let p = CATALOGUE.products().find(|p| build_id(p.designator, v) == n.build);
        let p = p.unwrap_or_else(|| panic!("{}: of no product", n.build));
        let rule = |v| p.pairings.iter().find_map(|f| unlisted_rule(&CATALOGUE, p, f, v));
        assert!(rule(v).is_none(), "{}", n.build);
        // another version of the same phone is built
        assert!(
            rule(SwVersion::MajorMinor { major: 99, minor: 98 }).is_some(),
            "{}",
            n.build
        );
    }
    assert_eq!(not_starting("rh20-v0515"), None);
}
