// SPDX-License-Identifier: MPL-2.0

//! Every UPP board the catalogue registers, and refusals made by altering the first. Per-board values are checked in
//! `tests/tests/node_upp_board.rs`, since this crate's code may not name a board (the model-names rule).

use alloc::boxed::Box;
use alloc::string::ToString;
use alloc::vec::Vec;

use ngfxe_catalogue::CATALOGUE;
use ngfxe_desc::companion::uem::{UemCond, UemFacts, UemLoop};
use ngfxe_desc::soc::upp::UppPoint;
use ngfxe_desc::{
    Attach, Board, Companion, CompanionFacts, CompanionPart, CompanionSetup, Endpoint, Ev, Fact, Fitment, Key, KeyWire,
    Keypad, Link, LinkKind, MemPackage, ModelKey, Node, NorDie, Part, PartRef, PmicInput, RamDie, RamKind, SiliconRev,
    SocFacts,
};

use super::{FmModel, KeyLine, Missing, NOR_MAX_REGIONS, XbusPins, board_facts};

/// A resolved board: the board, its step node, the node's silicon, its first companion.
type Resolved = (&'static Board, &'static Node, &'static SiliconRev, &'static Companion);

/// `t`, leaked for the test binary's life.
fn leak<T>(t: T) -> &'static T {
    Box::leak(Box::new(t))
}

/// Every UPP board the catalogue registers, resolved.
fn upp_boards() -> Vec<Resolved> {
    CATALOGUE
        .boards()
        .filter_map(|b| {
            let n = b.step_node;
            let s = Some(n.silicon).filter(|s| s.upp().is_some())?;
            Some((b, n, s, n.companion()?))
        })
        .collect()
}

/// The first of them: what the refusal tests alter.
fn base() -> Resolved {
    upp_boards().into_iter().next().expect("a UPP board is registered")
}

/// The `memory` line's package matches the catalogue's (`--board list`) on every UPP board.
#[test]
fn the_memory_package_is_the_catalogues() {
    for (b, n, s, c) in upp_boards() {
        let bf = board_facts(b, n, s, c).expect("a registered UPP board's facts");
        let ours = bf.memory_package.map(|p| (p.refdes, p.code, p.desc, p.die));
        let theirs = ngfxe_catalogue::one_package(b).map(|p| (p.refdes, p.code, p.desc, p.die));
        assert_eq!(ours, theirs, "{}", b.id);
    }
}

/// Whether a part attaches at a point `pred` accepts.
fn at(part: &Part, pred: impl Fn(&UppPoint) -> bool) -> bool {
    part.attaches(|a| matches!(a, Attach::Upp(p) if pred(p)))
}

/// The part of `node` at a point `pred` accepts.
fn part_at(node: &Node, pred: impl Fn(&UppPoint) -> bool) -> &'static Part {
    node.parts
        .iter()
        .copied()
        .find(|p| at(p, &pred))
        .expect("a part at the point")
}

/// `node` with each part mapped through `f`.
fn map_parts(node: &'static Node, f: impl Fn(&'static Part) -> &'static Part) -> &'static Node {
    let parts: Vec<&'static Part> = node.parts.iter().copied().map(f).collect();
    leak(Node {
        parts: Box::leak(parts.into_boxed_slice()),
        ..*node
    })
}

/// `node` with only the parts `keep` keeps.
fn keep_parts(node: &'static Node, keep: impl Fn(&Part) -> bool) -> &'static Node {
    let parts: Vec<&'static Part> = node.parts.iter().copied().filter(|p| keep(p)).collect();
    leak(Node {
        parts: Box::leak(parts.into_boxed_slice()),
        ..*node
    })
}

/// The memory package a part fits.
fn package(p: &Part) -> &'static MemPackage {
    match p.fit.default_part() {
        Some(PartRef::Mem(pkg)) => pkg,
        _ => panic!("not a memory package"),
    }
}

