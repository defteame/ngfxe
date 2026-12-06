// SPDX-License-Identifier: MPL-2.0

//! The UPP node's inputs (`PhoneIo::input`). A key or a plug reaches the node as its index in the board's key set. The
//! node moves that key's wire (the keypad matrix through the UIF; the power key, the charger, a headset, its hook and
//! the SIM holder as UEM inputs) and answers with the runner's line.

mod support;

use ngfxe_emu_core::Node;
use ngfxe_emu_core::surface::{Applied, Input, PhoneIo, PlugHow, SimHolder};
use ngfxe_node_upp::UppNode;
use ngfxe_node_upp::board::KeyLine;
use ngfxe_node_upp::config::UppOptions;
use ngfxe_node_upp::fabric::By;
use ngfxe_node_upp::inspect::Insides as _;
use ngfxe_part_sim::Holder;
use support::sections_of;

const BOARDS: [&str; 2] = ["rh20-0901", "rm37"];
const ENTRY: u32 = 0x0100_0100;

/// A key's index in the board's key set, by its name.
fn id(board: &str, name: &str) -> u16 {
    let b = ngfxe_catalogue::CATALOGUE.board(board).expect("registered");
    let i = b.keys.keys.iter().position(|k| k.name == name).expect("the key");
    u16::try_from(i).expect("a small set")
}

/// The line of an applied input (`None` when it printed none or was not applied).
fn line(a: Applied) -> Option<String> {
    match a {
        Applied::Done { line } => line,
        Applied::Nothing | Applied::Unsupported => None,
    }
}

/// What the node printed since the last call.
fn printed(n: &mut UppNode) -> Vec<String> {
    let mut d = Vec::new();
    n.take_diags(&mut d);
    d.iter().map(|d| format!("{d}")).collect()
}

/// Each wire prints its line and moves what a person sees (the panel's supply, headset and SIM holder).
#[test]
fn each_wire_moves_and_prints_its_line_of_record() {
    for board in BOARDS {
        let mut n = support::node(board, ENTRY);
        let key = |n: &mut UppNode, name: &str, down| {
            line(n.input(&Input::Key {
                id: id(board, name),
                down,
            }))
        };
        let plug = |n: &mut UppNode, name: &str, level| {
            line(n.input(&Input::Plug {
                id: id(board, name),
                how: PlugHow::Edge(level),
            }))
        };
        // the matrix: (column, row) in the firmware's bits; the UIF's state moves and moves back
        let rest = sections_of(&mut n);
        assert_eq!(key(&mut n, "5", true).as_deref(), Some("KEY       step 0 (2,3) down"));
        assert!(sections_of(&mut n) != rest, "{board}: the matrix holds the key");
        assert_eq!(key(&mut n, "5", false).as_deref(), Some("KEY       step 0 (2,3) up"));
        assert_eq!(
            key(&mut n, "volup", true).as_deref(),
            Some("KEY       step 0 (0,0) down")
        );
        assert_eq!(key(&mut n, "#", true).as_deref(), Some("KEY       step 0 (4,4) down"));
        // the UEM's inputs
        assert_eq!(
            key(&mut n, "power", true).as_deref(),
            Some("KEY       step 0 power down")
        );
        assert_eq!(
            key(&mut n, "power", false).as_deref(),
            Some("KEY       step 0 power up")
        );
        assert_eq!(n.panel().supply.map(|s| s.charger), Some(false));
        assert_eq!(plug(&mut n, "charger", true).as_deref(), Some("CHARGER   step 0 in"));
        assert_eq!(n.panel().supply.map(|s| s.charger), Some(true));
        assert_eq!(plug(&mut n, "charger", false).as_deref(), Some("CHARGER   step 0 out"));
        assert_eq!(n.panel().supply.map(|s| s.charger), Some(false));
        assert_eq!(plug(&mut n, "headset", true).as_deref(), Some("HEADSET   step 0 in"));
        assert_eq!(key(&mut n, "hook", true).as_deref(), Some("KEY       step 0 hook down"));
        let h = n.panel().headset.expect("the headset");
        assert!(h.present && h.hook, "{board}");
        assert_eq!(key(&mut n, "hook", false).as_deref(), Some("KEY       step 0 hook up"));
        assert_eq!(plug(&mut n, "headset", false).as_deref(), Some("HEADSET   step 0 out"));
        let h = n.panel().headset.expect("the headset");
        assert!(!h.present && !h.hook, "{board}");
        // the SIM out of its holder: held = out
        assert_eq!(n.panel().sim, Some(SimHolder::In));
        assert_eq!(
            plug(&mut n, "simout", true).as_deref(),
            Some("SIM       step 0 card out of the holder")
        );
        assert_eq!(n.panel().sim, Some(SimHolder::Out));
        assert_eq!(
            plug(&mut n, "simout", false).as_deref(),
            Some("SIM       step 0 card back in the holder")
        );
        assert_eq!(n.panel().sim, Some(SimHolder::In));
        // a key edge on a plug's key is the plug's edge (`--keys` names both alike)
        assert_eq!(key(&mut n, "charger", true).as_deref(), Some("CHARGER   step 0 in"));
        assert_eq!(n.panel().supply.map(|s| s.charger), Some(true));
    }
}

