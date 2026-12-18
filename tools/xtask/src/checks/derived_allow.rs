// SPDX-License-Identifier: MPL-2.0

//! The guard's and the size check's allow rows derived from records, never listed by hand.
//!
//! A file a record names with its SHA-256 is allowed under the record's rule (`repo-policy.toml` `[derived]`, each rule
//! a heading of the rules' file, [`policy::RULES`]):
//!
//! - a built-in skin package's picture (`modules/ngfxe-assets/skins/<id>/<file>`): by any object of the package's
//!   manifest, read as JSON whatever its format, that names the file with its `sha256` and `bytes`, or by its row of
//!   the assets' generated `ATTRIBUTION.yaml` (a `ngfxe.skin/5` manifest records neither), under the cutouts' rule. **A
//!   skin package holds no original**;
//! - a product's `facts.yaml` (`src/product-catalog/data/<generation>/<folder>/`): its `photos` list, each picture's
//!   display copy in the assets' `product-catalog/<generation>/<folder>/` (`file_sha256`, `file_bytes`), **a file in
//!   plain git**.
//!
//! Every original is kept outside the repository, in the originals folder. A catalog photo (a file in a `photos/`
//! folder under the catalog's `data/`, or named `photo.jpg` or `photo-original.*` there) is refused when it is outside
//! a product folder (`photo-place`), unrecorded or of another digest (`photo-record`), **a Git LFS pointer**
//! (`photo-lfs`, `lead-copy-lfs`) or **an original** (`photo-original`), whatever else it is.
//!
//! **History** (`guard --history`): a commit's files are judged by the records that commit holds, under the checkout's
//! `[derived]` rules (a commit older than a rule's heading has none). A commit from before the catalog and the skins
//! became submodules is judged by that era's rules (`era`: the catalog's former roots, its pictures in Git LFS, the
//! two skin originals committed before the rule). The checkout and the index are always held to today's rules; a skin
//! file no record vouches for is left to the hand rules.
//!
//! **Parts**: `views` (where records are read from), `records` (a file judged by its record), `trees` (the self-test's
//! trees), `today` (today's tree and the classes), `era` (the Git LFS era and its originals).

mod era;
mod photos;
mod records;
mod today;
mod trees;
mod views;

use era::{self_test_originals, self_test_photos};
use records::{classify, device_content, photo, photo_in_lfs, skin, sound, test_media};
use today::{self_test_classes, self_test_device_content, self_test_test_media, self_test_today};
use trees::{self_test_today_tree, self_test_tree};

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Result, bail};
use ngfxe_digest::sha256_hex;

use crate::util::policy;
use crate::util::{report::Report, tree::LFS_VERSION, tree::cat_file_batch, tree::lfs_pointer, tree::object_of};