/// Every registered UPP board builds, keeping the descriptors' order of nets, TESTIF lines, loops and panels (the
/// default first).
#[test]
fn every_registered_upp_board_builds() {
    let boards = upp_boards();
    assert!(!boards.is_empty());
    for (b, n, s, c) in boards {
        let f = board_facts(b, n, s, c).unwrap_or_else(|e| panic!("board {}: {e}", b.id));
        assert_eq!((f.board_id, f.silicon_id, f.companion_id), (b.id, s.id, c.part.id));
        // a modem beside an application processor may have no display of its own
        let lcd = n.parts.iter().find(|p| at(p, |q| matches!(q, UppPoint::Lcd { .. })));
        assert!(lcd.is_some() || b.nodes.len() > 1, "{}", b.id);
        if let Some(PartRef::Panel(p)) = lcd.and_then(|l| l.fit.default_part()) {
            assert_eq!(f.panels.first(), Some(&p.id));
        }
        assert_eq!(f.panels.len(), lcd.map_or(0, |l| l.fit.parts().len()));
        let Some(w) = f.wiring else {
            continue;
        };
        let nets = n
            .links
            .iter()
            .filter(|l| matches!(l.kind, LinkKind::Net(_)))
            .map(|l| (l.a.pin(), l.b.pin()));
        assert!(w.net.iter().map(|x| (x.upp_pin, x.peer_pin)).eq(nets));
        let lines = s.upp().and_then(|u| u.testif_lines.value()).unwrap_or_default();
        assert!(
            w.line
                .iter()
                .map(|l| (l.line, l.genio, l.upp_in, l.pin))
                .eq(lines.iter().map(|l| (l.line, l.genio, l.upp_in, l.pin)))
        );
        let loops = c.part.uem().and_then(|u| u.loops.value()).unwrap_or_default();
        assert_eq!(w.loops.len(), loops.len());
        for (x, y) in w.loops.iter().zip(loops) {
            assert_eq!(
                (x.from, x.to, x.gate, x.gate_level, x.idle),
                (y.from, y.to, y.gate, y.gate_level, y.idle)
            );
            assert!(
                x.cond
                    .iter()
                    .map(|k| (k.reg, k.mask, k.eq, k.device))
                    .eq(y.conds.iter().map(|k| (k.reg, k.mask, k.eq, k.device)))
            );
        }
    }
}

/// A UPP board with only its NOR fitted is valid: the chip-select window for external RAM is open, not a refusal.
#[test]
fn a_board_without_external_ram_has_no_ram_facts() {
    let (b, n, s, c) = base();
    let n = map_parts(n, |p| {
        if !at(p, |q| matches!(q, UppPoint::ExtRam { .. })) {
            return p;
        }
        let attach: Vec<Attach> = p
            .attach
            .iter()
            .copied()
            .filter(|a| !matches!(a, Attach::Upp(UppPoint::ExtRam { .. })))
            .collect();
        leak(Part {
            attach: Box::leak(attach.into_boxed_slice()),
            ..*p
        })
    });
    let f = board_facts(b, n, s, c).expect("a board may omit external RAM");
    assert_eq!(f.sram, super::MemWin { base: 0, bytes: 0 });
    assert_eq!(f.sram_device_bytes, 0);
    assert_eq!(f.sram_kind, super::RAM_SRAM);
    assert!(f.memory_package.is_none());
}

/// Every registered UPP board's clock graph states the node's time base (the master clock, and the step as the
/// reference clock), which the node counts in as a constant.
#[test]
fn every_registered_upp_board_states_the_nodes_time_base() {
    let boards = upp_boards();
    assert!(!boards.is_empty());
    for (b, ..) in boards {
        assert_eq!(
            b.clocks.master_hz.value(),
            Some(crate::TIME_BASE.master_hz()),
            "board {}: the master",
            b.id
        );
        assert_eq!(
            b.clocks.reference().and_then(|c| c.hz.value()),
            Some(crate::TIME_BASE.step_hz()),
            "board {}: the reference clock",
            b.id
        );
    }
}

/// An unknown fact refuses the board with the descriptor's reason.
#[test]
fn an_unknown_fact_refuses_with_its_reason() {
    let (b, n, s, c) = base();
    let mut die = *s;
    if let SocFacts::Upp(u) = &mut die.facts {
        u.asic_id = Fact::Unknown("never read on this die");
    }
    let e = board_facts(b, n, leak(die), c).unwrap_err();
    assert_eq!(
        e,
        Missing {
            what: "the ASIC id",
            why: "never read on this die".into(),
        }
    );
    assert_eq!(e.to_string(), "the ASIC id: never read on this die");
}

