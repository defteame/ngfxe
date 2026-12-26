// SPDX-License-Identifier: MPL-2.0

//! The sketch boards (`ngfxe-products-sketches`: the families no crate models) cannot run in this build, and the
//! catalogue says so: [`modelled`] refuses each with the kind no crate covers, and the resolver refuses it with
//! [`RefusalKind::Unmodelled`] whether `--board` names it or not, while every modelled board is modelled and a reference
//! build still resolves in a catalogue that holds the sketches. A board of two nodes that could each run is refused
//! too: the machine builds one.
//!
//! **The sketches at the catalogue's readers**: each sketch board, keyed by its designator's slug (`nhl10-8214`,
//! `nhm5`, `nse1-up8r` …), through the face a skin is fitted to ([`board_face`]), its `--board list` lines
//! ([`Catalogue::board_list`]) and the support table's row ([`table_of`]), each pinned. The readers read roles: the
//! face is its UI node's, refused since no sketch has a key set and the 9500's application engine records no view of
//! its panel; the list's memory line says what each node's roles hold, an unknown fact in words; the support row is
//! left out, with the reason. The sketches' family is never registered.

#![cfg(feature = "upp")] // the families' crates the refusals name are the upp bundle's

use ngfxe_catalogue::face::board_face;
use ngfxe_catalogue::ids::slug;
use ngfxe_catalogue::support::table_of;
use ngfxe_catalogue::{CATALOGUE, Catalogue, FirmwareIdentity, RefusalKind, modelled};
use ngfxe_desc::{Board, Capabilities, Family, FamilyStatus, Node, Product};
use ngfxe_products_sketches as sketches;
use ngfxe_products_sketches::products::{nhl10, nhm5, nse1, ra2, rm84, rm86, rm356};
use ngfxe_products_upp::products::rh20::RH20_0901;

#[path = "support/phone.rs"]
mod phone;
#[path = "support/text.rs"]
mod text;

use text::list_lines;

/// The families this build registers and the sketches side by side.
static WITH_SKETCHES: Catalogue = Catalogue {
    families: &[
        &ngfxe_products_upp::FAMILY,
        #[cfg(feature = "tiku")]
        &ngfxe_products_tiku::FAMILY,
        #[cfg(feature = "wd2")]
        &ngfxe_products_wd2::FAMILY,
        &sketches::FAMILY,
    ],
};

/// Every board of a catalogue modelled by its families' capabilities; the boards seen.
fn every_board_is_modelled(catalogue: &Catalogue) -> Vec<&'static str> {
    let mut seen = Vec::new();
    for b in catalogue.boards() {
        assert_eq!(catalogue.modelled(b), Ok(()), "{}", b.id);
        seen.push(b.id);
    }
    seen
}

#[test]
fn every_reference_board_is_modelled() {
    let seen = every_board_is_modelled(&CATALOGUE);
    for b in CATALOGUE.reference().boards() {
        assert_eq!(modelled(b), Ok(()), "{}", b.id);
    }
    // the four reference boards among them, whatever else is registered (add-a-phone case 3: no count pinned)
    assert!(CATALOGUE.reference().boards().all(|b| seen.contains(&b.id)), "{seen:?}");
    assert_eq!(CATALOGUE.reference().boards().count(), 4);
}

