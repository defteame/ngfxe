// SPDX-License-Identifier: MPL-2.0

//! The self-test's cases of the Git LFS era, which history's commits of that time are judged by: the
//! catalog's pictures (`self_test_photos`) and the originals committed before the rule of the originals
//! (`self_test_originals`).

use super::*;

/// [`self_test`]'s cases of the catalog's pictures **of the Git LFS era** (schema 5's list: the lead
/// whole, the others and every original LFS pointers; the one photo of before where the catalog was) and of a skin's
/// files; a frame of its own (clippy's stack threshold).
#[inline(never)]
pub(super) fn self_test_photos(
    r: &mut Report,
    tree: &BTreeMap<String, Vec<u8>>,
    rules: &policy::Derived,
    shown: &[u8],
    original: &[u8],
    cutout: &[u8],
) {
    let pointer = pointer_of(original);
    // the display copy's pointer: what git stores of a display copy but the lead's, and a pointer to another object for
    // an original
    let other_pointer = pointer_of(shown);
    let mut changed = shown.to_vec();
    changed[10] ^= 1;
    let allowed = |t: &str| Verdict::Allowed(t.to_owned());
    let refused = Verdict::Refused(String::new());
    let p = &format!("{PRODUCTS}dct4/zz-1-zz1/{}/", photos::DIR);
    let lead = &format!("{p}{}.jpg", photos::LEAD);
    let lead_original = &format!("{p}{}-original.tif", photos::LEAD);
    let before = &format!("{PRODUCTS_BEFORE}dct4/zz-1-zz1/");
    let cases: Vec<(&str, String, &[u8], bool, Verdict)> = vec![
        (
            "the lead's display copy",
            lead.clone(),
            shown,
            true,
            allowed("test-catalog-pictures"),
        ),
        (
            "the lead's original's pointer",
            lead_original.clone(),
            &pointer,
            true,
            allowed("test-catalog-pictures"),
        ),
        (
            "an original checked out",
            lead_original.clone(),
            original,
            false,
            allowed("test-catalog-pictures"),
        ),
        (
            "a pointer not yet fetched",
            lead_original.clone(),
            &pointer,
            false,
            allowed("test-catalog-pictures"),
        ),
        (
            "another picture's display copy, its pointer",
            format!("{p}back.jpg"),
            &other_pointer,
            true,
            allowed("test-catalog-pictures"),
        ),
        (
            "another picture's display copy, checked out",
            format!("{p}back.jpg"),
            shown,
            false,
            allowed("test-catalog-pictures"),
        ),
        (
            "another picture's original, its pointer",
            format!("{p}back-original.tif"),
            &pointer,
            true,
            allowed("test-catalog-pictures"),
        ),
        (
            "a skin's original",
            format!("{SKINS}zz-1-front/front.tif"),
            original,
            true,
            allowed("test-skin-originals"),
        ),
        (
            "a skin's picture",
            format!("{SKINS}zz-1-front/front-cutout.png"),
            cutout,
            true,
            allowed("test-skin-cutouts"),
        ),
        (
            "the lead's display copy changed",
            lead.clone(),
            &changed,
            true,
            refused.clone(),
        ),
        (
            "the lead's display copy stored as a pointer (it is ordinary git)",
            lead.clone(),
            &other_pointer,
            true,
            refused.clone(),
        ),
        (
            "another picture's display copy stored whole",
            format!("{p}back.jpg"),
            shown,
            true,
            refused.clone(),
        ),
        (
            "an original stored whole",
            lead_original.clone(),
            original,
            true,
            refused.clone(),
        ),
        (
            "a pointer to another object",
            lead_original.clone(),
            &other_pointer,
            true,
            refused.clone(),
        ),
        (
            "an original of another name",
            format!("{p}{}-original.png", photos::LEAD),
            &pointer,
            true,
            refused.clone(),
        ),
        (
            "a picture its folder does not record",
            format!("{PRODUCTS}dct4/zz-2-zz2/{}/{}.jpg", photos::DIR, photos::LEAD),
            shown,
            true,
            refused.clone(),
        ),
        (
            "a picture in no product folder",
            format!("{PRODUCTS}dct4/{}/x.jpg", photos::DIR),
            shown,
            true,
            refused.clone(),
        ),
        (
            "a picture in a folder below photos/",
            format!("{p}more/x.jpg"),
            shown,
            true,
            refused.clone(),
        ),
        (
            "a picture under a product folder's units",
            format!("{PRODUCTS}dct4/zz-1-zz1/units/{}/x.jpg", photos::DIR),
            shown,
            true,
            refused.clone(),
        ),
        (
            "the one photo of before in today's catalog, unrecorded",
            format!("{PRODUCTS}dct4/zz-1-zz1/{}", photos::PHOTO_BEFORE),
            shown,
            true,
            refused.clone(),
        ),
        (
            "an original with no facts.yaml",
            format!("{PRODUCTS}dct4/zz-3-zz3/{}/{}-original.tif", photos::DIR, photos::LEAD),
            &pointer,
            true,
            refused.clone(),
        ),
        (
            "a recorded display copy where the catalog was, before schema 5",
            format!("{before}{}", photos::PHOTO_BEFORE),
            shown,
            true,
            allowed("test-catalog-pictures"),
        ),
        (
            "a recorded original's pointer where the catalog was, before schema 5",
            format!("{before}{}tif", photos::ORIGINAL_BEFORE),
            &pointer,
            true,
            allowed("test-catalog-pictures"),
        ),
        (
            "a photo where the catalog was, with no record beside it",
            format!("{PRODUCTS_BEFORE}dct4/zz-2-zz2/{}", photos::PHOTO_BEFORE),
            shown,
            true,
            refused.clone(),
        ),
        (
            "a photo where the catalog was, outside a product folder",
            format!("{PRODUCTS_BEFORE}dct4/{}", photos::PHOTO_BEFORE),
            shown,
            true,
            refused.clone(),
        ),
        (
            "a skin's picture changed",
            format!("{SKINS}zz-1-front/front-cutout.png"),
            &changed,
            true,
            Verdict::Unrecorded,
        ),
        (
            "a skin's readme",
            format!("{SKINS}zz-1-front/README.md"),
            b"# a readme\n",
            true,
            Verdict::Unrecorded,
        ),
        (
            "a file elsewhere",
            "docs/x/photos/photo.jpg".to_owned(),
            shown,
            true,
            Verdict::Unrecorded,
        ),
    ];
    check_cases(r, tree, rules, cases);
}