/// A contested fact gives its chosen candidate.
#[test]
fn a_contested_fact_gives_the_chosen_candidate() {
    const IDS: &[(u16, Ev)] = &[(0x0AAA, Ev::u("one")), (0x0BBB, Ev::s("the other"))];
    let (b, n, s, c) = base();
    let mut die = *s;
    if let SocFacts::Upp(u) = &mut die.facts {
        u.asic_id = Fact::Candidates { values: IDS, chosen: 1 };
    }
    assert_eq!(board_facts(b, n, leak(die), c).map(|f| f.asic_id), Ok(0x0BBB));
}

/// An SDRAM die is refused.
#[test]
fn an_sdram_die_is_refused() {
    let (b, n, s, c) = base();
    let n = map_parts(n, |p| {
        if !at(p, |q| matches!(q, UppPoint::ExtRam { .. })) {
            return p;
        }
        let pkg = package(p);
        let ram = pkg.ram.expect("a RAM die");
        let ram = leak(RamDie {
            kind: Fact::c(RamKind::Sdram, "a test"),
            ..*ram
        });
        let pkg = leak(MemPackage { ram: Some(ram), ..*pkg });
        leak(Part {
            fit: Fitment::One(PartRef::Mem(pkg)),
            ..*p
        })
    });
    assert_eq!(board_facts(b, n, s, c).unwrap_err().what, "the RAM die's kind");
}

/// A sector map the NOR model cannot hold is refused, never cut short.
#[test]
fn a_sector_map_past_the_model_is_refused() {
    const REGION: ngfxe_desc::NorRegion = ngfxe_desc::NorRegion {
        first_off: 0,
        sector_bytes: 0x1000,
        count: 1,
    };
    const TOO_MANY: &[ngfxe_desc::NorRegion] = &[REGION; NOR_MAX_REGIONS + 1];
    let (b, n, s, c) = base();
    let n = map_parts(n, |p| {
        if !at(p, |q| matches!(q, UppPoint::FlashCs0)) {
            return p;
        }
        let pkg = package(p);
        let nor = pkg.nor.expect("a NOR die");
        let geometry = leak(ngfxe_desc::NorGeometry {
            regions: Fact::d(TOO_MANY, "a test"),
            ..*nor.geometry
        });
        let nor = leak(NorDie { geometry, ..*nor });
        let pkg = leak(MemPackage { nor: Some(nor), ..*pkg });
        leak(Part {
            fit: Fitment::One(PartRef::Mem(pkg)),
            ..*p
        })
    });
    assert_eq!(board_facts(b, n, s, c).unwrap_err().what, "the NOR die's sector map");
}

/// A companion with no register model is refused; so is an unrecorded setup, with its evidence.
#[test]
fn an_unanswered_companion_is_refused() {
    let (b, n, s, c) = base();
    let part = leak(CompanionPart {
        model: Fact::c(ModelKey("no-such-model"), "a test"),
        ..*c.part
    });
    let e = board_facts(b, n, s, leak(Companion { part, ..*c })).unwrap_err();
    assert_eq!(e.what, "the companion's register model");
    let unrecorded = leak(Companion {
        setup: CompanionSetup::Unrecorded(Ev::u("no setup read")),
        ..*c
    });
    let e = board_facts(b, n, s, unrecorded).unwrap_err();
    assert_eq!(
        (e.what, e.why.as_str()),
        ("the board's setup of its companion", "no setup read")
    );
}

/// A die with no revision row (a registered die's facts under another id) is refused.
#[test]
fn a_die_with_no_revision_row_is_refused() {
    let (b, n, s, c) = base();
    let other = leak(SiliconRev { id: "upp4m-v3.0", ..*s });
    let e = board_facts(b, n, other, c).unwrap_err();
    assert_eq!(
        (e.what, e.why.as_str()),
        (
            "the die's block revision",
            "silicon upp4m-v3.0 has no block revision in this node crate"
        )
    );
}

/// Two parts at one attachment point are refused.
#[test]
fn two_parts_at_one_point_are_refused() {
    let (b, n, s, c) = base();
    let ir = part_at(n, |q| matches!(q, UppPoint::Ir { .. }));
    let parts: Vec<&'static Part> = n.parts.iter().copied().chain([ir]).collect();
    let n = leak(Node {
        parts: Box::leak(parts.into_boxed_slice()),
        ..*n
    });
    assert_eq!(board_facts(b, n, s, c).unwrap_err().what, "the IrDA transceiver");
}

