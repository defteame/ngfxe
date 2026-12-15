// SPDX-License-Identifier: MPL-2.0

//! The key driver against RH-20's 27 keys, in the catalogue's order. The test node prints lines in its own words, so
//! each printed line is seen to come from the node; the real node's words are tested in `ngfxe-node-upp`'s
//! `tests/input.rs`.

mod support;

use ngfxe_desc::{Key, KeyFunction, KeyWire, Keypad};
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo, PlugHow};
use ngfxe_emu_core::{Diag, NodeId};
use ngfxe_emu_machine::{InputEvent, InputFrom};
use ngfxe_emu_proto::common::{KeyId, PlugAction, PlugAt};
use ngfxe_emu_script::keys::{
    id_of, inputs_of, plug_function, plug_inputs, plug_into, power_hold_line, release_word, run_key_events, wake_of,
    window_key, window_plug,
};
use ngfxe_emu_script::scenario::{Board, Scenario};

use support::{connectors, keypad, lines, nodes};

/// A test node: the inputs it was handed, its plugs' levels, and a line in its own words for each input it applied.
#[derive(Default)]
struct Node {
    inputs: Vec<Input>,
    /// The plugs' keys held, by key index: a charger or a headset in, the card out of its holder.
    held: Vec<u16>,
    /// A card is fitted (in its holder or out of it).
    card: bool,
}

impl Node {
    /// Whether the plug's key is movable: the holder with no card fitted moves nothing.
    fn movable(&self, id: u16) -> bool {
        self.card || !keypad().keys[usize::from(id)].has(KeyFunction::SimOut)
    }
}

impl PhoneIo for Node {
    fn input(&mut self, input: &Input) -> Applied {
        self.inputs.push(*input);
        match *input {
            Input::Key { id, down } => Applied::Done {
                line: Some(format!("key {id} {}", if down { "down" } else { "up" })),
            },
            Input::Plug { id, how } => {
                let now = self.held.contains(&id);
                let sim = keypad().keys[usize::from(id)].has(KeyFunction::SimOut);
                let to = match how {
                    PlugHow::Edge(level) => level,
                    _ if !self.movable(id) => return Applied::Nothing,
                    PlugHow::Toggle => !now,
                    // in and out name the plug: the card back in its holder is its key released
                    PlugHow::In => !sim,
                    PlugHow::Out => sim,
                };
                if to == now && how != PlugHow::Edge(to) {
                    return Applied::Nothing;
                }
                self.held.retain(|k| *k != id);
                if to {
                    self.held.push(id);
                }
                Applied::Done {
                    line: Some(format!("plug {id} {}", if to { "held" } else { "free" })),
                }
            }
            _ => Applied::Unsupported,
        }
    }
}

fn id(name: &str) -> KeyId {
    id_of(keypad(), name).unwrap()
}

/// The only event of a board key (each key has one wire, on the board's only node).
fn one(events: Vec<InputEvent>) -> InputEvent {
    assert_eq!(events.len(), 1, "{events:?}");
    events[0]
}

#[test]
fn every_key_is_an_input_for_its_node() {
    for (i, k) in keypad().keys.iter().enumerate() {
        let key = KeyId(i as u16);
        assert_eq!(id_of(keypad(), k.name), Some(key));
        assert!(std::ptr::eq(keypad().key(k.name).unwrap(), k));
        let e = one(inputs_of(keypad(), &nodes(), key, 77, true));
        assert_eq!((e.at, e.node, e.from), (77, NodeId(0), InputFrom::Script), "{}", k.name);
        // a plug's key makes a plug's edge, any other a key's: the key's index either way
        let want = if k.is_plug() {
            Input::Plug {
                id: key.0,
                how: PlugHow::Edge(true),
            }
        } else {
            Input::Key { id: key.0, down: true }
        };
        assert_eq!(e.input, want, "{}", k.name);
        assert_eq!(e.wake, wake_of(k), "{}", k.name);
        let up = one(inputs_of(keypad(), &nodes(), key, 78, false));
        assert_eq!(up.wake, None, "only a press wakes");
        assert!(!up.input.is_resolved() && !e.input.is_resolved());
    }
    assert!(inputs_of(keypad(), &nodes(), KeyId(27), 0, true).is_empty());
    // what can switch the phone on is read from a key's functions, never its name or its wire
    let wakes: Vec<(&str, &str)> = keypad()
        .keys
        .iter()
        .filter_map(|k| wake_of(k).map(|w| (k.name, w)))
        .collect();
    assert_eq!(
        wakes,
        [("power", "a power-key press"), ("charger", "the charger going in")]
    );
    assert_eq!(
        one(inputs_of(keypad(), &nodes(), id("charger"), 5, true)).wake,
        Some("the charger going in")
    );
    assert_eq!(
        power_hold_line(26_000_000),
        "power     key held from power-on until step 26000000 (--power-hold)"
    );
    assert_eq!(
        power_hold_line(0),
        "power     key NOT held at power-on (--power-hold 0)"
    );
}

