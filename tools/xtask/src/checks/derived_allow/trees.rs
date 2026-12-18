// SPDX-License-Identifier: MPL-2.0

//! The self-test's records in memory: the Git LFS era's tree (`self_test_tree`: its `.gitattributes`,
//! the rules' file, the product folders, the tree of `until`, two skin packages' manifests of the format before, one
//! of `ngfxe.skin/5` and the assets' attribution) and today's (`self_test_today_tree`).

use super::*;

/// The self-test's records of the Git LFS era: its `.gitattributes`, the rules' file, a product folder whose
/// `facts.yaml` lists four pictures (the lead and another with originals committed before the rule, one with a new
/// original, one with its original held outside) and one with none, the one photo of before schema 5 under the
/// catalog's former root, the tree of `until`, two skin packages' manifests of the older format (their classes and
/// originals) and an `ngfxe.skin/5` package whose front picture the assets' attribution records. `None`, with a
/// finding, when a manifest written here is not JSON.
/// The schema the self-test's packages of the format before name.
const FORMAT_BEFORE: &str = "ngfxe.skin/4";

pub(super) fn self_test_tree(
    r: &mut Report,
    shown: &[u8],
    original: &[u8],
    cutout: &[u8],
) -> Option<BTreeMap<String, Vec<u8>>> {
    let entry = |name: &str, original: &[u8]| {
        format!(
            "  - file: \"photos/{name}.jpg\"\n    original: \"photos/{name}-original.tif\"\n    sha256: \"{}\"\n    \
             bytes: {}\n    file_sha256: \"{}\"\n    file_bytes: {}\n",
            sha256_hex(original),
            original.len(),
            sha256_hex(shown),
            shown.len()
        )
    };
    let fresh = new_original(original);
    let held = entry("side", &fresh).replace(
        "    original: \"photos/side-original.tif\"\n",
        "    original_held: \"local\"\n    original_format: \"tif\"\n",
    );
    let facts = format!(
        "schema: 5\n\nphotos:\n{}{}{}{held}",
        entry(photos::LEAD, original),
        entry("back", original),
        entry("box", &fresh)
    );
    let before = format!(
        "schema: 2\n\nidentity:\n  photo:\n    file: \"{}\"\n    original: \"{}tif\"\n    sha256: \"{}\"\n    \
         bytes: {}\n    file_sha256: \"{}\"\n    file_bytes: {}\n",
        photos::PHOTO_BEFORE,
        photos::ORIGINAL_BEFORE,
        sha256_hex(original),
        original.len(),
        sha256_hex(shown),
        shown.len()
    );
    let id = |file: &str, format: &str, d: &[u8]| {
        format!(
            "{{\"file\": \"{file}\", \"format\": \"{format}\", \"bytes\": {}, \"sha256\": \"{}\"}}",
            d.len(),
            sha256_hex(d)
        )
    };
    let view = |extra: &str, photo: &str, orig: &str, d: &[u8]| {
        format!(
            "{{\"side\": \"front\", {extra}\"photo\": {}, \"original\": {}, \"frame\": {{\"rect\": [0, 0, 1, 1]}}}}",
            id(photo, "png", cutout),
            id(orig, "tiff", d)
        )
    };
    let mask = format!(
        "{{\"light\": \"keypad\", \"mask\": {{\"file\": \"grey-left-keypad.png\", \"format\": \"png\", \"bytes\": {}, \
         \"sha256\": \"{}\", \"at\": [0, 0]}}}}",
        shown.len(),
        sha256_hex(shown)
    );
    let left = format!(
        "{{\"side\": \"left\", \"photo\": {}, \"original\": {}, \"frame\": {{\"rect\": [0, 0, 1, 1]}}, \"lights\": \
         [{mask}]}}",
        id("grey-left.webp", "webp", cutout),
        id("grey-left-original.tif", "tiff", original)
            .replace("\"format\"", "\"held\": \"the originals folder\", \"format\"")
    );
    let press = "\"credit\": \"a press image\", \"sources\": [{\"url\": \"https://example.org/p.tif\"}]";
    let phone = format!(
        "{{\"schema\": \"{}\", \"id\": \"zz-1-front\", \"title\": \"t\", \"version\": 1, \"author\": \"a\", {press}, \
         \"fits\": {{\"products\": [\"ZZ-1\"]}}, \"skins\": [\
         {{\"id\": \"grey\", \"kind\": \"photo\", \"title\": \"Grey\", \"views\": [{}, {left}]}}, \
         {{\"id\": \"shell\", \"kind\": \"photo\", \"title\": \"Shell\", \"wears\": [\"cover-zz\"], \"views\": [{}]}}, \
         {{\"id\": \"mine\", \"kind\": \"photo\", \"title\": \"Mine\", \"views\": [{}]}}]}}",
        FORMAT_BEFORE,
        view("", "front-cutout.png", "front.tif", original),
        view("", "shell-front.png", "shell-front-original.tif", &fresh),
        view(
            "\"credit\": \"the ngfxe project\", ",
            "mine-front.png",
            "mine-front-original.tif",
            &fresh
        ),
    );
    let accessory = format!(
        "{{\"schema\": \"{}\", \"id\": \"zz-acc\", \"title\": \"t\", \"version\": 1, \"author\": \"a\", {press}, \
         \"fits\": {{\"accessories\": [\"headset-zz\"]}}, \"skins\": [{{\"kind\": \"photo\", \"views\": [{}]}}]}}",
        FORMAT_BEFORE,
        view("", "acc-front.png", "acc-front-original.tif", &fresh)
    );
    // a package of ngfxe.skin/5: its manifest names its pictures and their originals with no digest
    let five = "{\"schema\": \"ngfxe.skin/5\", \"id\": \"zz-5\", \"title\": \"t\", \"version\": 1, \"author\": \
                \"a\", \"fits\": [\"ZZ-1\"], \"looks\": [{\"kind\": \"picture\", \"id\": \"main\", \"title\": \"Main\", \
                \"views\": [{\"side\": \"front\", \"picture\": {\"file\": \"main-front.webp\", \"credit\": \"c\", \
                \"original\": {\"file\": \"main-front-original.tif\"}}, \"frame\": [0, 0, 1, 1]}, {\"side\": \
                \"back\", \"picture\": {\"file\": \"main-back.webp\", \"credit\": \"c\"}, \"frame\": [0, 0, 1, 1]}]}]}";
    let attribution = format!(
        "about: \"a test\"\n\nfiles:\n  - path: \"{}\"\n    sha256: \"{}\"\n    bytes: {}\n    kind: \"skin picture\"\n",
        "skins/zz-5/main-front.webp",
        sha256_hex(cutout),
        cutout.len()
    );
    for m in [phone.as_str(), accessory.as_str(), five] {
        if let Err(e) = serde_json::from_str::<serde_json::Value>(m) {
            r.fail(format!("records: the self-test's manifest is not JSON: {e}"));
            return None;
        }
    }
    Some(
        [
            (GITATTRIBUTES.to_owned(), LFS_ERA_ATTRIBUTES.as_bytes().to_vec()),
            (
                RULES_PAGE.to_owned(),
                b"## `test-skin-originals`\n## `test-skin-cutouts`\n## `test-catalog-pictures`\n\
                  ## `test-another-rule`\n## `test-catalog-originals`\n"
                    .to_vec(),
            ),
            (format!("{PRODUCTS}dct4/zz-1-zz1/facts.yaml"), facts.into_bytes()),
            (format!("{PRODUCTS}dct4/zz-2-zz2/facts.yaml"), b"schema: 5\n".to_vec()),
            (
                format!(
                    "{SELF_TEST_UNTIL}:{PRODUCTS}dct4/zz-1-zz1/{}/{}-original.tif",
                    photos::DIR,
                    photos::LEAD
                ),
                pointer_of(original),
            ),
            (
                format!("{PRODUCTS_BEFORE}dct4/zz-1-zz1/facts.yaml"),
                before.clone().into_bytes(),
            ),
            (
                format!("{PRODUCTS_BEFORE}dct4/zz-2-zz2/facts.yaml"),
                b"schema: 2\n".to_vec(),
            ),
            (
                format!("{SKINS}zz-1-front/{}", ngfxe_skin::v5::MANIFEST),
                phone.into_bytes(),
            ),
            (
                format!("{SKINS}zz-acc/{}", ngfxe_skin::v5::MANIFEST),
                accessory.into_bytes(),
            ),
            (
                format!("{SKINS}zz-5/{}", ngfxe_skin::v5::MANIFEST),
                five.as_bytes().to_vec(),
            ),
            (
                format!("{}{SKINS_ATTRIBUTION}", SKINS.strip_suffix("skins/").unwrap_or(SKINS)),
                attribution.into_bytes(),
            ),
        ]
        .into_iter()
        .collect(),
    )
}

