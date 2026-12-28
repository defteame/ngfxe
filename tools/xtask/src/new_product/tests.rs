// SPDX-License-Identifier: MPL-2.0

use super::{
    Folder, FolderBuild, NewBuild, Skeleton, board_ids, connector_ids, die_id, group, modelled_words, new_builds,
    parse, pinned_rows, with_builds,
};
use crate::util::report::Report;

fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| (*s).to_owned()).collect()
}

/// The phone7's folder as the catalog states it (`dct4/phone7-xx4jx`), shortened to two builds.
fn xx4jx() -> Folder {
    Folder {
        path: "dct4/phone7-xx4jx".into(),
        designator: "XX-4JX".into(),
        names: vec!["phone7".into()],
        family: "upp".into(),
        generation: "dct4".into(),
        nodes: vec!["upp".into()],
        radio: vec!["gsm".into()],
        main_asic: vec!["UPP8M v2.2".into(), "UPP8M v2.6".into()],
        pmic: vec!["UEMK v4.4".into()],
        scope: "in".into(),
        labels: vec!["DCT-4".into()],
        hwids: vec!["9040".into(), "9455".into(), "9465".into()],
        connector: vec!["Pop-Port (\"Tomahawk\") system connector + charging plug socket".into()],
        builds: vec![
            FolderBuild {
                key: "bf89ecae34ee7a77b5adae67f4996e9355d0f722416491f21bb9961d2149e2ff".into(),
                version: Some("5.30".into()),
                dsp: vec![("dsp".into(), 524_028, "a6b4".repeat(16))],
            },
            FolderBuild {
                key: "c5645aff4e7e95594cd8fd7fb27bc63c4efea29342390e198d42aec09e57e78f".into(),
                version: Some("5.41".into()),
                dsp: vec![("dsp".into(), 524_028, "b38d".repeat(16))],
            },
        ],
        ..Folder::default()
    }
}

#[test]
fn the_command_line() {
    let a = parse(&args(&["XX-4JX", "--build", "5.41", "--no-gen"])).expect("parses");
    assert_eq!(a.designator, "XX-4JX");
    assert_eq!(a.builds, ["5.41"]);
    assert!(a.no_gen && !a.pin);
    let t = parse(&args(&["XX-6X", "--parent", "XX-6"])).expect("parses");
    assert_eq!(t.parent.as_deref(), Some("XX-6"));
    assert!(parse(&args(&[])).is_err());
    assert!(parse(&args(&["A-1", "B-2"])).is_err());
    assert!(parse(&args(&["A-1", "--repin"])).is_err());
    assert!(parse(&args(&["A-1", "--bogus"])).is_err());
}

/// The connectors' ids a folder's `parts.connector` cell names, as the catalog's cells spell them.
#[test]
fn the_connectors_a_folder_names() {
    let ids = |cell: &str| connector_ids(&[cell.to_owned()]);
    assert_eq!(
        ids("Pop-Port system connector (charging, ACI, FBUS, Vout 2.78 V/70 mA) + charging plug socket"),
        ["charger-jack", "pop-port", "sim"]
    );
    assert_eq!(
        ids("Pop-Port 14-pole system connector (\"Tomahawk\" on the schematic)"),
        ["pop-port", "sim"]
    );
    assert_eq!(
        ids("Pop-Port system connector 14-pole (ACI, power out, FBUS; no MBUS) + DCT charger plug"),
        ["charger-jack", "pop-port", "sim"]
    );
    assert_eq!(ids("charger plug + headset connector"), ["charger-jack", "sim"]);
    assert_eq!(connector_ids(&[]), ["sim"]);
}

/// A die's id from the catalog's text (the `SiliconRev` ids of `ngfxe-parts`).
#[test]
fn a_die_s_id() {
    assert_eq!(die_id("UPP8M V2.2, marking F751986B C035, UBGA144"), "upp8m-v2.2");
    assert_eq!(die_id("UPP8M v3.01B2"), "upp8m-v3.01b2");
    assert_eq!(die_id("UPP2M v2"), "upp2m-v2");
}

