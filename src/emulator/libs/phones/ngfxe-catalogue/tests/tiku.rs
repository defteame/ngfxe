// SPDX-License-Identifier: MPL-2.0

//! **The `tiku` family at the catalogue's readers**: its products registered beside the `upp` family, as feature `tiku`
//! registers them, every board modelled by its family's capabilities. The 6230's image names its pairing, and the
//! resolver reaches the pairing's first board, as `--board` does; its 05.50 package names its build by key, and the
//! build's pins say what its die is made from; the face and the list's lines read its boards by their roles; its builds
//! are the catalogue's by id, and, being brought up, **none is offered in the support table**. The catalogue here is
//! the test's, whatever this build enables.

#![cfg(feature = "upp")] // the upp family beside it, whose lines come first

use ngfxe_catalogue::face::board_face;
use ngfxe_catalogue::held::{HELD_BACK, HeldBack, held_back};
use ngfxe_catalogue::support::table_of;
use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind, modelled};
use ngfxe_desc::{Board, BuildStatus, FamilyStatus, ImageRole, SwVersion};
use ngfxe_products_tiku::products::rh12;

#[path = "support/text.rs"]
mod text;

use text::list_lines;

/// The `upp` and `tiku` families side by side: the catalogue of a build with `tiku` on.
static WITH_TIKU: Catalogue = Catalogue {
    families: &[&ngfxe_products_upp::FAMILY, &ngfxe_products_tiku::FAMILY],
};

/// The `upp` family alone.
static WITH_UPP: Catalogue = Catalogue {
    families: &[&ngfxe_products_upp::FAMILY],
};

/// 05.50's key: the digest of its MCU image as plaintext.
const KEY_0550: &str = "1c72832b24ed1261cffabe9c5ef426d2f3a6486a273ccd771296173c4f88ba08";

/// The 6230's lines in a `--board list` over a catalogue that holds the family: the memory its roles say, and the
/// pairing whose default the first board is.
const LIST: &str = concat!(
    "  rh12-0660  Nokia 6230 (RH-12), HWID 0660\n",
    "             silicon tikuedge-v1.11, companion ueme\n",
    "             memory: NOR 16 MiB answering 00EC/22F8/001D, SDRAM 8192 KiB, NAND (adapter) 8 MiB\n",
    "             legal for: RH-12 (its default), every build (no minimum MCU SW is documented)\n",
);

/// Whether the support table over `catalogue` has a row for `b`, or why not.
fn support_today(catalogue: &Catalogue, b: &Board) -> Result<(), String> {
    let t = table_of(catalogue);
    if t.models.iter().flat_map(|m| &m.revisions).any(|r| r.board == b.id) {
        return Ok(());
    }
    let why = catalogue
        .modelled(b)
        .err()
        .unwrap_or_else(|| String::from("it runs, yet no model lists it"));
    Err(format!("no row: {why}"))
}

/// The 6230's boards resolve where the family is enabled, by `--board` and by the image's identity: the image names the
/// pairing, whose first board is that one. A catalogue without the family refuses them.
#[test]
fn the_6230_resolves_where_its_family_is_enabled() {
    let b = &rh12::RH12_0660;
    for board in [b, &rh12::RH12_0700, &rh12::RH12_0720] {
        assert_eq!(WITH_TIKU.modelled(board), Ok(()), "{}", board.id);
    }
    if !CATALOGUE.families.iter().any(|f| f.name == "tiku") {
        let why = modelled(b).expect_err("refused");
        assert!(
            why.starts_with("board rh12-0660 (Nokia 6230 (RH-12), HWID 0660) cannot run in this build"),
            "{why}"
        );
    }
    let r = WITH_TIKU
        .resolve(&FirmwareIdentity::default(), Some(b.id))
        .expect("by its id");
    assert_eq!(r.board.id, b.id);
    let image = FirmwareIdentity {
        product: Some("RH-12"),
        version: Some("5.50"),
        product_type: None,
        key: None,
    };
    let r = WITH_TIKU.resolve(&image, None).expect("by its image");
    assert_eq!(r.board.id, b.id);
}