/// A key goes to every node of the machine it is wired to, in the key's order, and to no other: the Communicator's
/// shape, with a key on the application node, the power key on the modem's power chip, and a lid switch both read.
#[test]
fn a_key_is_routed_to_the_nodes_it_is_wired_to() {
    static APE: [(&str, KeyWire); 1] = [("ape", KeyWire::Matrix { col: 1, row: 1 })];
    static CMT: [(&str, KeyWire); 1] = [("cmt", KeyWire::Matrix { col: 0, row: 0 })];
    static BOTH: [(&str, KeyWire); 2] = [
        ("ape", KeyWire::Matrix { col: 2, row: 2 }),
        ("cmt", KeyWire::Matrix { col: 3, row: 3 }),
    ];
    let key = |name, functions, wires| Key {
        name,
        functions,
        wires,
        ev: ngfxe_desc::Ev::c("a test"),
    };
    static POWER: [KeyFunction; 1] = [KeyFunction::Power];
    static CHARGER: [KeyFunction; 1] = [KeyFunction::Charger];
    let keys = [
        key("a", &[], &APE),
        key("end", &POWER, &CMT),
        key("lid", &[], &BOTH),
        key("dc", &CHARGER, &CMT),
    ];
    let pad = Keypad {
        keys: Box::leak(Box::new(keys)),
        ..Keypad::NONE
    };
    let machine = ["cmt", "ape"];
    let nodes = |key: u16| -> Vec<u8> {
        inputs_of(&pad, &machine, KeyId(key), 1, true)
            .iter()
            .map(|e| e.node.0)
            .collect()
    };
    assert_eq!(nodes(0), [1]);
    assert_eq!(nodes(1), [0]);
    assert_eq!(nodes(2), [1, 0], "one event a node, in the key's order");
    // the key that switches the phone on is found by what it is for, whatever it is named
    let end = one(inputs_of(&pad, &machine, KeyId(1), 1, true));
    assert_eq!(end.wake, Some("a power-key press"));
    let charger = one(plug_inputs(&pad, &machine, KeyFunction::Charger, PlugAction::In, 9));
    assert_eq!(
        (charger.node, charger.input, charger.wake),
        (
            NodeId(0),
            Input::Plug {
                id: 3,
                how: PlugHow::In
            },
            Some("the charger going in")
        )
    );
    assert!(plug_inputs(&pad, &machine, KeyFunction::Headset, PlugAction::In, 9).is_empty());
    // a machine that holds the modem alone: the application node's key reaches nothing
    assert!(inputs_of(&pad, &["cmt"], KeyId(0), 1, true).is_empty());
    assert_eq!(inputs_of(&pad, &["cmt"], KeyId(2), 1, true).len(), 1);
    // an interactive press goes to both nodes of a key wired to two
    let mut two = [Node::default(), Node::default()];
    let mut out = Vec::new();
    assert!(window_key(&mut two[..], &pad, &machine, "lid", true, &mut out));
    assert_eq!(two[0].inputs, [Input::Key { id: 2, down: true }]);
    assert_eq!(two[1].inputs, [Input::Key { id: 2, down: true }]);
    assert!(out.is_empty(), "an interactive key edge prints nothing");
}

#[test]
fn run_key_events_prints_what_the_node_says() {
    // what `--keys 0:power:1,0:charger:2,0:headset:3,0:simout:4,0:hook:5,0:#:6` makes, in its order
    let names = ["power", "charger", "headset", "simout", "hook", "#"];
    let mut ev: Vec<InputEvent> = names
        .iter()
        .map(|n| one(inputs_of(keypad(), &nodes(), id(n), 0, true)))
        .collect();
    ev.extend(
        names
            .iter()
            .enumerate()
            .map(|(i, n)| one(inputs_of(keypad(), &nodes(), id(n), i as u64 + 1, false))),
    );
    let mut node = [Node::default()];
    let mut out = Vec::new();
    run_key_events(&mut node[..], &ev, false, &mut out);
    assert_eq!(
        lines(&out),
        [
            "key 22 down",
            "plug 23 held",
            "plug 24 held",
            "plug 26 held",
            "key 25 down",
            "key 21 down",
            "key 22 up",
            "plug 23 free",
            "plug 24 free",
            "plug 26 free",
            "key 25 up",
            "key 21 up",
        ],
        "each event on its node, in order, the node's line printed"
    );
    assert_eq!(node[0].inputs.len(), 12);
    let mut quiet = Vec::new();
    run_key_events(&mut node[..], &ev, true, &mut quiet);
    assert!(quiet.is_empty(), "quiet: the edges, no lines");
    assert_eq!(node[0].inputs.len(), 24);
    // an event for a node the machine does not hold reaches nothing and prints nothing
    let stray = InputEvent {
        node: NodeId(3),
        ..ev[0]
    };
    run_key_events(&mut node[..], &[stray], false, &mut quiet);
    assert!(quiet.is_empty());
    assert_eq!(node[0].inputs.len(), 24);
}

