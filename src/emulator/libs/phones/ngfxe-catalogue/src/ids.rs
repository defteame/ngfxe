// SPDX-License-Identifier: MPL-2.0

//! The ids the catalogue spells from a designator, each through [`slug`]:
//!
//! - a product's **slug**: its designator lower-cased, `-` and `_` dropped (`RH-20` → `rh20`, `NHL-4JX` → `nhl4jx`):
//!   the stem of its module, board ids and build ids, the second half of its product catalog folder's name
//!   (data/dct4/6220-rh20), a sketch's key;
//! - a **board id**: `<slug>-<hwid>` (`rh20-0913`); for a new product always a revision key, `<slug>-<pwb>` or
//!   `<slug>-r1` where no HWID is read. The four reference boards' ids are frozen ([`crate::REFERENCE_BOARDS`]; `rm37`
//!   is a bare slug);
//! - a **build id**: `<slug>-v<fragment>`, the fragment in its identity form ([`IdForm`]: `MM.mm` as two padded
//!   numbers, `rh20-v0515`; the dotted form whole, as the image spells it: Symbian's `rh51-v4.0421.4` and
//!   `rh51-v7.0642.0ch`, BB5's VPL software version, an early TDMA build's three numbers, `npm2nx-v8.01.2`), or
//!   `<slug>-p<8 hex>` of its digest for a build no version names.
//!   The six tested builds' ids, their dies' names, are frozen ([`FROZEN_BUILDS`]). [`parse_build_id`] finds no `v` or
//!   `p` form in a board id, so no build id equals a board id.
//!
//! **The collision rule** ([`build_ids`]). A version does not name a build: the library holds product types with two
//! builds of one version (the 2650's two 6.19s; the 6170 line's 03.22, 03.24, 03.25 and 03.26; six builds of the 7650's
//! 4.46), and an `MM.mm` fragment drops a leading letter (`y3.30`). So among a product's builds an id is spelled once:
//! the build registered first keeps `<slug>-v<fragment>` (an id is frozen once hashed), and a later build of the same
//! fragment is `<slug>-v<fragment>-p<8 hex>` of its own digest.
//!
//! **One build, several product types.** An image can name two designators (`RM-72` and `RM-73`): the build has an id
//! under each product type, spelled from that type's slug.
//!
//! **A die id** ([`die_id`]) is its build's id for the die laid from the build's reference source (the product file its
//! pins name), else the build's id with the source's suffix: `rh20-0634-bare` is 06.34's die laid without a product
//! file ([`PmSource::Bare`]). No build id has the suffix, so [`parse_die_id`] gives the build and the source back.
//!
//! **A variant's die** ([`variant_die_id`]): `<build id>[-<variant slug>][-bare]`. A variant is not part of a build's
//! key (the build is its main image), so a variant other than the product's reference one is a die of its build, its
//! slug between the build's id and the source's suffix: `rh20-0634-0510960`, `rh20-0634-0510960-bare`. The slug
//! ([`variant_slug`]) is the variant's lowest product code (seven digits, as a package's product-code files are named),
//! or, where no product-code file names the variant (loose flash files without a table; a language pack no code names),
//! `pack-<letter>` of its language pack's letter in lower case: `rh20-0634-pack-e`. No build id ends with either, so
//! [`read_die_id`] reads all three back; the reference variant has no slug.
//!
//! `tests/ids.rs` holds every registered id to these rules, and the grammar to every build of the product catalog's
//! `dct4/` product types.

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt::Write as _;

use ngfxe_desc::{PmSource, SwVersion};

/// The six tested builds' ids, frozen: they are hashed into die names, the goldens and the caches.
pub const FROZEN_BUILDS: [&str; 6] = [
    "rh20-0408",
    "rh20-0634",
    "rm37-0310",
    "rm37-0410",
    "rm37-0420",
    "rm37-0440",
];

/// How many hex digits of a build's digest an id spells (`-p<8 hex>`).
pub const DIGEST_HEX: usize = 8;