/// **A 6230 package resolves to `rh12-v0550`'s board and recipe**: its MCU image as plaintext (what a factory
/// decrypts from the package) names the build by its key, and the version and the package's product type name the
/// same; the pairing that reads the package is the build's, its first board the one the build's pins lay its die on;
/// the pins name the package, its solid archive and the members the die is made from. The resolver, given all of it,
/// reaches that board.
#[test]
fn a_6230_package_resolves_to_its_build_s_board_and_recipe() {
    let keyed = WITH_TIKU.builds_keyed(KEY_0550);
    let ids: Vec<(&str, &str)> = keyed.iter().map(|(p, b)| (p.designator, b.id)).collect();
    assert_eq!(ids, [("RH-12", "rh12-v0550")]);
    let (p, build) = keyed[0];
    assert!(std::ptr::eq(
        WITH_TIKU
            .build_of("RH-12", "5.50")
            .map(|(_, b)| b)
            .expect("by its version"),
        build
    ));
    let pairing = p.pairing_of(build).expect("its pairing");
    let rule = pairing.package.expect("the pairing reads its packages");
    let pins = build.pins.expect("its pins");
    assert!(std::ptr::eq(pins.board, pairing.boards[0]));
    assert_eq!(pins.board.id, "rh12-0660");
    assert_eq!(
        (
            rule.procedure.0,
            pins.package.name,
            pins.container,
            pins.member(ImageRole::Mcu),
            pins.member(ImageRole::Ppm),
            pins.member(ImageRole::Ucp),
        ),
        (
            "dct4-tiku",
            "RH-12_dp_v_174.0_mcusw05.50.exe",
            Some("archive.dpc"),
            Some("rh12_28_11005.500"),
            Some("rh12_28_11005.50a"),
            Some("rh12_28_11005.50.ucp_a"),
        )
    );
    let package = FirmwareIdentity {
        product: Some("RH-12"),
        version: Some("5.50"),
        product_type: Some("RH-12"),
        key: Some(KEY_0550),
    };
    let r = WITH_TIKU.resolve(&package, None).expect("by its package");
    assert_eq!(r.board.id, rh12::RH12_0660.id);
}

/// Its builds by id: the catalogue's eleven, newest first, being brought up, 05.50 alone with its die pinned (the
/// factory's first boot's); its boards the product's.
#[test]
fn its_builds_are_the_catalogue_s_by_their_ids() {
    let (p, b) = WITH_TIKU.build("rh12-v0550").expect("the 6230's 05.50");
    assert_eq!(
        (p.designator, b.mcu_version()),
        ("RH-12", SwVersion::parse_major_minor("5.50"))
    );
    assert_eq!(p.builds.len(), 11);
    for b in p.builds {
        assert!(
            matches!(b.status, BuildStatus::Bringup { die, .. } if die.is_some() == (b.id == "rh12-v0550")),
            "{}",
            b.id
        );
        assert_eq!(WITH_TIKU.build(b.id).map(|(_, x)| x.id), Some(b.id));
    }
    for id in ["rh12-0660", "rh12-0700", "rh12-0720"] {
        assert_eq!(WITH_TIKU.product_of(id).map(|p| p.designator), Some("RH-12"), "{id}");
    }
}

/// With feature `tiku` on, the build's own catalogue holds the family after `upp` and resolves its boards; with it off,
/// the build registers none of it and knows no such board.
#[test]
fn the_feature_registers_the_family() {
    let held = CATALOGUE
        .families
        .iter()
        .any(|f| std::ptr::eq(*f, &ngfxe_products_tiku::FAMILY));
    assert_eq!(held, cfg!(feature = "tiku"));
    assert_eq!(CATALOGUE.build("rh12-v0550").is_some(), cfg!(feature = "tiku"));
    let r = CATALOGUE.resolve(&FirmwareIdentity::default(), Some("rh12-0660"));
    if cfg!(feature = "tiku") {
        assert!(r.is_ok());
        // right after `upp` (first without it), whatever family is registered after it
        let at = |name: &str| CATALOGUE.families.iter().position(|f| f.name == name);
        assert_eq!(at("tiku"), Some(at("upp").map_or(0, |u| u + 1)));
    } else {
        let e = r.expect_err("no such board");
        assert_eq!(e.kind, RefusalKind::NoSuchBoard, "{}", e.why);
    }
}

/// **A person is offered no phone that cannot run**: a family being brought up reaches no table, whatever the build's
/// features register. The table is what `gen ts` writes and the desktop's chooser lists, so this test is the only guard
/// between a board that resolves on a developer's command line and a page that offers it.
#[test]
fn a_family_being_brought_up_reaches_no_table() {
    assert_eq!(ngfxe_products_tiku::FAMILY.status, FamilyStatus::Bringup);
    let t = table_of(&WITH_TIKU);
    assert!(!t.models.is_empty(), "the family of record's");
    assert!(
        !t.models.iter().any(|m| m.product == "RH-12"
            || m.revisions.iter().any(|r| r.board.starts_with("rh12-"))
            || m.builds.iter().any(|b| b.build.starts_with("rh12-"))),
        "{:?}",
        t.models.iter().map(|m| &m.product).collect::<Vec<_>>()
    );
    assert_eq!(table_of(&WITH_TIKU), table_of(&WITH_UPP));
    // a board of the family modelled all the same: the row is kept off by the status alone
    assert_eq!(WITH_TIKU.modelled(&rh12::RH12_0660), Ok(()));
}

