// SPDX-License-Identifier: MPL-2.0

//! The `wd2` family at the catalogue's readers: its product registered beside the `upp` family, as feature `wd2`
//! registers it, its board modelled by its family's capabilities. The 7610's image names its pairing, and the resolver
//! reaches the pairing's first board, as `--board` does; the launch build's core names the build by its key, and the
//! build's pins say what its die is made from; being brought up, it is offered in no support table. The catalogue
//! here is the test's, whatever this build enables. The machine is the assembly's (`ngfxe-assembly`'s build module).

#![cfg(feature = "upp")] // the upp family beside it, whose lines come first

use ngfxe_catalogue::support::table_of;
use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind};
use ngfxe_desc::{BuildStatus, FamilyStatus, ImageRole, MediaSource, SwVersion};
use ngfxe_products_wd2::products::{nhl10, rh51};

/// The `upp` and `wd2` families side by side: the catalogue of a build with `wd2` on.
static WITH_WD2: Catalogue = Catalogue {
    families: &[&ngfxe_products_upp::FAMILY, &ngfxe_products_wd2::FAMILY],
};

/// The `upp` family alone.
static WITH_UPP: Catalogue = Catalogue {
    families: &[&ngfxe_products_upp::FAMILY],
};

/// V 4.0421.4's key: the digest of its core's image as plaintext (the product catalog's key of the build).
const KEY_4_0421_4: &str = "77f655a15db6f4f3c3c36e56ac370f25a35790d56c1e2e02c77a3260d14e17b1";

#[test]
fn the_short_version_and_the_global_core_resolve_to_the_four_die_board() {
    let b = &nhl10::NHL10_8414;
    assert_eq!(WITH_WD2.modelled(b), Ok(()));
    let pins = nhl10::V5_53_0.pins.expect("the EUR packages");
    assert_eq!(pins.member(ImageRole::Mcu), Some("NHL105530.C1"));
    assert_eq!(pins.member(ImageRole::Ppm), Some("NHL105530.02"));
    // the core's package has no variant for Europe: the variant's own is pinned beside it
    let packages: Vec<&str> = pins.packages().map(|f| f.name).collect();
    assert_eq!(
        packages,
        [
            "NHL-10_dp_EUR_v_5_0_MCUSW5_53_0.exe",
            "NHL-10_dp_EUR_v_5_06_MCUSW5_53_0.exe"
        ]
    );
    assert!(matches!(
        nhl10::V5_53_0.status,
        BuildStatus::Bringup { die: Some(_), .. }
    ));
    assert_eq!(pins.board.id, b.id);
    for key in [None, Some(pins.mcu.unwrap().sha256)] {
        let image = FirmwareIdentity {
            product: Some("NHL-10"),
            version: Some("5.53.0"),
            product_type: None,
            key,
        };
        let r = WITH_WD2.resolve(&image, None).unwrap();
        assert_eq!(
            (r.board.id, r.build.map(|x| x.id)),
            ("nhl10-8414", Some("nhl10-v5.53.0"))
        );
        let card = ngfxe_catalogue::card::card(&r).unwrap();
        assert_eq!((card.flash_base, card.flash_bytes), (0, 8 << 20));
        assert_eq!(card.panels, ["4850343"]);
    }
    assert!(WITH_UPP.build_of("NHL-10", "5.53.0").is_none());
    assert!(WITH_WD2.build_of("NHL-10", "5.0053.0").is_none());
    assert_eq!(ngfxe_catalogue::connectors::check(b), Vec::<String>::new());
    assert_eq!(ngfxe_catalogue::lights::check(b), Vec::<String>::new());
}

/// The 7610's board resolves where the family is enabled, by `--board` and by the image's identity (its designator,
/// its version in the dotted form and its key): the image names the pairing, whose first board is that one. A
/// catalogue without the family knows no such board.
#[test]
fn the_7610_resolves_where_its_family_is_enabled() {
    let b = &rh51::RH51_R1;
    assert_eq!(WITH_WD2.modelled(b), Ok(()));
    let r = WITH_WD2
        .resolve(&FirmwareIdentity::default(), Some(b.id))
        .expect("by its id");
    assert_eq!(r.board.id, b.id);
    let image = FirmwareIdentity {
        product: Some("RH-51"),
        version: Some("4.0421.4"),
        product_type: None,
        key: Some(KEY_4_0421_4),
    };
    let r = WITH_WD2.resolve(&image, None).expect("by its image");
    assert_eq!((r.board.id, r.paired), (b.id, true));
    assert_eq!(r.build.map(|x| x.id), Some("rh51-v4.0421.4"));
    let e = WITH_UPP
        .resolve(&FirmwareIdentity::default(), Some(b.id))
        .expect_err("no such board");
    assert_eq!(e.kind, RefusalKind::NoSuchBoard, "{}", e.why);
}