#[test]
fn every_sketch_board_is_refused_with_its_reason() {
    let expected: [(&Board, &str); 8] = [
        // with the wd2 family on, its node crate models the line, and the die is refused for its revision
        (
            &nhl10::NHL10_8214,
            if cfg!(feature = "wd2") {
                "board nhl10-8214 (Nokia 6600 (NHL-10), HWID 8214 (a sketch)) cannot run in this build: its node \
                 'wd2' is WD2 silicon, and its die upp-wd2-v3.2 has no block revision in this build"
            } else {
                "board nhl10-8214 (Nokia 6600 (NHL-10), HWID 8214 (a sketch)) cannot run in this build: its node \
                 'wd2' is WD2 silicon (upp-wd2-v3.2), and no node crate models that SoC line"
            },
        ),
        // the DCT-3 sketches: refused for their SoC line first, before their C54x DSP, their CCONT or their unrecorded
        // setup of it is judged
        (
            &nhm5::NHM5,
            "board nhm5 (Nokia 3310 (NHM-5) (a sketch)) cannot run in this build: its node 'mad' is MAD silicon \
             (mad2wd1-v16-rom6), and no node crate models that SoC line",
        ),
        (
            &nse1::NSE1_UP8R,
            "board nse1-up8r (Nokia 5110 (NSE-1), module UP8R: MAD2 rom3 (a sketch)) cannot run in this build: its \
             node 'mad' is MAD silicon (mad2-rom3), and no node crate models that SoC line",
        ),
        (
            &nse1::NSE1_UP8P,
            "board nse1-up8p (Nokia 5110 (NSE-1), module UP8P: MAD2 rom4 (a sketch)) cannot run in this build: its \
             node 'mad' is MAD silicon (mad2-rom4-v14), and no node crate models that SoC line",
        ),
        // the modem node fits the 173-ball UPP8M, a die the UPP node crate has a revision row for, so the application
        // engine is judged: refused for its SoC line
        (
            &ra2::RA2,
            "board ra2 (Nokia 9500 Communicator (RA-2), before HWID 6004 (a sketch)) cannot run in this build: its \
             node 'ape' is OMAP1 silicon (omap1510-helen1-v1), and no node crate models that SoC line",
        ),
        // the BB5 sketches: refused for their SoC line first (the N70 for its modem node), before its application
        // engine's HELEN3, its two-node shape or its cores are judged
        (
            &rm356::RM356,
            "board rm356 (Nokia 5800 XpressMusic (RM-356) (a sketch)) cannot run in this build: its node 'rap' is \
             RAP silicon (rapido-yawe-v1.13), and no node crate models that SoC line",
        ),
        (
            &rm84::RM84,
            "board rm84 (Nokia N70 (RM-84) (a sketch)) cannot run in this build: its node 'cmt' is RAP silicon \
             (rap3g-v2.20e), and no node crate models that SoC line",
        ),
        (
            &rm86::RM86,
            "board rm86 (Nokia 5500 Sport (RM-86) (a sketch)) cannot run in this build: its node 'rap' is RAP \
             silicon (rapgsm-v1.1), and no node crate models that SoC line",
        ),
    ];
    for (b, why) in expected {
        assert_eq!(modelled(b), Err(String::from(why)), "{}", b.id);
    }
    assert_eq!(expected.len(), sketches::BOARDS.len(), "every sketch board");
}

/// The sketches' family is never registered (no family of [`CATALOGUE`] is it, and no board of it has a registered
/// board's id), and every board of it is refused, by this build's families and by its own alone (which model nothing).
#[test]
fn the_sketches_are_never_registered() {
    static ALONE: Catalogue = Catalogue {
        families: &[&sketches::FAMILY],
    };
    assert!(!CATALOGUE.families.iter().any(|f| std::ptr::eq(*f, &sketches::FAMILY)));
    let mut n = 0;
    for b in ALONE.boards() {
        assert!(CATALOGUE.board(b.id).is_none(), "{}: a registered board's id", b.id);
        assert!(modelled(b).is_err(), "{}", b.id);
        assert!(ALONE.modelled(b).is_err(), "{}", b.id);
        n += 1;
    }
    assert_eq!(n, sketches::BOARDS.len(), "every sketch board");
}

#[test]
fn the_resolver_refuses_every_sketch_board() {
    for (b, _) in sketches::BOARDS {
        // --board names it; the image identifies nothing the catalogue pairs
        let e = WITH_SKETCHES
            .resolve(&FirmwareIdentity::default(), Some(b.id))
            .expect_err(b.id);
        assert_eq!(e.kind, RefusalKind::Unmodelled, "{}", b.id);
        assert_eq!(e.kind.code(), "ERR_UNSUPPORTED");
        assert_eq!(
            Err(e.why),
            WITH_SKETCHES.modelled(b),
            "{}: the resolver's reason is modelled()'s",
            b.id
        );
    }
    // a reference build naming a sketch board is refused by the pairing rule first, in the pinned order
    let rh20 = FirmwareIdentity {
        product: Some("RH-20"),
        version: Some("6.34"),
        product_type: None,
        key: None,
    };
    let e = WITH_SKETCHES.resolve(&rh20, Some("ra2")).expect_err("ra2");
    assert_eq!(e.kind, RefusalKind::Illegal);
    // and it still resolves to its own board, the sketches beside it changing nothing
    let r = WITH_SKETCHES.resolve(&rh20, None).expect("RH-20 on its default board");
    assert_eq!(r.board.id, "rh20-0901");
}

