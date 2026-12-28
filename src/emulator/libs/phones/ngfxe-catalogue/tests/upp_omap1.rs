// SPDX-License-Identifier: MPL-2.0

//! The `upp-omap1` family at the catalogue's readers: its product registered beside the `upp` family, as feature
//! `upp-omap1` registers it. Its board has two nodes, and no crate models one of them: the board is refused where every
//! node has to run, and the 9500's own image, whose pairing declares the application engine absent, reaches it. Being
//! brought up, it is offered in no support table. The catalogue here is the test's, whatever this build enables. The
//! machine is the session's (`ngfxe-emu-session/tests/modem_alone.rs`).

#![cfg(feature = "upp")] // the upp family beside it, whose lines come first

use ngfxe_catalogue::face::board_face;
use ngfxe_catalogue::support::table_of;
use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind};
use ngfxe_desc::{DspImpl, FamilyStatus, ImageRole, KeyFunction, MediaSource};
use ngfxe_products_upp_omap1::products::ra2;

#[path = "support/text.rs"]
mod text;

use text::{list_lines, told};

/// The `upp` and `upp-omap1` families side by side: the catalogue of a build with `upp-omap1` on.
static WITH_UPP_OMAP1: Catalogue = Catalogue {
    families: &[&ngfxe_products_upp::FAMILY, &ngfxe_products_upp_omap1::FAMILY],
};

/// The `upp` family alone.
static WITH_UPP: Catalogue = Catalogue {
    families: &[&ngfxe_products_upp::FAMILY],
};

/// The modem image's identity: its designator and its version, which no registered build has.
fn modem_image() -> FirmwareIdentity<'static> {
    told("RA-2", "4.55.01", None, None)
}

/// The 9500's modem image names its pairing, whose board is modelled without the application engine: the modem's node
/// runs. A catalogue without the family models no such phone.
#[test]
fn the_9500_s_modem_image_reaches_its_board_without_the_application_engine() {
    for board in [None, Some("ra2-r1")] {
        let r = WITH_UPP_OMAP1.resolve(&modem_image(), board).expect("by its image");
        assert_eq!((r.board.id, r.paired, r.build.map(|b| b.id)), ("ra2-r1", true, None));
        assert_eq!(r.pairing.map(|p| p.absent), Some(["ape"].as_slice()), "{board:?}");
        assert_eq!(r.board.step_node.id, "cmt");
    }
    let e = WITH_UPP.resolve(&modem_image(), None).expect_err("no such product");
    assert_eq!(e.kind, RefusalKind::NoPairing, "{}", e.why);
}

/// Its card, as a launcher and an opener read it from the image: the modem's die where its images are linked, and no
/// display, which is the absent application engine's.
#[test]
fn its_card_is_the_modem_s() {
    let r = WITH_UPP_OMAP1.resolve(&modem_image(), None).expect("by its image");
    let c = ngfxe_catalogue::card::card(&r).expect("its card");
    assert_eq!(
        (c.board_id, c.flash_base, c.flash_bytes),
        ("ra2-r1", 0x0100_0000, 4 << 20)
    );
    assert_eq!(c.panels, Vec::<&str>::new());
}

/// Where nothing says the application engine is absent, the board is refused for it: the family does not declare its DSP.
#[test]
fn the_board_is_refused_whole() {
    let why = "board ra2-r1 (Nokia 9500 Communicator (RA-2), the boards before HWID 6004) cannot run in this build: \
               silicon omap1510-helen1-v1 carries a LEAD3 phase 3 DSP, and no core crate runs it";
    assert_eq!(WITH_UPP_OMAP1.modelled(&ra2::RA2_R1), Err(String::from(why)));
    let e = WITH_UPP_OMAP1
        .resolve(&FirmwareIdentity::default(), Some("ra2-r1"))
        .expect_err("--board alone");
    assert_eq!((e.kind, e.why.as_str()), (RefusalKind::Unmodelled, why));
    // with no image, its phone's own pairing says what it runs without
    let r = WITH_UPP_OMAP1.resolve_board("ra2-r1").expect("as its phone's images");
    assert_eq!(r.pairing.map(|p| p.absent), Some(["ape"].as_slice()));
    let r = WITH_UPP_OMAP1.resolve_board("rm37").expect("as --board");
    assert!(r.pairing.is_none() && !r.paired, "nothing judges it");
}