/// A product's slug: every id that names a product is spelled with it.
#[must_use]
pub fn slug(designator: &str) -> String {
    designator
        .chars()
        .filter(|c| !matches!(c, '-' | '_'))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// A new build's id in its version's identity form (`rh20-v0515`, `rh51-v4.0421.4`): the id of the first build of its
/// version.
#[must_use]
pub fn build_id(designator: &str, version: SwVersion) -> String {
    let mut s = slug(designator);
    // Writing into a String cannot fail.
    let _ = write!(s, "-v{}", version.id_fragment());
    s
}

/// The id of a build whose version another build has already, by its digest in lower-case hex (`rh20-v0515-p01234567`;
/// the collision rule). `None` for a digest shorter than an id spells.
#[must_use]
pub fn another_build_id(designator: &str, version: SwVersion, digest: &str) -> Option<String> {
    let hex = digest.get(..DIGEST_HEX).filter(|h| digest_hex(h))?;
    Some(alloc::format!("{}-p{hex}", build_id(designator, version)))
}

/// The grammar of a build id's version fragment: one per identity form (how a build spells its version), named by
/// shape, never by generation. `SwVersion` spells the `MM.mm` form and both WD2 dotted forms
/// ([`SwVersion::Dotted`] and [`SwVersion::ShortDotted`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IdForm {
    /// `MM.mm`, the form of every DCT-3 build, most DCT-4 builds and most Series 40 BB5 builds: the two numbers, each
    /// zero-padded to two digits and joined (4.08 → `0408`), four to eight digits ([`SwVersion::id_fragment`]).
    MajorMinor,
    /// The dotted form: the whole version as the image spells it, numbers joined by dots, the last possibly followed
    /// by lower-case letters: Symbian's `sw.txt` versions (`4.0421.4`; `7.0642.0ch`, a China core, is another build),
    /// BB5's VPL software versions (`30.0.011`, `05.71`) and the three numbers of an early TDMA build's identity block
    /// (`8.01.2`).
    Dotted,
}

impl IdForm {
    /// Whether `fragment` is a version fragment of this form.
    #[must_use]
    pub fn admits(self, fragment: &str) -> bool {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        match self {
            IdForm::MajorMinor => (4..=8).contains(&fragment.len()) && digits(fragment),
            IdForm::Dotted => {
                let Some((rest, last)) = fragment.rsplit_once('.') else {
                    return false;
                };
                let last = last.trim_end_matches(|c: char| c.is_ascii_lowercase());
                rest.split('.').all(digits) && digits(last)
            }
        }
    }

    /// The fragment of a version as its image spells it: the `MM.mm` form's two numbers padded, any letters before them
    /// dropped (`y3.30` → `0330`, `3.110` → `03110`; [`SwVersion::parse_major_minor`]); the dotted form's whole version
    /// in lower case (`7.0642.0Ch` → `7.0642.0ch`). `None` for a spelling the form does not read.
    #[must_use]
    pub fn fragment(self, spelled: &str) -> Option<String> {
        let fragment = match self {
            IdForm::MajorMinor => SwVersion::parse_major_minor(spelled)?.id_fragment().to_string(),
            IdForm::Dotted => spelled.trim().to_ascii_lowercase(),
        };
        self.admits(&fragment).then_some(fragment)
    }
}

/// Whether `s` is the start of a digest as an id spells it: [`DIGEST_HEX`] lower-case hex digits.
fn digest_hex(s: &str) -> bool {
    ngfxe_digest::is_lower_hex(s, DIGEST_HEX)
}

/// The ids of one product's builds, in registration order (the collision rule). Each build comes as its version
/// fragment in its identity form ([`IdForm::fragment`]; `None`: no version read) and its digest in lower-case hex (its
/// decrypted MCU image's, or its package's where no image is read). `None` when a digest is shorter than an id spells,
/// or two builds of one fragment share the digest's start (the same build listed twice).
#[must_use]
pub fn build_ids<'a>(
    designator: &str,
    builds: impl IntoIterator<Item = (Option<&'a str>, &'a str)>,
) -> Option<Vec<String>> {
    let slug = slug(designator);
    let mut taken = BTreeSet::new();
    let mut ids = Vec::new();
    for (fragment, digest) in builds {
        let hex = digest.get(..DIGEST_HEX).filter(|h| digest_hex(h))?;
        let plain = fragment.map(|f| alloc::format!("{slug}-v{f}"));
        let id = match plain {
            Some(id) if !taken.contains(&id) => id,
            Some(id) => alloc::format!("{id}-p{hex}"),
            None => alloc::format!("{slug}-p{hex}"),
        };
        if !taken.insert(id.clone()) {
            return None;
        }
        ids.push(id);
    }
    Some(ids)
}

