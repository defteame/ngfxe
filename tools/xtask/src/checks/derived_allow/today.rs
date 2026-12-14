// SPDX-License-Identifier: MPL-2.0

//! The self-test's cases of today's rules: the catalog's pictures (`self_test_today`), the era read from a
//! `.gitattributes`, a skin's files by their class (`self_test_classes`), and the device content's archived files
//! (`self_test_device_content`).

use super::*;

/// [`self_test`]'s cases of the current catalog pictures: a recorded WebP display copy in plain git allowed, stored or
/// checked out; refused, with words that say why: a Git LFS pointer in `photos/` (`photo-lfs`, `lead-copy-lfs`), a
/// display copy changed or unrecorded (`photo-record`), **any original** (`photo-original`), a picture outside a
/// product folder (`photo-place`); and the era read from a `.gitattributes`.
#[inline(never)]
pub(super) fn self_test_today(
    r: &mut Report,
    today: &BTreeMap<String, Vec<u8>>,
    rules: &policy::Derived,
    shown: &[u8],
    original: &[u8],
) {
    let pointer = pointer_of(original);
    let shown_pointer = pointer_of(shown);
    let mut changed = shown.to_vec();
    changed[10] ^= 1;
    let allowed = Verdict::Allowed(rules.photos.rule.clone());
    let refused = Verdict::Refused(String::new());
    let p = &format!("{PRODUCTS}dct4/zz-1-zz1/{}/", photos::DIR);
    let lead = &format!("{p}{}.webp", photos::LEAD);
    let lead_original = &format!("{p}{}-original.tif", photos::LEAD);
    let cases: Vec<Case<'_>> = vec![
        (
            "today: the lead's display copy",
            lead.clone(),
            shown,
            true,
            allowed.clone(),
        ),
        (
            "today: another's display copy",
            format!("{p}back.webp"),
            shown,
            true,
            allowed.clone(),
        ),
        (
            "today: another's display copy, checked out",
            format!("{p}back.webp"),
            shown,
            false,
            allowed.clone(),
        ),
        (
            "today: a display copy stored as a Git LFS pointer",
            format!("{p}back.webp"),
            &shown_pointer,
            true,
            refused.clone(),
        ),
        (
            "today: a display copy checked out as a pointer (not fetched)",
            lead.clone(),
            &shown_pointer,
            false,
            refused.clone(),
        ),
        (
            "today: the lead's display copy changed",
            lead.clone(),
            &changed,
            true,
            refused.clone(),
        ),
        (
            "today: the lead's JPEG of the Git LFS era, unrecorded",
            format!("{p}{}.jpg", photos::LEAD),
            shown,
            true,
            refused.clone(),
        ),
        (
            "today: an original committed before the rule, its pointer",
            lead_original.clone(),
            &pointer,
            true,
            refused.clone(),
        ),
        (
            "today: an original stored whole",
            lead_original.clone(),
            original,
            true,
            refused.clone(),
        ),
        (
            "today: an original checked out",
            lead_original.clone(),
            original,
            false,
            refused.clone(),
        ),
        (
            "today: an original a record names as a file of its folder",
            format!("{p}box-original.tif"),
            &pointer,
            true,
            refused.clone(),
        ),
        (
            "today: a picture in no product folder",
            format!("{PRODUCTS}dct4/{}/x.webp", photos::DIR),
            shown,
            true,
            refused.clone(),
        ),
    ];
    check_cases(r, today, rules, cases);
    // the words: a pointer is `photo-lfs`, `lead-copy-lfs` and says why, an original `photo-original` and says where
    // originals are held
    let got = judge(&View::Memory(today, true), rules, &[(lead.as_str(), &shown_pointer)]);
    if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("photo-lfs") && w.contains("no file of the catalog is stored with Git LFS"))
    {
        r.fail(format!(
            "records: today: a pointer's refusal names the rule (photo-lfs), got {got:?}"
        ));
    }
    let got = judge(&View::Memory(today, true), rules, &[(lead_original.as_str(), &pointer)]);
    if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("photo-original") && w.contains("the originals folder at `product-catalog/") && w.contains("test-catalog-originals") && w.contains("`sha256`, `bytes`, `width` and `height`"))
    {
        r.fail(format!(
            "records: today: an original's refusal names the rule (photo-original), got {got:?}"
        ));
    }
    // the control: the same pointer is the lead's original as the Git LFS era stored it, in a tree of that era
    let mut then = today.clone();
    then.insert(GITATTRIBUTES.to_owned(), LFS_ERA_ATTRIBUTES.as_bytes().to_vec());
    then.insert(
        format!("{PRODUCTS}dct4/zz-1-zz1/facts.yaml"),
        format!(
            "schema: 5\n\nphotos:\n  - file: \"photos/lead.jpg\"\n    original: \"photos/lead-original.tif\"\n    \
             sha256: \"{}\"\n    bytes: {}\n    file_sha256: \"{}\"\n    file_bytes: {}\n",
            sha256_hex(original),
            original.len(),
            sha256_hex(shown),
            shown.len()
        )
        .into_bytes(),
    );
    let got = judge(&View::Memory(&then, true), rules, &[(lead_original.as_str(), &pointer)]);
    if !matches!(got.as_deref(), Ok([Verdict::Allowed(_)])) {
        r.fail(format!(
            "records: the control: a commit of the Git LFS era judges its original by that era's rules, got {got:?}"
        ));
    }
    // the era, as a `.gitattributes` says it: each rule the repository's own had, and near misses
    for (attributes, want) in [
        (LFS_ERA_ATTRIBUTES, true),
        (
            "docs/products/**/photo-original.* filter=lfs diff=lfs merge=lfs -text\n",
            true,
        ),
        (
            "product-registry/**/photo-original.* filter=lfs diff=lfs merge=lfs -text\n",
            true,
        ),
        // the catalog where it is today, and where it was under `src/`: a rule there would be one too
        (
            "modules/ngfxe-product-catalog/data/**/photos/** filter=lfs diff=lfs merge=lfs -text\n",
            true,
        ),
        (
            "src/product-registry/data/**/photos/** filter=lfs diff=lfs merge=lfs -text\n",
            true,
        ),
        (TODAY_ATTRIBUTES, false),
        (
            "assets/skins/**/*-original.* filter=lfs diff=lfs merge=lfs -text\n",
            false,
        ),
        ("#product-registry/**/photos/** filter=lfs\n", false),
        ("product-registry/**/photos/** -text\n", false),
        ("", false),
    ] {
        if catalog_in_lfs(attributes) != want {
            r.fail(format!("records: the era of `{attributes}`: expected {want}"));
        }
    }
}