/// A HWID board's id is the revision key `<slug>-<HWID>`; a product whose folder names no
/// HWID takes `<slug>-r1`.
#[test]
fn board_ids_are_revision_keys() {
    assert_eq!(
        board_ids("XX-4JX", &["1040".into(), "1455".into(), "1465".into()]),
        ["xx4jx-1040", "xx4jx-1455", "xx4jx-1465"]
    );
    assert_eq!(
        board_ids("XX-6", &["1001".into(), "1002".into(), "1005".into(), "1006".into()]),
        ["xx6-1001", "xx6-1002", "xx6-1005", "xx6-1006"]
    );
    assert_eq!(board_ids("XX-4J", &[]), ["xx4j-r1"]);
}

#[test]
fn a_build_named_by_its_version() {
    let f = xx4jx();
    let b = new_builds(&f, &["5.41".into()], &[]).expect("one build");
    assert_eq!(
        b,
        [NewBuild {
            id: "xx4jx-v0541".into(),
            version: ngfxe_desc::SwVersion::MajorMinor { major: 5, minor: 41 },
            key: f.builds[1].key.clone(),
            dsp: f.builds[1].dsp.clone(),
        }]
    );
    assert!(new_builds(&f, &["4.22".into()], &[]).is_err(), "no such build");
    let mut twice = xx4jx();
    twice.builds[0].version = Some("5.41".into());
    assert!(
        new_builds(&twice, &["5.41".into()], &[]).is_err(),
        "two builds of one version"
    );
    // a build the product lists already is refused; one of a version a listed build spells takes the collision
    // rule's id (`-p<8 hex>` of its key)
    let listed = vec![(Some("0541".to_owned()), f.builds[1].key.clone())];
    assert!(new_builds(&f, &["5.41".into()], &listed).is_err(), "listed already");
    let other = vec![(Some("0541".to_owned()), "ab".repeat(32))];
    let b = new_builds(&f, &["5.41".into()], &other).expect("a second build of 5.41");
    assert_eq!(b[0].id, "xx4jx-v0541-pc5645aff");
}

/// The skeleton states the folder's facts and nothing else: no board, no
/// variant, no build, the pairing's DSP rule `All(Lle)` and its landmark set by key alone.
#[test]
fn the_skeleton() {
    let f = xx4jx();
    let sk = Skeleton {
        folder: &f,
        parent: None,
        synthetic: false,
    };
    let text = sk.mod_rs();
    for want in [
        "pub mod content;",
        "designator: \"XX-4JX\",",
        "names: &[\"Nokia phone7\"],",
        "label: Fact::c(
        \"DCT-4\",
        \"the product catalog, its folder dct4/phone7-xx4jx, identity.label",
        "parent: None,",
        "boards: &[],",
        "landmarks: Some(SetKey(\"dct4\")),",
        "landmarks_path: None,",
        "dsp: DspDefaults::All(DspImpl::Lle),",
        "builds: &[],",
        "radio: Fact::d(\n        &[RadioSystem::Gsm],",
        "abilities: Abilities::unread(\"not read yet\"),",
        "`xx4jx-9040`, `xx4jx-9455`, `xx4jx-9465`",
        "connectors (`charger-jack`, `pop-port`, `sim`: the ids its",
    ] {
        assert!(text.contains(want), "{want}\n---\n{text}");
    }
    assert!(text.starts_with("// SPDX-License-Identifier: MPL-2.0\n\n//! XX-4JX (Nokia phone7): the skeleton"));
    assert!(sk.content_rs().contains("None is verified yet."));
    // what this build models of the folder is the tool's report, never the module's docs, where it would date
    assert!(!modelled_words(&f).is_empty());
    assert!(!text.contains("What this build models"), "{text}");
}