/// Its one DSP slot is the modem's, run by the DSP's own code; an absent node has none.
#[test]
fn its_dsp_slot_is_the_modem_s() {
    use ngfxe_catalogue::dsp;
    let r = WITH_UPP_OMAP1.resolve(&modem_image(), None).expect("by its image");
    let d = dsp::defaults(r.board, r.build, r.pairing);
    assert_eq!(
        d.iter().map(|(s, i)| (s.path.as_str(), *i)).collect::<Vec<_>>(),
        [("cmt.dsp", DspImpl::Lle)]
    );
}

/// With feature `upp-omap1` on, the build's own catalogue holds the family last and reaches its board from its image;
/// with it off, the build registers none of it.
#[test]
fn the_feature_registers_the_family() {
    let held = CATALOGUE
        .families
        .iter()
        .any(|f| std::ptr::eq(*f, &ngfxe_products_upp_omap1::FAMILY));
    assert_eq!(held, cfg!(feature = "upp-omap1"));
    assert_eq!(CATALOGUE.board("ra2-r1").is_some(), held);
    assert_eq!(CATALOGUE.resolve(&modem_image(), None).is_ok(), held);
    if held {
        assert_eq!(CATALOGUE.families.last().map(|f| f.name), Some("upp-omap1"));
    }
}

/// A person is offered no phone that cannot run: the family, being brought up, reaches no table whatever the build's
/// features register.
#[test]
fn a_family_being_brought_up_reaches_no_table() {
    assert_eq!(ngfxe_products_upp_omap1::FAMILY.status, FamilyStatus::Bringup);
    let t = table_of(&WITH_UPP_OMAP1);
    assert!(!t.models.is_empty(), "the family of record's");
    assert!(!t.models.iter().any(|m| m.product == "RA-2"));
    assert_eq!(t, table_of(&WITH_UPP));
}

/// At the readers: the face is of the node the person faces, the application engine, its screen the inner display; the
/// list names each node's memory, and the modem's die and companion on the silicon line.
#[test]
fn the_board_at_the_readers() {
    let face = board_face(&WITH_UPP_OMAP1, &ra2::RA2_R1).expect("a face");
    assert_eq!((face.product, face.lcd), ("RA-2", [640, 200]));
    assert_eq!(face.keys.len(), ra2::RA2_R1.keys.keys.len());
    let list = WITH_UPP_OMAP1.board_list();
    assert!(
        list.starts_with(&WITH_UPP.board_list()),
        "the other boards' lines unchanged"
    );
    assert_eq!(
        list_lines(&list, "ra2-r1"),
        Some(concat!(
            "  ra2-r1     Nokia 9500 Communicator (RA-2), the boards before HWID 6004\n",
            "             silicon upp8m-v3.5-pbga173, companion uemk-edge-lf\n",
            "             memory: cmt: NOR 4 MiB answering 0001/2A7E/0111; ape: SDRAM 65536 KiB, DiskOnChip G3 128 MiB\n",
            "             legal for: RA-2 (its default), every build (no minimum MCU SW is documented)\n",
        ))
    );
}

/// The media its modem lays from its image, read off its parts by their roles, and the board's three slots.
#[test]
fn its_modem_s_medium_is_its_nor() {
    use ngfxe_desc::media;
    let media: Vec<(String, MediaSource)> = media::of(&ra2::CMT)
        .map(|m| (format!("{}.{}", ra2::CMT.id, m.name), m.source))
        .collect();
    assert_eq!(media, [(String::from("cmt.nor"), MediaSource::Build(ImageRole::Mcu))]);
    assert_eq!(ra2::MEDIA.map(|m| m.name), ["nor", "mdoc", "mmc"]);
}

/// Its connectors keep the catalogue's rules whatever this build enables, under every phone's ids, each taking the plug
/// its key carries; the power key is on the modem.
#[test]
fn its_connectors_keep_the_rules() {
    use ngfxe_catalogue::connectors::{check, plug_of};
    let b = &ra2::RA2_R1;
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
    let (_, power) = b.keys.with(KeyFunction::Power).expect("a power key");
    assert_eq!(power.wires[0].0, "cmt");
}
