// SPDX-License-Identifier: MPL-2.0

//! The tables' own rules, what the Rust types cannot hold: every row has its `src`; rows are unique and, where a lookup
//! relies on it, sorted; values obey their grammars; the tables agree (a profile serves measured C2 and C3 values only,
//! a `(C2, C3)` pair once; a wide token names declared containers). And the digest, pinned.

use std::collections::BTreeSet;

use ngfxe_digest::Hex;
use ngfxe_fw_core::FamilySlug;
use ngfxe_fw_kb::ciphers::{KeySource, Oracle};
use ngfxe_fw_kb::{bb5, ciphers, dct3, designator, languages, nfp, normalise, products, tokens};

/// The kb's digest (`ngfxe_fw_kb::digest`). Any table change moves it (a hand table edited, the census regenerated, the
/// product table regenerated after a catalog edit): when a table changed on purpose, set this to the value the failure
/// prints, in the same commit.
const PINNED_DIGEST: &str = "a78658a8c84fc357da560de0aaba6546cb8fd420845945d9833521c26ba508ff";

/// The family a main ASIC's line names (a family is the main ASIC's line): the first die of the spelling (before a
/// `;`), its case, spaces, `_` and `-` ignored: `UPP_WD2…` is `wd2`; `UPP…` (UPP8M, UPP4M, UPP2M, UPP Costo) and `StUF`
/// (a stacked UPP and flash) `upp`; `TIKU…` (TIKUEDGE, TikuEDGE) `tiku`; `RAP…` `rap`; `MAD…` `mad`; the die Nokia
/// names Juno, marked BCM21351 (the catalog's item `bcm21351`), `juno`. Any other line (an application engine,
/// `OMAP1510`, `HELEN3`) and an empty spelling name none. A die id reads the same way (`upp8m-v3.01b2`, `upp-wd2-v3.2`,
/// `tiku-edge-1.1`).
fn asic_family(asic: &str) -> Option<FamilySlug> {
    let first = asic.split(';').next().unwrap_or_default();
    let letters: String = first
        .chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let starts = |p: &str| letters.starts_with(p);
    if starts("UPPWD2") {
        Some(FamilySlug::Wd2)
    } else if starts("UPP") || starts("STUF") {
        Some(FamilySlug::Upp)
    } else if starts("TIKU") {
        Some(FamilySlug::Tiku)
    } else if starts("RAP") {
        Some(FamilySlug::Rap)
    } else if starts("MAD") {
        Some(FamilySlug::Mad)
    } else if starts("JUNO") || starts("BCM21351") {
        Some(FamilySlug::Juno)
    } else {
        None
    }
}

#[test]
fn the_main_asic_names_its_line_s_family() {
    use FamilySlug::{Juno, Mad, Rap, Tiku, Upp, Wd2};
    for (asic, family) in [
        ("UPP8M v3.01B2", Some(Upp)),
        ("UPP v2.4; UPP4M", Some(Upp)),
        ("UPPCosto v1.3A", Some(Upp)),
        ("UPP Costo", Some(Upp)),
        ("STUF; UPP; OMAP1510 (HELEN V1)", Some(Upp)),
        ("upp8m-v3.01b2", Some(Upp)),
        ("upp-wd2-v3.2", Some(Wd2)),
        ("tiku-edge-1.1", Some(Tiku)),
        ("RAP3G V2.20E", Some(Rap)),
        ("RAPIDO YAWE", Some(Rap)),
        ("MAD2WD1 v16 rom6", Some(Mad)),
        ("BCM21351", Some(Juno)),
        ("omap1510-helen1-v1", None),
        ("HELEN3 PS1.1E", None),
        ("BCM2048", None),
        ("", None),
    ] {
        assert_eq!(asic_family(asic), family, "{asic}");
    }
}

fn has_src(what: &str, src: &str) {
    assert!(!src.trim().is_empty(), "{what}: no `src` (prior:work)");
}

