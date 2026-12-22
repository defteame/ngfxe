// SPDX-License-Identifier: MPL-2.0

//! A board's lights held to their rules (`ngfxe_catalogue::lights`): every registered board keeps them; a node without
//! a list of its own has the display and keypad lights of its routing; each rule refuses a list that breaks it.

#![cfg(feature = "upp")] // the boards checked are the upp family's

use ngfxe_catalogue::CATALOGUE;
use ngfxe_catalogue::lights::{check, check_drawn};
use ngfxe_desc::companion::uem::LightOutput;
use ngfxe_desc::light::{DrawnLight, Edge, LightKind, LightPin, LightPlace, LightSource, PmicLight, board_lights};
use ngfxe_desc::{Board, Ev, Light, Node};

/// Every registered board keeps the rules; a board whose nodes have no list of their own shows the display's and the
/// keypad's lights, on the outputs its routing names.
#[test]
fn every_registered_board_keeps_the_rules() {
    let mut n = 0;
    for b in CATALOGUE.boards() {
        n += 1;
        assert_eq!(check(b), Vec::<String>::new(), "{}", b.id);
        let lights: Vec<Light> = board_lights(b).collect();
        if b.nodes.iter().all(|n| n.lights.is_empty()) {
            let ids: Vec<&str> = lights.iter().map(|l| l.id).collect();
            assert_eq!(ids, ["display", "keypad"], "{}", b.id);
            assert!(lights.iter().all(|l| !l.signals && l.rgb.is_none()), "{}", b.id);
        }
    }
    assert!(n >= 4, "the reference boards at least");
}

fn light(id: &'static str, group: &'static str, kind: LightKind, source: LightSource) -> Light {
    Light {
        id,
        kind,
        group,
        leds: 1,
        rgb: None,
        place: LightPlace {
            edge: Edge::Left,
            from: 10,
            to: 40,
        },
        signals: kind == LightKind::Signal,
        source,
        ev: Ev::s("ngfxe:test"),
    }
}

/// The first registered board, its node carrying `lights` (the reference boards route DLIGHT to both LED groups).
fn with(lights: Vec<Light>) -> Board {
    let b = CATALOGUE.boards().next().expect("a registered board");
    let n: &'static Node = Box::leak(Box::new(Node {
        lights: Box::leak(lights.into_boxed_slice()),
        ..*b.nodes[0]
    }));
    Board {
        nodes: Box::leak(Box::new([n])),
        step_node: n,
        ui_node: n,
        ..*b
    }
}

/// The negative controls: each rule finds what breaks it, and nothing else.
#[test]
fn each_rule_finds_what_breaks_it() {
    let dlight = PmicLight::Uem(LightOutput::Dlight);
    let gated = |n, output| LightSource::Gated {
        pin: LightPin::genio(n),
        output: PmicLight::Uem(output),
    };
    let mut good = Vec::from([
        light("display", "display", LightKind::Display, LightSource::Output(dlight)),
        light("keypad", "keypad", LightKind::Keypad, gated(19, LightOutput::Dlight)),
        light(
            "side.left.red",
            "side.left",
            LightKind::Signal,
            gated(11, LightOutput::Klight),
        ),
        light(
            "side.left.green",
            "side.left",
            LightKind::Signal,
            gated(8, LightOutput::Klight),
        ),
    ]);
    good[0].place = LightPlace::FRONT;
    good[1].place = LightPlace::FRONT;
    let routing = CATALOGUE.boards().next().expect("a board").nodes[0]
        .companion()
        .and_then(|c| c.uem_setup())
        .and_then(|s| s.lights.value());
    assert_eq!(
        routing.map(|r| (r.display, r.keypad)),
        Some((LightOutput::Dlight, LightOutput::Dlight))
    );
    assert_eq!(check(&with(good.clone())), Vec::<String>::new());
    let one = |f: &dyn Fn(&mut Vec<Light>), what: &str| {
        let mut v = good.clone();
        f(&mut v);
        let found = check(&with(v));
        assert!(
            !found.is_empty() && found.iter().all(|f| f.contains(what)),
            "{what}: {found:?}"
        );
    };
    one(&|v| v[2].id = "Side.Left", "kebab-case");
    one(&|v| v[3].id = "side.left.red", "listed twice");
    one(&|v| v[3].group = "side..left", "its group");
    one(&|v| v[3].place.to = 50, "another kind, place or signalling");
    one(
        &|v| {
            v[2].place.from = 60;
            v[3].place.from = 60;
        },
        "its place runs",
    );
    one(
        &|v| v[2].source = LightSource::Pin(LightPin { bank: 0, line: 16 }),
        "a bank has sixteen",
    );
    one(&|v| v[1].signals = true, "marked as signalling");
    one(
        &|v| v[1].source = gated(19, LightOutput::Klight),
        "routes the keypad's LEDs",
    );
    one(
        &|v| {
            v.remove(0);
        },
        "no display's light",
    );
}

