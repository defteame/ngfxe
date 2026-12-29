// SPDX-License-Identifier: MPL-2.0

//! The `upp-omap1` family at the catalogue's readers: its products registered beside the `upp` family, as feature
//! `upp-omap1` registers them. Their boards have two nodes, both modelled, and each phone's modem image reaches its
//! board. Being brought up, they are offered in no support table. The catalogue here is the test's, whatever this build
//! enables. The machine is the session's (`ngfxe-emu-session/tests/modem_alone.rs`).

#![cfg(feature = "upp")] // the upp family beside it, whose lines come first

use ngfxe_catalogue::face::{FaceForm, board_face};
use ngfxe_catalogue::support::table_of;
use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind};
use ngfxe_desc::light::LightKind;
use ngfxe_desc::{DspImpl, FamilyStatus, Hold, ImageRole, KeyFunction, MediaSource, Pose, PowerKey};
use ngfxe_products_upp_omap1::products::{ra2, rm12};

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

/// The modem image's identity: its designator and its version, which the registered build has.
fn modem_image() -> FirmwareIdentity<'static> {
    told("RA-2", "4.55.01", None, None)
}

/// The 9500's modem image names its pairing, whose board is modelled whole, and its build. A catalogue without the family
/// models no such phone.
#[test]
fn the_9500_s_modem_image_reaches_its_board() {
    for board in [None, Some("ra2-r1")] {
        let r = WITH_UPP_OMAP1.resolve(&modem_image(), board).expect("by its image");
        assert_eq!(
            (r.board.id, r.paired, r.build.map(|b| b.id)),
            ("ra2-r1", true, Some("ra2-v4.55.01"))
        );
        assert_eq!(r.pairing.map(|p| p.absent.len()), Some(0), "{board:?}");
        assert_eq!(r.board.step_node.id, "cmt");
    }
    let e = WITH_UPP.resolve(&modem_image(), None).expect_err("no such product");
    assert_eq!(e.kind, RefusalKind::NoPairing, "{}", e.why);
}

/// The 7710's modem image likewise, never the 9500's board: its card has the same die's size and place and its own
/// display, its face that display's size and its own keys, and its list line its own parts.
#[test]
fn the_7710_s_modem_image_reaches_its_board() {
    let image = told("RM-12", "2.300", None, None);
    let r = WITH_UPP_OMAP1.resolve(&image, None).expect("by its image");
    assert_eq!(
        (r.board.id, r.paired, r.build.map(|b| b.id)),
        ("rm12-r1", true, Some("rm12-v02300"))
    );
    assert!(WITH_UPP_OMAP1.resolve(&image, Some("ra2-r1")).is_err());
    assert_eq!(WITH_UPP_OMAP1.modelled(r.board), Ok(()));
    let c = ngfxe_catalogue::card::card(&r).expect("its card");
    assert_eq!(
        (c.board_id, c.flash_base, c.flash_bytes),
        ("rm12-r1", 0x0100_0000, 4 << 20)
    );
    assert_eq!(c.panels, ["lcd-4850371"]);
    let face = board_face(&WITH_UPP_OMAP1, &rm12::RM12_R1).expect("a face");
    assert_eq!((face.product, face.lcd), ("RM-12", [640, 320]));
    assert_eq!(face.keys.len(), 19);
    let [front] = &*face.poses else { panic!("one position") };
    assert_eq!((front.id, front.hold, front.sensed), ("front", Hold::Right, false));
    assert_eq!(
        (front.displays.len(), front.keys.len(), face.form),
        (1, 15, FaceForm::Bar)
    );
    assert_eq!(
        list_lines(&WITH_UPP_OMAP1.board_list(), "rm12-r1"),
        Some(concat!(
            "  rm12-r1    Nokia 7710 (RM-12), the parts list's board (1EL_16)\n",
            "             silicon upp8m-v3.5-lf, companion uemk-edge-lf\n",
            "             memory: cmt: NOR 4 MiB answering 0001/2A7E/0111; ape: SDRAM 65536 KiB, DiskOnChip G3 128 MiB\n",
            "             legal for: RM-12 (its default), every build (no minimum MCU SW is documented)\n",
        ))
    );
    assert_eq!(ngfxe_catalogue::connectors::check(&rm12::RM12_R1), Vec::<String>::new());
}

