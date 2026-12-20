// SPDX-License-Identifier: MPL-2.0

//! The knowledge tables at work: the designator grammar on the prior work's spellings, the product rows, the width
//! table against the testkit's independent Phoenix builder, and the cipher dispatch. The tables' own rules are
//! `tables.rs`'s.

use ngfxe_fw_core::ImagePlatform;
use ngfxe_fw_kb::{designators, normalise, products, tokens};

fn names(v: &[ngfxe_fw_kb::Designator]) -> Vec<&str> {
    v.iter().map(|t| t.as_str()).collect()
}

#[test]
fn designators_normalise_as_the_prior_work_lists() {
    for s in ["RH_20", "rh-20", "RH20", "rh20", " RH-20 "] {
        assert_eq!(normalise(s).map(|t| t.to_string()), Some("RH-20".to_owned()), "{s}");
    }
    assert_eq!(normalise("nhl-4u").unwrap().as_str(), "NHL-4U");
    assert_eq!(normalise("RH-3DNG").unwrap().prefix(), "RH");
    for bad in ["XX-20", "RH-1234", "RH-20ABCD", "RH-30/31", "RH-", "20", ""] {
        assert_eq!(normalise(bad), None, "{bad}");
    }
    assert_eq!(names(&designators("RH-30/31")), ["RH-30", "RH-31"]);
    assert_eq!(names(&designators("RH-86_87")), ["RH-86", "RH-87"]);
    assert_eq!(names(&designators("RH12_28_-")), ["RH-12", "RH-28"]);
    assert_eq!(names(&designators("RH40+42")), ["RH-40", "RH-42"]);
    assert_eq!(names(&designators("NPM-6/6X")), ["NPM-6", "NPM-6X"]);
    assert_eq!(names(&designators("RV-1 (engine TFE-4)")), ["RV-1", "TFE-4"]);
    // a bare number after a space is a model number, not a sibling designator
    assert_eq!(names(&designators("3510 NHM-8, 3510i RH-9")), ["NHM-8", "RH-9"]);
    assert_eq!(names(&designators("RH-20 / RH-20 / rh20")), ["RH-20"]);
    assert!(designators("XRH-20 and 6220").is_empty());
}

#[test]
fn product_rows_are_found_in_any_spelling() {
    use ngfxe_fw_core::Generation;
    for p in products::PRODUCTS {
        assert_eq!(products::find(p.designator), Some(p), "{}", p.designator);
    }
    let rh20 = products::resolve("rh20").expect("the reference product");
    assert_eq!(
        (rh20.designator, rh20.names, rh20.platform, rh20.generation),
        ("RH-20", &["6220"][..], ImagePlatform::Dct4, Generation::Dct4)
    );
    assert!(products::resolve("RM_37").is_some_and(|p| p.names.contains(&"6610i")));
    assert_eq!(
        products::resolve("NHL-10").map(|p| p.platform),
        Some(ImagePlatform::Dct4Wd2)
    );
    assert_eq!(
        products::resolve("RH-12").map(|p| p.platform),
        Some(ImagePlatform::Dct4Tiku)
    );
    // the two other generations: a BB5 product type, a DCT-3 one by DCT-3's grammar (`nse1`)
    let n70 = products::resolve("rm84").expect("a BB5 row");
    assert_eq!(
        (n70.names, n70.platform, n70.generation),
        (&["N70"][..], ImagePlatform::Bb5, Generation::Bb5)
    );
    let nse1 = products::resolve("nse1").expect("a DCT-3 row");
    assert_eq!(
        (nse1.designator, nse1.platform, nse1.generation),
        ("NSE-1", ImagePlatform::Dct3, Generation::Dct3)
    );
    assert!(products::resolve("RH-999").is_none());
    assert!(products::resolve("not a designator").is_none());
    // an alias finds its row, in any spelling (the catalog's aliases); `find` takes the designator only
    for (alias, designator) in [
        ("NHM-8NX", "NHM-8"),
        ("nkc1x", "NKC-1"),
        ("NHL_2", "NHL-2NA"),
        ("NPD-4", "NPD-4AW"),
        ("npb1nb", "NPB-1"),
    ] {
        assert_eq!(
            products::resolve(alias).map(|p| p.designator),
            Some(designator),
            "{alias}"
        );
    }
    assert_eq!(products::find("NHM-8NX"), None);
}