/// The catalog's root while it was a submodule, as a path prefix: history's commits of that time hold it there.
const PRODUCTS: &str = "modules/ngfxe-product-catalog/data/";
/// Where the catalog was first, as a path prefix: what history's oldest commits hold it under.
const PRODUCTS_BEFORE: &str = "docs/products/";
/// Where the catalog was next (the repository's root), as a path prefix: history's commits of that time hold it
/// there.
const PRODUCTS_AT_ROOT: &str = "product-registry/";
/// Where the catalog was then, a product under `src/` until the split made it a submodule (`modules/` since), as a
/// path prefix: history's commits of that time hold it there.
const PRODUCTS_IN_SRC: &str = "src/product-registry/data/";
/// Every root the catalog has had, today's first.
const PRODUCTS_ROOTS: [&str; 4] = [PRODUCTS, PRODUCTS_IN_SRC, PRODUCTS_AT_ROOT, PRODUCTS_BEFORE];
/// The product catalog's pictures (in ngfxe-assets), as a path prefix: `<generation>/<folder>/<file>` below it, each
/// held to its record in the catalog's facts ([`FACTS`]).
const CATALOG_PICTURES: &str = "modules/ngfxe-assets/product-catalog/";
/// The product catalog's facts, whose `facts.yaml` record the pictures.
const FACTS: &str = ngfxe_catalog_facts::ROOT;
/// The built-in skin packages' folder (in ngfxe-assets), as a path prefix.
const SKINS: &str = crate::checks::skins::skins!("/");
/// The assets' attribution, beside the skin packages' folder (`skins/`): a row of it vouches for a skin's picture by
/// its SHA-256 and bytes.
const SKINS_ATTRIBUTION: &str = "ATTRIBUTION.yaml";
/// Where the skin packages were in the tree until the split moved them to the assets, as a path prefix: what
/// history's commits of that time hold them under.
const SKINS_IN_DATA: &str = "data/skins/";
/// Where the skin packages were before `data/`, as a path prefix: what history's commits hold them under.
const SKINS_BEFORE: &str = "assets/skins/";
/// The built-in sounds' folder (in ngfxe-assets), as a path prefix.
const SOUNDS: &str = "modules/ngfxe-assets/sounds/";
/// Where the built-in sounds were in the tree until they joined the assets, as a path prefix: what history's
/// commits of that time hold them under.
const SOUNDS_IN_DATA: &str = "data/sounds/";
/// Where the built-in sounds were before `data/`, as a path prefix: what history's commits hold them under.
const SOUNDS_BEFORE: &str = "assets/sounds/";
/// The built-in sounds' manifest, in their folder.
const SOUNDS_MANIFEST: &str = ngfxe_sounds::MANIFEST;
/// The manifest where the sounds were before the assets ([`SOUNDS_IN_DATA`], [`SOUNDS_BEFORE`]): JSON then.
const SOUNDS_MANIFEST_BEFORE: &str = "sounds.json";
/// The device content in the assets: its archived files, each in its kind's folder
/// (`<kind>/<accessory>/apps/<app>/original/`, an accessory's `memory/`; the functional covers' applications in
/// `xpresson-shell-apps/`), each recorded with its size and SHA-256 by the record of its folder (the application's
/// `app.yaml`, the accessory's `cover.yaml`).
const DEVICE_CONTENT: &str = "modules/ngfxe-assets/device-content/";
/// The test media in the assets: the real-time suite's larger pictures, sounds and clips, the project's own, each
/// recorded by the folder's `test-media.yaml` with its size and SHA-256 ([`crate::checks::test_media`]).
const TEST_MEDIA: &str = "modules/ngfxe-assets/test-media/";
/// The test media's record of their files, in their folder.
const TEST_MEDIA_RECORD: &str = crate::checks::test_media::RECORD;
/// The rules' file: every `[derived]` rule is one of its headings ([`policy::RULES`]).
const RULES_PAGE: &str = policy::RULES;
/// The file whose rules say how git stores a path: a commit's own says whether it is of the Git LFS era.
const GITATTRIBUTES: &str = ".gitattributes";