/// `dct4crypt`, `tiku.mcu`: lower-case words joined by dots or dashes.
fn cipher_id(s: &str) -> bool {
    !s.is_empty()
        && s.split(['.', '-'])
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// The two grammars are two values of one type (general, then DCT-3's, as `normalise_any` tries them), each with its
/// prefixes and limits; one normaliser serves both.
#[test]
fn the_designator_grammars() {
    use designator::{DCT3, GENERAL, GRAMMARS};
    assert_eq!((designator::MAX_DIGITS, designator::MAX_SUFFIX), (3, 3), "prior:work");
    assert_eq!(
        GRAMMARS.iter().map(|g| g.name).collect::<Vec<_>>(),
        ["general", "dct3"],
        "the order a spelling is tried in"
    );
    assert_eq!(
        (GENERAL.max_digits, GENERAL.max_suffix, DCT3.max_digits, DCT3.max_suffix),
        (3, 3, 3, 2),
        "prior:work; census:dct3"
    );
    assert!(std::ptr::eq(GENERAL.prefixes, designator::PREFIXES) && std::ptr::eq(DCT3.prefixes, dct3::PREFIXES));
    for g in GRAMMARS {
        let mut seen = BTreeSet::new();
        for p in g.prefixes {
            has_src(p.id, p.src);
            assert!(
                (1..=4).contains(&p.id.len()) && p.id.bytes().all(|b| b.is_ascii_uppercase()),
                "{}: prefix `{}` is not 1-4 upper-case letters",
                g.name,
                p.id
            );
            assert!(seen.insert(p.id), "{}: prefix `{}` twice", g.name, p.id);
            assert!(g.is_prefix(p.id));
            // a prefix with one digit is a designator of its grammar, and with one more letter than the grammar takes
            // it is none
            let d = format!("{}-1", p.id);
            assert_eq!(g.normalise(&d).map(|t| t.to_string()), Some(d.clone()), "{}", g.name);
            assert_eq!(g.normalise(&format!("{d}{}", "A".repeat(g.max_suffix + 1))), None);
        }
    }
    // eleven prefixes are in both tables, seven are DCT-3's alone: a spelling is taken by the first grammar that lists
    // its prefix
    let both = DCT3.prefixes.iter().filter(|p| GENERAL.is_prefix(p.id)).count();
    assert_eq!((both, DCT3.prefixes.len() - both), (11, 7));
    assert_eq!(normalise("nse1"), None, "the general grammar does not list NSE");
    assert_eq!(
        ngfxe_fw_kb::normalise_any("nse1").map(|d| d.to_string()).as_deref(),
        Some("NSE-1")
    );
    assert_eq!(
        ngfxe_fw_kb::normalise_any("rh20").map(|d| d.to_string()).as_deref(),
        Some("RH-20")
    );
    // the suffix limits differ: three letters are the general grammar's alone
    assert_eq!(
        ngfxe_fw_kb::normalise_any("NSM-3ABC").map(|d| d.to_string()).as_deref(),
        Some("NSM-3ABC")
    );
    assert_eq!(dct3::normalise("NSM-3ABC"), None);
    assert_eq!(ngfxe_fw_kb::normalise_any("NSE-1ABC"), None);
    // the compound-field reader is the grammar's too
    assert_eq!(
        DCT3.designators("NSE-1/3")
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        ["NSE-1", "NSE-3"]
    );
    assert!(designator::designators("NSE-1/3").is_empty());
}

/// The product rows' own rules (the generator's `--check` holds them to the catalog): sorted and unique, every spelling
/// normalised by one of the two grammars, the family of the row's generation and named by its main ASIC, the image
/// platform of the generation and the family, the out-of-scope family's rows out for it, the source a catalog folder.
#[test]
fn product_rows() {
    use ngfxe_fw_kb::products::{OutOfScope, Scope};
    let all = products::PRODUCTS;
    // sorted and unique, byte order: `find` binary-searches
    for w in all.windows(2) {
        assert!(
            w[0].designator < w[1].designator,
            "`{}` then `{}`: unsorted or twice",
            w[0].designator,
            w[1].designator
        );
    }
    let mut spellings = BTreeSet::new();
    for p in all {
        has_src(p.designator, p.src);
        // its folder under the catalog's root: `<generation>/<model>-<designator>`
        let folder = format!("{}/", p.generation.slug());
        assert!(
            p.src.starts_with(&folder),
            "{}: src names its catalog folder",
            p.designator
        );
        // every spelling a normalised designator of the general grammar, or (DCT-3's) of DCT-3's
        let normalised = |d: &str| ngfxe_fw_kb::normalise_any(d).is_some_and(|t| t.as_str() == d);
        for d in std::iter::once(&p.designator).chain(p.aliases) {
            assert!(normalised(d), "{}: `{d}` is not a normalised designator", p.designator);
            assert!(spellings.insert(*d), "`{d}` names two rows");
            assert_eq!(products::resolve(d).map(|r| r.designator), Some(p.designator), "{d}");
        }
        assert!(!p.names.is_empty(), "{}: no model names", p.designator);
        assert!(
            p.names.iter().all(|n| !n.trim().is_empty()),
            "{}: an empty name",
            p.designator
        );
        // the family is the product's fact, and the row's other cells agree: its generation is the row's; the main
        // ASIC's line names it where the row names one (RM-127, the 7360: an UPP8M v4.2E despite its TIKU label); the
        // image platform is the generation's and the family's; the family stays open only where nothing names the
        // silicon
        assert_eq!(
            p.platform.generation(),
            Some(p.generation),
            "{}: its platform",
            p.designator
        );
        match p.family {
            Some(f) => {
                assert_eq!(
                    f.generation(),
                    p.generation,
                    "{}: its family's generation",
                    p.designator
                );
                assert!(
                    f.image_platforms().contains(&p.platform),
                    "{}: `{}` is no platform of `{f}`",
                    p.designator,
                    p.platform
                );
                if let Some(fixed) = p.platform.family() {
                    assert_eq!(f, fixed, "{}: its family against `{}`'s", p.designator, p.platform);
                }
                if let Some(asic) = p.main_asic.first() {
                    assert_eq!(
                        asic_family(asic),
                        Some(f),
                        "{}: the main ASIC `{}` is not of the row's family",
                        p.designator,
                        p.main_asic[0]
                    );
                }
            }
            None => assert!(
                p.main_asic.is_empty(),
                "{}: a main ASIC `{:?}` and no family",
                p.designator,
                p.main_asic
            ),
        }
        // the family listed and not asked for: its rows, and only they, out for it
        assert_eq!(
            p.scope == Scope::Out(OutOfScope::Juno),
            p.family == Some(FamilySlug::Juno),
            "{}: the `juno` family and its scope",
            p.designator
        );
    }
}

/// A BB5 row's `src`: measured (`[C]`) or read (`[D]`), tagged first.
fn tagged(what: &str, src: &str) {
    has_src(what, src);
    assert!(
        src.starts_with("[C]") || src.starts_with("[D]"),
        "{what}: `src` starts with its evidence tag"
    );
}

/// The width table is one table: the header grammar's rows, all `u16be`, then the two `B2` rows, each tagged; no
/// `(id, container type)` is stated twice, so a lookup's answer does not depend on order.
#[test]
fn container_types_and_the_width_table() {
    use tokens::LenField;
    let mut codes = BTreeSet::new();
    for c in tokens::CONTAINERS {
        has_src(&format!("container {:#04X}", c.code), c.src);
        assert!(!c.what.is_empty(), "{:#04X}", c.code);
        assert!(codes.insert(c.code), "container {:#04X} twice", c.code);
    }
    let mut stated = BTreeSet::new();
    for w in tokens::WIDE_TOKENS {
        has_src(&format!("wide token {:#04X}", w.id), w.src);
        for c in w.containers {
            assert!(
                codes.contains(c),
                "wide token {:#04X}: unknown container {c:#04X}",
                w.id
            );
        }
        // an empty list is every container type
        let of: Vec<u8> = if w.containers.is_empty() {
            codes.iter().copied().collect()
        } else {
            w.containers.to_vec()
        };
        for c in of {
            assert!(stated.insert((w.id, c)), "wide token {:#04X} in {c:#04X} twice", w.id);
            assert_eq!(tokens::len_field(c, w.id), Some(w.len));
        }
        if w.containers == [0xB2] {
            // the BB5 corpus's rows
            tagged(&format!("B2 width {:#04X}", w.id), w.src);
        } else {
            assert!(
                w.src.starts_with("prior:work, the header grammar"),
                "wide token {:#04X}: {}",
                w.id,
                w.src
            );
            assert_eq!(w.len, LenField::U16, "prior:work states u16be alone");
        }
    }
    let b2: Vec<(u8, LenField)> = tokens::WIDE_TOKENS
        .iter()
        .filter(|w| w.containers == [0xB2])
        .map(|w| (w.id, w.len))
        .collect();
    assert_eq!(
        b2,
        [(0xEE, LenField::U16), (0xFA, LenField::ZeroU32)],
        "survey:bb5-packages"
    );
    assert_eq!(tokens::len_field(0xA2, 0xEE), None, "EE is wide in B2 alone");
    assert_eq!(tokens::len_field(0xB2, 0xE1), None, "E1 is u8 in B2 (u16be only in A2)");
}

/// The platform tokens, filed by token: a value once per corpus, the A2 token dictionary's rows first; a row of the BB5
/// corpus is tagged, counted and names its products.
#[test]
fn platform_token_values() {
    use tokens::Corpus;
    for (name, list) in [
        ("C2", tokens::C2),
        ("C3", tokens::C3),
        ("E7", tokens::E7),
        ("E8", tokens::E8),
    ] {
        let mut seen = BTreeSet::new();
        for t in list {
            has_src(t.value, t.src);
            assert!(
                !t.value.is_empty() && t.value.bytes().all(|b| (0x20..0x7F).contains(&b)),
                "{name} value `{}`: empty, not printable ASCII or with its NUL",
                t.value
            );
            assert!(
                seen.insert((t.value, t.corpus.name())),
                "{name} value `{}` twice in one corpus",
                t.value
            );
            assert!(t.count > 0, "{name} value `{}`: no count", t.value);
            match t.corpus {
                Corpus::A2 => {
                    assert!(
                        t.src.starts_with("prior:work, the A2 token dictionary"),
                        "{name} `{}`: {}",
                        t.value,
                        t.src
                    );
                    assert!(
                        t.products.is_empty(),
                        "{name} `{}`: the A2 token dictionary counts containers alone",
                        t.value
                    );
                }
                Corpus::B2 => {
                    tagged(t.value, t.src);
                    assert!(!t.products.is_empty(), "{name} `{}`: its products", t.value);
                }
            }
        }
        // a corpus's rows together: the record's first
        let corpora: Vec<&str> = list.iter().map(|t| t.corpus.name()).collect();
        assert!(corpora.is_sorted(), "{name}: the A2 rows, then the B2 rows");
    }
    // the application engine's two tokens are the BB5 corpus's alone
    assert!(tokens::E7.iter().chain(tokens::E8).all(|t| t.corpus == Corpus::B2));
    // a value two corpora measured fixes one platform
    for list in [tokens::C2, tokens::C3] {
        for t in list {
            for u in list.iter().filter(|u| u.value == t.value) {
                assert_eq!(u.platform, t.platform, "`{}`", t.value);
            }
        }
    }
    // the lookups know the BB5 corpus's values: its two NAND algorithms name no platform
    assert_eq!(
        tokens::c3(b"XSR 1.5\0").map(|t| (t.corpus, t.platform)),
        Some((Corpus::B2, None))
    );
    assert_eq!(
        tokens::c2(b"BB5").map(|t| t.corpus),
        Some(Corpus::A2),
        "the first row of a value"
    );
}

#[test]
fn bb5_tables() {
    assert!(tokens::container(0xB2).is_some());
    // the device types and ASICs: sorted by code, once, named
    for (what, list) in [("device type", bb5::DEVICE_TYPES), ("ASIC", bb5::ASICS)] {
        for w in list.windows(2) {
            assert!(w[0].code < w[1].code, "{what} {} then {}", w[0].code, w[1].code);
        }
        for d in list {
            tagged(d.name, d.src);
            assert!(!d.name.is_empty() && d.name.is_ascii(), "{what} {}", d.code);
        }
    }
    assert_eq!(
        (bb5::device_type(3), bb5::asic(1), bb5::device_type(2)),
        (Some("MuxOneNAND"), Some("APE"), None)
    );
}

#[test]
fn dct4_mcu_magic() {
    for m in ciphers::DCT4_MCU_MAGIC {
        let header = [m.as_slice(), b"PeaK"].concat();
        assert!(ciphers::is_dct4_mcu_magic(&m) && ciphers::is_dct4_mcu_magic(&header));
    }
    assert!(!ciphers::is_dct4_mcu_magic(&[0xAD, 0x7E, 0xB6]));
    assert!(!ciphers::is_dct4_mcu_magic(&[0xAD, 0x7E, 0xB6, 0x1C]));
    assert!(!ciphers::is_dct4_mcu_magic(&[0x7E, 0xAD, 0x1B, 0xB6]));
}

#[test]
fn cipher_profiles() {
    let c2: BTreeSet<&str> = tokens::C2.iter().map(|t| t.value).collect();
    let c3: BTreeSet<&str> = tokens::C3.iter().map(|t| t.value).collect();
    let mut ids = BTreeSet::new();
    let mut served = BTreeSet::new();
    for r in ciphers::CIPHER_PROFILES {
        let p = &r.profile;
        let id = p.id.0;
        has_src(id, r.src);
        assert!(cipher_id(id) && ids.insert(id), "profile `{id}` malformed or twice");
        assert!(
            !p.c2.is_empty() && !p.c3.is_empty() && !p.roles.is_empty() && !p.oracles.is_empty(),
            "profile `{id}`: an empty c2, c3, roles or oracles"
        );
        for v in p.c2 {
            assert!(c2.contains(v), "profile `{id}`: C2 `{v}` is not a measured value");
        }
        for v in p.c3 {
            assert!(c3.contains(v), "profile `{id}`: C3 `{v}` is not a measured value");
            for w in p.c2 {
                assert!(served.insert((*w, *v)), "({w}, {v}) is served by two profiles");
            }
        }
        let mut roles = BTreeSet::new();
        for role in p.roles {
            assert!(roles.insert(*role), "profile `{id}`: role {role:?} twice");
        }
        let mut kinds = BTreeSet::new();
        for k in p.key_sources {
            let kind = format!("{k:?}");
            let kind = kind.split([' ', '{']).next().unwrap_or_default().to_owned();
            assert!(kinds.insert(kind.clone()), "profile `{id}`: key source {kind} twice");
            if let KeySource::Anchor { off, redundancy } = k {
                assert!(
                    r.anchor_value.is_some() && *redundancy >= 1 && off % 2 == 0,
                    "profile `{id}`: an anchor needs anchor_value, an even off and redundancy >= 1"
                );
            }
        }
        let mut oracles = BTreeSet::new();
        for o in p.oracles {
            assert!(oracles.insert(*o), "profile `{id}`: oracle {o:?} twice");
        }
        // a round trip holds even with EN and DE swapped: the last oracle, never an early one
        if p.oracles.contains(&Oracle::RoundTrip) {
            assert_eq!(
                p.oracles.last(),
                Some(&Oracle::RoundTrip),
                "profile `{id}`: round-trip must be the last oracle"
            );
        }
    }
}

// ---- DCT-3 -----------------------------------------------------------------------------------------------

#[test]
fn the_dct3_prefixes() {
    // the table's own rules are the grammars' (`the_designator_grammars`); what is DCT-3's alone:
    for p in dct3::PREFIXES {
        assert!(p.id.len() >= 2, "DCT-3 prefix `{}` is not 2-4 upper-case letters", p.id);
        assert!(dct3::is_prefix(p.id));
    }
    assert!(
        !dct3::is_prefix("RH"),
        "the general grammar's prefixes are designator.rs's"
    );
}

/// The spellings the DCT-3 collection uses: version headers, file names, the flash tool's folders.
#[test]
fn the_dct3_spellings_normalise() {
    for (s, want) in [
        ("nsm3", "NSM-3"),
        ("NSM-3", "NSM-3"),
        ("nse-1", "NSE-1"),
        ("NSM3D", "NSM-3D"),
        ("nhm5", "NHM-5"),
        ("NAM-2", "NAM-2"),
        ("rae2", "RAE-2"),
        ("NPM-5", "NPM-5"),
    ] {
        assert_eq!(dct3::normalise(s).map(|d| d.to_string()).as_deref(), Some(want), "{s}");
    }
    for s in ["NSM", "NSM-", "NSM-1234", "NSM-3ABC", "RH-20", "nsm3_5.310"] {
        assert_eq!(dct3::normalise(s), None, "{s}");
    }
}

#[test]
fn the_dct3_file_names_name_their_roles() {
    use dct3::FileRole;
    for (name, want) in [
        ("nsm3_5.310", Some(FileRole::Mcu)),
        ("nsm3_5.31a", Some(FileRole::Ppm('A'))),
        ("NHM6NX04.16J", Some(FileRole::Ppm('J'))),
        ("nam205.840", Some(FileRole::Mcu)),
        ("nse5nx04.94o", Some(FileRole::Ppm('O'))),
        ("nsb1_3.pp", None),
        ("5110i MCU-05.53.fls", None),
    ] {
        assert_eq!(dct3::file_role(name), want, "{name}");
    }
}

#[test]
fn the_nfp_key_is_held_by_its_fingerprint() {
    assert_eq!(nfp::KEY_LEN, 12, "prior:work");
    assert_eq!(
        Hex(&nfp::KEY_SHA256).to_string(),
        "53e155764051eed0492f3d90dcac6af970a53db36c158f9893671195fac822d9"
    );
}

/// A language tag of the forms the table uses (BCP 47's `language[-Script][-REGION]`): `uk`, `zh-Hant-HK`, `es-419`.
fn language_tag(t: &str) -> bool {
    let mut parts = t.split('-');
    let lang = parts.next().unwrap_or_default();
    if !(2..=3).contains(&lang.len()) || !lang.bytes().all(|b| b.is_ascii_lowercase()) {
        return false;
    }
    parts.all(|p| {
        let script = p.len() == 4
            && p.bytes().next().is_some_and(|b| b.is_ascii_uppercase())
            && p.bytes().skip(1).all(|b| b.is_ascii_lowercase());
        let region = (p.len() == 2 && p.bytes().all(|b| b.is_ascii_uppercase()))
            || (p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit()));
        script || region
    })
}