#[test]
fn a_board_of_two_nodes_that_could_each_run_is_refused() {
    let node = RH20_0901.nodes[0];
    let nodes: &'static [&'static Node] = Box::leak(Box::new([node, node]));
    let two = Board { nodes, ..RH20_0901 };
    assert_eq!(
        modelled(&two),
        Err(String::from(
            "board rh20-0901 (Nokia 6220 (RH-20), HWID 0901) cannot run in this build: it has 2 nodes (upp, upp), and \
             this build runs at most one"
        ))
    );
}

// --- the sketches at the readers ---------------------------------------------------------------

/// One sketch board as the catalogue's readers take it.
struct AtTheReaders {
    /// The key: the board's id, spelled from its product's slug ([`slug`] of the designator).
    board: &'static str,
    /// The face ([`board_face`] over a catalogue that holds the sketches): its refusal.
    face: &'static str,
    /// Its `--board list` lines in a catalogue that holds the sketches, as printed: every node's memory as its roles
    /// say, an unknown fact in words; no registered product pairs with it.
    list: &'static str,
    /// The support table's row ([`table_of`]): left out, with [`support_today`]'s reason.
    support: &'static str,
}

/// Every sketch board at the readers, in the sketches' order (faces and memory lines read by role; a family that
/// starts moves its rows to its own tests, as the 6230's to `tests/tiku.rs`). The DCT-3 boards show their display (the
/// MAD's display point gives its role a view), so their face lacks only a key set; their memory lines name the serial
/// EEPROM where it is a part.
const AT_THE_READERS: [AtTheReaders; 8] = [
    AtTheReaders {
        board: "nhl10-8214",
        face: "no face: board nhl10-8214's UI node 'wd2' fits no display and no keypad",
        list: concat!(
            "  nhl10-8214 Nokia 6600 (NHL-10), HWID 8214 (a sketch)\n",
            "             silicon upp-wd2-v3.2, companion uemk-4.4\n",
            "             memory: 4 x NOR 8 MiB answering an id not read, SDRAM 16384 KiB\n",
            "             legal for: no registered product\n",
        ),
        support: if cfg!(feature = "wd2") {
            "no row: the table lists a model only with a revision that runs, and board nhl10-8214 (Nokia 6600 \
             (NHL-10), HWID 8214 (a sketch)) cannot run in this build: its node 'wd2' is WD2 silicon, and its die \
             upp-wd2-v3.2 has no block revision in this build"
        } else {
            "no row: the table lists a model only with a revision that runs, and board nhl10-8214 (Nokia 6600 \
             (NHL-10), HWID 8214 (a sketch)) cannot run in this build: its node 'wd2' is WD2 silicon \
             (upp-wd2-v3.2), and no node crate models that SoC line"
        },
    },
    AtTheReaders {
        board: "nhm5",
        face: "no face: board nhm5's UI node 'mad' fits no keypad",
        list: concat!(
            "  nhm5       Nokia 3310 (NHM-5) (a sketch)\n",
            "             silicon mad2wd1-v16-rom6, companion ccont-2i\n",
            "             memory: NOR 2 MiB answering an id not read, SRAM 128 KiB\n",
            "             legal for: no registered product\n",
        ),
        support: "no row: the table lists a model only with a revision that runs, and board nhm5 (Nokia 3310 (NHM-5) \
                  (a sketch)) cannot run in this build: its node 'mad' is MAD silicon (mad2wd1-v16-rom6), and no \
                  node crate models that SoC line",
    },
    AtTheReaders {
        board: "nse1-up8r",
        face: "no face: board nse1-up8r's UI node 'mad' fits no keypad",
        list: concat!(
            "  nse1-up8r  Nokia 5110 (NSE-1), module UP8R: MAD2 rom3 (a sketch)\n",
            "             silicon mad2-rom3, companion ccont-2f\n",
            "             memory: NOR 1 MiB answering an id not read, SRAM 64 KiB, EEPROM 2 KiB\n",
            "             legal for: no registered product\n",
        ),
        support: "no row: the table lists a model only with a revision that runs, and board nse1-up8r (Nokia 5110 \
                  (NSE-1), module UP8R: MAD2 rom3 (a sketch)) cannot run in this build: its node 'mad' is MAD \
                  silicon (mad2-rom3), and no node crate models that SoC line",
    },
    AtTheReaders {
        board: "nse1-up8p",
        face: "no face: board nse1-up8p's UI node 'mad' fits no keypad",
        list: concat!(
            "  nse1-up8p  Nokia 5110 (NSE-1), module UP8P: MAD2 rom4 (a sketch)\n",
            "             silicon mad2-rom4-v14, companion ccont-2h\n",
            "             memory: NOR 1 MiB answering an id not read, SRAM 64 KiB, EEPROM 2 KiB\n",
            "             legal for: no registered product\n",
        ),
        support: "no row: the table lists a model only with a revision that runs, and board nse1-up8p (Nokia 5110 \
                  (NSE-1), module UP8P: MAD2 rom4 (a sketch)) cannot run in this build: its node 'mad' is MAD \
                  silicon (mad2-rom4-v14), and no node crate models that SoC line",
    },
    // the face reads the node the person faces, the application engine; the list names each node's memory, and the
    // modem's die and companion on the silicon line
    AtTheReaders {
        board: "ra2",
        face: "no face: board ra2's UI node 'ape' shows I013 with no view recorded, and fits no keypad",
        list: concat!(
            "  ra2        Nokia 9500 Communicator (RA-2), before HWID 6004 (a sketch)\n",
            "             silicon upp8m-v3.5-pbga173, companion uemk-edge-lf\n",
            "             memory: cmt: NOR 4 MiB answering an id not read; ape: DiskOnChip G3 128 MiB, SDRAM 65536 KiB\n",
            "             legal for: no registered product\n",
        ),
        support: "no row: the table lists a model only with a revision that runs, and board ra2 (Nokia 9500 \
                  Communicator (RA-2), before HWID 6004 (a sketch)) cannot run in this build: its node 'ape' is \
                  OMAP1 silicon (omap1510-helen1-v1), and no node crate models that SoC line",
    },
    // the BB5 sketches: the 5800's display is behind a buffer on ViSSI, with no position read; the N70's face is its
    // application engine's, its list each node's memory, the NAND after the RAM
    AtTheReaders {
        board: "rm356",
        face: "no face: board rm356's UI node 'rap' shows its display with no view recorded, and fits no keypad",
        list: concat!(
            "  rm356      Nokia 5800 XpressMusic (RM-356) (a sketch)\n",
            "             silicon rapido-yawe-v1.13, companion avilmas-1.x\n",
            "             memory: DDR 131072 KiB, OneNAND 256 MiB\n",
            "             legal for: no registered product\n",
        ),
        support: "no row: the table lists a model only with a revision that runs, and board rm356 (Nokia 5800 \
                  XpressMusic (RM-356) (a sketch)) cannot run in this build: its node 'rap' is RAP silicon \
                  (rapido-yawe-v1.13), and no node crate models that SoC line",
    },
    AtTheReaders {
        board: "rm84",
        face: "no face: board rm84's UI node 'ape' shows I014 with no view recorded, and fits no keypad",
        list: concat!(
            "  rm84       Nokia N70 (RM-84) (a sketch)\n",
            "             silicon rap3g-v2.20e, companion retu-3.02\n",
            "             memory: cmt: NOR 8 MiB answering an id not read, SDRAM 8192 KiB; ape: DDR 65536 KiB, NAND 64 MiB\n",
            "             legal for: no registered product\n",
        ),
        support: "no row: the table lists a model only with a revision that runs, and board rm84 (Nokia N70 (RM-84) \
                  (a sketch)) cannot run in this build: its node 'cmt' is RAP silicon (rap3g-v2.20e), and no node \
                  crate models that SoC line",
    },
    AtTheReaders {
        board: "rm86",
        face: "no face: board rm86's UI node 'rap' fits no display and no keypad",
        list: concat!(
            "  rm86       Nokia 5500 Sport (RM-86) (a sketch)\n",
            "             silicon rapgsm-v1.1, companion retu-3.02\n",
            "             memory: NOR 64 MiB answering an id not read, DDR 32768 KiB; one package, D3000 (no part code \
             read) \"T COMBO 256M+256M NOR +256M DDR DRAM, FBGA133_11.1X10.1_H1.3\"\n",
            "             legal for: no registered product\n",
        ),
        support: "no row: the table lists a model only with a revision that runs, and board rm86 (Nokia 5500 Sport \
                  (RM-86) (a sketch)) cannot run in this build: its node 'rap' is RAP silicon (rapgsm-v1.1), \
                  and no node crate models that SoC line",
    },
];