/// The catalog's statements the table carries, each as the catalog states it.
#[test]
fn the_catalog_s_statements_hold() {
    use ngfxe_fw_core::FamilySlug;
    use ngfxe_fw_kb::products::{OutOfScope, Scope};
    let row = |d: &str| products::resolve(d).unwrap_or_else(|| panic!("{d}: no row"));
    // RM-127, the 7360: an UPP8M v4.2E phone, not TIKU despite its label "DCT4.5"
    let rm127 = row("RM-127");
    assert_eq!(rm127.platform, ImagePlatform::Dct4);
    assert_eq!(rm127.family, Some(FamilySlug::Upp));
    assert!(rm127.main_asic.first().is_some_and(|a| a.starts_with("UPP8M")));
    // the 6670 is RH-67 and RH-68, not the 7610 RH-51
    assert!(!row("RH-51").names.contains(&"6670"));
    assert!(row("RH-67").names.contains(&"6670"));
    // the 1202, 1661, 1662 and 5030 are UPP; the four CDMA TIKU phones the census found no row for are TIKU
    for d in ["RH-112", "RH-121", "RH-122", "RM-524"] {
        assert_eq!(row(d).family, Some(FamilySlug::Upp), "{d}");
    }
    for d in ["RM-61", "RM-41", "RM-96", "RM-59"] {
        assert_eq!(row(d).family, Some(FamilySlug::Tiku), "{d}");
        assert_eq!(row(d).scope, Scope::Out(OutOfScope::Cdma), "{d}");
    }
    // a type the images name beside a listed one is a variant of it: its family
    for (variant, of) in [
        ("RM-73", "RM-72"),
        ("RM-85", "RM-47"),
        ("NHL-6U", "NHL-6"),
        ("RM-95", "RM-94"),
    ] {
        assert_eq!(row(variant).family, row(of).family, "{variant} beside {of}");
    }
    // the two product types the census read that no document describes: the PT-6's packages carry UPP_WD2 cores; the
    // DTE-1's DCT-4 container does not open, so nothing names its main ASIC
    assert_eq!(row("PT-6").family, Some(FamilySlug::Wd2));
    assert_eq!(
        (row("dte1").platform, row("DTE-1").family, row("DTE-1").main_asic),
        (ImagePlatform::Dct4, None, &[][..])
    );
    // the main ASICs the catalog corrects
    assert_eq!(row("RH-118").main_asic.first(), Some(&"UPP8M v6.11"));
    assert_eq!(row("RM-590").main_asic.first(), Some(&"UPP8M v6.4"));
    // the APE+CMT boards: `dct4-ape`, still `upp`
    assert_eq!(
        (row("RA-2").platform, row("RA-2").family),
        (ImagePlatform::Dct4Ape, Some(FamilySlug::Upp))
    );
    // BB5's two families on one platform: `juno`, its five product types out of scope for it
    let juno: Vec<&str> = products::PRODUCTS
        .iter()
        .filter(|p| p.family == Some(FamilySlug::Juno))
        .map(|p| p.designator)
        .collect();
    for d in ["RM-497", "RM-586", "RM-614", "RM-618", "RM-709"] {
        assert!(juno.contains(&d), "{d}");
    }
    for d in juno {
        let p = row(d);
        assert_eq!(
            (p.platform, p.scope),
            (ImagePlatform::Bb5, Scope::Out(OutOfScope::Juno)),
            "{d}"
        );
        // the family's chip by name: the tables' family rule passes over a row with no main ASIC
        assert!(p.main_asic.first().is_some_and(|a| a.starts_with("BCM21351")), "{d}");
    }
    // the 7250i, the 7250 and the 5100: the 6610i's chips, in scope, `upp` on `dct4`
    for d in ["NHL-4JX", "NHL-4J", "NPM-6"] {
        let p = row(d);
        assert_eq!(p.scope, Scope::In, "{d}");
        assert_eq!(
            (p.family, p.platform),
            (Some(FamilySlug::Upp), ImagePlatform::Dct4),
            "{d}"
        );
    }
}