/// A person reads the application engine's version; everything that is told apart or found goes on by the modem's: the
/// build's id, the build an image names, and the machine configuration a snapshot is held to.
#[test]
fn the_engine_s_version_is_read_and_names_nothing() {
    use ngfxe_catalogue::{ids, support};
    use ngfxe_desc::{Build, BuildIdentity};
    let r = WITH_UPP_OMAP1.resolve(&modem_image(), None).expect("by its image");
    let b = r.build.expect("its build");
    assert_eq!(support::firmware_text(b).as_deref(), Some("05.22(07)"));
    assert!(b.title.contains("05.22(07)"), "{}", b.title);
    assert_eq!(b.mcu_version().map(|v| ids::build_id("RA-2", v)).as_deref(), Some(b.id));
    let by_engine = WITH_UPP_OMAP1.resolve(&told("RA-2", "05.22(07)", None, None), None);
    assert!(
        by_engine.ok().and_then(|r| r.build).is_none(),
        "no build is found by it"
    );
    // the same build with its images alone
    let BuildIdentity::WithEngine { images, .. } = b.identity else {
        panic!("a phone with an application engine");
    };
    let alone: &'static Build = Box::leak(Box::new(Build {
        identity: BuildIdentity::Images(images),
        ..*b
    }));
    assert_eq!(support::firmware_text(alone).as_deref(), Some("4.55.01"));
    let of_alone = ngfxe_catalogue::Resolved {
        build: Some(alone),
        ..r
    };
    assert_eq!(of_alone.machine_config_id(), r.machine_config_id());
    assert_eq!(of_alone.machine_config_hash(), r.machine_config_hash());
}

/// The 9500 a person makes starts in English: the reference variant is Euro English, the only one registered, and the
/// die's language file and user disk are that variant's.
#[test]
fn the_9500_s_reference_is_euro_english() {
    let p = &ra2::PRODUCT;
    let v = p.reference_variant.expect("its reference");
    assert_eq!((v.slug(), v.group.value()), (Some("0516733"), Some("Euro English")));
    assert!(v.operator.is_none());
    let pack = v.pack(ImageRole::Ape).expect("its files' number");
    for b in p.builds {
        assert!(b.variants.iter().all(|w| w.slug() == v.slug()), "{}", b.id);
        let files: Vec<&str> = b.pins.expect("its pins").members_of(ImageRole::Ape).collect();
        let [_, language, disk] = files[..] else {
            panic!("{}: {files:?}", b.id);
        };
        assert!(language.ends_with(&format!(".l{pack}")), "{}: {language}", b.id);
        assert!(disk.ends_with(&format!(".u{pack}")), "{}: {disk}", b.id);
    }
}

/// A phone without an application engine keeps the text it had: its main image's version, in every other family.
#[test]
fn every_other_phone_s_version_is_its_main_image_s() {
    use ngfxe_catalogue::support;
    let others: [&ngfxe_desc::Family; 3] = [
        &ngfxe_products_upp::FAMILY,
        &ngfxe_products_tiku::FAMILY,
        &ngfxe_products_wd2::FAMILY,
    ];
    let mut n = 0;
    for b in others.iter().flat_map(|f| f.products).flat_map(|p| p.builds) {
        assert_eq!(b.identity.engine(), None, "{}", b.id);
        let main = b.mcu_version().map(support::version_text);
        assert_eq!(support::firmware_text(b), main, "{}", b.id);
        n += usize::from(main.is_some());
    }
    assert!(n >= 11, "the phones that are out, {n} builds");
}

/// Its card, as a launcher and an opener read it from the image: the modem's die where its images are linked, and the
/// application engine's inner display.
#[test]
fn its_card_has_the_modem_s_die_and_the_engine_s_display() {
    let r = WITH_UPP_OMAP1.resolve(&modem_image(), None).expect("by its image");
    let c = ngfxe_catalogue::card::card(&r).expect("its card");
    assert_eq!(
        (c.board_id, c.flash_base, c.flash_bytes),
        ("ra2-r1", 0x0100_0000, 4 << 20)
    );
    assert_eq!(c.panels.len(), 1, "{:?}", c.panels);
}