/// The readers read it by its roles: a face on each board (its display's 128 × 128 view, its key set's 29 keys in
/// order, the power key's and the plugs' functions, its connectors each with the plug key it goes by), its `--board
/// list` lines after the `upp` boards', and no support table row; the `upp` family's lines and rows are unchanged
/// beside it.
#[test]
fn the_readers_read_it_by_its_roles() {
    let b = &rh12::RH12_0660;
    for board in [&rh12::RH12_0660, &rh12::RH12_0700, &rh12::RH12_0720] {
        let face = board_face(&WITH_TIKU, board).expect("a face");
        assert_eq!((face.id, face.product, face.lcd), (board.id, "RH-12", [128, 128]));
        assert_eq!(
            face.keys,
            [
                "volup", "voldown", "left", "lsk", "1", "2", "3", "send", "up", "4", "5", "6", "end", "down", "7", "8",
                "9", "right", "rsk", "*", "0", "#", "select", "power", "charger", "headset", "hook", "simout", "usb",
            ]
        );
        let functions: Vec<(&str, &[ngfxe_catalogue::face::KeyFunction])> = face
            .keys
            .iter()
            .zip(&face.functions)
            .filter(|(_, f)| !f.is_empty())
            .map(|(k, f)| (*k, *f))
            .collect();
        use ngfxe_catalogue::face::KeyFunction as F;
        assert_eq!(
            functions,
            [
                ("power", &[F::Power][..]),
                ("charger", &[F::Charger][..]),
                ("headset", &[F::Headset][..]),
                ("hook", &[F::Hook][..]),
                ("simout", &[F::SimOut][..]),
                ("usb", &[F::UsbCable][..]),
            ]
        );
        let plugs: Vec<&str> = (face.keys.iter().zip(&face.plugs))
            .filter(|(_, p)| **p)
            .map(|(k, _)| *k)
            .collect();
        assert_eq!(plugs, ["charger", "headset", "simout", "usb"]);
        assert_eq!(ngfxe_catalogue::connectors::check(board), Vec::<String>::new());
    }
    let list = WITH_TIKU.board_list();
    assert_eq!(list_lines(&list, b.id), Some(LIST));
    for other in [&rh12::RH12_0700, &rh12::RH12_0720] {
        let lines = list_lines(&list, other.id).expect("its lines");
        assert!(
            lines.ends_with("legal for: RH-12, every build (no minimum MCU SW is documented)\n"),
            "{lines}"
        );
    }
    // the lines of record are the upp family's, whatever else this build registers
    let ours = WITH_UPP.board_list();
    assert!(list.starts_with(&ours), "the family changes no line of record");
    assert_eq!(
        support_today(&WITH_TIKU, b),
        Err(String::from("no row: it runs, yet no model lists it")),
        "a family being brought up offers nothing"
    );
    assert_eq!(table_of(&WITH_TIKU), table_of(&WITH_UPP));
}

/// **A node's media, as a list**, read off its parts by their roles (`ngfxe_desc::media::of`): every `upp` board's node
/// holds its NOR alone; the 6230's its NOR and its NAND behind the adapter, in that order, each with where its contents
/// come from. The card's socket is not part of the node: its slot (`rh12::MMC`, `tiku.mmc`) is the family's alone.
#[test]
fn a_node_s_media_are_its_parts_by_their_roles() {
    use ngfxe_desc::MediaSource;
    use ngfxe_desc::media::{self, MediaKind};
    let media_of = |b: &'static Board| -> Vec<(String, MediaSource)> {
        b.nodes
            .iter()
            .flat_map(|n| media::of(n).map(move |m| (format!("{}.{}", n.id, m.name), m.source)))
            .collect()
    };
    for b in WITH_UPP.boards() {
        assert_eq!(
            media_of(b),
            [(String::from("upp.nor"), MediaSource::Build(ImageRole::Mcu))],
            "{}",
            b.id
        );
    }
    for b in [&rh12::RH12_0660, &rh12::RH12_0700, &rh12::RH12_0720] {
        assert_eq!(
            media_of(b),
            [
                (String::from("tiku.nor"), MediaSource::Build(ImageRole::Mcu)),
                (String::from("tiku.nand"), MediaSource::Laid),
            ],
            "{}",
            b.id
        );
    }
    assert!(matches!(rh12::MMC.kind, MediaKind::Card { .. }));
    assert_eq!(
        (rh12::MMC.node.id, rh12::MMC.name, rh12::MMC.source),
        ("tiku", "mmc", MediaSource::Handset)
    );
}

/// The models a build without the family names (`ngfxe_catalogue::held`) hold the families' own: every product of every
/// family in bring-up, by its designator and its marketing name, in order (the others' beside them: `tests/held.rs`).
#[test]
fn the_models_a_build_may_leave_out_are_those_of_the_families_in_bring_up() {
    let want: Vec<HeldBack> = WITH_TIKU
        .families
        .iter()
        .filter(|f| f.status == FamilyStatus::Bringup)
        .flat_map(|f| f.products.iter().map(move |p| (f.name, p)))
        .map(|(family, p)| HeldBack {
            product: p.designator,
            model: p.model_name(),
            family,
            image_bytes: ngfxe_catalogue::media::flash_dies(p.boards[0])
                .expect("its dies")
                .iter()
                .map(|d| u64::from(d.bytes))
                .sum(),
        })
        .collect();
    let named: Vec<HeldBack> = HELD_BACK.iter().filter(|h| want.contains(h)).copied().collect();
    assert_eq!(named, want);
    assert_eq!(held_back("RH-12").map(|h| h.model), Some("Nokia 6230"));
    assert_eq!(held_back("RH-20"), None);
}
