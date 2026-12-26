// SPDX-License-Identifier: MPL-2.0

//! **The add-a-phone path's acceptance**: eighteen cases the path must express for the 7250i, the 7250 and the 5100,
//! each held by a test. A synthetic phone stands in for the real one (`tests/support/phone.rs`: `XX-4JX`, the 7250i's
//! shape, and its twin `XX-4JXT`). Cases not held here are held where the code is:
//!
//! | # | Case | Its test |
//! |---:|---|---|
//! | 1 | a product as a folder `src/products/<slug>/{mod.rs, content.rs}` | xtask's `gen::products::tests::a_product_is_a_folder_or_a_file`, `new_product::tests::the_skeleton`; every product of `ngfxe-products-upp` and `ngfxe-products-tiku`, a folder each |
//! | 2 | a `Verified` build whose DSP default is `Lle` and whose program the stand-in does not know | `tests/dsp.rs`: `a_phone_added_keeps_the_dsp_rules` |
//! | 3 | the counts of products, builds, caps and sketches not pinned | `tests/dsp.rs`, `tests/sketches.rs` (`a_phone_added_is_modelled_and_read`), the products crate's `tests/content.rs`, `ngfxe-tests`' `node_upp_board`, `ngfxe-app-shell`'s skins: rules over every registered one, the reference view pinned |
//! | 4 | the reference firmware table read from the reference view | here: [`the_reference_view_is_the_same_with_a_phone_added`] |
//! | 5 | a new board's machine digest recorded by the tool | `tests/machine_digest.rs`: `a_phone_added_pins_its_boards_beside_it`; xtask's `new_product::tests::pins` (`new-product --pin`) |
//! | 6 | board ids `<slug>-<key>` for HWID boards | here: [`a_phone_added_s_ids_are_revision_keys`]; xtask's `new_product::tests::board_ids_are_revision_keys` |
//! | 7 | the HWIDs in the lint's vocabulary | xtask's `checks::model_names::vocabulary::tests::the_release_phones_hwids_are_in_the_vocabulary` |
//! | 8 | the library index's rows | the factory's `recipe::tests::a_build_the_library_does_not_hold_is_the_person_s_to_give` (the index is data, beside the data roots) |
//! | 9 | the trial-builds row with the kernels and the record optional | `ngfxe-trial-builds`' `tests::a_row_with_nothing_measured_is_a_row` |
//! | 10 | a program family other than A and B, or none | the same test; `ngfxe-trial-builds` reads `upp::family_of` |
//! | 11 | a third and a fourth menu set | `ngfxe-tests`' `hostlink_irda` (its recorded flows); `ngfxe-trial-builds`' arms per set |
//! | 12 | a product without a skin of its own | `ngfxe-app-shell`'s `skin::tests::a_phone_without_a_skin_of_its_own_shows_the_generic_phone` |
//! | 13 | a regional twin that shares its parent's builds (`--parent`) | here: [`a_twin_shares_its_parent_s_builds_and_nothing_else`]; xtask's `new_product::tests::a_twin` |
//! | 14 | `Legality::MinSw` on a board | here: [`a_combo_s_minimum_refuses_an_older_build_on_its_board`] |
//! | 15 | a companion alternative | here: [`an_alternate_recorded_is_answered_as_the_part_it_names`]; `tests/machine_digest.rs` (no machine moves) |
//! | 16 | the package rule with `SwTypeRule::FromImage` and the variant from the product file | here: [`the_6610i_s_package_rule_serves_a_phone_added`] |
//! | 17 | a build's recipe and menu set: `builds.toml` gains a table and no field | `ngfxe-trial-builds`' `tests::a_build_added_is_a_table_and_no_field` |
//! | 18 | a pairing with the built-in landmark set by its key alone | here: [`a_pairing_names_its_landmark_set_by_its_key_alone`]; xtask's `new_product::tests::the_skeleton` |

#![cfg(feature = "upp")] // the phone's capabilities and boards are the upp family's

use ngfxe_catalogue::ids::{self, slug};
use ngfxe_catalogue::support::table_of;
use ngfxe_catalogue::{CATALOGUE, RefusalKind};
use ngfxe_desc::{ImageRole, Legality, PackageForm, PartRef, PmSource, SetKey, SwTypeRule, SwVersion, VariantBy};

#[path = "support/phone.rs"]
mod phone;
#[path = "support/text.rs"]
mod text;

use phone::WITH_A_PHONE;
use text::told;