/// Whether the support table over `catalogue` has a row for `b`, or why not.
fn support_today(catalogue: &Catalogue, b: &Board) -> Result<(), String> {
    let t = table_of(catalogue);
    if t.models.iter().flat_map(|m| &m.revisions).any(|r| r.board == b.id) {
        return Ok(());
    }
    // a registered board of a model the apps hold back (`ngfxe_catalogue::held`) has no row, by design; a sketch of the
    // same model has none because nothing runs it
    let held = |p: &Product| ngfxe_catalogue::held::held_from_apps(p.designator);
    if CATALOGUE
        .products()
        .any(|p| held(p) && p.boards.iter().any(|x| x.id == b.id))
    {
        return Ok(());
    }
    let why = catalogue
        .modelled(b)
        .err()
        .unwrap_or_else(|| String::from("it runs, yet no model lists it"));
    Err(format!(
        "no row: the table lists a model only with a revision that runs, and {why}"
    ))
}

#[test]
fn every_sketch_board_at_the_readers_is_keyed_by_its_designator() {
    let boards: Vec<&str> = sketches::BOARDS.iter().map(|(b, _)| b.id).collect();
    let rows: Vec<&str> = AT_THE_READERS.iter().map(|r| r.board).collect();
    assert_eq!(boards, rows, "one row per sketch board, in the sketches' order");
    for p in sketches::PRODUCTS {
        let s = slug(p.designator);
        for b in p.boards {
            assert!(
                b.id == s || b.id.starts_with(&format!("{s}-")),
                "{}: keyed by its designator's slug `{s}`",
                b.id
            );
        }
    }
}