/// The lights an accessory shows that the machine never drives: a cover's twelve keep the rules, and each rule finds
/// what breaks it, and nothing else; every registered board's face keeps them: the boards with functional-cover
/// contacts list the Fun Shell's twelve LEDs and can wear it, the others list none.
#[test]
fn drawn_lights_keep_their_rules() {
    let b = CATALOGUE.boards().next().expect("a registered board");
    let led = |id: &'static str| DrawnLight {
        id,
        kind: LightKind::Cover,
        group: "a-cover",
        rgb: Some([255, 140, 0]),
        part: "a-cover",
        ev: Ev::s("ngfxe:test"),
    };
    let ids = ["a-cover.led-1", "a-cover.led-2", "a-cover.led-3"];
    let good: Vec<DrawnLight> = ids.iter().map(|i| led(i)).collect();
    assert_eq!(check_drawn(b, &good), Vec::<String>::new());
    let one = |change: &dyn Fn(&mut Vec<DrawnLight>), want: &str| {
        let mut v = good.clone();
        change(&mut v);
        let found = check_drawn(b, &v);
        assert_eq!(found.len(), 1, "{want}: {found:?}");
        assert!(found[0].contains(want), "{want}: {found:?}");
    };
    one(&|v| v[0].id = "A cover", "not kebab-case");
    one(&|v| v[1].id = "keypad", "a light's or a group's of the board's");
    one(&|v| v[2].group = "display", "a light's or a group's of the board's");
    one(&|v| v[2].id = "a-cover.led-1", "drawn twice");
    one(
        &|v| v[1].part = "another-cover",
        "is the part a-cover's and the part another-cover's",
    );
    let mut covers = 0;
    for b in CATALOGUE.boards() {
        // no face where the node with the display is absent
        if ngfxe_catalogue::dsp::absent_on(&CATALOGUE, b).contains(&b.ui_node.id) {
            continue;
        }
        let face = ngfxe_catalogue::face::board_face(&CATALOGUE, b).expect("a face");
        assert_eq!(check_drawn(b, &face.drawn_lights), Vec::<String>::new(), "{}", b.id);
        let parts: Vec<&str> = face.parts().collect();
        if b.connectors
            .iter()
            .any(|c| c.kind == ngfxe_desc::ConnectorKind::FunctionalCover)
        {
            covers += 1;
            let ids: Vec<&str> = face.drawn_lights.iter().map(|l| l.id).collect();
            if parts == ["gps-shell"] {
                // the 5140's GPS shell: no lights of its own
                assert!(ids.is_empty(), "{}: {ids:?}", b.id);
                continue;
            }
            assert_eq!(parts, ["fun-shell"], "{}", b.id);
            assert_eq!(ids.len(), 12, "{}", b.id);
            assert_eq!((ids[0], ids[11]), ("fun-shell.led-1", "fun-shell.led-12"), "{}", b.id);
            assert!(face.drawn_lights.iter().all(|l| l.part == "fun-shell"), "{}", b.id);
        } else {
            assert!(face.drawn_lights.is_empty() && parts.is_empty(), "{}", b.id);
        }
    }
    assert!(covers >= 1, "the 3220's board");
}