/// A version in the dotted form names its build as an `MM.mm` one does (`Catalogue::build_of`, and the resolver's
/// build for an image that gives no key): `4.0421.4` as `sw.txt` spells it, never the China build of the same numbers
/// (`4.0421.4ch`, a line of its own, which no product lists yet). A spelling neither form reads names no version.
#[test]
fn a_dotted_version_names_its_build() {
    use ngfxe_catalogue::catalogue::version_spelled;
    assert_eq!(version_spelled("4.0421.4"), SwVersion::parse_dotted("4.0421.4"));
    assert_eq!(version_spelled("a4.08"), SwVersion::parse_major_minor("a4.08"));
    assert_eq!(
        version_spelled("4.0421"),
        SwVersion::parse_major_minor("4.0421"),
        "an `MM.mm` spelling"
    );
    assert_eq!(version_spelled("4.0421.4ab"), None, "neither form");
    let (p, b) = WITH_WD2.build_of("RH-51", "4.0421.4").expect("by its version");
    assert_eq!((p.designator, b.id), ("RH-51", "rh51-v4.0421.4"));
    assert_eq!(WITH_WD2.build_of("RH-51", "4.0421.4ch").map(|(_, b)| b.id), None);
    assert_eq!(WITH_UPP.build_of("RH-51", "4.0421.4").map(|(_, b)| b.id), None);
    let image = FirmwareIdentity {
        product: Some("RH-51"),
        version: Some("4.0421.4"),
        product_type: None,
        key: None,
    };
    let r = WITH_WD2.resolve(&image, None).expect("by its version");
    assert_eq!((r.board.id, r.build.map(|x| x.id)), ("rh51-r1", Some("rh51-v4.0421.4")));
}

/// The launch build's core names `rh51-v4.0421.4`, by its key: the build is being brought up with the die its
/// procedure makes pinned, its version is the dotted form's, the pairing that reads its installer is the build's,
/// and that pairing's first board is the one the pins lay its die on; the pins name the installer and the two members
/// the die is made from, the core and the variant `.02`, Euro-A's.
#[test]
fn the_launch_build_s_core_names_its_build_and_recipe() {
    let keyed = WITH_WD2.builds_keyed(KEY_4_0421_4);
    let ids: Vec<(&str, &str)> = keyed.iter().map(|(p, b)| (p.designator, b.id)).collect();
    assert_eq!(ids, [("RH-51", "rh51-v4.0421.4")]);
    let (p, build) = keyed[0];
    assert_eq!(build.mcu_version(), SwVersion::parse_dotted("4.0421.4"));
    assert!(matches!(build.status, BuildStatus::Bringup { die: Some(_), .. }));
    assert_eq!(WITH_WD2.build(build.id).map(|(_, x)| x.id), Some(build.id));
    let pairing = p.pairing_of(build).expect("its pairing");
    let rule = pairing.package.expect("the pairing reads its packages");
    let pins = build.pins.expect("its pins");
    assert!(std::ptr::eq(pins.board, pairing.boards[0]));
    assert_eq!(
        (
            rule.procedure.0,
            pins.package.name,
            pins.container,
            pins.member(ImageRole::Mcu),
            pins.member(ImageRole::Ppm),
        ),
        (
            "dct4-wd2",
            "RH-51_dp_EA_v_1_0_MCU4_0421_4-Jun03-115058.exe",
            None,
            Some("RH51_52PE404214.C1"),
            Some("RH51PE404214.02"),
        )
    );
}

/// With feature `wd2` on, the build's own catalogue holds the family after `upp` and `tiku` and resolves its board;
/// with it off, the build registers none of it and knows no such board.
#[test]
fn the_feature_registers_the_family() {
    let held = CATALOGUE
        .families
        .iter()
        .any(|f| std::ptr::eq(*f, &ngfxe_products_wd2::FAMILY));
    assert_eq!(held, cfg!(feature = "wd2"));
    assert_eq!(CATALOGUE.build("rh51-v4.0421.4").is_some(), cfg!(feature = "wd2"));
    let r = CATALOGUE.resolve(&FirmwareIdentity::default(), Some(rh51::RH51_R1.id));
    if cfg!(feature = "wd2") {
        assert!(r.is_ok());
        let before = CATALOGUE.families.iter().map(|f| f.name).take_while(|n| *n != "wd2");
        assert!(before.clone().all(|n| matches!(n, "upp" | "tiku")) && before.count() >= 1);
    } else {
        let e = r.expect_err("no such board");
        assert_eq!(e.kind, RefusalKind::NoSuchBoard, "{}", e.why);
    }
}