/// [`self_test`]'s cases of a skin's files by their class (a skin package holds no original); its own stack frame, for
/// clippy's threshold.
#[inline(never)]
pub(super) fn self_test_classes(
    r: &mut Report,
    tree: &BTreeMap<String, Vec<u8>>,
    rules: &policy::Derived,
    shown: &[u8],
    original: &[u8],
    cutout: &[u8],
) {
    let fresh = new_original(original);
    let pointer = pointer_of(original);
    let allowed = |t: &str| Verdict::Allowed(t.to_owned());
    let refused = Verdict::Refused(String::new());
    let cases: Vec<Case<'_>> = vec![
        (
            "a skin's mask, of the format before",
            format!("{SKINS}zz-1-front/grey-left-keypad.png"),
            shown,
            true,
            allowed("test-skin-cutouts"),
        ),
        (
            "a skin's picture, a WebP",
            format!("{SKINS}zz-1-front/grey-left.webp"),
            cutout,
            true,
            allowed("test-skin-cutouts"),
        ),
        (
            "an original committed before the rule, its record's",
            format!("{SKINS}zz-1-front/front.tif"),
            original,
            true,
            allowed("test-skin-originals"),
        ),
        (
            "an original committed before the rule, another file under its name",
            format!("{SKINS}zz-1-front/front.tif"),
            &fresh,
            true,
            refused.clone(),
        ),
        (
            "a held original committed (skin-original-held)",
            format!("{SKINS}zz-1-front/grey-left-original.tif"),
            original,
            true,
            refused.clone(),
        ),
        (
            "a held original checked out",
            format!("{SKINS}zz-1-front/grey-left-original.tif"),
            original,
            false,
            refused.clone(),
        ),
        (
            "a held original's Git LFS pointer",
            format!("{SKINS}zz-1-front/grey-left-original.tif"),
            &pointer,
            true,
            refused.clone(),
        ),
        (
            "a cover's press photograph, new (skin-original)",
            format!("{SKINS}zz-1-front/shell-front-original.tif"),
            &fresh,
            true,
            refused.clone(),
        ),
        (
            "an accessory's press photograph, new (skin-original)",
            format!("{SKINS}zz-acc/acc-front-original.tif"),
            &fresh,
            true,
            refused.clone(),
        ),
        (
            "the project's own photograph (skin-original)",
            format!("{SKINS}zz-1-front/mine-front-original.tif"),
            &fresh,
            true,
            refused.clone(),
        ),
        (
            "a picture of ngfxe.skin/5 its attribution row records",
            format!("{SKINS}zz-5/main-front.webp"),
            cutout,
            true,
            allowed("test-skin-cutouts"),
        ),
        (
            "another file under that name",
            format!("{SKINS}zz-5/main-front.webp"),
            shown,
            true,
            Verdict::Unrecorded,
        ),
        (
            "a picture of ngfxe.skin/5 no attribution row records",
            format!("{SKINS}zz-5/main-back.webp"),
            cutout,
            true,
            Verdict::Unrecorded,
        ),
        (
            "an original of ngfxe.skin/5 in its package (skin-original)",
            format!("{SKINS}zz-5/main-front-original.tif"),
            &fresh,
            true,
            refused.clone(),
        ),
    ];
    check_cases(r, tree, rules, cases);
}