/// The panels list the default first, then the rest in the fitment's order.
#[test]
fn the_default_panel_comes_first() {
    let (b, n, s, c) = base();
    let lcd = part_at(n, |q| matches!(q, UppPoint::Lcd { .. }));
    let listed = lcd.fit.parts();
    let Some(last) = listed.len().checked_sub(1) else {
        panic!("no panel is listed");
    };
    let n = map_parts(n, |p| {
        if !core::ptr::eq(p, lcd) {
            return p;
        }
        leak(Part {
            fit: Fitment::Alternatives {
                parts: listed,
                default: last,
                ev: Ev::s("a test"),
            },
            ..*p
        })
    });
    let id = |r: &PartRef| match r {
        PartRef::Panel(p) => p.id,
        _ => panic!("not a panel"),
    };
    let mut want: Vec<&str> = listed.get(last).map(id).into_iter().collect();
    want.extend(listed.iter().take(last).map(id));
    assert_eq!(board_facts(b, n, s, c).map(|f| f.panels), Ok(want));
}

/// A node with no part at the UIF's LCD link has no display: no panel and no link, the rest of its facts the same.
#[test]
fn a_node_with_no_display_has_no_panel() {
    let (b, n, s, c) = base();
    let shown = board_facts(b, n, s, c).expect("a registered UPP board's facts");
    let n = keep_parts(n, |p| !at(p, |q| matches!(q, UppPoint::Lcd { .. })));
    let f = board_facts(b, n, s, c).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((f.panels.len(), f.lcd), (0, None));
    assert!(shown.lcd.is_some());
    assert_eq!((f.camera, f.flash_bytes), (shown.camera, shown.flash_bytes));
}

/// A node without self-test nets has no wiring. The FM tuner is a separate part on GenIO 8, 11 and 12 whatever the
/// nets; without the receiver there is none.
#[test]
fn the_wiring_follows_the_nets_and_the_tuner_its_part() {
    let (b, n, s, c) = base();
    let fm = board_facts(b, n, s, c).map(|f| f.fm);
    if let Ok(Some(f)) = fm {
        assert_eq!((f.wr, f.clk, f.data), (8, 11, 12));
        assert_eq!(
            f.model,
            FmModel::Tea5767 {
                write_level: true,
                status: [0, 0]
            }
        );
    }
    let bare = leak(Node { links: &[], ..*n });
    assert_eq!(
        board_facts(b, bare, s, c).map(|f| (f.wiring.is_none(), f.fm)),
        fm.map(|fm| (true, fm))
    );
    let no_fm = keep_parts(n, |p| !at(p, |q| matches!(q, UppPoint::Genio3Wire { .. })));
    assert_eq!(board_facts(b, no_fm, s, c).map(|f| f.fm), Ok(None));
}

/// A UEMEK companion builds with that backend, and a loop's condition keeps its CBUS device.
#[test]
fn a_uemek_companion_builds_with_its_backend_and_its_loops_devices() {
    static LOOPS: [UemLoop; 1] = [UemLoop {
        from: "EARDATA",
        to: "MICDATA",
        gate: None,
        gate_level: 1,
        idle: 0,
        conds: &[UemCond {
            reg: 0x18,
            mask: 0x0008,
            eq: 0x0008,
            device: Some(2),
        }],
    }];
    let (b, n, s, c) = base();
    let CompanionFacts::Uem(facts) = c.part.facts else {
        panic!("the base board's companion is a UEM-family part");
    };
    let part = leak(CompanionPart {
        model: Fact::c(ModelKey("uemek"), "a test"),
        facts: CompanionFacts::Uem(UemFacts {
            loops: Fact::Known(&LOOPS, Ev::d("a test")),
            ..facts
        }),
        ..*c.part
    });
    let f = board_facts(b, n, s, leak(Companion { part, ..*c })).expect("the board builds");
    assert_eq!(f.uem_backend, ngfxe_pmic_uem::Backend::Uemek);
    let w = f.wiring.expect("the base board's self-test wiring");
    assert_eq!(w.loops.len(), 1);
    assert_eq!(
        *w.loops[0].cond,
        [ngfxe_ip_upp::stwire::PwCond {
            reg: 0x18,
            mask: 0x0008,
            eq: 0x0008,
            device: Some(2),
        }]
    );
}

