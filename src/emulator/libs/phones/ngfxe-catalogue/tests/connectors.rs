// SPDX-License-Identifier: MPL-2.0

//! A board's connectors held to its key set (`ngfxe_catalogue::connectors`): every registered board keeps the rules,
//! with the pinned ids; each rule refuses a board that breaks it; a plug finds its key.

#![cfg(feature = "upp")] // the pinned entries are the upp family's

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::connectors::{check, plug_key, plug_of};
use ngfxe_desc::companion::uem::UemPin;
use ngfxe_desc::{
    Accessory, AccessoryKind, Board, CompanionPin, Connector, ConnectorKind, ConnectorPoint, Ev, KeyFunction, PointAt,
};
use ngfxe_products_upp::shared::accessories as accessory;

/// Every registered board keeps the rules and its pinned connector IDs. Each pin accessory finds the plug key the
/// window presses for it. A shell, fitted when the phone is made, finds none. A board of a family being brought up that
/// declares no connector yet (the 6230's, where the `tiku` family is built in) keeps the rules and is held to no ids.
#[test]
fn every_registered_board_keeps_the_rules() {
    let mut n = 0;
    let mut covers = 0;
    for b in CATALOGUE.boards() {
        n += 1;
        assert_eq!(check(b), Vec::<String>::new(), "{}", b.id);
        let ids: Vec<&str> = b.connectors.iter().map(|c| c.id).collect();
        // a headset's socket beside the charger's, and no Pop-Port
        if ["nhl10-8414", "nhm7-0801", "rh18-0881", "rh64-r1", "rm4-0532"].contains(&b.id) {
            assert_eq!(ids, ["charger-jack", "headset-jack", "sim"], "{}", b.id);
            for (connector, accessory, key) in [
                ("charger-jack", "charger", "charger"),
                ("headset-jack", "headset", "headset"),
                ("sim", "sim-card", "simout"),
            ] {
                let (a, i) = plug_of(b, connector, accessory).expect("a plug");
                assert_eq!((a.id, b.keys.keys[i].name), (accessory, key));
            }
            continue;
        }
        let bringup = CATALOGUE.families.iter().any(|f| {
            f.status == ngfxe_desc::FamilyStatus::Bringup
                && f.products.iter().any(|p| p.boards.iter().any(|x| x.id == b.id))
        });
        if ids.is_empty() && bringup {
            continue;
        }
        if ids.len() == 4 {
            covers += 1;
            assert_eq!(ids, ["charger-jack", "pop-port", "sim", "cover"], "{}", b.id);
            // the shell the board's cover takes (the 3220's Fun Shell, the 5140's GPS shell): a model, no key
            let shell = b.connectors[3].options[0].id;
            assert_eq!(
                plug_of(b, "cover", shell).unwrap_err(),
                format!("no key of board {} carries the {shell}", b.id)
            );
            continue;
        }
        assert_eq!(ids, ["charger-jack", "pop-port", "sim"], "{}", b.id);
        for (connector, acc, key) in [
            ("charger-jack", "charger", "charger"),
            ("pop-port", "headset", "headset"),
            ("sim", "sim-card", "simout"),
        ] {
            let (a, i) = plug_of(b, connector, acc).expect("a plug");
            assert_eq!((a.id, b.keys.keys[i].name), (acc, key), "{}", b.id);
        }
        assert_eq!(
            plug_of(b, "pop-port", "charger").unwrap_err(),
            format!("the pop-port of board {} does not take a charger", b.id)
        );
        assert_eq!(
            plug_of(b, "cover", "charger").unwrap_err(),
            format!("board {} has no connector cover", b.id)
        );
    }
    assert!(n >= 4, "the four reference boards at least");
    assert!(covers >= 1, "the 3220's board has its cover's contacts");
}

/// A modelled accessory sits at functional-cover contacts with a line on a pin of the node; at another kind of
/// connector, or one with no pin, it is refused.
#[test]
fn a_model_accessory_is_fitted_at_a_cover_s_contacts() {
    static SHELL: Accessory = Accessory {
        id: "fun-shell",
        title: "Fun Shell",
        kind: AccessoryKind::Model,
        drawn_lights: &[],
        ev: Ev::c("a test"),
    };
    let pin = ConnectorPoint {
        line: "INT",
        node: "upp",
        at: PointAt::Pin { pin: 25 },
        ev: Ev::c("a test"),
    };
    let cover = |kind, points: Vec<ConnectorPoint>| Connector {
        id: "cover",
        kind,
        points: leak(points),
        options: leak(vec![&SHELL]),
        default: None,
        ev: Ev::c("a test"),
    };
    let base: Vec<Connector> = CATALOGUE.boards().next().expect("a board").connectors.to_vec();
    let with_cover = |c: Connector| {
        let mut cs = base.clone();
        cs.push(c);
        with(leak(cs))
    };
    let fine = with_cover(cover(ConnectorKind::FunctionalCover, vec![pin]));
    assert_eq!(check(&fine), Vec::<String>::new());
    let id = fine.id;
    assert!(
        check(&with_cover(cover(ConnectorKind::PopPort, vec![pin]))).contains(&format!(
            "board {id}: connector cover: accessory fun-shell: a model of its own is fitted at a functional cover's \
             contacts, not a pop-port"
        ))
    );
    assert!(
        check(&with_cover(cover(ConnectorKind::FunctionalCover, vec![]))).contains(&format!(
            "board {id}: connector cover: accessory fun-shell: its connector has no line on a pin of the node"
        ))
    );
}

/// A test's board: the first registered one, with `connectors` in place of its own.
fn with(connectors: &'static [Connector]) -> Board {
    Board {
        connectors,
        ..**CATALOGUE.boards().collect::<Vec<_>>().first().expect("a board")
    }
}