/// [`self_test`]'s cases of the originals **of the Git LFS era** (`photo-original` as it was then): an original
/// whose object is none of those committed before the rule refused — recorded as a file of the folder, checked out,
/// or the file of a picture whose record holds it outside the repository — with words that name the rule; that
/// picture's display copy allowed; the same original in a commit before the rule judged by the rules of its day; and
/// the control: without the tree of `until`, the lead's committed original is refused too.
#[inline(never)]
pub(super) fn self_test_originals(
    r: &mut Report,
    tree: &BTreeMap<String, Vec<u8>>,
    rules: &policy::Derived,
    shown: &[u8],
    original: &[u8],
) {
    let fresh = new_original(original);
    let fresh_pointer = pointer_of(&fresh);
    let shown_pointer = pointer_of(shown);
    let p = &format!("{PRODUCTS}dct4/zz-1-zz1/{}/", photos::DIR);
    let refused = Verdict::Refused(String::new());
    let cases: Vec<Case<'_>> = vec![
        (
            "a new original, its record naming it as a file of the folder",
            format!("{p}box-original.tif"),
            &fresh_pointer,
            true,
            refused.clone(),
        ),
        (
            "a new original, checked out",
            format!("{p}box-original.tif"),
            &fresh,
            false,
            refused.clone(),
        ),
        (
            "the file of an original held outside the repository",
            format!("{p}side-original.tif"),
            &fresh_pointer,
            true,
            refused.clone(),
        ),
        (
            "the display copy of a picture whose original is held outside the repository",
            format!("{p}side.jpg"),
            &shown_pointer,
            true,
            Verdict::Allowed("test-catalog-pictures".to_owned()),
        ),
    ];
    check_cases(r, tree, rules, cases);
    let path = format!("{p}box-original.tif");
    let got = judge(&View::Memory(tree, true), rules, &[(path.as_str(), &fresh_pointer)]);
    if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("photo-original") && w.contains("test-catalog-originals") && w.contains("`sha256`, `bytes`, `width` and `height`"))
    {
        r.fail(format!(
            "records: a new original is refused with words that name the rule (photo-original), got {got:?}"
        ));
    }
    // a commit before the rule: the same file judged by its record alone
    let got = judge(&View::History(tree, tree), rules, &[(path.as_str(), &fresh_pointer)]);
    if !matches!(got.as_deref(), Ok([Verdict::Allowed(t)]) if t == "test-catalog-pictures") {
        r.fail(format!(
            "records: a commit before the rule judges an original by the rules of its day, got {got:?}"
        ));
    }
    // the control: the tree of `until` is what lets the lead's original stay
    let mut without = tree.clone();
    without.retain(|k, _| !k.starts_with(SELF_TEST_UNTIL));
    let lead_original = format!("{p}{}-original.tif", photos::LEAD);
    let pointer = pointer_of(original);
    let got = judge(
        &View::Memory(&without, true),
        rules,
        &[(lead_original.as_str(), &pointer)],
    );
    if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("photo-original")) {
        r.fail(format!(
            "records: the control: without the originals committed before the rule, the lead's is refused, got \
             {got:?}"
        ));
    }
}