#[test]
fn the_face_refuses_every_sketch_in_words() {
    for ((b, _), row) in sketches::BOARDS.iter().zip(&AT_THE_READERS) {
        assert_eq!(
            board_face(&WITH_SKETCHES, b),
            Err(String::from(row.face)),
            "{}",
            row.board
        );
    }
}

#[test]
fn the_list_reads_every_sketch_by_its_roles() {
    let list = WITH_SKETCHES.board_list();
    // the registered boards' lines come first, unchanged; then each sketch's, and nothing else
    let ours = CATALOGUE.board_list();
    assert!(list.starts_with(&ours), "the sketches change no line of record");
    let mut sketched = String::new();
    for ((b, _), row) in sketches::BOARDS.iter().zip(&AT_THE_READERS) {
        assert_eq!(list_lines(&list, b.id), Some(row.list), "{}", row.board);
        sketched.push_str(row.list);
    }
    assert_eq!(&list[ours.len()..], sketched);
}

#[test]
fn the_support_table_leaves_every_sketch_out_in_words() {
    for ((b, _), row) in sketches::BOARDS.iter().zip(&AT_THE_READERS) {
        assert_eq!(
            support_today(&WITH_SKETCHES, b),
            Err(String::from(row.support)),
            "{}",
            row.board
        );
    }
    // the sketches change nothing in the table
    assert_eq!(table_of(&WITH_SKETCHES), table_of(&CATALOGUE));
}