#[test]
fn the_window_toggles_plugs() {
    let mut node = [Node::default()];
    let mut out = Vec::new();
    let press = |node: &mut [Node], name: &str, down: bool, out: &mut Vec<Diag>| {
        window_key(node, keypad(), &nodes(), name, down, out)
    };
    assert!(press(&mut node, "charger", true, &mut out));
    assert!(press(&mut node, "charger", false, &mut out), "a release does nothing");
    assert!(press(&mut node, "charger", true, &mut out));
    assert!(press(&mut node, "headset", true, &mut out));
    // no card fitted: the holder does nothing
    assert!(press(&mut node, "simout", true, &mut out));
    node[0].card = true;
    assert!(press(&mut node, "simout", true, &mut out));
    assert!(press(&mut node, "simout", true, &mut out));
    // keys are edges, and print nothing
    assert!(press(&mut node, "lsk", true, &mut out));
    assert!(press(&mut node, "lsk", false, &mut out));
    assert!(!press(&mut node, "nokey", true, &mut out));
    assert_eq!(
        lines(&out),
        [
            "plug 23 held",
            "plug 23 free",
            "plug 24 held",
            "plug 26 held",
            "plug 26 free",
        ]
    );
    // every plug press is a toggle the node resolves; a plug's release reaches no node
    let toggle = |name| Input::Plug {
        id: id(name).0,
        how: PlugHow::Toggle,
    };
    let lsk = id("lsk").0;
    assert_eq!(
        node[0].inputs,
        [
            toggle("charger"),
            toggle("charger"),
            toggle("headset"),
            toggle("simout"),
            toggle("simout"),
            toggle("simout"),
            Input::Key { id: lsk, down: true },
            Input::Key { id: lsk, down: false },
        ]
    );
}

#[test]
fn a_plug_command_is_resolved_by_the_node_when_applied() {
    let mut node = [Node {
        card: true,
        ..Node::default()
    }];
    let mut out = Vec::new();
    let plug = |what, action| one(plug_inputs(keypad(), &nodes(), what, action, 20));
    let e = plug(KeyFunction::Charger, PlugAction::Toggle);
    assert_eq!(
        (e.input, e.wake, e.node, e.from),
        (
            Input::Plug {
                id: id("charger").0,
                how: PlugHow::Toggle
            },
            Some("the charger going in"),
            NodeId(0),
            InputFrom::Script
        ),
        "a toggle may plug the charger in"
    );
    assert!(e.input.is_resolved());
    assert_eq!(plug(KeyFunction::Charger, PlugAction::Out).wake, None);
    assert_eq!(plug(KeyFunction::SimOut, PlugAction::In).wake, None);
    // each plug's key holds its function
    for what in [KeyFunction::Charger, KeyFunction::Headset, KeyFunction::SimOut] {
        let Input::Plug { id, .. } = plug(what, PlugAction::In).input else {
            panic!("a plug")
        };
        assert!(keypad().keys[usize::from(id)].has(what));
    }
    let script = [
        plug(KeyFunction::Charger, PlugAction::Toggle), // out → in
        plug(KeyFunction::Charger, PlugAction::In),     // in already: nothing
        plug(KeyFunction::Charger, PlugAction::Toggle), // in → out
        plug(KeyFunction::Charger, PlugAction::Out),    // out already: nothing
        plug(KeyFunction::Headset, PlugAction::In),
        plug(KeyFunction::SimOut, PlugAction::In), // in its holder already: nothing
        plug(KeyFunction::SimOut, PlugAction::Out),
        plug(KeyFunction::SimOut, PlugAction::Toggle),
    ];
    run_key_events(&mut node[..], &script, true, &mut out);
    assert_eq!(
        lines(&out),
        [
            "plug 23 held",
            "plug 23 free",
            "plug 24 held",
            "plug 26 held",
            "plug 26 free",
        ],
        "printed as an interactive toggle prints, quiet or not"
    );
    assert_eq!(node[0].inputs.len(), 8, "every command reached the node, which decided");
    // with no card fitted the holder does nothing
    let mut bare = [Node::default()];
    let mut out = Vec::new();
    run_key_events(
        &mut bare[..],
        &[plug(KeyFunction::SimOut, PlugAction::Out)],
        false,
        &mut out,
    );
    assert!(out.is_empty() && bare[0].held.is_empty());
}