/// What follows a build id's slug.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuildIdTail<'a> {
    /// `v<fragment>`: a version fragment in its identity form, plus `-p<8 hex>` of the build's digest for a later build
    /// of the same product and fragment (the collision rule).
    Version {
        /// The fragment.
        fragment: &'a str,
        /// The digest's start, on a build that is not the first of its fragment.
        digest: Option<&'a str>,
    },
    /// `p<8 hex>`: a versionless build, by its digest.
    Package(&'a str),
    /// One of the frozen ids ([`FROZEN_BUILDS`]).
    Frozen,
}

/// A build id read by the grammar: its slug and what follows it. `None` for a string that is no build id, such as a
/// board id.
#[must_use]
pub fn parse_build_id(id: &str) -> Option<(&str, BuildIdTail<'_>)> {
    let (slug, tail) = id.split_once('-')?;
    let slug_ok = !slug.is_empty() && slug.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    if !slug_ok {
        return None;
    }
    if FROZEN_BUILDS.contains(&id) {
        return Some((slug, BuildIdTail::Frozen));
    }
    let fragment_chars = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase() || b == b'.')
    };
    if let Some(versioned) = tail.strip_prefix('v') {
        let (fragment, digest) = match versioned.split_once('-') {
            Some((f, d)) => (f, Some(d.strip_prefix('p').filter(|h| digest_hex(h))?)),
            None => (versioned, None),
        };
        return fragment_chars(fragment).then_some((slug, BuildIdTail::Version { fragment, digest }));
    }
    tail.strip_prefix('p')
        .filter(|h| digest_hex(h))
        .map(|h| (slug, BuildIdTail::Package(h)))
}

/// The source every registered build's reference die is laid from: the product file its pins name
/// (`BuildPins::product_file`). A die laid from it carries the build's id whole.
pub const REFERENCE_SOURCE: PmSource = PmSource::ProductFile;

/// What a die id ends with for a source that is not the build's reference source.
const fn source_suffix(source: PmSource) -> &'static str {
    match source {
        PmSource::ProductFile => "pm",
        PmSource::Bare => "bare",
    }
}

/// A die's id: the id of `build` for the die laid from the build's reference source ([`REFERENCE_SOURCE`]), else
/// `<build id>-<source>` (`rh20-0634-bare`). The die cache's folder, the stamp's `build` and a build under way are
/// named by it, so two dies of one build never share a place.
#[must_use]
pub fn die_id(build: &str, source: PmSource) -> String {
    if source == REFERENCE_SOURCE {
        build.to_string()
    } else {
        alloc::format!("{build}-{}", source_suffix(source))
    }
}

/// A die id read back as its build's id and its source, dropping any variant slug ([`read_die_id`] keeps it). Every id
/// reads; one without a source suffix is laid from its build's reference source.
#[must_use]
pub fn parse_die_id(id: &str) -> (&str, PmSource) {
    let d = read_die_id(id);
    (d.build, d.source)
}

/// A die id read whole: its build, its variant's slug and its source.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DieId<'a> {
    /// The build's id.
    pub build: &'a str,
    /// The variant's slug (`0510960`, `pack-e`); `None` for the product's reference variant.
    pub variant: Option<&'a str>,
    /// What its permanent memory's starting content is laid from.
    pub source: PmSource,
}

/// The length of a product code (`0510960`): a package's product-code files are named by seven digits.
pub const PRODUCT_CODE_LEN: usize = 7;

/// What a variant's slug starts with where it names a language pack by its letter.
pub const PACK_SLUG: &str = "pack-";