/// The DCT-3 sketches' flash at its bus base: the MAD's flash point names its base, read from the images' layout (what
/// the factory would lay a build on); the die's size is its NOR's.
#[test]
fn the_dct3_sketches_lay_their_flash_at_its_base() {
    let dies = |b: &Board| {
        ngfxe_catalogue::media::flash_dies(b)
            .expect("its dies")
            .iter()
            .map(|d| (d.node, d.refdes, d.base, d.bytes))
            .collect::<Vec<_>>()
    };
    assert_eq!(dies(&nhm5::NHM5), [("mad", Some("D301"), 0x0020_0000, 0x0020_0000)]);
    for b in [&nse1::NSE1_UP8R, &nse1::NSE1_UP8P] {
        assert_eq!(dies(b), [("mad", Some("D211"), 0x0020_0000, 0x0010_0000)], "{}", b.id);
    }
}

/// Every board of a catalogue has the readers' output: a face, four lines of `--board list`, a support row, but for a
/// family being brought up, which is offered nowhere. Returns the boards seen.
fn the_readers_words(catalogue: &Catalogue) -> Vec<&'static str> {
    let list = catalogue.board_list();
    let mut seen = Vec::new();
    for f in catalogue.families {
        for b in f.products.iter().flat_map(|p| p.boards.iter().copied()) {
            let face = board_face(catalogue, b);
            assert!(face.is_ok(), "{}: a registered board has a face", b.id);
            assert_eq!(list_lines(&list, b.id).map(|l| l.lines().count()), Some(4), "{}", b.id);
            let row = support_today(catalogue, b).map_err(|_| ());
            assert_eq!(
                row,
                if f.status == FamilyStatus::Bringup {
                    Err(())
                } else {
                    Ok(())
                },
                "{}",
                b.id
            );
            seen.push(b.id);
        }
    }
    seen
}

/// Every registered board has a face, four list lines and a support row, and its face is the same over a catalogue that
/// holds the sketches.
#[test]
fn the_words_follow_the_readers() {
    let seen = the_readers_words(&CATALOGUE);
    for b in CATALOGUE.boards() {
        assert_eq!(board_face(&CATALOGUE, b), board_face(&WITH_SKETCHES, b), "{}", b.id);
    }
    assert!(
        CATALOGUE.reference().boards().all(|b| seen.contains(&b.id)),
        "the four boards of record: {seen:?}"
    );
}

/// Add-a-phone case 3: a phone added is modelled and has the readers' output (a face, its `--board list` lines, a
/// support row) by the same rules, with no count of boards pinned anywhere.
#[test]
fn a_phone_added_is_modelled_and_read() {
    let catalogue = &phone::WITH_A_PHONE;
    let modelled = every_board_is_modelled(catalogue);
    let read = the_readers_words(catalogue);
    for b in phone::PRODUCT.boards {
        assert!(modelled.contains(&b.id) && read.contains(&b.id), "{}", b.id);
        assert_eq!(
            board_face(catalogue, b).map(|f| f.product),
            Ok(phone::DESIGNATOR),
            "{}",
            b.id
        );
    }
}

/// The face names a board's product from the catalogue it is asked about: a test catalogue's board (here RH-20's HWID
/// 0901 board under another id, in a product of its own) its own product's designator, and a board no product of the
/// catalogue lists none.
#[test]
fn the_face_names_the_product_of_the_catalogue_asked() {
    let board: &'static Board = Box::leak(Box::new(Board {
        id: "faced",
        ..RH20_0901
    }));
    let product: &'static Product = Box::leak(Box::new(Product {
        designator: "XX-1",
        boards: Box::leak(Box::new([board])),
        ..ngfxe_products_tiku::products::rh12::PRODUCT
    }));
    let family: &'static Family = Box::leak(Box::new(Family {
        name: "a test's",
        products: Box::leak(Box::new([product])),
        status: FamilyStatus::Sketch,
        machine_digests: &[],
        capabilities: Capabilities::NONE,
    }));
    let catalogue = Catalogue {
        families: Box::leak(Box::new([family])),
    };
    let face = board_face(&catalogue, board).expect("RH-20's face");
    assert_eq!((face.id, face.product), ("faced", "XX-1"));
    assert_eq!(board_face(&CATALOGUE, board).map(|f| f.product), Ok(""));
    assert_eq!(face.keys, board_face(&CATALOGUE, &RH20_0901).expect("a face").keys);
}