/// [`self_test`]'s cases of the device content's archived files: a file its catalogue records in its kind's folder with
/// its size and SHA-256 allowed; refused (`content-record`): another file under a recorded name, a recorded file in
/// another place or outside its kind's folder, an unrecorded file, any file where the catalogue is not; a folder's
/// record (`cover.toml`) left to the hand rules; and an error for a `device-content` rule that is no heading of the
/// rules.
#[inline(never)]
pub(super) fn self_test_device_content(r: &mut Report, today: &BTreeMap<String, Vec<u8>>, rules: &policy::Derived) {
    let rule = rules.device_content.rule.clone();
    let jar: Vec<u8> = (0..5_000u32)
        .map(|i| (i.wrapping_mul(2_246_822_519) >> 11) as u8)
        .collect();
    let image = vec![0x5Au8; 512];
    let tool = vec![0xA5u8; 700];
    let mut changed = jar.clone();
    changed[100] ^= 1;
    let catalogue = format!(
        "content\taccessory\tapp\tfile\tkind\tsize\tsha256\tsource_url\tarchived_url\tretrieved\n\
         zz-kind\tzz-cover\tzz-app\tzz-app.jar\tjar\t{}\t{}\thttp://example.invalid/zz-app.jar\t-\t2026-01-01\n\
         zz-kind\tzz-cover\t-\tzz-cover.bin\tmemory\t{}\t{}\thttp://example.invalid/zz-cover.bin\t-\t2026-01-01\n\
         zz-other-kind\tzz-device\tzz-tool\tzz-tool.jar\tjar\t{}\t{}\thttp://example.invalid/zz-tool.jar\t-\t2026-01-01\n",
        jar.len(),
        sha256_hex(&jar),
        image.len(),
        sha256_hex(&image),
        tool.len(),
        sha256_hex(&tool)
    );
    // today's headings, and the device content's
    let mut headings = today.get(RULES_PAGE).cloned().unwrap_or_default();
    headings.extend_from_slice(format!("## `{rule}`\n").as_bytes());
    let tree: BTreeMap<String, Vec<u8>> = [
        (RULES_PAGE.to_owned(), headings),
        (format!("{DEVICE_CONTENT}{CONTENT_CATALOGUE}"), catalogue.into_bytes()),
    ]
    .into_iter()
    .collect();
    let cover = format!("{DEVICE_CONTENT}zz-kind/zz-cover/");
    let app = format!("{cover}apps/zz-app/original/zz-app.jar");
    // the application's file in the other kind's folder, and in no kind's folder
    let in_other_kind = format!("{DEVICE_CONTENT}zz-other-kind/zz-cover/apps/zz-app/original/zz-app.jar");
    let in_no_kind = format!("{DEVICE_CONTENT}zz-cover/apps/zz-app/original/zz-app.jar");
    let refused = Verdict::Refused(String::new());
    let cases: Vec<Case<'_>> = vec![
        (
            "an application's recorded file",
            app.clone(),
            &jar,
            true,
            Verdict::Allowed(rule.clone()),
        ),
        (
            "a recorded file of another kind, in its kind's folder",
            format!("{DEVICE_CONTENT}zz-other-kind/zz-device/apps/zz-tool/original/zz-tool.jar"),
            &tool,
            true,
            Verdict::Allowed(rule.clone()),
        ),
        (
            "a cover's recorded memory image",
            format!("{cover}memory/zz-cover.bin"),
            &image,
            true,
            Verdict::Allowed(rule.clone()),
        ),
        (
            "another file under a recorded name",
            app.clone(),
            &changed,
            true,
            refused.clone(),
        ),
        (
            "a recorded file in another application's folder",
            format!("{cover}apps/zz-other/original/zz-app.jar"),
            &jar,
            true,
            refused.clone(),
        ),
        (
            "a recorded memory image in an application's folder",
            format!("{cover}apps/zz-app/original/zz-cover.bin"),
            &image,
            true,
            refused.clone(),
        ),
        (
            "an unrecorded file",
            format!("{cover}apps/zz-app/original/zz-app.jad"),
            &image,
            false,
            refused.clone(),
        ),
        (
            "a cover's record",
            format!("{cover}cover.toml"),
            &image,
            true,
            Verdict::Unrecorded,
        ),
    ];
    check_cases(r, &tree, rules, cases);
    // a recorded file outside its kind's folder: refused in those words
    for (label, path, words) in [
        ("in another kind's folder", &in_other_kind, "outside its kind's folder"),
        ("in no kind's folder", &in_no_kind, "outside every kind's folder"),
    ] {
        let got = judge(&View::Memory(&tree, true), rules, &[(path.as_str(), &jar)]);
        if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("content-record") && w.contains(words))
        {
            r.fail(format!(
                "records: a recorded file {label} ({path}): expected a refusal (content-record) saying `{words}`, got {got:?}"
            ));
        }
    }
    // with no catalogue, nothing archived passes
    let mut bare = tree.clone();
    bare.remove(&format!("{DEVICE_CONTENT}{CONTENT_CATALOGUE}"));
    let got = judge(&View::Memory(&bare, true), rules, &[(app.as_str(), &jar)]);
    if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("content-record")) {
        r.fail(format!(
            "records: an archived file with no catalogue: expected a refusal (content-record), got {got:?}"
        ));
    }
    // a rule that is not a heading: an error, not a verdict
    let mut wrong = rules.clone();
    wrong.device_content = policy::DerivedDeviceContent {
        rule: "no-such-rule".to_owned(),
    };
    if judge(&View::Memory(&tree, true), &wrong, &[(app.as_str(), &jar)]).is_ok() {
        r.fail("records: an archived file judged with a rule that is not a heading was accepted".to_owned());
    }
}