/// Every key answers both edges with its line and prints nothing else; a matrix key's press moves the saved state (the
/// power key, held from power-on, moves nothing on a new node).
#[test]
fn every_key_of_the_board_moves_its_own_wire() {
    for board in BOARDS {
        let facts = support::facts(board);
        assert_eq!(facts.keys.len(), 27, "{board}");
        let mut n = support::node(board, ENTRY);
        for (key, wire) in facts.keys.clone() {
            let rest = sections_of(&mut n);
            let down = n.input(&Input::Key { id: key, down: true });
            assert!(matches!(down, Applied::Done { line: Some(_) }), "{board} key {key}");
            if matches!(wire, KeyLine::Matrix { .. }) {
                // (compared without printing: the node's state is megabytes)
                assert!(
                    sections_of(&mut n) != rest,
                    "{board} key {key}: the press moved the node"
                );
            }
            let up = n.input(&Input::Key { id: key, down: false });
            assert!(matches!(up, Applied::Done { line: Some(_) }), "{board} key {key}");
            assert!(printed(&mut n).is_empty(), "{board} key {key}");
        }
    }
}

/// A plug edge is resolved against the node's state when applied: putting in what is in, pulling out what is out, or
/// any edge on an empty SIM holder does nothing.
#[test]
fn a_plug_is_resolved_against_the_node_when_applied() {
    let board = BOARDS[0];
    let mut n = support::node(board, ENTRY);
    let mut plug = |name: &str, how| {
        n.input(&Input::Plug {
            id: id(board, name),
            how,
        })
    };
    let done = |s: &str| Applied::Done {
        line: Some(s.to_owned()),
    };
    // the charger: out at first
    assert_eq!(
        plug("charger", PlugHow::Out),
        Applied::Nothing,
        "pulling out what is out"
    );
    assert_eq!(plug("charger", PlugHow::In), done("CHARGER   step 0 in"));
    assert_eq!(plug("charger", PlugHow::In), Applied::Nothing, "putting in what is in");
    assert_eq!(plug("charger", PlugHow::Toggle), done("CHARGER   step 0 out"));
    assert_eq!(plug("charger", PlugHow::Toggle), done("CHARGER   step 0 in"));
    assert_eq!(plug("charger", PlugHow::Out), done("CHARGER   step 0 out"));
    // a headset
    assert_eq!(plug("headset", PlugHow::Toggle), done("HEADSET   step 0 in"));
    assert_eq!(plug("headset", PlugHow::In), Applied::Nothing);
    assert_eq!(plug("headset", PlugHow::Out), done("HEADSET   step 0 out"));
    // the SIM card: "in" is in its holder (the key's level low)
    assert_eq!(
        plug("simout", PlugHow::In),
        Applied::Nothing,
        "the card is in its holder"
    );
    assert_eq!(
        plug("simout", PlugHow::Out),
        done("SIM       step 0 card out of the holder")
    );
    assert_eq!(plug("simout", PlugHow::Out), Applied::Nothing);
    assert_eq!(
        plug("simout", PlugHow::Toggle),
        done("SIM       step 0 card back in the holder")
    );
    assert_eq!(
        plug("simout", PlugHow::Toggle),
        done("SIM       step 0 card out of the holder")
    );
    assert_eq!(
        plug("simout", PlugHow::In),
        done("SIM       step 0 card back in the holder")
    );
    // a key that is no plug has nothing to plug
    assert_eq!(plug("power", PlugHow::Toggle), Applied::Unsupported);
    assert_eq!(plug("5", PlugHow::Edge(true)), Applied::Unsupported);
    // no card fitted (`--sim none`)
    let o = UppOptions {
        sim: Holder::Empty,
        ..UppOptions::default()
    };
    let mut bare = support::node_from(&support::facts(board), &o, ENTRY);
    assert_eq!(bare.panel().sim, Some(SimHolder::Empty));
    let simout = id(board, "simout");
    for how in [PlugHow::Toggle, PlugHow::In, PlugHow::Out] {
        assert_eq!(
            bare.input(&Input::Plug { id: simout, how }),
            Applied::Nothing,
            "{how:?}"
        );
    }
    assert_eq!(bare.panel().sim, Some(SimHolder::Empty));
}