/// Where the records are read from: the place the files being judged come from.
pub(crate) enum View<'a> {
    /// The checkout, as on disk (an LFS file is its content once fetched, its pointer before).
    Worktree(&'a Path),
    /// The index: what the next commit stores.
    Index(&'a Path),
    /// A commit's tree.
    Commit(&'a Path, &'a str),
    /// Files in memory (the self-test), as stored (`true`) or as checked out.
    Memory(&'a BTreeMap<String, Vec<u8>>, bool),
    /// A commit's files in memory beside the checkout's (the self-test): the records are the first's, the rules the
    /// second's; a commit older than the rules (`photo-original` does not apply).
    History(&'a BTreeMap<String, Vec<u8>>, &'a BTreeMap<String, Vec<u8>>),
}

/// Whether a `.gitattributes` stores the catalog's pictures with Git LFS: a rule (not a comment) for a path under the
/// catalog, where it is or where it was, that sets `filter=lfs` — what the repository's own said in the Git LFS era
/// (its former root's `**/photo-original.*`, then `product-registry/**/photo-original.*`, then
/// `product-registry/**/photos/**`). The skins' rule is not one.
pub(crate) fn catalog_in_lfs(attributes: &str) -> bool {
    attributes.lines().any(|l| {
        let mut words = l.split_whitespace();
        let Some(pattern) = words.next() else {
            return false;
        };
        !pattern.starts_with('#')
            && PRODUCTS_ROOTS.iter().any(|root| pattern.starts_with(root))
            && words.any(|w| w == "filter=lfs")
    })
}

/// What a record says of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// No record names it: the hand rules and rows apply.
    Unrecorded,
    /// Its record names it with these bytes: allowed under the rule.
    Allowed(String),
    /// A catalog photo its record does not vouch for (the photo rules).
    Refused(String),
}

/// What a file is to the records.
enum Class {
    /// Neither a catalog photo nor a skin package's file.
    Other,
    /// A catalog photo outside a product folder.
    Stray,
    /// A catalog photo in a product folder: the folder's `facts.yaml`, and the file's path from the folder.
    Photo(String, String),
    /// A file of a skin package: its manifest, and the assets' attribution beside the packages.
    Skin(String, String),
    /// A stored file of the built-in sounds (an Opus file, its frames): the sounds' manifest.
    Sound(String),
    /// An archived file of the device content: the record of its folder.
    DeviceContent(String),
    /// A file under an archived file's folder (`original/`, `memory/`) of the device content that is not at an
    /// archived file's place.
    ContentStray,
    /// A file of the test media: their record.
    TestMedia(String),
}

/// Judges `files` (path and bytes, read from `view`) against their records.
///
/// # Errors
/// A record or the rules cannot be read, or a `[derived]` rule is not a heading of the rules' file.
pub(crate) fn judge(view: &View, rules: &policy::Derived, files: &[(&str, &[u8])]) -> Result<Vec<Verdict>> {
    let classes: Vec<Class> = files.iter().map(|(p, _)| classify(p)).collect();
    if classes.iter().all(|c| matches!(c, Class::Other)) {
        return Ok(files.iter().map(|_| Verdict::Unrecorded).collect());
    }
    // the records the files need, read once
    let mut wanted: Vec<String> = Vec::new();
    for c in &classes {
        let records: Vec<&String> = match c {
            Class::Photo(r, _) | Class::Sound(r) | Class::DeviceContent(r) | Class::TestMedia(r) => vec![r],
            Class::Skin(m, a) => vec![m, a],
            Class::Other | Class::Stray | Class::ContentStray => Vec::new(),
        };
        for r in records {
            if !wanted.contains(r) {
                wanted.push(r.clone());
            }
        }
    }
    let read = view.read(&wanted)?;
    let text: BTreeMap<&str, Option<&[u8]>> = wanted
        .iter()
        .map(String::as_str)
        .zip(read.iter().map(Option::as_deref))
        .collect();
    let headings = view
        .rules()
        .map(|d| String::from_utf8_lossy(&d).into_owned())
        .unwrap_or_default();
    let tags = policy::rule_tags(&headings);
    let s = &rules.skins;
    for tag in [
        &rules.photos.rule,
        &rules.photos.originals.rule,
        &s.originals.rule,
        &s.picture,
    ] {
        if !tags.contains(&tag.as_str()) {
            bail!("repo-policy.toml [derived]: the rule `{tag}` is not a heading of {RULES_PAGE}");
        }
    }
    // the sounds' rule, where a sound's file is judged (a commit before the sounds has none)
    if classes.iter().any(|c| matches!(c, Class::Sound(_))) && !tags.contains(&rules.sounds.rule.as_str()) {
        bail!(
            "repo-policy.toml [derived]: the rule `{}` is not a heading of {RULES_PAGE}",
            rules.sounds.rule
        );
    }
    // the device content's rule, where an archived file is judged
    if classes
        .iter()
        .any(|c| matches!(c, Class::DeviceContent(_) | Class::ContentStray))
        && !tags.contains(&rules.device_content.rule.as_str())
    {
        bail!(
            "repo-policy.toml [derived]: the rule `{}` is not a heading of {RULES_PAGE}",
            rules.device_content.rule
        );
    }
    // the test media's rule, where a file of theirs is judged
    if classes.iter().any(|c| matches!(c, Class::TestMedia(_))) && !tags.contains(&rules.test_media.rule.as_str()) {
        bail!(
            "repo-policy.toml [derived]: the rule `{}` is not a heading of {RULES_PAGE}",
            rules.test_media.rule
        );
    }
    // the era of the catalog's pictures (read once, only for a catalog photo), and in the Git LFS era the originals
    // committed before the rule (read once and only for a catalog original: `photo-original`)
    let lfs_era = if classes.iter().any(|c| matches!(c, Class::Photo(..))) {
        view.lfs_era()?
    } else {
        false
    };
    let mut committed: Option<Option<BTreeSet<String>>> = None;
    let mut out = Vec::with_capacity(files.len());
    for ((path, data), class) in files.iter().zip(&classes) {
        if let Class::Photo(_, name) = class
            && photos::is_original(name)
        {
            if !lfs_era {
                out.push(Verdict::Refused(format!(
                    "photo-original: an original in the repository. The catalog's originals are kept outside it, in \
                     the originals folder at `product-catalog/<generation>/<folder>/` (rule `{}`), whatever a record \
                     says: record it with `original_format` and the original's `sha256`, `bytes`, `width` and \
                     `height`, and take the file out of the commit",
                    rules.photos.originals.rule
                )));
                continue;
            }
            if committed.is_none() {
                committed = Some(view.committed_originals(&rules.photos.originals.until)?);
            }
            let oid = object_of(data);
            if let Some(Some(set)) = &committed
                && !set.contains(&oid)
            {
                out.push(Verdict::Refused(format!(
                    "photo-original: a new original in the repository (its object {oid} is none of the catalog's originals \
                     committed before the rule `{}`). Originals stay outside the repository; only display copies are \
                     committed: record it with `original_format` and the original's `sha256`, `bytes`, `width` and \
                     `height`, and take the file out of the commit",
                    rules.photos.originals.rule
                )));
                continue;
            }
        }
        out.push(match class {
            Class::Other => Verdict::Unrecorded,
            Class::Stray => Verdict::Refused(format!(
                "photo-place: a catalog photo outside a product folder's pictures ({PRODUCTS}<generation>/<folder>/{}/<name>)",
                photos::DIR
            )),
            Class::Photo(facts, name) => match text.get(facts.as_str()).copied().flatten() {
                None => Verdict::Refused(format!("photo-record: no {facts} records it")),
                Some(f) => match photos::recorded_files(&String::from_utf8_lossy(f)) {
                    Err(e) => Verdict::Refused(format!("photo-record: {facts} does not parse: {e}")),
                    Ok(rec) if lfs_era => photo_in_lfs(name, data, &rec, view.stored(), &rules.photos.rule),
                    Ok(rec) => photo(name, data, &rec, &rules.photos.rule),
                },
            },
            Class::Skin(manifest, attribution) => skin(
                path,
                data,
                text.get(manifest.as_str()).copied().flatten(),
                text.get(attribution.as_str()).copied().flatten(),
                &rules.skins,
            ),
            Class::Sound(manifest) => sound(
                path,
                data,
                text.get(manifest.as_str()).copied().flatten(),
                &rules.sounds,
            ),
            Class::DeviceContent(record) => device_content(
                path,
                data,
                Some(record.as_str()).zip(text.get(record.as_str()).copied().flatten()),
                &rules.device_content.rule,
            ),
            Class::ContentStray => Verdict::Refused(format!(
                "content-record: an archived file of the device content out of its place ({}): an archived file is \
                 at the place its folder's record names it",
                crate::checks::device_content::LAYOUT
            )),
            Class::TestMedia(record) => test_media(
                path,
                data,
                text.get(record.as_str()).copied().flatten(),
                &rules.test_media.rule,
            ),
        });
    }
    Ok(out)
}

/// The pointer text Git LFS stores for `data`.
fn pointer_of(data: &[u8]) -> Vec<u8> {
    format!("{LFS_VERSION}\noid sha256:{}\nsize {}\n", sha256_hex(data), data.len()).into_bytes()
}

/// The self-test's `until` (repo-policy.toml `[derived]`): in memory, the tree of the last commit with originals is the
/// map's files named `<until>:<path>`.
const SELF_TEST_UNTIL: &str = "0123456789abcdef0123456789abcdef0123a10a";

/// An original that is none of those committed before the rule of the originals: the self-test's original with one
/// byte changed.
fn new_original(original: &[u8]) -> Vec<u8> {
    let mut d = original.to_vec();
    if let Some(b) = d.first_mut() {
        *b ^= 0x5a;
    }
    d
}

/// A `.gitattributes` of the Git LFS era of the catalog's pictures: every file of `photos/` in Git LFS but the lead's
/// display copy.
const LFS_ERA_ATTRIBUTES: &str = "*.jpg binary\nproduct-registry/**/photos/** filter=lfs diff=lfs merge=lfs -text\n\
                                  product-registry/**/photos/lead.* -filter -diff -merge -text\n\
                                  assets/skins/**/*-original.* filter=lfs diff=lfs merge=lfs -text\n";
/// Today's `.gitattributes`: no Git LFS rule at all.
const TODAY_ATTRIBUTES: &str = "*.webp binary\n# modules/ngfxe-product-catalog/data/**/photos/** filter=lfs (gone)\n\
                                # modules/ngfxe-assets/skins/**/*-original.* filter=lfs (gone)\n";

/// One self-test case: what it is, the file's path and bytes, whether the view is what git stores, the verdict wanted.
type Case<'a> = (&'a str, String, &'a [u8], bool, Verdict);

/// Runs [`self_test`]'s cases over `tree`: each file judged, its verdict the one wanted (a refusal's words aside).
fn check_cases(r: &mut Report, tree: &BTreeMap<String, Vec<u8>>, rules: &policy::Derived, cases: Vec<Case<'_>>) {
    for (label, path, data, stored, want) in cases {
        let got = judge(&View::Memory(tree, stored), rules, &[(path.as_str(), data)]);
        let ok = match (&got, &want) {
            (Ok(v), Verdict::Refused(_)) => matches!(v.first(), Some(Verdict::Refused(_))),
            (Ok(v), w) => v.first() == Some(w),
            (Err(_), _) => false,
        };
        if !ok {
            r.fail(format!("records: {label} ({path}): expected {want:?}, got {got:?}"));
        }
    }
}

/// The self-test's rule of the originals, and the tree of [`SELF_TEST_UNTIL`] in memory.
fn self_test_originals_rule() -> policy::DerivedOriginals {
    policy::DerivedOriginals {
        rule: "test-catalog-originals".to_owned(),
        until: SELF_TEST_UNTIL.to_owned(),
    }
}

/// The self-test's `[derived].sounds`.
fn self_test_sounds_rule() -> policy::DerivedSounds {
    policy::DerivedSounds {
        rule: "test-sounds".to_owned(),
    }
}

/// The self-test's `[derived].device-content`.
fn self_test_content_rule() -> policy::DerivedDeviceContent {
    policy::DerivedDeviceContent {
        rule: "archived-device-content".to_owned(),
    }
}

/// The self-test's `[derived].test-media`.
fn self_test_media_rule() -> policy::DerivedTestMedia {
    policy::DerivedTestMedia {
        rule: "synthetic-test-media".to_owned(),
    }
}

/// The self-test's `[derived].skins`: the original committed before the rule is the self-test's own.
fn self_test_skins_rule(original: &[u8]) -> policy::DerivedSkins {
    policy::DerivedSkins {
        originals: policy::DerivedSkinOriginals {
            rule: "test-skin-originals".to_owned(),
            before: vec![sha256_hex(original).to_string()],
        },
        picture: "test-skin-cutouts".to_owned(),
    }
}

/// The records' half of `guard --self-test`: recorded photos and originals accepted, stored or checked out; refused, a
/// photo whose SHA-256 differs from its record, an original that is not an LFS pointer where git stores it, a pointer
/// to another object, an unrecorded photo, a photo outside a product folder; a photo under the catalog's first root
/// held to the record beside it; a skin's pictures by its manifest or attribution row, no original
/// (`skin-original`, `skin-original-held`) but one committed before; no new original (`photo-original`); and the
/// device content by the record of its folder (`content-record`).
pub(crate) fn self_test(r: &mut Report) {
    // the pictures, made at run time: a "JPEG" display copy and a "TIFF" original
    let shown: Vec<u8> = [&[0xFF, 0xD8, 0xFF, 0xE0][..], &[7u8; 300]].concat();
    let original: Vec<u8> = (0..70_000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let rules = policy::Derived {
        photos: policy::DerivedPhotos {
            rule: "test-catalog-pictures".to_owned(),
            originals: self_test_originals_rule(),
        },
        skins: self_test_skins_rule(&original),
        sounds: self_test_sounds_rule(),
        device_content: self_test_content_rule(),
        test_media: self_test_media_rule(),
    };
    let cutout: Vec<u8> = (0..40_000u32).map(|i| (i.wrapping_mul(40_503) >> 7) as u8).collect();
    let Some(lfs_era) = self_test_tree(r, &shown, &original, &cutout) else {
        return;
    };
    // the Git LFS era's rules, which history's commits of that time are judged by
    self_test_photos(r, &lfs_era, &rules, &shown, &original, &cutout);
    self_test_originals(r, &lfs_era, &rules, &shown, &original);
    // today's
    let tree = self_test_today_tree(&lfs_era, &shown, &original);
    self_test_today(r, &tree, &rules, &shown, &original);
    let lead = format!("{PRODUCTS}dct4/zz-1-zz1/{}/{}.webp", photos::DIR, photos::LEAD);
    self_test_classes(r, &tree, &rules, &shown, &original, &cutout);
    self_test_device_content(r, &tree, &rules);
    self_test_test_media(r, &tree, &rules);
    // a commit older than a rule's heading is judged by its own records under the checkout's rules: one with no
    // rules file at all, and one whose file has not the photos' rule yet
    let mut before_the_file = tree.clone();
    before_the_file.remove(RULES_PAGE);
    let mut before_the_rule = tree.clone();
    before_the_rule.insert(RULES_PAGE.to_owned(), b"## `test-skin-originals`\n".to_vec());
    for (label, old) in [
        ("a commit with no rules file", &before_the_file),
        ("a commit older than a rule", &before_the_rule),
    ] {
        let skin = format!("{SKINS}zz-1-front/front.tif");
        let got = judge(&View::History(old, &tree), &rules, &[(skin.as_str(), &original)]);
        if !matches!(got.as_deref(), Ok([Verdict::Allowed(t)]) if t == "test-skin-originals") {
            r.fail(format!(
                "records: {label}: its skin file is judged under the checkout's rules, got {got:?}"
            ));
        }
        // read from the commit itself, as before, the same file stops the walk
        if judge(&View::Memory(old, true), &rules, &[(skin.as_str(), &original)]).is_ok() {
            r.fail(format!(
                "records: {label}: the control did not fail without the checkout's rules"
            ));
        }
    }
    // a [derived] rule that is no heading of the rules' file is an error
    let wrong = policy::Derived {
        photos: policy::DerivedPhotos {
            rule: "no-such-rule".to_owned(),
            originals: rules.photos.originals.clone(),
        },
        skins: rules.skins.clone(),
        sounds: rules.sounds.clone(),
        device_content: rules.device_content.clone(),
        test_media: rules.test_media.clone(),
    };
    let wrong_originals = policy::Derived {
        photos: policy::DerivedPhotos {
            rule: rules.photos.rule.clone(),
            originals: policy::DerivedOriginals {
                rule: "no-such-rule".to_owned(),
                until: SELF_TEST_UNTIL.to_owned(),
            },
        },
        skins: rules.skins.clone(),
        sounds: rules.sounds.clone(),
        device_content: rules.device_content.clone(),
        test_media: rules.test_media.clone(),
    };
    for w in [&wrong, &wrong_originals] {
        if judge(&View::Memory(&tree, true), w, &[(lead.as_str(), &shown)]).is_ok() {
            r.fail("records: a [derived] rule that is not a heading was accepted".to_owned());
        }
    }
    // the pointer parser: the spec's text, and near misses
    if lfs_pointer(&pointer_of(&original)) != Some((sha256_hex(&original).to_string(), original.len() as u64)) {
        r.fail("records: a Git LFS pointer is not read".to_owned());
    }
    for bad in [
        &b"version https://git-lfs.github.com/spec/v1\noid sha256:abc\nsize 3\n"[..],
        b"oid sha256:\n",
        &original,
    ] {
        if lfs_pointer(bad).is_some() {
            r.fail("records: a near miss read as a Git LFS pointer".to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_self_test_passes() {
        let mut r = Report::new("t");
        self_test(&mut r);
        assert!(r.ok(), "{:?}", r.failures);
    }

    #[test]
    fn an_original_stored_whole_is_refused_and_its_pointer_allowed() {
        let rules = policy::Derived {
            photos: policy::DerivedPhotos {
                rule: "test-catalog-pictures".to_owned(),
                originals: self_test_originals_rule(),
            },
            skins: self_test_skins_rule(b""),
            sounds: self_test_sounds_rule(),
            device_content: self_test_content_rule(),
            test_media: self_test_media_rule(),
        };
        let original = vec![42u8; 2000];
        let facts = format!(
            "schema: 2\n\nidentity:\n  photo:\n    file: \"photo.jpg\"\n    original: \"photo-original.jpg\"\n    \
             sha256: \"{}\"\n    bytes: 2000\n    file_sha256: \"00\"\n",
            sha256_hex(&original)
        );
        let path = &format!("{PRODUCTS}dct4/a-b1/photo-original.jpg");
        let tree: BTreeMap<String, Vec<u8>> = [
            (GITATTRIBUTES.to_owned(), LFS_ERA_ATTRIBUTES.as_bytes().to_vec()),
            (
                RULES_PAGE.to_owned(),
                b"## `test-skin-originals`\n## `test-skin-cutouts`\n## `test-catalog-pictures`\n\
                  ## `test-another-rule`\n## `test-catalog-originals`\n"
                    .to_vec(),
            ),
            (format!("{PRODUCTS}dct4/a-b1/facts.yaml"), facts.into_bytes()),
            // the original committed before the rule of the originals
            (format!("{SELF_TEST_UNTIL}:{path}"), pointer_of(&original)),
        ]
        .into_iter()
        .collect();
        let v = judge(&View::Memory(&tree, true), &rules, &[(path, &original)]).unwrap();
        assert!(
            matches!(&v[0], Verdict::Refused(w) if w.starts_with("photo-lfs")),
            "{v:?}"
        );
        let pointer = pointer_of(&original);
        let v = judge(&View::Memory(&tree, true), &rules, &[(path, &pointer)]).unwrap();
        assert_eq!(v[0], Verdict::Allowed("test-catalog-pictures".to_owned()));
        let v = judge(&View::Memory(&tree, false), &rules, &[(path, &original)]).unwrap();
        assert_eq!(v[0], Verdict::Allowed("test-catalog-pictures".to_owned()));
        // a display copy whose digest is not the record's
        let v = judge(
            &View::Memory(&tree, true),
            &rules,
            &[(&format!("{PRODUCTS}dct4/a-b1/photo.jpg"), b"x")],
        )
        .unwrap();
        assert!(
            matches!(&v[0], Verdict::Refused(w) if w.starts_with("photo-record")),
            "{v:?}"
        );
        // today: the same original refused, its pointer too, whatever its record says
        let mut today = tree.clone();
        today.insert(GITATTRIBUTES.to_owned(), TODAY_ATTRIBUTES.as_bytes().to_vec());
        for (data, stored) in [(&original, true), (&pointer, true), (&original, false)] {
            let v = judge(&View::Memory(&today, stored), &rules, &[(path, data)]).unwrap();
            assert!(
                matches!(&v[0], Verdict::Refused(w) if w.starts_with("photo-original")),
                "{v:?}"
            );
        }
    }

    /// A record in the built-in sounds' history passes where the manifest extends the set its name and its bytes are;
    /// other bytes under that name, or a record the manifest does not extend, is refused.
    #[test]
    fn an_earlier_sound_set_s_record_passes_where_the_manifest_extends_it() {
        let earlier = b"{\"the earlier set\": true}\n".to_vec();
        let sha = sha256_hex(&earlier).to_string();
        let m = ngfxe_sounds::manifest::Manifest {
            schema: ngfxe_sounds::manifest::SCHEMA,
            about: String::new(),
            rules: Vec::new(),
            extends: vec![sha.clone()],
            pieces: Vec::new(),
            items: Vec::new(),
        };
        let text = m.text();
        let at = format!("{SOUNDS}{}/{sha}.json", ngfxe_sounds::manifest::HISTORY);
        let rule = self_test_sounds_rule();
        assert_eq!(
            sound(&at, &earlier, Some(text.as_bytes()), &rule),
            Verdict::Allowed("test-sounds".to_owned())
        );
        assert!(matches!(
            sound(&at, b"{}", Some(text.as_bytes()), &rule),
            Verdict::Refused(w) if w.starts_with("sound-record")
        ));
        let none = ngfxe_sounds::manifest::Manifest {
            extends: Vec::new(),
            ..m
        };
        assert!(matches!(
            sound(&at, &earlier, Some(none.text().as_bytes()), &rule),
            Verdict::Refused(w) if w.starts_with("sound-record")
        ));
    }

    #[test]
    fn the_checkout_and_the_index_are_held_to_todays_rules() {
        // whatever a `.gitattributes` says: only a commit is of an era
        let root = Path::new(".");
        assert!(!View::Worktree(root).lfs_era().unwrap());
        assert!(!View::Index(root).lfs_era().unwrap());
    }
}
