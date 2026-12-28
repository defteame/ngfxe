// SPDX-License-Identifier: MPL-2.0

//! The catalogue is consistent, and the resolution chain does what its recorded rules say: every recorded check (or,
//! where Rust's types make one impossible, a note saying so), and the whole (firmware identity × board choice)
//! cross-product with the recorded verdicts, 36 of its cases compared byte for byte with what the reference
//! implementation printed.
//!
//! The descriptors are hand-written literals that refer to each other. A reference between levels is typed, so a typo
//! is a compile error; left to walk here are the invariants a literal keeps for the models it parameterises, the
//! legality rule over the whole cross-product, and the refusal rule proven able to fire on a synthetic board (no
//! reference board carries a minimum MCU SW, so a rule exercised only on them would never be seen to refuse).

#![cfg(feature = "upp")] // the pinned entries are the upp family's

use std::cmp::Ordering;
use std::collections::BTreeSet;

use ngfxe_catalogue::{CATALOGUE, FirmwareIdentity, RefusalKind, Resolved, legal, mcusw_cmp};
use ngfxe_desc::companion::uem::UemSetup;
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Abilities, Attach, Board, DspDefaults, DspImpl, Ev, Fact, FirmwarePairing, HwidRange, ImageIdentity, ImageRole,
    KeyFunction, KeyWire, Legality, MemPackage, PartRef, Product, RamKind, SiliconRev, SocKind,
};

fn ident<'a>(product: Option<&'a str>, version: Option<&'a str>) -> FirmwareIdentity<'a> {
    FirmwareIdentity {
        product,
        version,
        product_type: None,
        key: None,
    }
}

/// The part and memory package at the step node's flash chip select (`flash`) or its RAM window.
fn mem(board: &Board, flash: bool) -> (&'static ngfxe_desc::Part, &'static MemPackage) {
    let node = board.step_node;
    for part in node.parts {
        let here = part.attach.iter().any(|p| match p {
            Attach::Upp(UppPoint::FlashCs0) => flash,
            Attach::Upp(UppPoint::ExtRam { .. }) => !flash,
            _ => false,
        });
        if here && let Some(PartRef::Mem(m)) = part.fit.default_part() {
            return (part, m);
        }
    }
    panic!(
        "{}: no memory at {}",
        board.id,
        if flash { "CS0" } else { "the RAM chip select" }
    );
}

fn ram_window(board: &Board) -> (u32, u32) {
    let node = board.step_node;
    for part in node.parts {
        for p in part.attach {
            if let Attach::Upp(UppPoint::ExtRam { base, window }) = p {
                return (base.value().expect("base"), window.value().expect("window"));
            }
        }
    }
    panic!("{}: no RAM window", board.id);
}

fn uem_setup(board: &Board) -> &'static UemSetup {
    board
        .step_node
        .companion()
        .and_then(|c| c.uem_setup())
        .expect("a UEM setup")
}

fn keypad(board: &Board) -> &'static ngfxe_desc::Keypad {
    assert!(!board.keys.keys.is_empty(), "{}: a key set", board.id);
    board.keys
}

fn panels(board: &Board) -> (&'static ngfxe_desc::Part, u8, ngfxe_desc::LcdView) {
    let node = board.step_node;
    for part in node.parts {
        for p in part.attach {
            if let Attach::Upp(UppPoint::Lcd { reset_genio, view }) = p {
                return (part, reset_genio.value().expect("reset"), view.value().expect("view"));
            }
        }
    }
    panic!("{}: no display", board.id);
}

// ---------------------------------------------------------------------------------------------------------------
// test_silicon

#[test]
fn silicon() {
    let revs = CATALOGUE.reference().silicon_revs();
    assert!(!revs.is_empty());
    // the reference boards fit exactly these three dies
    let known: [&SiliconRev; 3] = [
        &ngfxe_parts::upp::UPP8M_V3_01B2,
        &ngfxe_parts::upp::UPP8M_V3_5,
        &ngfxe_parts::upp::UPP8M_V2_2,
    ];
    assert_eq!(revs.len(), known.len());
    let mut ids = BTreeSet::new();
    for s in &revs {
        assert!(!s.id.is_empty() && !s.title.is_empty());
        assert!(ids.insert(s.id), "{}: ids unique", s.id);
        // the reference boards' node crate
        assert_eq!(s.soc, SocKind::Upp);
        let u = s.upp().expect("UPP facts");
        // hw_mdi's family gate: (id & 0x0FF0) in {0x120, 0x130, 0x140} [C] -- for every candidate, not only the chosen
        for (id, _) in u.asic_id.candidates() {
            let fam = id & 0x0FF0;
            assert!(fam == 0x0120 || fam == 0x0130 || fam == 0x0140, "{}: {id:#06x}", s.id);
        }
        // executable RAM must be a power of two (mGBA's activeMask)
        let pdram = u.pdram.value().expect("pdram");
        assert!(pdram.bytes.is_power_of_two());
        assert_ne!(u.dsp_window.value().expect("dsp window").bytes, 0);
        // the ARM pipeline: the PC reads 8 ahead of the branch
        let entry = u.entry.value().expect("entry");
        assert_eq!(entry.pc_at_branch, entry.branch_at + 8);
        assert!(entry.branch_at >= u.flash_cs0.value().expect("cs0"));
    }
    for k in known {
        assert!(revs.iter().any(|r| std::ptr::eq(*r, k)), "{} fitted", k.id);
    }
    // find("no-such-die") == NULL: an unknown name finds no die (find(NULL) has no Rust form)
    assert!(!revs.iter().any(|r| r.id == "no-such-die"));
}

// ---------------------------------------------------------------------------------------------------------------
// test_companions