#[test]
fn a_sensors_reading_lands_on_the_adc() {
    let mut n = support::node(BOARDS[0], ENTRY);
    assert_eq!(
        n.input(&Input::Sensor { id: 3, value: 0x155 }),
        Applied::Done { line: None }
    );
    assert_eq!(n.fab().devs().uem().adc_read(3), 0x155);
    assert!(printed(&mut n).is_empty(), "a reading prints nothing");
    // a channel past the multiplexer, or a reading wider than the converter: refused
    assert_eq!(n.input(&Input::Sensor { id: 14, value: 1 }), Applied::Unsupported);
    assert_eq!(n.input(&Input::Sensor { id: 300, value: 1 }), Applied::Unsupported);
    assert_eq!(n.input(&Input::Sensor { id: 3, value: 0x1_0000 }), Applied::Unsupported);
    assert_eq!(n.fab().devs().uem().adc_read(3), 0x155);
}

/// The 5140's thermometer reads 25 °C from power-on (supply end on channel 7, NTC end on the UEMEK's slot 14); a set
/// temperature (sensor 259, tenths of a degree) moves only the NTC end, along the NTC's curve.
#[test]
fn the_thermometer_reads_the_temperature_a_person_sets() {
    let mut n = support::node("npl5-r1", ENTRY);
    let t = support::facts("npl5-r1").thermometer.expect("the 5140's thermometer");
    assert_eq!((t.supply_channel, t.sense_channel), (7, 14));
    assert_eq!(n.fab().devs().uem().adc_read(7), 800);
    assert_eq!(n.fab().devs().uem().adc_read(14), 103, "25 °C from power-on");
    for (tenths, reading) in [(-100i32, 319), (0, 235), (370, 69)] {
        // signed, in the reading's bits, as the session sends it
        let value = tenths.cast_unsigned();
        assert_eq!(
            n.input(&Input::Sensor { id: 259, value }),
            Applied::Done { line: None },
            "{tenths}"
        );
        assert_eq!(n.fab().devs().uem().adc_read(14), reading, "{tenths}");
        assert_eq!(n.fab().devs().uem().adc_read(7), 800, "the supply end stays");
    }
    assert!(printed(&mut n).is_empty(), "a setting prints nothing");
    // the UEMEK's two inputs (slot 14's and the auxiliary one) take a reading; none past them
    assert_eq!(
        n.input(&Input::Sensor { id: 15, value: 0x123 }),
        Applied::Done { line: None }
    );
    assert_eq!(n.fab().devs().uem().adc_read(15), 0x123);
    assert_eq!(n.input(&Input::Sensor { id: 16, value: 1 }), Applied::Unsupported);
    // a board with no thermometer, and no UEMEK
    let mut other = support::node(BOARDS[0], ENTRY);
    assert!(support::facts(BOARDS[0]).thermometer.is_none());
    assert_eq!(
        other.input(&Input::Sensor { id: 259, value: 250 }),
        Applied::Unsupported
    );
    assert_eq!(other.input(&Input::Sensor { id: 15, value: 1 }), Applied::Unsupported);
}