#[test]
fn model_names_are_the_catalog_s() {
    let models = |d: &str| products::resolve(d).map(|p| p.names.to_vec()).unwrap_or_default();
    assert_eq!(
        models("RA-2"),
        ["9500"],
        "one model, the marketing words the catalog's notes"
    );
    assert_eq!(models("RH-51"), ["7610"]);
    assert_eq!(models("NHL-8"), ["3650", "3660"]);
    assert_eq!(models("RM-166"), ["6070", "6080", "5070"]);
}

#[test]
fn the_width_table_agrees_with_the_testkit_builder() {
    let codes: Vec<u8> = tokens::CONTAINERS.iter().map(|c| c.code).collect();
    assert_eq!(codes, [0xA0, 0xA1, 0xA2, 0xA3, 0xA6, 0xB0, 0xB1, 0xB2, 0xB3]);
    // the builder knows the header grammar's rule; the two `B2` rows are the BB5 corpus's, stated beside it
    let b2 = |c: u8, id: u8| match (c, id) {
        (0xB2, 0xEE) => Some(tokens::LenField::U16),
        (0xB2, 0xFA) => Some(tokens::LenField::ZeroU32),
        _ => None,
    };
    for &c in &codes {
        for id in 0..=255u8 {
            let a2 = ngfxe_testkit::synth::phoenix::wide(c, id).then_some(tokens::LenField::U16);
            assert!(
                a2.is_none() || b2(c, id).is_none(),
                "a B2 row over the header grammar's"
            );
            assert_eq!(
                tokens::len_field(c, id),
                a2.or(b2(c, id)),
                "container {c:#04X} token {id:#04X}"
            );
        }
    }
    assert_eq!(
        tokens::len_field(0xA6, 0xE5),
        None,
        "E5 in A6 is u8 (the header grammar)"
    );
    assert_eq!(
        tokens::container(0xA2).map(|c| c.payload),
        Some(tokens::Payload::Records)
    );
    assert_eq!(tokens::container(0x91), None);
}

#[test]
fn platform_tokens_fix_image_platforms() {
    assert_eq!(
        tokens::c2(b"DCT4\0").and_then(|t| t.platform),
        Some(ImagePlatform::Dct4)
    );
    assert_eq!(
        tokens::c2(b"TIKU BT2").and_then(|t| t.platform),
        Some(ImagePlatform::Dct4Tiku)
    );
    assert_eq!(
        tokens::c3(b"WD2 ALGORITHM\0").and_then(|t| t.platform),
        Some(ImagePlatform::Dct4Wd2)
    );
    assert_eq!(tokens::c3(b"MX/ORCA ALGORITHM").map(|t| t.platform), Some(None));
    assert_eq!(tokens::c3(b"NOT AN ALGORITHM"), None);
    let a2 = |t: &&tokens::PlatformToken| t.corpus == tokens::Corpus::A2;
    assert_eq!(
        tokens::C3.iter().filter(a2).map(|t| t.count).sum::<u32>(),
        8030,
        "the A2 token dictionary's C3 counts"
    );
    assert_eq!(
        tokens::C3.iter().filter(|t| !a2(t)).map(|t| t.count).sum::<u32>(),
        5793,
        "survey:bb5-packages: the B2 rows sum to the corpus's 5,793 files"
    );
}