#[test]
fn companions() {
    let parts = CATALOGUE.reference().companion_parts();
    assert!(!parts.is_empty());
    let mut ids = BTreeSet::new();
    for c in parts {
        assert!(!c.id.is_empty() && !c.title.is_empty());
        assert!(ids.insert(c.id), "{}: ids unique", c.id);
        // a companion names a model; that it resolves to a buildable one (with registers) is the node crate's check,
        // since the catalogue sees no model crate
        let model = c.model.value().expect("a model");
        assert!(!model.0.is_empty());
        assert!(c.uem().is_some());
    }
}

// ---------------------------------------------------------------------------------------------------------------
// test_boards

#[test]
fn boards() {
    let boards: Vec<&Board> = CATALOGUE.reference().boards().collect();
    assert!(!boards.is_empty());
    for b in &boards {
        assert!(!b.id.is_empty() && !b.title.is_empty());
        assert!(
            std::ptr::eq(CATALOGUE.board(b.id).expect("found"), *b),
            "{}: ids unique",
            b.id
        );
        let node = b.step_node;
        let silicon = node.silicon;
        let companion = node.companion().expect("the companion exists");
        let upp = silicon.upp().expect("UPP facts");
        let uem = companion.part.uem().expect("UEM facts");
        assert!(
            b.clocks
                .reference()
                .and_then(|c| c.hz.value())
                .is_some_and(|hz| hz != 0)
        );
        assert!(
            b.clocks
                .bus(ngfxe_desc::BusKind::Cbus)
                .and_then(|c| c.hz.value())
                .is_some_and(|hz| hz != 0)
        );

        // the NOR: its size IS its sector map's, and fits one CS window
        let (flash_part, flash_pkg) = mem(b, true);
        let nor = flash_pkg.nor.expect("a NOR die");
        let regions = nor.geometry.regions.value().expect("regions");
        let sum: u64 = regions
            .iter()
            .map(|r| u64::from(r.sector_bytes) * u64::from(r.count))
            .sum();
        assert_eq!(
            sum,
            u64::from(nor.geometry.total_bytes.value().expect("total")),
            "{}",
            b.id
        );
        assert_ne!(nor.jedec.value().expect("jedec").mfr, 0); // 0 is the terminator row
        // the RAM window covers the part; a smaller one would fault where the part decodes
        let (ram_part, ram_pkg) = mem(b, false);
        let ram = ram_pkg.ram.expect("a RAM die");
        let (_, window) = ram_window(b);
        let device = ram.bytes.value().expect("device bytes");
        assert_ne!(window, 0);
        assert_ne!(device, 0);
        assert!(window >= device, "{}", b.id);
        assert!(matches!(ram.kind.value(), Some(RamKind::Sram | RamKind::UtRam)));
        // the memory parts are named, as the parts list names them
        for (part, pkg) in [(flash_part, flash_pkg), (ram_part, ram_pkg)] {
            assert!(part.refdes.value().is_some_and(|r| !r.is_empty()), "{}", b.id);
            assert!(pkg.desc.value().is_some_and(|d| !d.is_empty()));
            assert!(pkg.nokia_code.value().is_some_and(|c| c != 0));
        }
        // legality fields: an HWID is four digits; a minimum reads as a version (a compile error otherwise, see
        // `Legality::min_sw`) and names its bulletin
        if let Some(h) = b.hwid.value() {
            assert!(h.is_well_formed(), "{}", b.id);
        }
        for l in b.legality {
            if let Legality::MinSw { spelled, ev, .. } = l {
                assert!(mcusw_cmp(Some(spelled), Some(spelled)).is_some(), "{spelled}");
                assert!(!ev.src().is_empty(), "{}", b.id);
            }
        }

        // panels: at least one, every one with a model (whether the display model knows it is the node crate's
        // check); the view lies inside every panel's controller RAM
        let (panel_part, reset_genio, view) = panels(b);
        assert!(!panel_part.fit.parts().is_empty());
        for p in panel_part.fit.parts() {
            let PartRef::Panel(panel) = p else {
                panic!("{}: a non-panel at the LCD", b.id)
            };
            assert!(panel.model.value().is_some_and(|m| !m.0.is_empty()));
            let ram = panel.ram.value().expect("controller RAM");
            assert!(view.org_row + view.rows <= ram.h);
            assert!(view.org_col + view.cols <= ram.w);
        }

        // keys: names distinct; each wired, to nodes of the board; no wire taken twice on a node; matrix positions
        // inside the 5x5 ports; a function held by one key at most. A key on another wire (the power key on the UEM's
        // PWRONX) has no matrix position.
        let keys = keypad(b);
        for (k, kk) in keys.keys.iter().enumerate() {
            assert!(std::ptr::eq(keys.key(kk.name).expect("found"), kk), "{}", kk.name);
            assert!(!kk.wires.is_empty(), "{}: a key with no wire", kk.name);
            for (node, wire) in kk.wires {
                assert!(
                    b.node(node).is_some(),
                    "{}: key '{}' is wired to node '{node}', which the board has not",
                    b.id,
                    kk.name
                );
                for other in &keys.keys[k + 1..] {
                    assert!(
                        !other.wires.contains(&(*node, *wire)),
                        "{}: its wire on '{node}' taken twice",
                        kk.name
                    );
                }
                if let KeyWire::Matrix { col, row } = wire {
                    // the OMAP1's keyboard has eight columns and eight rows, the boards on it six and five
                    let cols = if b.node(node).is_some_and(|n| n.silicon.soc == SocKind::Omap1) {
                        6
                    } else {
                        5
                    };
                    assert!(*col < cols && *row < 5);
                }
            }
            for f in kk.functions {
                assert!(
                    std::ptr::eq(keys.with(*f).expect("found").1, kk),
                    "{}: {f:?} held by two keys",
                    kk.name
                );
            }
        }
        // the five functions the two phones' key sets hold, by key
        let by = |f| keys.with(f).map(|(i, k)| (i, k.name));
        assert_eq!(by(KeyFunction::Power), Some((22, "power")), "{}", b.id);
        assert_eq!(by(KeyFunction::Charger), Some((23, "charger")), "{}", b.id);
        assert_eq!(by(KeyFunction::Headset), Some((24, "headset")), "{}", b.id);
        assert_eq!(by(KeyFunction::Hook), Some((25, "hook")), "{}", b.id);
        assert_eq!(by(KeyFunction::SimOut), Some((26, "simout")), "{}", b.id);
        let setup = uem_setup(b);
        let channels = uem.adc_channels.value().expect("channels");
        let max = (1u32 << uem.adc_bits.value().expect("bits")) - 1;
        for a in setup.adc {
            assert!(a.channel < channels && u32::from(a.value) <= max);
        }

        // the camera, when fitted: a part with a model, a sensor it can hold, CE on a GenIO line that is not the
        // panel's reset (the node crate checks that the model's frame buffer holds the sensor)
        for part in node.parts {
            for p in part.attach {
                if let Attach::Upp(UppPoint::Camera { ce_genio }) = p {
                    let Some(PartRef::CameraHwa(hwa)) = part.fit.default_part() else {
                        panic!("a camera accelerator")
                    };
                    assert!(hwa.model.value().is_some_and(|m| !m.0.is_empty()));
                    let ce = ce_genio.value().expect("ce");
                    assert!(ce < upp.genio_pins.value().expect("pins"));
                    assert_ne!(ce, reset_genio);
                }
                if let Attach::Upp(UppPoint::CameraSensor) = p {
                    let Some(PartRef::CameraModule(m)) = part.fit.default_part() else {
                        panic!("a camera module")
                    };
                    let size = m.size.value().expect("sensor");
                    assert!(size.w >= 2 && size.h >= 2);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// test_firmware

#[test]
fn firmware() {
    let pairings: Vec<(&Product, &FirmwarePairing)> = CATALOGUE.reference().pairings().collect();
    assert!(!pairings.is_empty());
    for (product, f) in &pairings {
        let designator = f.designator(ImageRole::Mcu).expect("an MCU image");
        assert!(!f.boards.is_empty());
        // each reference build serves one product: its designator finds this pairing alone
        let found = CATALOGUE.pairings_of(designator);
        assert_eq!(found.len(), 1, "{designator}");
        assert!(std::ptr::eq(found[0].1, *f) && std::ptr::eq(found[0].0, *product));
        assert_eq!(designator, product.designator);
        for (k, bk) in f.boards.iter().enumerate() {
            assert!(
                std::ptr::eq(CATALOGUE.board(bk.id).expect("the board exists"), *bk),
                "{}",
                bk.id
            );
            assert!(f.runs_on(bk.id));
            // one board per HWID within a product: two literals for one revision would let them disagree
            if let Some(hk) = bk.hwid.value() {
                for bj in &f.boards[k + 1..] {
                    assert!(bj.hwid.value().is_none_or(|hj| hj != hk), "{}", bj.id);
                }
            }
        }
        // the landmark set the pairing names, as recorded: the sets are Rust code (open::dct4::builtin_signatures),
        // so only the path's form is checked
        if let Some(l) = f.landmarks_path {
            assert!(l.starts_with("data/signatures/") && l.ends_with(".toml"), "{l}");
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// test_every_board_paired: a board no pairing lists could never be a default, and every run on it would go unjudged

#[test]
fn every_board_paired() {
    for b in CATALOGUE.reference().boards() {
        assert!(
            CATALOGUE.reference().pairings().any(|(_, f)| f.runs_on(b.id)),
            "{}",
            b.id
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------
// test_resolve

#[test]
fn resolve() {
    // every registered product resolves to its first board, paired
    for (_, f) in CATALOGUE.reference().pairings() {
        let r = ngfxe_catalogue::resolve(&ident(f.designator(ImageRole::Mcu), None), None).expect("resolves");
        assert!(r.pairing.is_some_and(|p| std::ptr::eq(p, f)));
        assert_eq!(r.board.id, f.boards[0].id);
        assert!(r.paired && !r.board_given);
    }

    // NO DEFAULT BOARD: an unidentified image, or an unpaired product, needs --board -- and says so
    let e = ngfxe_catalogue::resolve(&ident(None, None), None).expect_err("refused");
    assert_eq!(e.kind, RefusalKind::NoIdentity);
    assert!(e.why.contains("--board"));
    let e = ngfxe_catalogue::resolve(&ident(Some("XX-99"), Some("1.00")), None).expect_err("refused");
    assert_eq!(e.kind, RefusalKind::NoPairing);
    assert!(e.why.contains("XX-99"));

    // --board names the machine where nothing can be judged (an unknown product, an anonymous image), and the result
    // says it was not judged
    let b0 = CATALOGUE.reference().boards().next().expect("a board").id;
    let r = ngfxe_catalogue::resolve(&ident(Some("XX-99"), Some("1.00")), Some(b0)).expect("resolves");
    assert!(r.pairing.is_none() && r.board_given && !r.paired);
    let r = ngfxe_catalogue::resolve(&ident(None, None), Some(b0)).expect("resolves");
    assert!(r.board_given && !r.paired);

    // an unknown board is refused, by name
    let e = ngfxe_catalogue::resolve(&ident(None, None), Some("no-such-board")).expect_err("refused");
    assert_eq!(e.kind, RefusalKind::NoSuchBoard);
    assert!(e.why.contains("no-such-board"));
    // (resolve with a NULL `out` -> INVAL has no Rust form: the result is returned, not written through a pointer.)
}

// ---------------------------------------------------------------------------------------------------------------
// test_mcusw_order: the version order the minimum is judged by

#[test]
fn mcusw_order() {
    let lt = |a, b| mcusw_cmp(Some(a), Some(b)) == Some(Ordering::Less);
    let gt = |a, b| mcusw_cmp(Some(a), Some(b)) == Some(Ordering::Greater);
    let eq = |a, b| mcusw_cmp(Some(a), Some(b)) == Some(Ordering::Equal);
    assert!(lt("a4.08", "5.15"));
    assert!(lt("5.02", "5.15")); // not decimal
    assert!(gt("5.20", "5.15"));
    assert!(gt("6.34", "6.29"));
    assert!(gt("4.10", "4.9"));
    // letters are dropped: the 7250i's "V 4.22" is its bulletins' "G4.22"
    assert!(eq("G4.22", "4.22"));
    assert!(eq("03.10", "3.10"));
    // what does not read as a version is never ordered
    for bad in ["", "4", "4.", ".08", "4.08x", "4.08 ", "V 4.08", "12345.1", "a"] {
        assert_eq!(mcusw_cmp(Some(bad), Some("1.00")), None, "{bad:?}");
    }
    assert_eq!(mcusw_cmp(None, Some("1.00")), None);
    assert!(eq("1.00", "1.00"));
    // the string is read as NUL-terminated: the version ends at the first NUL (Rust-only vector)
    assert!(eq("4.08\0junk", "4.08"));
}

// ---------------------------------------------------------------------------------------------------------------
// test_min_mcusw_refuses: a synthetic product with one board that carries a bulletin-style minimum -- the shape of
// NHL-4J SB-017, "MCU SW version 3.62 or later must be used with Combo Memory 4347029"

/// A node for the synthetic boards (the rule under test never looks at it).
static SYN_NODE: ngfxe_desc::Node = ngfxe_desc::Node {
    id: "upp",
    silicon: &ngfxe_parts::upp::UPP8M_V3_5,
    companions: &[],
    parts: &[],
    links: &[],
    lights: &[],
};

static SYN_CLOCKS: ngfxe_desc::ClockGraph = ngfxe_desc::ClockGraph {
    master_hz: Fact::Unknown("synthetic"),
    clocks: &[],
};

static SYN_BOARD: Board = Board {
    id: "syn-board",
    title: "a synthetic revision",
    hwid: Fact::c(HwidRange::one("1234"), "synthetic"),
    nodes: &[&SYN_NODE],
    links: &[],
    clocks: &SYN_CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &SYN_NODE,
    ui_node: &SYN_NODE,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: &[Legality::min_sw(ImageRole::Mcu, None, "3.62", Ev::c("a test bulletin"))],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

static SYN_NOMIN: Board = Board {
    id: "syn-board",
    title: "no minimum",
    hwid: Fact::Unknown("synthetic"),
    nodes: &[&SYN_NODE],
    links: &[],
    clocks: &SYN_CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &SYN_NODE,
    ui_node: &SYN_NODE,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

static SYN_OTHER: Board = Board {
    id: "not-listed",
    title: "another product's",
    hwid: Fact::Unknown("synthetic"),
    nodes: &[&SYN_NODE],
    links: &[],
    clocks: &SYN_CLOCKS,
    bands: Fact::Unknown("synthetic"),
    step_node: &SYN_NODE,
    ui_node: &SYN_NODE,
    keys: &ngfxe_desc::Keypad::NONE,
    battery: None,
    draw_ma: Fact::Unknown("synthetic"),
    legality: &[],
    bulletins: &[],
    connectors: &[],
    poses: &[],
};

static SYN_PAIRING: FirmwarePairing = FirmwarePairing {
    images: &[ImageIdentity {
        role: ImageRole::Mcu,
        designator: "XX-1",
    }],
    boards: &[&SYN_BOARD],
    package: None,
    landmarks: None,
    landmarks_path: None,
    absent: &[],
    dsp: DspDefaults::All(DspImpl::Lle),
    ev: Ev::c("synthetic"),
};

static SYN_PRODUCT: Product = Product {
    designator: "XX-1",
    names: &[],
    label: Fact::Unknown("a test product"),
    parent: None,
    aliases: &[],
    boards: &[&SYN_BOARD],
    pairings: &[],
    builds: &[],
    variants: &[],
    reference_variant: None,
    default_skin: None,
    radio: Fact::Unknown("synthetic"),
    abilities: Abilities::unread("synthetic"),
    legality: &[],
};

#[test]
fn min_mcusw_refuses() {
    let ok = |v: Option<&str>, b: &Board| legal(&SYN_PRODUCT, &SYN_PAIRING, v, b);
    assert!(ok(Some("3.62"), &SYN_BOARD).is_ok());
    assert!(ok(Some("a4.08"), &SYN_BOARD).is_ok());
    assert!(ok(Some("G4.63"), &SYN_BOARD).is_ok());
    let why = ok(Some("3.10"), &SYN_BOARD).expect_err("refused");
    assert!(
        why.contains("syn-board")
            && why.contains("HWID 1234")
            && why.contains("3.62 or later")
            && why.contains("a test bulletin")
            && why.contains("V 3.10"),
        "{why}"
    );
    // the whole text, in the pinned refusal format
    assert_eq!(
        why,
        "board syn-board, HWID 1234 needs MCU SW 3.62 or later (a test bulletin); this build is V 3.10"
    );
    assert!(ok(Some("03.61"), &SYN_BOARD).is_err());
    // a version that does not read cannot meet a minimum
    let why = ok(Some("t.est"), &SYN_BOARD).expect_err("refused");
    assert!(why.contains("does not read"));
    assert_eq!(
        why,
        "board syn-board needs MCU SW 3.62 or later (a test bulletin), and this build's version 't.est' does not \
         read as one"
    );
    let why = ok(None, &SYN_BOARD).expect_err("refused");
    assert!(why.ends_with("this build's version '(none)' does not read as one"));

    // ... and with no minimum, every build of the product is legal
    assert!(ok(Some("0.01"), &SYN_NOMIN).is_ok());
    assert!(ok(None, &SYN_NOMIN).is_ok());
    // ... while another product's board is refused whatever the version
    let why = ok(Some("9.99"), &SYN_OTHER).expect_err("refused");
    assert!(why.contains("XX-1 firmware does not run on board not-listed") && why.contains("its boards are syn-board"));
    assert_eq!(
        why,
        "XX-1 firmware does not run on board not-listed (another product's): its boards are syn-board"
    );
    // (legal(NULL, …) and legal(…, NULL) have no Rust form: the pairing and the board are references.)
}

// ---------------------------------------------------------------------------------------------------------------
// test_cross_product: every reference firmware against every reference board, the way the resolver judges it -- legal
// exactly when the pairing lists the board (no reference board has a minimum), refused with the reason otherwise

#[test]
fn cross_product() {
    let (mut legal_n, mut refused_n) = (0usize, 0usize);
    let boards: Vec<&Board> = CATALOGUE.reference().boards().collect();
    for (product, f) in CATALOGUE.reference().pairings() {
        let designator = f.designator(ImageRole::Mcu).expect("MCU");
        for b in &boards {
            let want = f.runs_on(b.id);
            assert_eq!(
                legal(product, f, Some("9.99"), b).is_ok(),
                want,
                "{designator} on {}",
                b.id
            );
            let r = ngfxe_catalogue::resolve(&ident(Some(designator), Some("9.99")), Some(b.id));
            if want {
                let r = r.expect("legal");
                assert!(std::ptr::eq(r.board, *b) && r.paired && r.board_given);
                legal_n += 1;
            } else {
                let e = r.expect_err("refused");
                assert_eq!(e.kind, RefusalKind::Illegal);
                assert!(e.why.contains(b.id) && e.why.contains(designator), "{}", e.why);
                refused_n += 1;
            }
        }
    }
    assert!(legal_n >= boards.len()); // every board is some product's
    assert!(refused_n >= 1); // and a pair can be refused
    assert_eq!((legal_n, refused_n), (4, 4));
}

// ---------------------------------------------------------------------------------------------------------------
// test_documented_revisions: RH-20's three HWIDs and what each bulletin changed (SB-012: the UPP; SB-017: the
// combo), every RH-20 build in the corpus legal on all three; the RM-37 builds on their one board. Versions as the
// identity blocks spell them.

#[test]
fn documented_revisions() {
    let rh20_builds = ["a4.07", "a4.08", "5.15", "6.29", "6.34"];
    let rh20_hwids = ["rh20-0901", "rh20-0910", "rh20-0913"];
    let rm37_builds = ["3.10", "4.10", "4.20", "4.40"];
    for v in rh20_builds {
        // the default is the baseline HWID
        let r = ngfxe_catalogue::resolve(&ident(Some("RH-20"), Some(v)), None).expect("resolves");
        assert_eq!(r.board.id, "rh20-0901");
        for h in rh20_hwids {
            let r = ngfxe_catalogue::resolve(&ident(Some("RH-20"), Some(v)), Some(h)).expect("resolves");
            assert!(r.paired);
        }
        let e = ngfxe_catalogue::resolve(&ident(Some("RH-20"), Some(v)), Some("rm37")).expect_err("refused");
        assert_eq!(e.kind, RefusalKind::Illegal);
    }
    for v in rm37_builds {
        let r = ngfxe_catalogue::resolve(&ident(Some("RM-37"), Some(v)), None).expect("resolves");
        assert_eq!(r.board.id, "rm37");
        for h in rh20_hwids {
            let e = ngfxe_catalogue::resolve(&ident(Some("RM-37"), Some(v)), Some(h)).expect_err("refused");
            assert_eq!(e.kind, RefusalKind::Illegal);
        }
    }

    let b0901 = CATALOGUE.board("rh20-0901").expect("0901");
    let b0910 = CATALOGUE.board("rh20-0910").expect("0910");
    let b0913 = CATALOGUE.board("rh20-0913").expect("0913");
    let sil = |b: &Board| b.step_node.silicon;
    let comp = |b: &Board| b.step_node.companion().expect("companion").part;
    // SB-012 changes the UPP and nothing the machine sees besides
    assert_eq!(sil(b0901).id, "upp8m-v3.01b2");
    assert_eq!(sil(b0910).id, "upp8m-v3.5");
    assert!(
        std::ptr::eq(mem(b0910, true).0, mem(b0901, true).0) && std::ptr::eq(mem(b0910, false).0, mem(b0901, false).0)
    );
    let jedec = |b: &Board| mem(b, true).1.nor.and_then(|d| d.jedec.value()).expect("jedec");
    assert_eq!(jedec(b0910).dev, jedec(b0901).dev);
    assert_eq!(jedec(b0910).ext, jedec(b0901).ext);
    assert_eq!(ram_window(b0910).1, ram_window(b0901).1);
    // SB-017 changes the combo and nothing else
    assert!(std::ptr::eq(sil(b0913), sil(b0910)));
    assert!(std::ptr::eq(comp(b0913), comp(b0910)));
    assert!(!std::ptr::eq(mem(b0913, true).1, mem(b0910, true).1));
    assert_eq!(mem(b0913, true).1.nokia_code.value(), Some(4_347_029));
    assert_eq!(mem(b0910, true).1.nokia_code.value(), Some(4_341_501));
    let device = |b: &Board| mem(b, false).1.ram.and_then(|r| r.bytes.value()).expect("bytes");
    assert_eq!(device(b0913), 2 * device(b0910));
    assert_eq!(
        mem(b0913, false).1.ram.and_then(|r| r.kind.value()),
        Some(RamKind::UtRam)
    );
    // the chassis is shared: keys, wiring, panels, ADC scenario
    let n = |b: &Board| b.step_node;
    assert!(std::ptr::eq(keypad(b0913), keypad(b0901)));
    assert!(std::ptr::eq(n(b0913).links, n(b0901).links));
    assert!(std::ptr::eq(panels(b0913).0, panels(b0901).0));
    assert!(std::ptr::eq(uem_setup(b0913).adc, uem_setup(b0901).adc));
    // both dies' triples are rows every RH-20 build accepts: 00EC/22F0/00E4, 00EC/22F8/7011, 00EC/22F8/701D
    for b in [b0901, b0910, b0913] {
        let j = jedec(b);
        assert!(
            j.mfr == 0x00EC
                && ((j.dev == 0x22F0 && j.ext == 0x00E4) || (j.dev == 0x22F8 && (j.ext == 0x7011 || j.ext == 0x701D))),
            "{}",
            b.id
        );
        assert!(b.legality.is_empty());
    }
    // the v3.5 die reads an id of the v3 family that takes 04.08's v3.0x branch (major 3, minor < 4 at 0x0139456E), as
    // v3.01B2's does
    let v35 = sil(b0910).upp().and_then(|u| u.asic_id.value()).expect("asic id");
    assert_eq!((v35 >> 4) & 0xF, 3);
    assert!((v35 & 0xF) < 4);
}

// ---------------------------------------------------------------------------------------------------------------
// The whole cross-product: every identity × every board choice, with the recorded verdict. The first 36 rows are what
// the reference implementation printed for its six dies (`--flash <die> [--board <b>] --steps 0`): exit 0 with its
// `machine` line, or exit 2 with the reason after the program's and the die's prefix. The other rows are judged by
// the resolver's rules (the identities no die carries: the other corpus builds, no version, an unknown product, no
// identity).

/// The `machine` line printed for a resolved pair, as recorded.
fn machine_line(r: &Resolved, identified: bool) -> String {
    let how = if !r.board_given {
        "  (the firmware's pairing)"
    } else if r.paired {
        "  (--board; a legal pair)"
    } else if identified {
        "  (--board; legality NOT judged: no board is registered for this product)"
    } else {
        "  (--board; legality NOT judged: the image does not identify itself)"
    };
    format!(
        "machine   board {} + silicon {} + companion {}{how}",
        r.board.id, r.silicon.id, r.companion.part.id
    )
}

/// The verdict line: `0|<machine line>` or `2|why: <reason>`.
fn verdict(product: Option<&str>, version: Option<&str>, board: Option<&str>) -> String {
    match ngfxe_catalogue::resolve(&ident(product, version), board) {
        Ok(r) => format!("0|{}", machine_line(&r, product.is_some())),
        Err(e) => format!("2|why: {}", e.why),
    }
}

/// The recorded verdicts: (identity of the die, `--board`, exit code | line). The dies' identities are what the
/// reference implementation printed for them ("firmware RH-20 V a4.08 …").
const RECORDED: &[(&str, &str, &str, &str)] = &[
    (
        "RH-20",
        "a4.08",
        "-",
        "0|machine   board rh20-0901 + silicon upp8m-v3.01b2 + companion uemk-edge  (the firmware's pairing)",
    ),
    (
        "RH-20",
        "a4.08",
        "rh20-0901",
        "0|machine   board rh20-0901 + silicon upp8m-v3.01b2 + companion uemk-edge  (--board; a legal pair)",
    ),
    (
        "RH-20",
        "a4.08",
        "rh20-0910",
        "0|machine   board rh20-0910 + silicon upp8m-v3.5 + companion uemk-edge  (--board; a legal pair)",
    ),
    (
        "RH-20",
        "a4.08",
        "rh20-0913",
        "0|machine   board rh20-0913 + silicon upp8m-v3.5 + companion uemk-edge  (--board; a legal pair)",
    ),
    (
        "RH-20",
        "a4.08",
        "rm37",
        "2|why: RH-20 firmware does not run on board rm37 (Nokia 6610i (RM-37), TB3): its boards are rh20-0901, rh20-0910, rh20-0913",
    ),
    (
        "RH-20",
        "a4.08",
        "no-such-board",
        "2|why: no board 'no-such-board' is registered (--board list)",
    ),
    (
        "RH-20",
        "6.34",
        "-",
        "0|machine   board rh20-0901 + silicon upp8m-v3.01b2 + companion uemk-edge  (the firmware's pairing)",
    ),
    (
        "RH-20",
        "6.34",
        "rh20-0901",
        "0|machine   board rh20-0901 + silicon upp8m-v3.01b2 + companion uemk-edge  (--board; a legal pair)",
    ),
    (
        "RH-20",
        "6.34",
        "rh20-0910",
        "0|machine   board rh20-0910 + silicon upp8m-v3.5 + companion uemk-edge  (--board; a legal pair)",
    ),
    (
        "RH-20",
        "6.34",
        "rh20-0913",
        "0|machine   board rh20-0913 + silicon upp8m-v3.5 + companion uemk-edge  (--board; a legal pair)",
    ),
    (
        "RH-20",
        "6.34",
        "rm37",
        "2|why: RH-20 firmware does not run on board rm37 (Nokia 6610i (RM-37), TB3): its boards are rh20-0901, rh20-0910, rh20-0913",
    ),
    (
        "RH-20",
        "6.34",
        "no-such-board",
        "2|why: no board 'no-such-board' is registered (--board list)",
    ),
    (
        "RM-37",
        "3.10",
        "-",
        "0|machine   board rm37 + silicon upp8m-v2.2 + companion uemk-4.4  (the firmware's pairing)",
    ),
    (
        "RM-37",
        "3.10",
        "rh20-0901",
        "2|why: RM-37 firmware does not run on board rh20-0901 (Nokia 6220 (RH-20), HWID 0901): its boards are rm37",
    ),
    (
        "RM-37",
        "3.10",
        "rh20-0910",
        "2|why: RM-37 firmware does not run on board rh20-0910 (Nokia 6220 (RH-20), HWID 0910): its boards are rm37",
    ),
    (
        "RM-37",
        "3.10",
        "rh20-0913",
        "2|why: RM-37 firmware does not run on board rh20-0913 (Nokia 6220 (RH-20), HWID 0913 (the bench unit)): its boards are rm37",
    ),
    (
        "RM-37",
        "3.10",
        "rm37",
        "0|machine   board rm37 + silicon upp8m-v2.2 + companion uemk-4.4  (--board; a legal pair)",
    ),
    (
        "RM-37",
        "3.10",
        "no-such-board",
        "2|why: no board 'no-such-board' is registered (--board list)",
    ),
    (
        "RM-37",
        "4.10",
        "-",
        "0|machine   board rm37 + silicon upp8m-v2.2 + companion uemk-4.4  (the firmware's pairing)",
    ),
    (
        "RM-37",
        "4.10",
        "rh20-0901",
        "2|why: RM-37 firmware does not run on board rh20-0901 (Nokia 6220 (RH-20), HWID 0901): its boards are rm37",
    ),
    (
        "RM-37",
        "4.10",
        "rh20-0910",
        "2|why: RM-37 firmware does not run on board rh20-0910 (Nokia 6220 (RH-20), HWID 0910): its boards are rm37",
    ),
    (
        "RM-37",
        "4.10",
        "rh20-0913",
        "2|why: RM-37 firmware does not run on board rh20-0913 (Nokia 6220 (RH-20), HWID 0913 (the bench unit)): its boards are rm37",
    ),
    (
        "RM-37",
        "4.10",
        "rm37",
        "0|machine   board rm37 + silicon upp8m-v2.2 + companion uemk-4.4  (--board; a legal pair)",
    ),
    (
        "RM-37",
        "4.10",
        "no-such-board",
        "2|why: no board 'no-such-board' is registered (--board list)",
    ),
    (
        "RM-37",
        "4.20",
        "-",
        "0|machine   board rm37 + silicon upp8m-v2.2 + companion uemk-4.4  (the firmware's pairing)",
    ),
    (
        "RM-37",
        "4.20",
        "rh20-0901",
        "2|why: RM-37 firmware does not run on board rh20-0901 (Nokia 6220 (RH-20), HWID 0901): its boards are rm37",
    ),
    (
        "RM-37",
        "4.20",
        "rh20-0910",
        "2|why: RM-37 firmware does not run on board rh20-0910 (Nokia 6220 (RH-20), HWID 0910): its boards are rm37",
    ),
    (
        "RM-37",
        "4.20",
        "rh20-0913",
        "2|why: RM-37 firmware does not run on board rh20-0913 (Nokia 6220 (RH-20), HWID 0913 (the bench unit)): its boards are rm37",
    ),
    (
        "RM-37",
        "4.20",
        "rm37",
        "0|machine   board rm37 + silicon upp8m-v2.2 + companion uemk-4.4  (--board; a legal pair)",
    ),
    (
        "RM-37",
        "4.20",
        "no-such-board",
        "2|why: no board 'no-such-board' is registered (--board list)",
    ),
    (
        "RM-37",
        "4.40",
        "-",
        "0|machine   board rm37 + silicon upp8m-v2.2 + companion uemk-4.4  (the firmware's pairing)",
    ),
    (
        "RM-37",
        "4.40",
        "rh20-0901",
        "2|why: RM-37 firmware does not run on board rh20-0901 (Nokia 6220 (RH-20), HWID 0901): its boards are rm37",
    ),
    (
        "RM-37",
        "4.40",
        "rh20-0910",
        "2|why: RM-37 firmware does not run on board rh20-0910 (Nokia 6220 (RH-20), HWID 0910): its boards are rm37",
    ),
    (
        "RM-37",
        "4.40",
        "rh20-0913",
        "2|why: RM-37 firmware does not run on board rh20-0913 (Nokia 6220 (RH-20), HWID 0913 (the bench unit)): its boards are rm37",
    ),
    (
        "RM-37",
        "4.40",
        "rm37",
        "0|machine   board rm37 + silicon upp8m-v2.2 + companion uemk-4.4  (--board; a legal pair)",
    ),
    (
        "RM-37",
        "4.40",
        "no-such-board",
        "2|why: no board 'no-such-board' is registered (--board list)",
    ),
];

#[test]
fn cross_product_against_the_recorded_verdicts() {
    for (product, version, board, want) in RECORDED {
        let board = if *board == "-" { None } else { Some(*board) };
        assert_eq!(
            verdict(Some(product), Some(version), board),
            *want,
            "{product} {version} --board {board:?}"
        );
    }
    assert_eq!(RECORDED.len(), 36);
}

/// The identities no recorded die carries, judged by the resolver's rules. `None` product = no identity block;
/// `XX-99` = a product no pairing names.
#[test]
fn cross_product_by_the_rules() {
    let choices: [Option<&str>; 6] = [
        None,
        Some("rh20-0901"),
        Some("rh20-0910"),
        Some("rh20-0913"),
        Some("rm37"),
        Some("no-such-board"),
    ];
    let rh20_like: &[(Option<&str>, Option<&str>)] = &[
        (Some("RH-20"), Some("a4.07")),
        (Some("RH-20"), Some("5.15")),
        (Some("RH-20"), Some("6.29")),
        (Some("RH-20"), None),
    ];
    let rm37_like: &[(Option<&str>, Option<&str>)] = &[(Some("RM-37"), None)];
    let mut cases = 0usize;
    // Every RH-20 build behaves as a4.08 did in the record (no board carries a minimum); every RM-37 build as 3.10.
    for (like, reference) in [(rh20_like, ("RH-20", "a4.08")), (rm37_like, ("RM-37", "3.10"))] {
        for (p, v) in like {
            for c in choices {
                let want = verdict(Some(reference.0), Some(reference.1), c);
                assert_eq!(verdict(*p, *v, c), want, "{p:?} {v:?} --board {c:?}");
                cases += 1;
            }
        }
    }
    // An image with no identity block: FORMAT without --board; with it, the board unjudged.
    for c in choices {
        let got = verdict(None, None, c);
        let want = match c {
            None => String::from(
                "2|why: the image has no identity block, so its board is unknown; name it with --board (--board list)",
            ),
            Some("no-such-board") => String::from("2|why: no board 'no-such-board' is registered (--board list)"),
            Some(b) => {
                let r = ngfxe_catalogue::resolve(&ident(None, None), Some(b)).expect("resolves");
                assert!(r.board_given && !r.paired && r.pairing.is_none());
                format!("0|{}", machine_line(&r, false))
            }
        };
        assert_eq!(got, want, "no identity --board {c:?}");
        if let Some(b) = c.filter(|b| *b != "no-such-board") {
            assert!(
                got.ends_with("(--board; legality NOT judged: the image does not identify itself)"),
                "{b}"
            );
        }
        cases += 1;
    }
    // A product no pairing names: UNSUPPORTED without --board; with it, the board unjudged.
    for c in choices {
        let got = verdict(Some("XX-99"), Some("1.00"), c);
        match c {
            None => assert_eq!(
                got,
                "2|why: no board is registered for product XX-99; name one with --board (--board list)"
            ),
            Some("no-such-board") => assert_eq!(got, "2|why: no board 'no-such-board' is registered (--board list)"),
            Some(_) => {
                assert!(
                    got.ends_with("(--board; legality NOT judged: no board is registered for this product)"),
                    "{got}"
                )
            }
        }
        cases += 1;
    }
    // with the 36 recorded rows and the 6 of each die-less identity above: 13 identities x 6 board choices
    assert_eq!(cases + 36, 78);
}

/// A node with its board (`ResolvedNode`: what a node crate builds a node from): every registered board's one node (its
/// step node: `upp` on a UPP board, its line's on a family's in bring-up) is its only node, the board's first, and every
/// key of the board is wired to it, in the key set's order, each key's wires in theirs (one but on the 6600's Down key,
/// which drives two lines); a board of two nodes gives each node the keys wired to it, by the board's key index, as a
/// registered one does (the modem's, `cmt`, has its phone's keys here).
#[test]
fn a_resolved_node_reads_its_board() {
    use ngfxe_desc::{Key, Keypad, Node, PmicInput, ResolvedNode};
    for b in CATALOGUE.boards() {
        let id = b.step_node.id;
        if b.nodes.len() > 1 {
            let modem = ResolvedNode::of(b, "cmt").expect("the modem's node");
            assert!(std::ptr::eq(modem.node, b.step_node), "{}", b.id);
            let mut keys = Vec::new();
            for n in b.nodes {
                let of = ResolvedNode::of(b, n.id).expect("a node of the board");
                keys.extend(of.key_wires().map(|(k, _)| k));
            }
            assert_eq!(
                keys,
                (0..b.keys.keys.len()).collect::<Vec<_>>(),
                "{}: each key once",
                b.id
            );
            continue;
        }
        if b.step_node.silicon.soc == SocKind::Upp {
            assert_eq!(id, "upp", "{}: a UPP board's node", b.id);
        }
        let r = ResolvedNode::of(b, id).expect("the board's node");
        assert!(b.nodes.len() == 1 && std::ptr::eq(r.node, b.nodes[0]), "{}", b.id);
        assert!(std::ptr::eq(r.silicon(), b.nodes[0].silicon) && r.companions().len() == 1);
        let wires: Vec<(usize, KeyWire)> = r.key_wires().collect();
        let keys = b.keys.keys.iter().enumerate();
        let want: Vec<(usize, KeyWire)> = keys.flat_map(|(i, k)| k.wires.iter().map(move |w| (i, w.1))).collect();
        assert_eq!(wires, want, "{}", b.id);
        for k in b.keys.keys {
            let lines = if (b.id, k.name) == ("nhl10-8414", "down") { 2 } else { 1 };
            assert_eq!(k.wires.len(), lines, "{}: {}", b.id, k.name);
        }
        assert!(ResolvedNode::of(b, "ape").is_none());
    }
    // the Communicator's shape: the power key on the modem's PMIC, a key on the application node's matrix, a lid switch
    // both nodes read
    let one = *CATALOGUE.boards().next().expect("a board").nodes[0];
    let cmt: &'static Node = Box::leak(Box::new(Node { id: "cmt", ..one }));
    let ape: &'static Node = Box::leak(Box::new(Node { id: "ape", ..one }));
    let key = |name, wires| Key {
        name,
        functions: &[],
        wires,
        ev: Ev::c("a test"),
    };
    static A: [(&str, KeyWire); 1] = [("ape", KeyWire::Matrix { col: 1, row: 1 })];
    static P: [(&str, KeyWire); 1] = [("cmt", KeyWire::Pmic(PmicInput::Pwronx))];
    static LID: [(&str, KeyWire); 2] = [
        ("ape", KeyWire::Matrix { col: 0, row: 0 }),
        ("cmt", KeyWire::Pmic(PmicInput::Hook)),
    ];
    let keys: &'static Keypad = Box::leak(Box::new(Keypad {
        keys: Box::leak(Box::new([key("a", &A), key("power", &P), key("lid", &LID)])),
        ..Keypad::NONE
    }));
    let two: &'static Board = Box::leak(Box::new(Board {
        nodes: Box::leak(Box::new([cmt, ape])),
        step_node: cmt,
        ui_node: ape,
        keys,
        ..*CATALOGUE.boards().next().expect("a board")
    }));
    let (c, a) = (
        ResolvedNode::of(two, "cmt").expect("cmt"),
        ResolvedNode::of(two, "ape").expect("ape"),
    );
    assert!(std::ptr::eq(c.node, cmt) && std::ptr::eq(a.node, ape));
    assert_eq!(
        c.key_wires().collect::<Vec<_>>(),
        [
            (1, KeyWire::Pmic(PmicInput::Pwronx)),
            (2, KeyWire::Pmic(PmicInput::Hook))
        ]
    );
    assert_eq!(
        a.key_wires().collect::<Vec<_>>(),
        [
            (0, KeyWire::Matrix { col: 1, row: 1 }),
            (2, KeyWire::Matrix { col: 0, row: 0 })
        ]
    );
}