/// Every setting the catalogue's face lists for a board (the `SensorSetting`s its parts imply) is an id the node takes,
/// at its default and at both ends of its range; a board whose face lists none (RH-20) takes none.
#[test]
fn the_faces_settings_are_the_nodes() {
    use ngfxe_catalogue::face::{SensorSetting, board_face};
    for board in ["npl5-r1", BOARDS[0]] {
        let b = ngfxe_catalogue::CATALOGUE.board(board).expect("registered");
        let face = board_face(&ngfxe_catalogue::CATALOGUE, b).expect("a face");
        let mut n = support::node(board, ENTRY);
        for s in &face.sensors {
            for v in [s.default, s.min, s.max] {
                let value = v.cast_unsigned();
                assert_eq!(
                    n.input(&Input::Sensor { id: s.id, value }),
                    Applied::Done { line: None },
                    "{board}: {} {v}",
                    s.name
                );
            }
        }
        let names: Vec<&str> = face.sensors.iter().map(|s| s.name).collect();
        if board == "npl5-r1" {
            assert_eq!(names, ["heading", "field", "turn", "temperature"]);
            // a control starts at the part's power-on value
            assert_eq!(
                SensorSetting::FIELD.default,
                i32::from(ngfxe_part_sensor::magic::FIELD_DEFAULT_MG)
            );
        } else {
            assert!(names.is_empty(), "{board}: {names:?}");
            for s in [
                SensorSetting::HEADING,
                SensorSetting::FIELD,
                SensorSetting::TURN,
                SensorSetting::TEMPERATURE,
            ] {
                assert_eq!(
                    n.input(&Input::Sensor { id: s.id, value: 0 }),
                    Applied::Unsupported,
                    "{board}"
                );
            }
        }
    }
}

/// The 5140's node lists and answers the MagIC's inspector (off, with no measurement, until the compass application
/// powers it); a board with no compass lists and answers none.
#[test]
fn the_compass_s_activity_is_listed_where_the_board_fits_one() {
    use ngfxe_emu_core::inspect::{Inspect, Inspection, names};
    let n = support::node("npl5-r1", ENTRY);
    let mut listed = Vec::new();
    n.inspectors(&mut listed);
    assert!(
        listed.iter().any(|i| (i.at, i.name) == ("compass", names::COMPASS)),
        "{listed:?}"
    );
    assert_eq!(
        n.inspect("compass", names::COMPASS),
        Some(Inspection::Counters(vec![
            (names::COMPASS_ACTIVITY, 0),
            (names::COMPASS_MEASUREMENTS, 0)
        ]))
    );
    let other = support::node(BOARDS[0], ENTRY);
    let mut listed = Vec::new();
    other.inspectors(&mut listed);
    assert!(listed.iter().all(|i| i.name != names::COMPASS), "{listed:?}");
    assert_eq!(other.inspect("compass", names::COMPASS), None);
}