/// `--build`: a build added to a product that has its boards, `Unverified`, its identity and
/// its DSP program the catalog's row, listed last; its names spelled as the file imports them.
#[test]
fn a_build_added() {
    let f = xx4jx();
    let b = new_builds(&f, &["5.41".into()], &[]).expect("one build");
    let sk = Skeleton {
        folder: &f,
        parent: None,
        synthetic: false,
    };
    // the skeleton imports none of a build's names: each by its path
    let text = with_builds(&sk.mod_rs(), &f, &b).expect("added");
    for want in [
        "pub static V0541: ngfxe_desc::Build = ngfxe_desc::Build {",
        "id: \"xx4jx-v0541\",",
        "kind: ngfxe_desc::BuildKind::Retail,",
        "identity: ngfxe_desc::BuildIdentity::Images(&[ngfxe_desc::ImageVersion::mcu(\"XX-4JX\", 5, 41)]),",
        "status: ngfxe_desc::BuildStatus::Unverified,",
        "crate::shared::dsp::program(\"b38db38d",
        ", 524_028)",
        "    builds: &[&V0541],",
    ] {
        assert!(text.contains(want), "{want}\n---\n{text}");
    }
    // the build's static before the product's docs
    assert!(text.find("pub static V0541").unwrap() < text.find("/// XX-4JX (Nokia phone7).").unwrap());
    // a file that imports them: by their names; a second build listed after the first
    let src = "use ngfxe_desc::{Build, BuildIdentity, BuildKind, BuildStatus, Ev, ImageVersion, Product};\n\nuse \
                   crate::shared;\nuse crate::shared::builds::{self, Verified};\n\n/// X.\npub static PRODUCT: Product = \
                   Product {\n    designator: \"XX-4JX\",\n    builds: &[&V0530],\n};\n";
    let text = with_builds(src, &f, &b).expect("added");
    assert!(text.contains("pub static V0541: Build = Build {"), "{text}");
    assert!(
        text.contains("identity: BuildIdentity::Images(&[ImageVersion::mcu("),
        "{text}"
    );
    assert!(
        text.contains("shared::dsp::program(") && !text.contains("crate::shared::dsp"),
        "{text}"
    );
    assert!(text.contains("    builds: &[&V0530, &V0541],"), "{text}");
    // a file that imports `shared` alone (the boards' file): through it, never by the crate's path
    let src = "use ngfxe_desc::{Ev, Product};\n\nuse crate::shared;\n\n/// X.\npub static PRODUCT: Product = Product \
                   {\n    designator: \"XX-4JX\",\n    builds: &[],\n};\n";
    let text = with_builds(src, &f, &b).expect("added");
    assert!(
        text.contains("identity: ngfxe_desc::BuildIdentity::Images(&[ngfxe_desc::ImageVersion::mcu(")
            && !text.contains("crate::shared::"),
        "{text}"
    );
}