#[test]
fn the_pack_languages() {
    let rows = languages::PACK_LANGUAGES;
    assert!(
        rows.len() >= 100,
        "every name of the registered builds' packs and the corpus's (103 measured)"
    );
    for w in rows.windows(2) {
        assert!(
            w[0].name < w[1].name,
            "sorted and unique by name: {} then {}",
            w[0].name,
            w[1].name
        );
    }
    for r in rows {
        has_src(r.name, r.src);
        assert!(
            r.name.len() == 4 && r.name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()),
            "{}: a pack's name is four letters or digits",
            r.name
        );
        assert!(
            language_tag(r.tag),
            "{}: {} is not a language tag of the table's forms",
            r.name,
            r.tag
        );
        assert!(!r.english.is_empty() && !r.own.is_empty(), "{}: both names", r.name);
        assert_eq!(
            languages::pack_language(r.name),
            Some(r),
            "{}: the lookup finds it",
            r.name
        );
        // one language a number: every name of an id has the id's language (its editions differ in script or region)
        let primary = |t: &str| t.split('-').next().unwrap_or_default().to_owned();
        for o in rows.iter().filter(|o| o.id == r.id) {
            assert_eq!(
                primary(o.tag),
                primary(r.tag),
                "{} and {}: one id, one language",
                r.name,
                o.name
            );
        }
    }
    // the two spellings of one language agree (the same ids, as the prior work found)
    for (four, two) in [
        ("UKRA", "UK00"),
        ("RUSS", "RU00"),
        ("ENGL", "EN00"),
        ("CHNT", "ZH10"),
        ("CHNS", "ZH00"),
    ] {
        let (a, b) = (
            languages::pack_language(four).unwrap(),
            languages::pack_language(two).unwrap(),
        );
        assert_eq!(
            (a.id, a.tag, a.english, a.own),
            (b.id, b.tag, b.english, b.own),
            "{four} and {two}"
        );
    }
    assert_eq!(languages::pack_language("uk00"), None, "exactly as the pack spells it");
}