/// Case 4: the reference view (its boards, their pairings and silicon, `--board list` over them) is the same in a
/// catalogue with a phone added, so the exactness tests that read it edit nothing.
#[test]
fn the_reference_view_is_the_same_with_a_phone_added() {
    let (a, b) = (CATALOGUE.reference(), WITH_A_PHONE.reference());
    let ids = |v: ngfxe_catalogue::ReferenceView<'_>| v.boards().map(|b| b.id).collect::<Vec<_>>();
    assert_eq!(ids(a), ids(b));
    let pairings = |v: ngfxe_catalogue::ReferenceView<'_>| {
        v.pairings()
            .map(|(p, f)| {
                (
                    p.designator,
                    f.boards.iter().map(|b| b.id).collect::<Vec<_>>(),
                    f.landmarks_path,
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(pairings(a), pairings(b));
    assert_eq!(a.board_list(), b.board_list());
    let builds = |v: ngfxe_catalogue::ReferenceView<'_>| v.builds().map(|(_, b)| b.id).collect::<Vec<_>>();
    assert_eq!(builds(a), builds(b));
    assert_eq!(a.silicon_revs().len(), b.silicon_revs().len());
}

/// Case 6: the phone's boards are revision keys of its slug (`<slug>-<HWID>`, the twin's `<slug>-r1`), none reads as a
/// build id, and its build's id is its slug's and its version's.
#[test]
fn a_phone_added_s_ids_are_revision_keys() {
    for p in [&phone::PRODUCT, &phone::TWIN_PRODUCT] {
        let s = slug(p.designator);
        for b in p.boards {
            let key = b.id.strip_prefix(&s).and_then(|k| k.strip_prefix('-'));
            assert!(key.is_some_and(|k| !k.is_empty()), "{}: no revision key of `{s}`", b.id);
            assert!(!ngfxe_catalogue::REFERENCE_BOARDS.contains(&b.id));
            assert_eq!(
                ids::parse_build_id(b.id).map(|(_, t)| t),
                None,
                "{}: reads as a build id",
                b.id
            );
        }
    }
    let hwids: Vec<&str> = phone::PRODUCT.boards.iter().map(|b| b.id).collect();
    assert_eq!(hwids, ["xx4jx-1040", "xx4jx-1455", "xx4jx-1465"]);
    let v = SwVersion::MajorMinor { major: 5, minor: 41 };
    assert_eq!(ids::build_id(phone::DESIGNATOR, v), phone::V0541.id);
}

/// Case 13: the twin shares its parent's builds and inherits nothing else (its own board, its own pairing, which
/// accepts the images its parent spells). Both products serve the build, so without a board or a product-type hint the
/// resolver refuses to choose (`Ambiguous`, the 5100's case), naming both products' boards; the board or the hint
/// chooses.
#[test]
fn a_twin_shares_its_parent_s_builds_and_nothing_else() {
    let twin = &phone::TWIN_PRODUCT;
    assert!(twin.builds.is_empty());
    assert_eq!(twin.shared_builds().map(|b| b.id).collect::<Vec<_>>(), ["xx4jx-v0541"]);
    assert!(twin.pairing_of(&phone::V0541).is_some());
    assert_ne!(twin.boards[0].id, phone::PRODUCT.boards[0].id);
    let served: Vec<&str> = WITH_A_PHONE
        .pairings_of(phone::DESIGNATOR)
        .iter()
        .map(|(p, _)| p.designator)
        .collect();
    assert_eq!(served, [phone::DESIGNATOR, phone::TWIN]);
    let e = WITH_A_PHONE
        .resolve(&told(phone::DESIGNATOR, "5.41", None, None), None)
        .expect_err("two products serve the build");
    assert_eq!(e.kind, RefusalKind::Ambiguous);
    assert!(e.why.contains("xx4jx-1040") && e.why.contains("xx4jxt-r1"), "{}", e.why);
    // the board chooses its product; so does the product-type hint
    let r = WITH_A_PHONE
        .resolve(&told(phone::DESIGNATOR, "5.41", None, None), Some("xx4jxt-r1"))
        .expect("the twin's board");
    assert_eq!(r.product.map(|p| p.designator), Some(phone::TWIN));
    assert_eq!(r.build.map(|b| b.id), Some("xx4jx-v0541"));
    let r = WITH_A_PHONE
        .resolve(&told(phone::DESIGNATOR, "5.41", Some(phone::TWIN), None), None)
        .expect("the hint");
    assert_eq!(r.board.id, "xx4jxt-r1");
}

/// Case 14: the combo's minimum on the third board (`Legality::MinSw`, the bulletin's "4.63 or later"): an older
/// build is refused there in the bulletin's words and runs on the first board it is legal on; a newer one runs there.
#[test]
fn a_combo_s_minimum_refuses_an_older_build_on_its_board() {
    let [
        Legality::MinSw {
            image, part, version, ..
        },
    ] = phone::XX4JX_1465.legality
    else {
        panic!("one minimum");
    };
    assert_eq!(*image, ImageRole::Mcu);
    assert!(matches!(part, Some(PartRef::Mem(m)) if m.nokia_code.value() == Some(4_347_029)));
    assert_eq!(*version, SwVersion::MajorMinor { major: 4, minor: 63 });
    let e = WITH_A_PHONE
        .resolve(
            &told(phone::DESIGNATOR, "4.22", Some(phone::DESIGNATOR), None),
            Some("xx4jx-1465"),
        )
        .expect_err("refused");
    assert_eq!(e.kind, RefusalKind::Illegal);
    assert!(e.why.contains("needs MCU SW 4.63 or later"), "{}", e.why);
    let r = WITH_A_PHONE
        .resolve(&told(phone::DESIGNATOR, "4.22", Some(phone::DESIGNATOR), None), None)
        .expect("the first legal board");
    assert_eq!(r.board.id, "xx4jx-1040");
    let r = WITH_A_PHONE
        .resolve(
            &told(phone::DESIGNATOR, "5.41", Some(phone::DESIGNATOR), None),
            Some("xx4jx-1465"),
        )
        .expect("legal");
    assert_eq!(r.board.id, "xx4jx-1465");
}

/// Case 15: the power chip's interchangeable alternate (4376001 from HWID 1455) is recorded on the board that brings it
/// (a bulletin), and the board is modelled as the part it names: its companion the 6610i's UEMK 4.4, its machine the
/// 1040 board's (`tests/machine_digest.rs`).
#[test]
fn an_alternate_recorded_is_answered_as_the_part_it_names() {
    let b = &phone::XX4JX_1455;
    assert_eq!(WITH_A_PHONE.modelled(b), Ok(()));
    assert!(b.bulletins.iter().any(|e| e.src().contains("4376001")));
    let c = b.nodes[0].companions[0].part;
    assert_eq!(c.nokia_code.value(), Some(4_370_825));
    assert_eq!(c.id, phone::XX4JX_1040.nodes[0].companions[0].part.id);
}

/// Case 16: the 6610i's package rule (a data package, the variant from the product file, the SW-type record from the
/// image's own test) serves a phone added: the support table lists its model with its verified build, the build's files
/// those the rule reads, on its boards.
#[test]
fn the_6610i_s_package_rule_serves_a_phone_added() {
    let rule = phone::PRODUCT.pairings[0].package.expect("a package rule");
    assert_eq!(
        (rule.form, rule.variant, rule.sw_type),
        (
            PackageForm::DataPackage,
            VariantBy::ProductFile,
            Some(SwTypeRule::FromImage)
        )
    );
    assert!(
        !rule.lays_from(PmSource::Bare),
        "its product file not yet proven optional"
    );
    let t = table_of(&WITH_A_PHONE);
    let m = t
        .models
        .iter()
        .find(|m| m.product == phone::DESIGNATOR)
        .expect("the phone's model");
    let b = m
        .builds
        .iter()
        .find(|b| b.build == "xx4jx-v0541")
        .expect("its verified build");
    assert!(b.boards.iter().any(|id| id == "xx4jx-1040"), "{:?}", b.boards);
    assert!(!b.files.is_empty());
}

/// Case 18: the pairing names the built-in landmark set by its key alone (no printed path, which the tree does not
/// hold; only the reference pairings print a recorded path), and the resolved pairing carries the key, which the
/// assembly's `builtin_signatures` reads.
#[test]
fn a_pairing_names_its_landmark_set_by_its_key_alone() {
    let f = &phone::PRODUCT.pairings[0];
    assert_eq!((f.landmarks, f.landmarks_path), (Some(SetKey("dct4")), None));
    let r = WITH_A_PHONE
        .resolve(&told(phone::DESIGNATOR, "5.41", Some(phone::DESIGNATOR), None), None)
        .expect("resolves");
    let p = r.pairing.expect("its pairing");
    assert_eq!((p.landmarks, p.landmarks_path), (Some(SetKey("dct4")), None));
    // the key is the one every registered pairing of a UPP board names, a built-in set's; none binds on a TIKU or a WD2
    // image
    for (_, g) in CATALOGUE.pairings() {
        let upp = g.boards.iter().any(|b| b.step_node.id == "upp");
        assert_eq!(
            g.landmarks,
            upp.then_some(SetKey("dct4")),
            "{:?}",
            g.boards.first().map(|b| b.id)
        );
    }
}