/// The self-test's current records: the Git LFS era's tree with the current `.gitattributes` and the pictures out of
/// Git LFS (WebP display copies in plain git, originals held outside), and a third picture whose record still names a
/// committed `original` (refused whatever it says).
pub(super) fn self_test_today_tree(
    lfs: &BTreeMap<String, Vec<u8>>,
    shown: &[u8],
    original: &[u8],
) -> BTreeMap<String, Vec<u8>> {
    let entry = |name: &str, held: bool| {
        format!(
            "  - file: \"photos/{name}.webp\"\n{}    sha256: \"{}\"\n    bytes: {}\n    file_sha256: \"{}\"\n    \
             file_bytes: {}\n",
            if held {
                "    original_held: \"local\"\n    original_format: \"tif\"\n".to_owned()
            } else {
                format!("    original: \"photos/{name}-original.tif\"\n")
            },
            sha256_hex(original),
            original.len(),
            sha256_hex(shown),
            shown.len()
        )
    };
    let facts = format!(
        "schema: 5\n\nphotos:\n{}{}{}",
        entry(photos::LEAD, true),
        entry("back", true),
        entry("box", false)
    );
    let mut today = lfs.clone();
    today.insert(GITATTRIBUTES.to_owned(), TODAY_ATTRIBUTES.as_bytes().to_vec());
    today.insert(format!("{PRODUCTS}dct4/zz-1-zz1/facts.yaml"), facts.into_bytes());
    today
}