/// A plug (an accessory at a connector, by their ids) is carried by the key of the accessory's function; a connector
/// the board lacks, or an accessory it does not take, is named in the session's words.
#[test]
fn a_plug_finds_its_function_by_the_boards_connectors() {
    let cs = connectors();
    for (c, a, f) in [
        ("charger-jack", "charger", KeyFunction::Charger),
        ("pop-port", "headset", KeyFunction::Headset),
        ("sim", "sim-card", KeyFunction::SimOut),
    ] {
        assert_eq!(plug_function(cs, &PlugAt::new(c, a)), Ok(f), "{c}/{a}");
    }
    assert_eq!(
        plug_function(cs, &PlugAt::new("cover", "charger")),
        Err("a connector the board does not have")
    );
    assert_eq!(
        plug_function(cs, &PlugAt::new("pop-port", "charger")),
        Err("an accessory the connector does not take")
    );
}

/// The scenario's words: `plug` finds the only connector that takes an accessory, or uses the one named; `release` of
/// a plug key names the word to write instead; `window_plug` puts in and pulls out at once, a no-op where it already
/// is.
#[test]
fn the_scenarios_plug_words() {
    let cs = connectors();
    assert_eq!(plug_into(cs, "charger", None), Ok(String::from("charger-jack")));
    assert_eq!(plug_into(cs, "headset", Some("pop-port")), Ok(String::from("pop-port")));
    assert_eq!(
        plug_into(cs, "charger", Some("pop-port")),
        Err(String::from("the pop-port does not take"))
    );
    assert_eq!(
        plug_into(cs, "charger", Some("cover")),
        Err(String::from("the board has no connector cover to plug into"))
    );
    assert_eq!(
        plug_into(cs, "fun-camera", None),
        Err(String::from("no connector of the board takes"))
    );
    assert_eq!(
        release_word(keypad(), cs, "charger"),
        Some(String::from("unplug charger-jack"))
    );
    assert_eq!(
        release_word(keypad(), cs, "headset"),
        Some(String::from("unplug pop-port"))
    );
    assert_eq!(
        release_word(keypad(), cs, "simout"),
        Some(String::from("plug sim-card"))
    );
    assert_eq!(release_word(keypad(), cs, "hook"), None, "the hook is a key, released");
    assert_eq!(release_word(keypad(), cs, "5"), None);
    // in, in again (nothing), out, out again (nothing): the node's lines, at once
    let mut node = [Node {
        card: true,
        ..Node::default()
    }];
    let mut out = Vec::new();
    for how in [PlugHow::In, PlugHow::In, PlugHow::Out, PlugHow::Out] {
        assert!(window_plug(
            &mut node[..],
            keypad(),
            &nodes(),
            KeyFunction::Charger,
            how,
            &mut out
        ));
    }
    assert_eq!(lines(&out), ["plug 23 held", "plug 23 free"]);
    assert!(!window_plug(
        &mut node[..],
        &Keypad::NONE,
        &nodes(),
        KeyFunction::Charger,
        PlugHow::In,
        &mut out
    ));
}

/// A script is read against the board before the machine exists (`scenario::Board`): its keys, the word for a plug
/// key's release, the connector a plug goes into and the connectors an unplug names are RH-20's.
#[test]
fn a_script_is_read_against_the_boards_keys_and_connectors() {
    let board = Board {
        pad: keypad(),
        connectors: connectors(),
    };
    let read = |text: &str| Scenario::parse(text.as_bytes(), 128, 128, &board, "").map(|_| ());
    assert_eq!(
        read("key lsk\nkey star\nplug charger\nunplug charger-jack\nend\n"),
        Ok(())
    );
    assert_eq!(read("plug headset into pop-port\nrelease 5\nend\n"), Ok(()));
    for (text, why) in [
        ("key nokey\nend\n", "the board has no key"),
        (
            "release charger\nend\n",
            "a plug is not released (write: unplug charger-jack)",
        ),
        ("release simout\nend\n", "a plug is not released (write: plug sim-card)"),
        ("plug fun-camera\nend\n", "no connector of the board takes"),
        ("unplug cover\nend\n", "the board has no connector"),
    ] {
        let e = read(text).expect_err(text);
        assert!(e.contains(why), "{text}: {e}");
    }
}