/// A crate of the family covers every part of both nodes; without the family's own the board is refused for its engine.
#[test]
fn the_board_is_modelled_whole() {
    assert_eq!(WITH_UPP_OMAP1.modelled(&ra2::RA2_R1), Ok(()));
    let why = WITH_UPP.modelled(&ra2::RA2_R1).expect_err("no engine");
    assert!(why.contains("its node 'ape' is OMAP1 silicon"), "{why}");
    for id in ["ra2-r1", "rm37"] {
        let r = WITH_UPP_OMAP1
            .resolve(&FirmwareIdentity::default(), Some(id))
            .expect("--board alone");
        assert!(r.pairing.is_none() && !r.paired, "{id}: nothing judges it");
    }
}

/// Its two DSP slots, each run by the DSP's own code.
#[test]
fn each_of_its_nodes_has_a_dsp_slot() {
    use ngfxe_catalogue::dsp;
    let r = WITH_UPP_OMAP1.resolve(&modem_image(), None).expect("by its image");
    let d = dsp::defaults(r.board, r.build, r.pairing);
    assert_eq!(
        d.iter().map(|(s, i)| (s.path.as_str(), *i)).collect::<Vec<_>>(),
        [("cmt.dsp", DspImpl::Lle), ("ape.dsp", DspImpl::Lle)]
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
    assert!(!t.models.iter().any(|m| matches!(&*m.product, "RA-2" | "RM-12")));
    assert_eq!(t, table_of(&WITH_UPP));
}

/// At the readers: the face is of the node the person faces, the application engine, its screen the inner display; the
/// list names each node's memory, and the modem's die and companion on the silicon line.
#[test]
fn the_board_at_the_readers() {
    let face = board_face(&WITH_UPP_OMAP1, &ra2::RA2_R1).expect("a face");
    assert_eq!((face.product, face.lcd), ("RA-2", [640, 200]));
    assert_eq!(face.keys.len(), ra2::RA2_R1.keys.keys.len());
    // its displays and its lid's two positions, the board's in its order: a phone closed, another machine open
    let displays: Vec<_> = face.displays.iter().map(|d| (d.id, d.size)).collect();
    assert_eq!(displays, [("main", [640, 200]), ("cover", [130, 130])]);
    assert!(!face.displays.iter().any(|d| d.touch));
    // the inner one alone writes what the four keys beside it do
    let commands: Vec<_> = face.displays.iter().map(|d| d.commands).collect();
    assert_eq!(commands, [Some(85), None]);
    assert_eq!(face.form, FaceForm::Communicator);
    let poses: Vec<_> = face
        .poses
        .iter()
        .map(|p| (p.id, p.sensed, p.hold, &p.displays[..], p.keys.len(), &p.next[..]))
        .collect();
    assert_eq!(
        poses,
        [
            ("closed", true, Hold::Upright, &[1][..], 22, &[1][..]),
            ("open", true, Hold::Right, &[0][..], 4 + 71, &[0][..]),
        ]
    );
    for (p, of) in face.poses.iter().zip(ra2::RA2_R1.poses) {
        let names: Vec<&str> = p.keys.iter().map(|&k| face.keys[k]).collect();
        assert_eq!(names, of.keys, "{}", p.id);
    }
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

/// The media of its nodes, read off their parts by their roles; the board's slots have the same names, and the card's
/// beside them.
#[test]
fn its_media_are_the_modem_s_nor_and_the_engine_s_diskonchip() {
    use ngfxe_desc::media;
    let media: Vec<(String, MediaSource)> = [&ra2::CMT, &ra2::APE]
        .into_iter()
        .flat_map(|n| media::of(n).map(move |m| (format!("{}.{}", n.id, m.name), m.source)))
        .collect();
    let want = [
        ("cmt.nor", MediaSource::Build(ImageRole::Mcu)),
        ("ape.nand", MediaSource::Laid),
    ];
    assert_eq!(media, want.map(|(n, s)| (String::from(n), s)));
    assert_eq!(ra2::MEDIA.map(|m| m.name), ["nor", "nand", "mmc"]);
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

/// Its two positions, the lid's: closed, as a person starts it, the cover's display and keypad with the power key; open,
/// the inner display with its four command buttons and the keyboard. No key is in both; of those a finger presses, only the
/// headset's button and `special`, which no picture shows, are in neither.
#[test]
fn its_lid_has_two_positions() {
    let b = &ra2::RA2_R1;
    let [closed, open] = b.poses else {
        panic!("{:?}", b.poses);
    };
    let lid = |p: &Pose| p.at.map(|s| (s.node, s.switch, s.position));
    assert_eq!((open.id, lid(open)), ("open", Some(("ape", 0, 1))));
    assert_eq!((closed.id, lid(closed)), ("closed", Some(("ape", 0, 0))));
    assert_eq!((open.hold, open.displays), (Hold::Right, &[0_u8][..]));
    assert_eq!((closed.hold, closed.displays), (Hold::Upright, &[1_u8][..]));
    // the inner display's own light at the step a new phone has; the cover's display is lit with the cover's keys
    let light = |p: &Pose| p.light.value().map(|l| (l.of, l.usual));
    assert_eq!(light(open), Some((LightKind::Display, 46)));
    assert_eq!(light(closed), Some((LightKind::Keypad, 100)));
    // the 7710 lights its one display in full, so its picture goes by the bare level
    assert_eq!(light(&rm12::RM12_R1.poses[0]), Some((LightKind::Display, 100)));
    // a phone of one processor names none, so its picture goes by its display's light as it is
    for b in CATALOGUE.boards().filter(|b| b.nodes.len() == 1) {
        assert!(b.poses.iter().all(|p| p.light.value().is_none()), "{}", b.id);
    }
    assert_eq!((open.keys.len(), closed.keys.len()), (4 + 71, 22));
    assert_eq!(open.keys[..4], ["cba1", "cba2", "cba3", "cba4"]);
    assert!(open.keys[4..].iter().all(|k| k.starts_with("kb-")), "{:?}", open.keys);
    let neither: Vec<&str> = b
        .keys
        .keys
        .iter()
        .filter(|k| !k.is_plug())
        .map(|k| k.name)
        .filter(|k| !open.keys.contains(k) && !closed.keys.contains(k))
        .collect();
    assert_eq!(neither, ["hook", "special"]);
    assert!(!open.keys.iter().any(|k| closed.keys.contains(k)));
}

/// Its power key switches the telephone alone, and only with the lid closed: the face says both, the key by its place
/// in the key set. The 7710 and every phone of one processor are switched whole, and one that opens in one shape leaves
/// no key unanswered.
#[test]
fn its_power_key_switches_the_telephone_with_the_lid_closed() {
    let face = board_face(&CATALOGUE, &ra2::RA2_R1).expect("a face");
    assert_eq!(face.power, PowerKey::Telephone);
    let [closed, open] = &face.poses[..] else {
        panic!("{:?}", face.poses);
    };
    let names = |of: &[usize]| of.iter().map(|&i| face.keys[i]).collect::<Vec<_>>();
    assert_eq!(names(&open.unanswered), ["power"]);
    assert!(closed.unanswered.is_empty() && names(&closed.keys).contains(&"power"));
    for b in CATALOGUE
        .boards()
        .filter(|b| b.nodes.len() == 1 && !b.keys.keys.is_empty())
    {
        assert_eq!(b.keys.power.value(), Some(PowerKey::Phone), "{}", b.id);
        assert!(b.poses.iter().all(|p| p.unanswered.is_empty()), "{}", b.id);
    }
    assert_eq!(rm12::RM12_R1.keys.power.value(), Some(PowerKey::List));
    let face = board_face(&CATALOGUE, &rm12::RM12_R1).expect("a face");
    assert_eq!(face.power, PowerKey::List);
    // held until its list's row is taken by itself; the 9500's telephone goes off as any phone does
    let off = |b: &ngfxe_desc::Board| b.keys.off_hold_ms.value();
    assert_eq!((off(&rm12::RM12_R1), off(&ra2::RA2_R1)), (Some(4_000), Some(1_500)));
}