/// Whether `s` is a product code: seven digits.
fn product_code(s: &str) -> bool {
    s.len() == PRODUCT_CODE_LEN && s.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `s` is a pack's letter as a slug spells it: lower-case letters and digits (`e`, `r2`).
fn pack_letter(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// A die id read whole. Every id reads: one with no variant slug is a die of the reference variant.
#[must_use]
pub fn read_die_id(id: &str) -> DieId<'_> {
    let (rest, source) = match id
        .strip_suffix(source_suffix(PmSource::Bare))
        .and_then(|b| b.strip_suffix('-'))
        .filter(|b| !b.is_empty())
    {
        Some(b) => (b, PmSource::Bare),
        None => (id, REFERENCE_SOURCE),
    };
    // `<build>-<7 digits>`, else `<build>-pack-<letter>`
    let coded = rest
        .rsplit_once('-')
        .filter(|(b, code)| !b.is_empty() && product_code(code));
    let lettered = || {
        let at = rest.rfind(&alloc::format!("-{PACK_SLUG}"))?;
        let (build, slug) = (rest.get(..at)?, rest.get(at + 1..)?);
        let letter = slug.strip_prefix(PACK_SLUG)?;
        (!build.is_empty() && pack_letter(letter)).then_some((build, slug))
    };
    match coded.or_else(lettered) {
        Some((build, variant)) => DieId {
            build,
            variant: Some(variant),
            source,
        },
        None => DieId {
            build: rest,
            variant: None,
            source,
        },
    }
}

/// A variant's slug in a die id: its lowest product code where a product-code file names it, else `pack-<letter>` of
/// its language pack's letter in lower case; `None` where it has neither, or the one it has is not of the grammar.
#[must_use]
pub fn variant_slug(code: Option<&str>, letter: Option<&str>) -> Option<String> {
    if let Some(c) = code {
        return product_code(c).then(|| c.to_string());
    }
    let l = letter?.to_ascii_lowercase();
    pack_letter(&l).then(|| alloc::format!("{PACK_SLUG}{l}"))
}

/// The id of a die of `build` for the variant of slug `variant` ([`variant_slug`]; `None`: the product's reference
/// variant, as [`die_id`]) laid from `source`: `rh20-0634-0510960`, `rh20-0634-pack-e-bare`.
#[must_use]
pub fn variant_die_id(build: &str, variant: Option<&str>, source: PmSource) -> String {
    match variant {
        None => die_id(build, source),
        Some(v) if source == REFERENCE_SOURCE => alloc::format!("{build}-{v}"),
        Some(v) => alloc::format!("{build}-{v}-{}", source_suffix(source)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn die_ids() {
        // the reference source: the build's id whole, the six frozen ones among them
        for b in FROZEN_BUILDS {
            assert_eq!(die_id(b, PmSource::ProductFile), b);
            assert_eq!(parse_die_id(b), (b, PmSource::ProductFile));
        }
        assert_eq!(die_id("rh20-0634", PmSource::Bare), "rh20-0634-bare");
        assert_eq!(die_id("rh20-v0515", PmSource::Bare), "rh20-v0515-bare");
        assert_eq!(parse_die_id("rh20-0634-bare"), ("rh20-0634", PmSource::Bare));
        assert_eq!(parse_die_id("rh20-v0515-bare"), ("rh20-v0515", PmSource::Bare));
        assert_eq!(parse_die_id("-bare"), ("-bare", PmSource::ProductFile));
    }

    #[test]
    fn a_variant_s_die_ids() {
        // the slug between the build and the source, read back whole
        let v = |build, variant, source| DieId { build, variant, source };
        for (build, slug, source, id) in [
            ("rh20-0634", "0510960", PmSource::ProductFile, "rh20-0634-0510960"),
            ("rh20-0634", "0510960", PmSource::Bare, "rh20-0634-0510960-bare"),
            ("rh20-0634", "pack-e", PmSource::ProductFile, "rh20-0634-pack-e"),
            ("rh37-v0622", "pack-r2", PmSource::Bare, "rh37-v0622-pack-r2-bare"),
            (
                "rh53-v0619-pcc1f6f22",
                "0516165",
                PmSource::Bare,
                "rh53-v0619-pcc1f6f22-0516165-bare",
            ),
            (
                "rh51-v4.0421.4",
                "pack-a",
                PmSource::ProductFile,
                "rh51-v4.0421.4-pack-a",
            ),
        ] {
            assert_eq!(variant_die_id(build, Some(slug), source), id);
            assert_eq!(read_die_id(id), v(build, Some(slug), source), "{id}");
            assert_eq!(parse_die_id(id), (build, source), "{id}: the build, the slug dropped");
            assert_eq!(parse_build_id(id), None, "{id}: no build id");
        }
        // the reference variant's ids are its build's own, and read with no slug
        for b in FROZEN_BUILDS.iter().copied().chain([
            "rh20-v0515",
            "rm86-p0a1b2c3d",
            "rh51-v4.0421.4",
            "rh53-v0619-pcc1f6f22",
        ]) {
            for source in [PmSource::ProductFile, PmSource::Bare] {
                let id = die_id(b, source);
                assert_eq!(variant_die_id(b, None, source), id);
                assert_eq!(read_die_id(&id), v(b, None, source), "{id}");
            }
        }
        assert_eq!(
            variant_slug(Some("0510960"), Some("E")).as_deref(),
            Some("0510960"),
            "the code first"
        );
        assert_eq!(variant_slug(None, Some("E")).as_deref(), Some("pack-e"));
        assert_eq!(variant_slug(None, Some("R2")).as_deref(), Some("pack-r2"));
        assert_eq!(variant_slug(Some("510960"), None), None, "a code is seven digits");
        assert_eq!(variant_slug(None, Some("e-1")), None);
        assert_eq!(variant_slug(None, None), None);
        // a die id with a source's suffix is no build id, of either grammar
        for b in [
            "rh20-0634",
            "rh20-v0515",
            "rh53-v0619-pcc1f6f22",
            "rm86-p0a1b2c3d",
            "rh51-v4.0421.4",
        ] {
            assert!(parse_build_id(b).is_some(), "{b}");
            assert_eq!(parse_build_id(&die_id(b, PmSource::Bare)), None, "{b}");
        }
    }

    #[test]
    fn slugs_and_ids() {
        assert_eq!(slug("RH-20"), "rh20");
        assert_eq!(slug("NHL-4JX"), "nhl4jx");
        assert_eq!(slug("RH_20"), "rh20", "`_` dropped too, as `-` is");
        let v = |major, minor| SwVersion::MajorMinor { major, minor };
        assert_eq!(build_id("RH-20", v(5, 15)), "rh20-v0515");
        assert_eq!(build_id("NPL-2", v(5, 10)), "npl2-v0510");
        assert_eq!(build_id("RM-37", v(4, 8)), "rm37-v0408");
        // no new id can be a frozen one: the frozen ids carry no `v`
        assert_ne!(build_id("RH-20", v(4, 8)), "rh20-0408");
    }

    #[test]
    fn the_per_form_grammar() {
        use IdForm::{Dotted, MajorMinor};
        for (fragment, form, ok) in [
            ("0515", MajorMinor, true),
            ("100515", MajorMinor, true),
            ("515", MajorMinor, false),
            ("05.15", MajorMinor, false),
            // the dotted form spells the image's version whole: Symbian's
            ("4.0421.4", Dotted, true),
            ("7.0642.0ch", Dotted, true),
            ("4.0421", Dotted, true),
            ("0421", Dotted, false),
            ("4.0421.", Dotted, false),
            ("4.ch.4", Dotted, false),
            // and BB5's VPL software version
            ("30.0.011", Dotted, true),
            ("05.71", Dotted, true),
        ] {
            assert_eq!(form.admits(fragment), ok, "{form:?} {fragment}");
        }
    }

    #[test]
    fn a_version_as_spelled_gives_its_fragment() {
        use IdForm::{Dotted, MajorMinor};
        for (spelled, form, fragment) in [
            ("5.15", MajorMinor, Some("0515")),
            ("05.15", MajorMinor, Some("0515")),
            ("y3.30", MajorMinor, Some("0330")), // the leading letter is dropped: the collision rule's case
            ("3.110", MajorMinor, Some("03110")),
            ("4.49.00", MajorMinor, None), // an image set's version: not the `MM.mm` form
            ("4.0421.4", Dotted, Some("4.0421.4")),
            ("7.0642.0Ch", Dotted, Some("7.0642.0ch")),
            ("04.00", Dotted, Some("04.00")), // whole, as spelled: not `0400`
            ("V 4.0421.4", Dotted, None),
            ("30.0.011", Dotted, Some("30.0.011")),
        ] {
            assert_eq!(form.fragment(spelled).as_deref(), fragment, "{form:?} {spelled}");
        }
    }

    /// Each WD2 shape the dotted reader accepts gives the fragment the form
    /// gives the same spelling, and the build id spelled from it reads back to that fragment. The form reads more
    /// (BB5's versions, two numbers, other WD2 shapes, other letters), which `SwVersion` leaves to their own forms.
    #[test]
    fn the_dotted_form_agrees_with_sw_version() {
        for spelled in [
            "4.09.1",
            "5.53.0",
            "4.55.01",
            "4.0421.4",
            "7.0642.0ch",
            "7.0642.0Ch",
            "5.0509.0",
            "7.0642.2",
            "4.0445.0ch",
        ] {
            let v = SwVersion::parse_dotted(spelled).unwrap();
            let fragment = v.id_fragment().to_string();
            assert_eq!(IdForm::Dotted.fragment(spelled), Some(fragment.clone()), "{spelled}");
            assert!(IdForm::Dotted.admits(&fragment), "{spelled}");
            let id = build_id("RH-51", v);
            assert_eq!(id, alloc::format!("rh51-v{fragment}"));
            assert_eq!(
                parse_build_id(&id),
                Some((
                    "rh51",
                    BuildIdTail::Version {
                        fragment: &fragment,
                        digest: None
                    }
                ))
            );
        }
        for spelled in ["30.0.011", "05.71", "4.0421", "5.53.0ch", "3.0452.0prc", "4.0421.4ab"] {
            assert!(IdForm::Dotted.fragment(spelled).is_some(), "{spelled}");
            assert_eq!(SwVersion::parse_dotted(spelled), None, "{spelled}");
        }
    }

    #[test]
    fn the_collision_rule() {
        // two builds of one version: the first registered keeps the id, the second takes its digest
        let ids = build_ids(
            "RH-53",
            [
                (Some("0517"), "1d389db7b7e463b5"),
                (Some("0619"), "766d6880aaaaaaaa"),
                (Some("0619"), "cc1f6f22bbbbbbbb"),
                (None, "0a1b2c3d4e5f6071"),
            ],
        );
        assert_eq!(
            ids.as_deref(),
            Some(
                &[
                    "rh53-v0517".to_string(),
                    "rh53-v0619".to_string(),
                    "rh53-v0619-pcc1f6f22".to_string(),
                    "rh53-p0a1b2c3d".to_string()
                ][..]
            )
        );
        // the same build twice, or a digest too short to spell, names nothing
        assert_eq!(build_ids("RH-53", [(None, "0a1b2c3d"), (None, "0a1b2c3d")]), None);
        assert_eq!(build_ids("RH-53", [(Some("0619"), "766d")]), None);
        assert_eq!(build_ids("RH-53", [(None, "0A1B2C3D")]), None, "lower-case hex");
    }

    #[test]
    fn build_ids_parse() {
        let version = |fragment| BuildIdTail::Version { fragment, digest: None };
        assert_eq!(parse_build_id("rh51-v4.0421.4"), Some(("rh51", version("4.0421.4"))));
        assert_eq!(
            parse_build_id("rh51-v7.0642.0ch"),
            Some(("rh51", version("7.0642.0ch")))
        );
        assert_eq!(parse_build_id("npl2-v0510"), Some(("npl2", version("0510"))));
        assert_eq!(
            parse_build_id("rh53-v0619-pcc1f6f22"),
            Some((
                "rh53",
                BuildIdTail::Version {
                    fragment: "0619",
                    digest: Some("cc1f6f22")
                }
            ))
        );
        assert_eq!(
            parse_build_id("rm86-p0a1b2c3d"),
            Some(("rm86", BuildIdTail::Package("0a1b2c3d")))
        );
        assert_eq!(parse_build_id("rh20-0408"), Some(("rh20", BuildIdTail::Frozen)));
        // a board id is no build id
        for board in [
            "rh20-0913",
            "rm37",
            "nhl10-8214",
            "rh51-r1",
            "rh51-1bz",
            "ra2-r1",
            "rm12-r1",
        ] {
            assert_eq!(parse_build_id(board), None, "{board}");
        }
        assert_eq!(parse_build_id("RH20-v0515"), None, "a slug is lower case");
        assert_eq!(parse_build_id("rh20-v05-15"), None);
        assert_eq!(parse_build_id("rh20-v0515-p12"), None);
    }
}