fn point(node: &'static str, index: u8, pin: UemPin) -> ConnectorPoint {
    ConnectorPoint {
        line: "L",
        node,
        at: PointAt::Companion {
            index,
            pin: CompanionPin::Uem(pin),
        },
        ev: Ev::c("a test"),
    }
}

fn leak<T>(v: Vec<T>) -> &'static [T] {
    Box::leak(v.into_boxed_slice())
}

fn connector(id: &'static str, points: Vec<ConnectorPoint>, options: Vec<&'static Accessory>) -> Connector {
    Connector {
        id,
        kind: ConnectorKind::PopPort,
        points: leak(points),
        options: leak(options),
        default: None,
        ev: Ev::c("a test"),
    }
}

/// Each rule refuses: an id not kebab-case, a connector twice, one that takes nothing, a default it does not take, a
/// line to a node or a companion the board has not, an accessory's key wired to no pin among its lines, an accessory at
/// two connectors, a plug key no connector reaches.
#[test]
fn each_rule_refuses_in_words() {
    let jack = || {
        connector(
            "charger-jack",
            vec![point("upp", 0, UemPin::Vchar)],
            vec![&accessory::CHARGER],
        )
    };
    let port = || {
        connector(
            "pop-port",
            vec![point("upp", 0, UemPin::HeadInt)],
            vec![&accessory::HEADSET],
        )
    };
    let sim = || {
        connector(
            "sim",
            vec![point("upp", 0, UemPin::SimCardDet)],
            vec![&accessory::SIM_CARD],
        )
    };
    // the three pinned connectors, written out: no finding
    let fine = with(leak(vec![jack(), port(), sim()]));
    assert_eq!(check(&fine), Vec::<String>::new());
    let id = fine.id;
    let finds = |cs: Vec<Connector>| check(&with(leak(cs)));
    // an id not kebab-case; a connector listed twice
    let mut bad = jack();
    bad.id = "Charger_Jack";
    assert!(
        finds(vec![bad, port(), sim()])
            .contains(&format!("board {id}: connector Charger_Jack: its id is not kebab-case"))
    );
    assert!(
        finds(vec![jack(), jack(), port(), sim()])
            .iter()
            .any(|f| f.ends_with("charger-jack: listed twice"))
    );
    // one that takes nothing (and so its plug key is reached by none); a default it does not take
    let empty = connector("charger-jack", vec![point("upp", 0, UemPin::Vchar)], vec![]);
    let f = finds(vec![empty, port(), sim()]);
    assert!(
        f.contains(&format!("board {id}: connector charger-jack: takes no accessory")),
        "{f:?}"
    );
    assert!(f.contains(&format!(
        "board {id}: the plug key charger is reached by no connector's accessory"
    )));
    let mut odd = sim();
    odd.default = Some(&accessory::HEADSET);
    assert!(finds(vec![jack(), port(), odd]).contains(&format!(
        "board {id}: connector sim: its default, headset, is none of its options"
    )));
    // a line to a node the board has not, to a companion its node has not
    let lost = connector(
        "charger-jack",
        vec![point("ape", 0, UemPin::Vchar)],
        vec![&accessory::CHARGER],
    );
    assert!(finds(vec![lost, port(), sim()]).contains(&format!(
        "board {id}: connector charger-jack: its line L reaches node ape, which the board has not"
    )));
    let far = connector(
        "charger-jack",
        vec![point("upp", 3, UemPin::Vchar)],
        vec![&accessory::CHARGER],
    );
    assert!(finds(vec![far, port(), sim()]).contains(&format!(
        "board {id}: connector charger-jack: its line L lands on companion 3 of node upp, which has 1"
    )));
    // the charger offered where its key's pin is not among the lines
    let wrong = connector(
        "charger-jack",
        vec![point("upp", 0, UemPin::HeadInt)],
        vec![&accessory::CHARGER],
    );
    assert!(finds(vec![wrong, port(), sim()]).contains(&format!(
        "board {id}: connector charger-jack: accessory charger: its key charger is wired to no power-chip pin or USB \
         controller among the connector's lines"
    )));
    // the charger at two connectors (the Pop-Port's charging pads wired, too)
    let cradle = connector(
        "pop-port",
        vec![point("upp", 0, UemPin::HeadInt), point("upp", 0, UemPin::Vchar)],
        vec![&accessory::HEADSET, &accessory::CHARGER],
    );
    assert!(finds(vec![jack(), cradle, sim()]).contains(&format!(
        "board {id}: connector pop-port: the charger is offered at charger-jack too -- a pin accessory is offered at \
         one connector (its plug key's level cannot say which)"
    )));
    // an accessory whose function no key holds
    static TONE: Accessory = Accessory {
        id: "power-pack",
        title: "A power pack",
        kind: AccessoryKind::Pin(KeyFunction::Power),
        drawn_lights: &[],
        ev: Ev::c("a test"),
    };
    let pack = connector("pack", vec![], vec![&TONE]);
    let f = finds(vec![jack(), port(), sim(), pack]);
    assert!(
        f.contains(&format!(
            "board {id}: connector pack: accessory power-pack: its key power is no plug"
        )),
        "{f:?}"
    );
}

/// The plug key of an accessory is the key of the board that holds its function.
#[test]
fn a_plug_key_holds_the_accessorys_function() {
    let b = CATALOGUE.boards().next().expect("a board");
    for (a, name) in [
        (&accessory::CHARGER, "charger"),
        (&accessory::HEADSET, "headset"),
        (&accessory::SIM_CARD, "simout"),
    ] {
        let (i, k) = plug_key(b, a).expect("a key");
        assert_eq!((k.name, b.keys.keys[i].name), (name, name));
    }
}