/// `board` with the key set `keys`.
fn with_keys(board: &'static Board, keys: Vec<Key>) -> &'static Board {
    leak(Board {
        keys: leak(Keypad {
            keys: Box::leak(keys.into_boxed_slice()),
            ..Keypad::NONE
        }),
        ..*board
    })
}

fn key(name: &'static str, wires: &'static [(&'static str, KeyWire)]) -> Key {
    Key {
        name,
        functions: &[],
        wires,
        ev: Ev::s("a test"),
    }
}

/// The node's keys are the board's keys wired to it, under their key-set index: each key of a registered board once,
/// another node's key left out, a key wired here twice as two wires.
#[test]
fn the_keys_are_the_boards_wired_to_this_node() {
    for (b, n, s, c) in upp_boards() {
        let keys = board_facts(b, n, s, c).expect("the facts").keys;
        let ids: Vec<u16> = keys.iter().map(|(k, _)| *k).collect();
        // on a board of one node every key is wired here
        let here = |k: &Key| b.nodes.len() == 1 || k.wires.iter().any(|(node, _)| *node == n.id);
        let wired: Vec<u16> = (0..)
            .zip(b.keys.keys)
            .filter(|(_, k)| here(k))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(ids, wired, "{}", b.id);
    }
    let (b, n, s, c) = base();
    static ELSEWHERE: [(&str, KeyWire); 1] = [("ape", KeyWire::Matrix { col: 1, row: 1 })];
    let here: &'static [(&'static str, KeyWire)] = leak([(n.id, KeyWire::Matrix { col: 2, row: 3 })]);
    let twice: &'static [(&'static str, KeyWire)] = leak([
        (n.id, KeyWire::Matrix { col: 0, row: 4 }),
        ("ape", KeyWire::Matrix { col: 0, row: 0 }),
        (n.id, KeyWire::Pmic(PmicInput::Pwronx)),
    ]);
    let board = with_keys(
        b,
        alloc::vec![key("a", &ELSEWHERE), key("5", here), key("power", twice)],
    );
    assert_eq!(
        board_facts(board, n, s, c).map(|f| f.keys),
        Ok(alloc::vec![
            (1, KeyLine::Matrix { col: 2, row: 3 }),
            (2, KeyLine::Matrix { col: 0, row: 4 }),
            (2, KeyLine::Power),
        ])
    );
    // every input of the PMIC a board names as a key
    let all: &'static [(&'static str, KeyWire)] = leak([
        (n.id, KeyWire::Pmic(PmicInput::Charger)),
        (n.id, KeyWire::Pmic(PmicInput::Headset)),
        (n.id, KeyWire::Pmic(PmicInput::Hook)),
        (n.id, KeyWire::Pmic(PmicInput::SimOut)),
    ]);
    let lines: Vec<KeyLine> = board_facts(with_keys(b, alloc::vec![key("all", all)]), n, s, c)
        .expect("the facts")
        .keys
        .into_iter()
        .map(|(_, l)| l)
        .collect();
    assert_eq!(
        lines,
        [KeyLine::Charger, KeyLine::Headset, KeyLine::Hook, KeyLine::SimOut]
    );
    assert!(lines.iter().filter(|l| l.is_plug()).count() == 3 && !KeyLine::Power.is_plug());
    // a board with no key set builds, with no keys
    assert_eq!(
        board_facts(with_keys(b, Vec::new()), n, s, c).map(|f| f.keys),
        Ok(Vec::new())
    );
}