/// The Symbian packs' numbers: each row is named by its number, and a language another table holds has that one's names.
#[test]
fn the_symbian_pack_languages() {
    let rows = languages::SYMBIAN_LANGUAGES;
    assert!(
        rows.windows(2).all(|w| w[0].name < w[1].name),
        "sorted and unique by name"
    );
    for r in rows {
        has_src(r.name, r.src);
        assert_eq!(r.name, format!("{:02}", r.id), "named by its number");
        assert!(language_tag(r.tag), "{}: {}", r.name, r.tag);
        assert!(!r.english.is_empty() && !r.own.is_empty(), "{}: both names", r.name);
        assert_eq!(languages::pack_language(r.name), Some(r), "{}", r.name);
        assert_eq!(languages::pack_language_numbered(r.name, r.id), Some(r), "{}", r.name);
        assert_eq!(
            rows.iter().filter(|o| o.tag == r.tag).count(),
            1,
            "{}: one number a tag",
            r.name
        );
        for m in languages::PACK_LANGUAGES.iter().chain(languages::S30_PACK_LANGUAGES) {
            if m.tag == r.tag {
                assert_eq!(
                    (m.english, m.own),
                    (r.english, r.own),
                    "{} and {}: the same names",
                    r.name,
                    m.name
                );
            }
        }
    }
    let english = |n: &str| languages::pack_language(n).map(|r| r.english);
    assert_eq!(
        ["01", "16", "59", "157"].map(english),
        [Some("English"), Some("Russian"), Some("Indonesian"), None]
    );
}