/// A person is offered no phone that cannot run: the family, being brought up, reaches no table whatever the
/// build's features register, though its board is modelled: the row is kept off by the status alone.
#[test]
fn a_family_being_brought_up_reaches_no_table() {
    assert_eq!(ngfxe_products_wd2::FAMILY.status, FamilyStatus::Bringup);
    let t = table_of(&WITH_WD2);
    assert!(!t.models.is_empty(), "the family of record's");
    assert!(
        !t.models.iter().any(|m| m.product == "RH-51"
            || m.revisions.iter().any(|r| r.board.starts_with("rh51-"))
            || m.builds.iter().any(|b| b.build.starts_with("rh51-"))),
        "{:?}",
        t.models.iter().map(|m| &m.product).collect::<Vec<_>>()
    );
    assert_eq!(table_of(&WITH_WD2), table_of(&WITH_UPP));
    assert_eq!(WITH_WD2.modelled(&nhl10::NHL10_8414), Ok(()));
    assert_eq!(WITH_WD2.modelled(&rh51::RH51_R1), Ok(()));
}

/// Its node's media, as a list, read off its parts by their roles (`ngfxe_desc::media::of`): the NOR alone, laid
/// from the build's core; the card's socket is not part of the node: its slot (`rh51::MMC`, `wd2.mmc`) is the
/// family's own.
#[test]
fn its_node_s_media_are_its_parts_by_their_roles() {
    use ngfxe_desc::media::{self, MediaKind};
    let media: Vec<(String, MediaSource)> = rh51::RH51_R1
        .nodes
        .iter()
        .flat_map(|n| media::of(n).map(move |m| (format!("{}.{}", n.id, m.name), m.source)))
        .collect();
    assert_eq!(media, [(String::from("wd2.nor"), MediaSource::Build(ImageRole::Mcu))]);
    assert!(matches!(rh51::MMC.kind, MediaKind::Card { .. }));
    assert_eq!(
        (rh51::MMC.node.id, rh51::MMC.name, rh51::MMC.source),
        ("wd2", "mmc", MediaSource::Handset)
    );
}

/// Its card, as a launcher and an opener read it: its first NOR die at flash 0, where its images are linked, and its
/// one display module.
#[test]
fn its_card_has_its_first_die_and_its_display() {
    let r = WITH_WD2
        .resolve(&FirmwareIdentity::default(), Some(rh51::RH51_R1.id))
        .expect("by its id");
    let c = ngfxe_catalogue::card::card(&r).expect("its card");
    assert_eq!(
        (c.board_id, c.flash_base, c.flash_bytes),
        (rh51::RH51_R1.id, 0, 16 << 20)
    );
    assert_eq!(c.panels, ["4850831"]);
}

/// Its connectors keep the catalogue's rules whatever this build enables, under every phone's ids, each taking the plug
/// its key carries.
#[test]
fn its_connectors_keep_the_rules() {
    use ngfxe_catalogue::connectors::{check, plug_of};
    let b = &rh51::RH51_R1;
    assert_eq!(check(b), Vec::<String>::new());
    let ids: Vec<&str> = b.connectors.iter().map(|c| c.id).collect();
    assert_eq!(ids, ["charger-jack", "pop-port", "sim"]);
    for (connector, accessory, key) in [
        ("charger-jack", "charger", "charger"),
        ("pop-port", "headset", "headset"),
        ("sim", "sim-card", "simout"),
    ] {
        let (_, i) = plug_of(b, connector, accessory).expect("a plug");
        assert_eq!(b.keys.keys[i].name, key);
    }
}

/// Its lights keep the catalogue's rules whatever this build enables: its node's own list, the display's and the
/// keypad's, each on the output its power chip's setup routes to it.
#[test]
fn its_lights_keep_the_rules() {
    use ngfxe_desc::light::{LightKind, board_lights};
    let b = &rh51::RH51_R1;
    assert_eq!(ngfxe_catalogue::lights::check(b), Vec::<String>::new());
    let lights: Vec<(&str, LightKind)> = board_lights(b).map(|l| (l.id, l.kind)).collect();
    assert_eq!(lights, [("display", LightKind::Display), ("keypad", LightKind::Keypad)]);
    let routed = b.ui_node.companion().and_then(|c| c.setup.light_routing());
    assert!(routed.is_some(), "its power chip's setup routes them");
}