/// Pin keys (bank × 16 + line) and port-line keys become the node's wires; a pin past the PUP's 48, a line past the
/// UIF's two ports of eight or a matrix column on a pin refuses the board; another node's wire is left out.
#[test]
fn keys_on_pins_and_lines_are_built_and_past_the_die_refused() {
    let (b, n, s, c) = base();
    let pin: &'static [(&'static str, KeyWire)] = leak([(n.id, KeyWire::Pin { bank: 0, line: 0 })]);
    let line: &'static [(&'static str, KeyWire)] = leak([(n.id, KeyWire::Line { port: 1, bit: 5 })]);
    let right: &'static [(&'static str, KeyWire)] = leak([(n.id, KeyWire::Line { port: 0, bit: 0 })]);
    let high: &'static [(&'static str, KeyWire)] = leak([(n.id, KeyWire::Pin { bank: 2, line: 15 })]);
    let board = with_keys(
        b,
        alloc::vec![
            key("left", line),
            key("5", &[]),
            key("right", right),
            key("select", pin),
            key("hi", high)
        ],
    );
    assert_eq!(
        board_facts(board, n, s, c).map(|f| f.keys),
        Ok(alloc::vec![
            (0, KeyLine::Line { port: 1, bit: 5 }),
            (2, KeyLine::Line { port: 0, bit: 0 }),
            (3, KeyLine::Pin { pin: 0 }),
            (4, KeyLine::Pin { pin: 47 }),
        ])
    );
    let past: &'static [(&'static str, KeyWire)] = leak([(n.id, KeyWire::Pin { bank: 3, line: 0 })]);
    let e = board_facts(with_keys(b, alloc::vec![key("select", past)]), n, s, c).unwrap_err();
    assert_eq!(
        e.to_string(),
        "the keys: key 'select' is on a pin of the die (bank 3, line 0) past the PUP's 48 GenIO pins"
    );
    let wide: &'static [(&'static str, KeyWire)] = leak([(n.id, KeyWire::Pin { bank: 0, line: 16 })]);
    assert!(board_facts(with_keys(b, alloc::vec![key("select", wide)]), n, s, c).is_err());
    let off: &'static [(&'static str, KeyWire)] = leak([(n.id, KeyWire::Line { port: 2, bit: 0 })]);
    let e = board_facts(with_keys(b, alloc::vec![key("left", off)]), n, s, c).unwrap_err();
    assert_eq!(
        e.to_string(),
        "the keys: key 'left' grounds a line of a keypad port (port 2, bit 0) past the UIF's two ports of eight lines"
    );
    let column: &'static [(&'static str, KeyWire)] = leak([(
        n.id,
        KeyWire::PinMatrix {
            bank: 1,
            line: 2,
            row: 3,
        },
    )]);
    let e = board_facts(with_keys(b, alloc::vec![key("clear", column)]), n, s, c).unwrap_err();
    assert_eq!(
        e.to_string(),
        "the keys: key 'clear' joins a pin of the die (bank 1, line 2) to keypad row 3: a matrix column on a pin, which \
         the UPP node's keypad does not scan"
    );
    static THEIRS: [(&str, KeyWire); 1] = [("ape", KeyWire::Pin { bank: 1, line: 2 })];
    assert_eq!(
        board_facts(with_keys(b, alloc::vec![key("lid", &THEIRS)]), n, s, c).map(|f| f.keys),
        Ok(Vec::new())
    );
}

const XBUS: LinkKind = LinkKind::Xbus {
    baud: Fact::s(1_000_000, "a test"),
    start_ms: None,
};

/// The boot ROM's time is that of the link's near end alone; a link without one gives none.
#[test]
fn the_boot_roms_time_is_the_near_ends() {
    let (b, n, s, c) = base();
    let far: &'static Node = leak(Node { id: "far", ..*n });
    let time = |links: Vec<Link>| {
        let board = leak(Board {
            links: Box::leak(links.into_boxed_slice()),
            ..*b
        });
        super::xbus::start_ms(board, n)
    };
    let timed = LinkKind::Xbus {
        baud: Fact::s(1_000_000, "a test"),
        start_ms: Some(Fact::s(600, "a test")),
    };
    assert_eq!(time(Vec::new()), Ok(0));
    assert_eq!(time(alloc::vec![link(XBUS, (n, "A"), (far, "B"))]), Ok(0));
    assert_eq!(time(alloc::vec![link(timed, (n, "A"), (far, "B"))]), Ok(600));
    assert_eq!(time(alloc::vec![link(timed, (far, "B"), (n, "A"))]), Ok(0));
    assert_eq!(board_facts(b, n, s, c).map(|f| f.start_ms), Ok(0));
}

/// One link of a two-node board, from pin `a` to pin `b`.
fn link(kind: LinkKind, a: (&'static Node, &'static str), b: (&'static Node, &'static str)) -> Link {
    Link {
        kind,
        a: Endpoint::Node(a.0, a.1),
        b: Endpoint::Node(b.0, b.1),
        ev: Ev::s("a test"),
    }
}

