// SPDX-License-Identifier: MPL-2.0

//! The self-test's cases of today's rules: the catalog's pictures (`self_test_today`), the era read from a
//! `.gitattributes`, a skin's files by their class (`self_test_classes`), the device content's archived files
//! (`self_test_device_content`) and the test media (`self_test_test_media`).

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

/// [`self_test`]'s cases of the device content's archived files: a file the record of its folder names with its size
/// and SHA-256 allowed (an application's by its `app.yaml`, a cover's memory image by its `cover.yaml`); refused
/// (`content-record`): another file under a recorded name, a recorded file in another place, out of every kind's
/// folder or where its record is not, an unrecorded file; a folder's record (`cover.yaml`) left to the hand rules; and
/// an error for a `device-content` rule that is no heading of the rules.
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
    let app_record = |slug: &str, cover: &str, name: &str, data: &[u8]| {
        format!(
            "slug: \"{slug}\"\naccessory: \"{cover}\"\nvendor: \"Nokia\"\nretrieved: \"2026-01-01\"\n\nsource:\n  \
             url: \"http://example.invalid/{slug}.zip\"\n  archived_url: null\n\nfiles:\n  - name: \"{name}\"\n    \
             kind: \"jar\"\n    size: {}\n    sha256: \"{}\"\n",
            data.len(),
            sha256_hex(data)
        )
    };
    let cover_record = format!(
        "id: \"zz-cover\"\n\nmemory:\n  - file: \"zz-cover.bin\"\n    url: \"http://example.invalid/zz-cover.bin\"\n    \
         archived_url: null\n    retrieved: \"2026-01-01\"\n    size: {}\n    sha256: \"{}\"\n",
        image.len(),
        sha256_hex(&image)
    );
    let cover = format!("{DEVICE_CONTENT}zz-kind/zz-cover/");
    let app_yaml = format!("{cover}apps/zz-app/app.yaml");
    // today's headings, and the device content's
    let mut headings = today.get(RULES_PAGE).cloned().unwrap_or_default();
    headings.extend_from_slice(format!("## `{rule}`\n").as_bytes());
    let tree: BTreeMap<String, Vec<u8>> = [
        (RULES_PAGE.to_owned(), headings),
        (
            app_yaml.clone(),
            app_record("zz-app", "zz-cover", "zz-app.jar", &jar).into_bytes(),
        ),
        (format!("{cover}cover.yaml"), cover_record.into_bytes()),
        (
            format!("{DEVICE_CONTENT}zz-other-kind/zz-device/apps/zz-tool/app.yaml"),
            app_record("zz-tool", "zz-device", "zz-tool.jar", &tool).into_bytes(),
        ),
    ]
    .into_iter()
    .collect();
    let app = format!("{cover}apps/zz-app/original/zz-app.jar");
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
            format!("{cover}cover.yaml"),
            &image,
            true,
            Verdict::Unrecorded,
        ),
    ];
    check_cases(r, &tree, rules, cases);
    // a recorded file in another kind's folder, where no record is, and in no kind's folder: refused in those words
    for (label, path, words) in [
        (
            "in another kind's folder",
            format!("{DEVICE_CONTENT}zz-other-kind/zz-cover/apps/zz-app/original/zz-app.jar"),
            "is not there to record",
        ),
        (
            "in no kind's folder",
            format!("{DEVICE_CONTENT}zz-cover/apps/zz-app/original/zz-app.jar"),
            "out of its place",
        ),
    ] {
        let got = judge(&View::Memory(&tree, true), rules, &[(path.as_str(), &jar)]);
        if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("content-record") && w.contains(words))
        {
            r.fail(format!(
                "records: a recorded file {label} ({path}): expected a refusal (content-record) saying `{words}`, got {got:?}"
            ));
        }
    }
    // with no record, nothing archived passes
    let mut bare = tree.clone();
    bare.remove(&app_yaml);
    let got = judge(&View::Memory(&bare, true), rules, &[(app.as_str(), &jar)]);
    if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("content-record")) {
        r.fail(format!(
            "records: an archived file with no record: expected a refusal (content-record), got {got:?}"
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

/// [`self_test`]'s cases of the test media: a file their record lists with its size and SHA-256 allowed; refused: the
/// same name with a byte changed, a file the record does not list, any file with no record; the record and the readme
/// not judged; a rule that is not a heading an error.
#[inline(never)]
pub(super) fn self_test_test_media(r: &mut Report, today: &BTreeMap<String, Vec<u8>>, rules: &policy::Derived) {
    let rule = rules.test_media.rule.clone();
    let clip: Vec<u8> = (0..20_000u32)
        .map(|i| (i.wrapping_mul(2_891_336_453) >> 9) as u8)
        .collect();
    let mut changed = clip.clone();
    changed[1_000] ^= 1;
    let record = format!(
        "about: \"The test media.\"\n\nfiles:\n  - file: \"zz-clip.3gp\"\n    bytes: {}\n    sha256: \"{}\"\n    \
         licence: \"MPL-2.0\"\n    recipe: \"README.md:1\"\n",
        clip.len(),
        sha256_hex(&clip)
    );
    // today's headings, and the test media's
    let mut headings = today.get(RULES_PAGE).cloned().unwrap_or_default();
    headings.extend_from_slice(format!("## `{rule}`\n").as_bytes());
    let tree: BTreeMap<String, Vec<u8>> = [
        (RULES_PAGE.to_owned(), headings),
        (format!("{TEST_MEDIA}{TEST_MEDIA_RECORD}"), record.into_bytes()),
    ]
    .into_iter()
    .collect();
    let listed = format!("{TEST_MEDIA}zz-clip.3gp");
    let refused = Verdict::Refused(String::new());
    let cases: Vec<Case<'_>> = vec![
        (
            "a listed test medium",
            listed.clone(),
            &clip,
            true,
            Verdict::Allowed(rule.clone()),
        ),
        (
            "a listed test medium, checked out",
            listed.clone(),
            &clip,
            false,
            Verdict::Allowed(rule.clone()),
        ),
        (
            "a listed test medium with a byte changed",
            listed.clone(),
            &changed,
            true,
            refused.clone(),
        ),
        (
            "an unlisted test medium",
            format!("{TEST_MEDIA}zz-other.3gp"),
            &clip,
            true,
            refused.clone(),
        ),
        (
            "a listed test medium in a folder below",
            format!("{TEST_MEDIA}zz/zz-clip.3gp"),
            &clip,
            true,
            refused,
        ),
        (
            "the test media's readme",
            format!("{TEST_MEDIA}README.md"),
            &clip,
            true,
            Verdict::Unrecorded,
        ),
    ];
    check_cases(r, &tree, rules, cases);
    // with no record, nothing of the test media passes
    let mut bare = tree.clone();
    bare.remove(&format!("{TEST_MEDIA}{TEST_MEDIA_RECORD}"));
    let got = judge(&View::Memory(&bare, true), rules, &[(listed.as_str(), &clip)]);
    if !matches!(got.as_deref(), Ok([Verdict::Refused(w)]) if w.starts_with("test-media-record")) {
        r.fail(format!(
            "records: a test medium with no record: expected a refusal (test-media-record), got {got:?}"
        ));
    }
    // a rule that is not a heading: an error, not a verdict
    let mut wrong = rules.clone();
    wrong.test_media = policy::DerivedTestMedia {
        rule: "no-such-rule".to_owned(),
    };
    if judge(&View::Memory(&tree, true), &wrong, &[(listed.as_str(), &clip)]).is_ok() {
        r.fail("records: a test medium judged with a rule that is not a heading was accepted".to_owned());
    }
}
