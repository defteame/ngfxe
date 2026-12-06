// SPDX-License-Identifier: MPL-2.0

//! A takedown on a copy of the facts and the pictures: a lead that two variants show is refused, then withdrawn with
//! `--with-variants`; a lead with pictures after it gives way to the next. The facts stay green.

mod common;

#[test]
fn a_takedown_with_variants_is_refused_then_done() {
    let (scratch, images) = common::scratch_catalog("catalog-withdraw");
    let root = scratch.path();
    let before = ngfxe_catalog_facts::read(root).expect("facts").pictures().len();
    // a lead that two variants show by `same_as`
    let lead = "dct4/1100-rh18/lead.webp".to_owned();
    let refused = ngfxe_catalog_facts::withdraw::withdraw(root, &images, std::slice::from_ref(&lead), false)
        .expect_err("refused");
    let why = format!("{refused:#}");
    assert!(
        why.contains("RH-36") && why.contains("RH-38") && why.contains("--with-variants"),
        "{why}"
    );
    assert!(images.join(&lead).is_file(), "nothing done");
    let reports =
        ngfxe_catalog_facts::withdraw::withdraw(root, &images, std::slice::from_ref(&lead), true).expect("withdrawn");
    for r in &reports {
        assert!(r.ok(), "{r}");
    }
    assert!(!images.join(&lead).exists());
    assert_eq!(
        ngfxe_catalog_facts::read(root).expect("facts").pictures().len(),
        before - 1
    );
    // a lead with pictures after it: the next becomes the lead, its bytes kept
    let lead = "dct4/6060-rh73/lead.webp".to_owned();
    let next = std::fs::read(images.join("dct4/6060-rh73/front-closed-black.webp")).expect("next");
    let reports =
        ngfxe_catalog_facts::withdraw::withdraw(root, &images, std::slice::from_ref(&lead), false).expect("withdrawn");
    for r in &reports {
        assert!(r.ok(), "{r}");
    }
    assert_eq!(std::fs::read(images.join(&lead)).expect("the new lead"), next);
    assert!(!images.join("dct4/6060-rh73/front-closed-black.webp").exists());
    assert_eq!(
        ngfxe_catalog_facts::read(root).expect("facts").pictures().len(),
        before - 2
    );
}