/// The inter-processor UART and its four lines come from the board's links at this node, whichever end is written
/// first; a board without the UART has none, and one that wires it elsewhere, or a line badly, is refused.
#[test]
fn the_inter_processor_uart_takes_the_boards_links() {
    let (b, n, s, c) = base();
    let far: &'static Node = leak(Node { id: "far", ..*n });
    let facts = |links: Vec<Link>| {
        let board = leak(Board {
            links: Box::leak(links.into_boxed_slice()),
            ..*b
        });
        board_facts(board, n, s, c).map(|f| f.xbus)
    };
    let good = || {
        alloc::vec![
            link(XBUS, (n, "LPRF UART"), (far, "UART2")),
            link(LinkKind::Rts, (n, "GENIO21"), (far, "CTS")),
            link(LinkKind::Rts, (far, "RTS"), (n, "GENIO18")),
            link(LinkKind::Wake, (n, "GENIO41"), (far, "IN")),
            link(LinkKind::Wake, (far, "OUT"), (n, "GENIO43")),
        ]
    };
    let pins = Some(XbusPins {
        rts: 21,
        cts: 18,
        wake_out: (1, 1),
        wake_in: (1, 3),
        purx: false,
        voice: false,
    });
    assert_eq!(facts(good()), Ok(pins));
    let delay = LinkKind::NetDelay {
        ns: Fact::s(130_000_000, "a test"),
    };
    let mut reset = good();
    reset.push(link(delay, (n, "PURX"), (far, "PURX")));
    let held = pins.map(|p| XbusPins { purx: true, ..p });
    assert_eq!(facts(reset), Ok(held), "the far end's reset too");
    let mut speaking = good();
    speaking.push(link(LinkKind::Xabus, (n, "DSPSIO"), (far, "MCSI_2")));
    let voice = pins.map(|p| XbusPins { voice: true, ..p });
    assert_eq!(facts(speaking), Ok(voice), "the voice bus too");
    let mut turned = good();
    turned[0] = link(XBUS, (far, "UART2"), (n, "LPRF UART"));
    assert_eq!(facts(turned), Ok(pins));
    assert_eq!(facts(Vec::new()), Ok(None));
    // a UART between two other nodes is not this one's
    assert_eq!(facts(alloc::vec![link(XBUS, (far, "A"), (far, "B"))]), Ok(None));

    let refused = |at: usize, with: Option<Link>| {
        let mut links = good();
        match with {
            Some(l) => links[at] = l,
            None => drop(links.remove(at)),
        }
        facts(links).unwrap_err().to_string()
    };
    let what = "the inter-processor UART: ";
    assert_eq!(
        refused(0, Some(link(XBUS, (n, "FBUS"), (far, "UART2")))),
        alloc::format!("{what}it is wired to 'FBUS', and the node joins only 'LPRF UART'")
    );
    assert_eq!(
        refused(2, None),
        alloc::format!("{what}the board does not wire the clear to send")
    );
    assert_eq!(
        refused(2, Some(link(LinkKind::Rts, (n, "GENIO20"), (far, "CTS")))),
        alloc::format!("{what}two links carry the request to send at node '{}'", n.id)
    );
    assert_eq!(
        refused(1, Some(link(LinkKind::Rts, (n, "GENIO41"), (far, "CTS")))),
        alloc::format!("{what}the request to send is on GenIO 41, not one of the PUP's")
    );
    assert_eq!(
        refused(4, Some(link(LinkKind::Wake, (far, "OUT"), (n, "GENIO18")))),
        alloc::format!("{what}the wake line in is on GenIO 18, not one of the UIF's")
    );
    assert_eq!(
        refused(3, Some(link(LinkKind::Wake, (n, "IRRX"), (far, "IN")))),
        alloc::format!("{what}the wake line out is on 'IRRX', not a GenIO pin")
    );
    assert_eq!(
        refused(4, Some(link(delay, (n, "PURX2"), (far, "PURX")))),
        alloc::format!("{what}the far end's reset is on 'PURX2', and the node drives it from 'PURX'")
    );
    let mut elsewhere = good();
    elsewhere.push(link(LinkKind::Xabus, (n, "CDI"), (far, "MCSI_2")));
    assert_eq!(
        facts(elsewhere).unwrap_err().to_string(),
        alloc::format!("{what}the voice bus is on 'CDI', and the node joins only 'DSPSIO'")
    );
}