#[test]
fn cipher_profiles_dispatch_on_c2_and_c3() {
    use ngfxe_fw_core::vocab::{CipherId, Endian};
    use ngfxe_fw_kb::ciphers;
    use ngfxe_fw_kb::ciphers::{KeySource, Oracle, ProfileStatus, RegionRole};

    let d = ciphers::serving(b"DCT4\0", b"DCT4 ALGORITHM\0").expect("the DCT4 MCU profile");
    assert_eq!(d.profile.id, CipherId::DCT4CRYPT);
    assert_eq!(d.profile.status, ProfileStatus::Verified);
    assert_eq!(d.profile.halfword, Endian::Big);
    assert_eq!((d.profile.flash_base, d.profile.crypt_start), (0x0100_0000, 0x84));
    assert_eq!(d.anchor_value, Some(0xFFFF));
    assert!(matches!(
        d.profile.key_sources.first(),
        Some(KeySource::Anchor {
            off: 0x84,
            redundancy: 4
        })
    ));
    assert_eq!(d.profile.roles, &[RegionRole::Mcu]);
    assert_eq!(
        d.profile.oracles.last(),
        Some(&Oracle::RoundTrip),
        "the round trip is the last oracle"
    );
    for c3 in ["DCT4 HITCHHIKER ALGORITHM", "MX/ORCA ALGORITHM", "DCT4 & BT ALGORITHM"] {
        assert_eq!(
            ciphers::serving(b"DCT4", c3.as_bytes()).map(|p| p.profile.id),
            Some(CipherId::DCT4CRYPT),
            "{c3}"
        );
    }
    let t = ciphers::serving(b"TIKU BT2", b"TIKU MON CSM").expect("the TIKU profile");
    assert_eq!(t.profile.id, CipherId::TIKU_MCU);
    assert_eq!(t.profile.status, ProfileStatus::Verified, "the TIKU cipher is verified");
    assert_eq!((t.profile.halfword, t.profile.crypt_start), (Endian::Little, 0x200));
    assert_eq!(
        t.profile.key_sources.first(),
        Some(&KeySource::WindowSum),
        "Nokia's own checksum first"
    );
    assert_eq!(t.profile.oracles.first(), Some(&Oracle::WindowSum));
    let w = ciphers::serving(b"WD2 BT2", b"WD2 ALGORITHM").expect("the WD2 profile");
    assert_eq!(w.profile.id, CipherId::TIKU_WD2_ISA);
    assert_eq!(w.profile.status, ProfileStatus::Verified);
    assert_eq!(w.profile.roles, &[RegionRole::IsaWindow]);
    assert!(
        !w.profile.oracles.contains(&Oracle::WindowSum),
        "a WD2 window stores no checksum"
    );
    assert_eq!(
        w.profile.oracles.first(),
        Some(&Oracle::RomDigest),
        "Nokia's ROM digests first: what makes a WD2 decrypt Supported"
    );
    // BB5 is signed plaintext: no profile; a pair across families is not served
    assert!(ciphers::serving(b"BB5", b"BB5 ALGORITHM").is_none());
    assert!(ciphers::serving(b"DCT4", b"TIKU ALGORITHM").is_none());
    // an unmapped C3 falls back by family, never by guess
    assert_eq!(
        ciphers::family_fallback(b"DCT4\0").map(|p| p.profile.id),
        Some(CipherId::DCT4CRYPT)
    );
    assert!(ciphers::family_fallback(b"BB5").is_none());
    // every C3 measured on the A2 files but BB5's is served by exactly one profile; a B2 file's is served by none
    for c3 in tokens::C3 {
        let n = ciphers::CIPHER_PROFILES
            .iter()
            .filter(|p| p.profile.c3.contains(&c3.value))
            .count();
        let served = c3.corpus == tokens::Corpus::A2 && c3.value != "BB5 ALGORITHM";
        assert_eq!(n, usize::from(served), "{}", c3.value);
    }
    assert_eq!(
        ciphers::profile(CipherId::TIKU_MCU).map(|p| p.profile.id),
        Some(CipherId::TIKU_MCU)
    );
}