/// The Series 30 packs' own numbers: a table of the same form; a name the main table holds is there with another number
/// and the same names; one language a number within it.
#[test]
fn the_series_30_pack_languages() {
    let rows = languages::S30_PACK_LANGUAGES;
    for w in rows.windows(2) {
        assert!(
            w[0].name < w[1].name,
            "sorted and unique by name: {} then {}",
            w[0].name,
            w[1].name
        );
    }
    for r in rows {
        has_src(r.name, r.src);
        assert!(language_tag(r.tag), "{}: {}", r.name, r.tag);
        assert!(!r.english.is_empty() && !r.own.is_empty(), "{}: both names", r.name);
        assert_eq!(languages::pack_language_numbered(r.name, r.id), Some(r), "{}", r.name);
        for o in rows.iter().filter(|o| o.id == r.id) {
            assert_eq!(o.name, r.name, "{}: one number, one name", r.name);
        }
        match languages::PACK_LANGUAGES.iter().find(|m| m.name == r.name) {
            Some(m) => {
                assert_ne!(m.id, r.id, "{}: listed only where its number differs", r.name);
                assert_eq!(
                    (m.tag, m.english, m.own),
                    (r.tag, r.english, r.own),
                    "{}: the same names",
                    r.name
                );
                assert_eq!(
                    languages::pack_language(r.name),
                    Some(m),
                    "{}: the main table's row first",
                    r.name
                );
            }
            None => assert_eq!(languages::pack_language(r.name), Some(r), "{}: found by name", r.name),
        }
    }
    // the two numbers of Ukrainian, each its own pack's
    assert_eq!(
        languages::pack_language_numbered("UK00", 0x29).map(|r| r.id),
        Some(0x29)
    );
    assert_eq!(
        languages::pack_language_numbered("UK00", 0x2A).map(|r| r.id),
        Some(0x2A)
    );
    assert_eq!(languages::pack_language_numbered("UK00", 0x2B), None);
}

#[test]
fn the_digest_is_pinned() {
    let d = ngfxe_fw_kb::digest();
    assert_eq!(d, ngfxe_fw_kb::digest(), "deterministic");
    assert_eq!(
        Hex(&d).to_string(),
        PINNED_DIGEST,
        "the kb's digest moved: a table changed, and every cached fact's key with it; if that is intended, pin the new \
         value"
    );
}