/// `--build` in the dotted form a WD2 core's `sw.txt` spells: the folder's row of that spelling, a China build (`ch`)
/// another; the id the version whole, the static its dots as `_`, the identity the dotted form's literal.
#[test]
fn a_build_named_by_its_dotted_version() {
    let f = Folder {
        path: "dct4/phone9-xx51".into(),
        designator: "XX-51".into(),
        names: vec!["phone9".into()],
        family: "wd2".into(),
        nodes: vec!["wd2".into()],
        builds: vec![
            FolderBuild {
                key: "77".repeat(32),
                version: Some("4.0421.4".into()),
                dsp: vec![("dsp".into(), 454_624, "5e8a".repeat(16))],
            },
            FolderBuild {
                key: "4c".repeat(32),
                version: Some("4.0421.4ch".into()),
                dsp: vec![("dsp".into(), 454_624, "5e8a".repeat(16))],
            },
            FolderBuild {
                key: "4d".repeat(32),
                version: Some("4.09.1".into()),
                dsp: Vec::new(),
            },
        ],
        ..xx4jx()
    };
    let b = new_builds(&f, &["4.0421.4".into()], &[]).expect("one build");
    let want = ngfxe_desc::SwVersion::Dotted {
        major: 4,
        build: 421,
        patch: 4,
        china: false,
    };
    assert_eq!(
        (b[0].id.as_str(), b[0].version, b[0].key.as_str()),
        ("xx51-v4.0421.4", want, f.builds[0].key.as_str())
    );
    let ch = new_builds(&f, &["4.0421.4ch".into()], &[]).expect("the China build");
    let short = new_builds(&f, &["4.09.1".into()], &[]).expect("the short version");
    assert_eq!(short[0].id, "xx51-v4.09.1");
    assert!(
        super::build_text(&f, &short[0], "")
            .contains("SwVersion::ShortDotted { major: 4, minor: 9, patch: 1, padded: false }")
    );
    assert_eq!(
        (ch[0].id.as_str(), ch[0].key.as_str()),
        ("xx51-v4.0421.4ch", f.builds[1].key.as_str())
    );
    assert!(new_builds(&f, &["4.0421.4ab".into()], &[]).is_err(), "neither form");
    assert!(
        new_builds(&f, &["4.0421".into()], &[]).is_err(),
        "an `MM.mm` version the folder lists no build of"
    );
    let sk = Skeleton {
        folder: &f,
        parent: None,
        synthetic: false,
    };
    let text = with_builds(&sk.mod_rs(), &f, &b).expect("added");
    for want in [
        "pub static V4_0421_4: ngfxe_desc::Build = ngfxe_desc::Build {",
        "id: \"xx51-v4.0421.4\",",
        "title: \"phone9 XX-51, MCU 4.0421.4\",",
        "ngfxe_desc::ImageVersion { role: ImageRole::Mcu, designator: \"XX-51\", version: \
         ngfxe_desc::SwVersion::Dotted { major: 4, build: 421, patch: 4, china: false } }",
        "    builds: &[&V4_0421_4],",
    ] {
        assert!(text.contains(want), "{want}\n---\n{text}");
    }
}

/// `--parent`: the twin shares its parent's builds — `parent`, no build, its pairing
/// accepting the images the parent spells.
#[test]
fn a_twin() {
    let f = Folder {
        path: "dct4/phone5-xx6x".into(),
        designator: "XX-6X".into(),
        names: vec!["phone5".into()],
        ..xx4jx()
    };
    let sk = Skeleton {
        folder: &f,
        parent: Some("XX-6"),
        synthetic: false,
    };
    let text = sk.mod_rs();
    assert!(text.contains("parent: Some(&super::xx6::PRODUCT),"), "{text}");
    assert!(text.contains("designator: \"XX-6X\",\n    names"), "{text}");
    assert!(
        text.contains("role: ImageRole::Mcu,\n            designator: \"XX-6\","),
        "{text}"
    );
    assert!(text.contains("builds: &[],"), "{text}");
    assert!(text.contains("**A twin of XX-6**"), "{text}");
}

/// `--pin`: a new board's row is added, an equal one kept, one that differs refused
/// unless `--repin` names the move; comments and other rows stay.
#[test]
fn pins() {
    let old = "# a comment\nxx7-1\t0000000000000001\nxx7-2\t0000000000000002\n";
    let mut r = Report::new("t");
    let got = pinned_rows(old, [("xx7-1", 1), ("xx7-3", 0xab)].into_iter(), false, &mut r);
    assert!(r.failures.is_empty());
    assert_eq!(
        got,
        "# a comment\nxx7-1\t0000000000000001\nxx7-2\t0000000000000002\nxx7-3\t00000000000000ab\n"
    );
    let mut r = Report::new("t");
    let refused = pinned_rows(old, [("xx7-2", 3)].into_iter(), false, &mut r);
    assert_eq!(refused, old);
    assert!(r.failures[0].contains("xx7-2: pinned 0000000000000002, and its digest is 0000000000000003"));
    let mut r = Report::new("t");
    let moved = pinned_rows(old, [("xx7-2", 3)].into_iter(), true, &mut r);
    assert!(r.failures.is_empty());
    assert_eq!(moved, "# a comment\nxx7-1\t0000000000000001\nxx7-2\t0000000000000003\n");
}

#[test]
fn long_literals_are_grouped() {
    assert_eq!(group(524_028), "524_028");
    assert_eq!(group(589_564), "589_564");
    assert_eq!(group(4096), "4096");
    assert_eq!(group(29_044_240), "29_044_240");
}