#[test]
fn what_the_node_does_not_have_it_does_not_answer() {
    let mut n = support::node(BOARDS[0], ENTRY);
    let rest = sections_of(&mut n);
    // a key outside the board's set (another node's: no wire here)
    assert_eq!(n.input(&Input::Key { id: 27, down: true }), Applied::Unsupported);
    assert_eq!(
        n.input(&Input::Plug {
            id: 400,
            how: PlugHow::Toggle
        }),
        Applied::Unsupported
    );
    // input kinds no UPP phone has
    for input in [
        Input::Switch { id: 0, position: 1 },
        Input::Step { id: 0, detents: -1 },
        Input::Pointer {
            surface: 0,
            contact: 0,
            x: 10,
            y: 10,
            down: true,
        },
        Input::Medium {
            slot: 0,
            present: false,
        },
    ] {
        assert_eq!(n.input(&input), Applied::Unsupported, "{input:?}");
    }
    assert!(sections_of(&mut n) == rest, "nothing moved");
    assert!(printed(&mut n).is_empty());
}

/// Keys off the matrix. A key on a GenIO pin pulls the pin low while pressed, and each edge raises the GenIO interrupt
/// line the firmware routed to it (line 5, CTSI `0x413`, as the 3220's keypad driver routes its select key). A key on a
/// port line holds that line low. Only a node with such a key registers the port lines' section, after the UIF's.
#[test]
fn keys_on_a_pin_and_on_a_port_line() {
    let board = BOARDS[0];
    let mut bf = support::facts(board);
    let select = u16::try_from(bf.keys.len()).expect("a small set") + 1;
    let left = select + 1;
    bf.keys.push((select, KeyLine::Pin { pin: 0 }));
    bf.keys.push((left, KeyLine::Line { port: 1, bit: 5 }));
    let mut n = support::node_from(&bf, &UppOptions::default(), ENTRY);
    let names: Vec<String> = n.sections().iter().map(|d| format!("{}", d.name)).collect();
    let uif = names.iter().position(|x| x == "upp.uif").expect("the UIF's");
    assert_eq!(names.get(uif + 1).map(String::as_str), Some("upp.uif.lines"));
    let plain: Vec<String> = support::node(board, ENTRY)
        .sections()
        .iter()
        .map(|d| format!("{}", d.name))
        .collect();
    assert!(
        !plain.iter().any(|x| x == "upp.uif.lines"),
        "a board without such a key registers none"
    );
    assert_eq!(names.len(), plain.len() + 1);
    // the pin's key released: the pin reads high
    assert!(n.fab().devs().pup().level(0));
    // the firmware routes line 5 to GenIO 0, either edge (`PUPGENIOPISR2` <- 0x00E0, `PUPGENIOESR` <- 0x0080)
    n.fab_mut().write(By::Runner(0), 2, 0x0601_021A, 0x00E0);
    n.fab_mut().write(By::Runner(0), 2, 0x0601_0216, 0x0080);
    assert_eq!(n.fab().devs().ctsi().pending_of(3) & (1 << 5), 0);
    let down = n.input(&Input::Key { id: select, down: true });
    assert_eq!(line(down).as_deref(), Some("KEY       step 0 GenIO 0 down"));
    assert!(!n.fab().devs().pup().level(0));
    assert_ne!(
        n.fab().devs().ctsi().pending_of(3) & (1 << 5),
        0,
        "CTSI 0x413: group 3 bit 5"
    );
    let up = n.input(&Input::Key {
        id: select,
        down: false,
    });
    assert_eq!(line(up).as_deref(), Some("KEY       step 0 GenIO 0 up"));
    assert!(n.fab().devs().pup().level(0));
    // the port line: port 1 bit 5, an input, held low
    assert_eq!(n.fab_mut().read(By::Runner(0), 2, 0x0601_040C) & 0x20, 0x20);
    let down = n.input(&Input::Key { id: left, down: true });
    assert_eq!(line(down).as_deref(), Some("KEY       step 0 port 1 bit 5 down"));
    assert_eq!(n.fab_mut().read(By::Runner(0), 2, 0x0601_040C) & 0x20, 0);
    let up = n.input(&Input::Key { id: left, down: false });
    assert_eq!(line(up).as_deref(), Some("KEY       step 0 port 1 bit 5 up"));
    assert_eq!(n.fab_mut().read(By::Runner(0), 2, 0x0601_040C) & 0x20, 0x20);
    assert!(printed(&mut n).is_empty());
}
