// SPDX-License-Identifier: MPL-2.0

//! A session's commands as inputs, on the test kit's synthetic program (no firmware). A key, a hold, a plug and a
//! sensor's reading are queued for item 17's inputs of the next step on the node the board wires them to, applied
//! there through `PhoneIo::input` with the node's line, and logged with that step. The session's inputs are told from
//! the run's script by who queued them, never by a bit of a packed code. Checked:
//!
//! * each command lands at the count + 1, prints the node's line and is logged there, in the order given;
//! * two equal sensor readings given at one stop are two events, applied and logged in the order given;
//! * a plug is resolved when applied (a second "in" moves nothing and prints nothing) and found by its function; a
//!   hold releases itself; a key the board lacks is refused with a line and not logged;
//! * a load drops the session's pending inputs, which the loaded machine never saw, and keeps the script's
//!   (`--keys`), whose history the loaded `keys_through` re-derives;
//! * the power key of a start is held as long as the board says, or the options where they do;
//! * a service message goes to the network, and into the log, only in a session with the operator's push server.

use ngfxe_emu_testkit::synthetic;

use ngfxe_emu_proto::api::{Command, Event, ReplayEntry};
use ngfxe_emu_proto::common::{DisplayId, HostPath, KeyId, MediaSlot, PlugAction, PlugAt, PoseId, SensorId};
use ngfxe_emu_proto::options::{ImageSource, Internet, SessionOptions};
use ngfxe_emu_proto::smart::Smart;
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};

/// `ngfxe run synthetic.img --board rm37 [--keys KEYS]`, interactive, the key lines printed.
fn open(keys: Option<&str>) -> Session {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.scripts.keys = keys.map(String::from);
    o.run.interactive = true;
    let inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    Session::open(o, inputs).expect("the synthetic program opens")
}

fn key(s: &Session, name: &str) -> KeyId {
    let pad = s.keypad().expect("the board's key set");
    KeyId(pad.keys.iter().position(|k| k.name == name).expect("the key") as u16)
}

/// Lines with the step each was printed at.
type Lines = Vec<(u64, String)>;
/// Commands with the step each was logged at.
type Logged = Vec<(u64, Command)>;

/// What the session printed and logged since the last call: its key, plug and own lines, and the commands logged, each
/// with its step.
fn said(s: &mut Session) -> (Lines, Logged) {
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let mut lines = Vec::new();
    let mut log = Vec::new();
    for e in ev {
        match e {
            Event::Diagnostic(d)
                if ["KEY ", "CHARGER ", "HEADSET ", "SIM ", "session: "]
                    .iter()
                    .any(|p| d.line.text.starts_with(p)) =>
            {
                lines.push((d.step, d.line.text));
            }
            Event::Replay(r) => {
                if let ReplayEntry::Command(c) = r.entry {
                    log.push((r.step, c));
                }
            }
            _ => {}
        }
    }
    (lines, log)
}

#[test]
fn a_command_lands_at_the_next_step_on_its_node_and_is_logged_there() {
    let mut s = open(None);
    let _ = s.run(GuestDuration::Steps(1_000));
    let _ = said(&mut s);
    let at = s.steps() + 1;
    let lsk = key(&s, "lsk");
    let reading = Command::Sensor {
        id: SensorId(3),
        value: 0x155,
    };
    let given = [
        Command::Key { key: lsk, down: true },
        Command::Plug {
            what: PlugAt::new("charger-jack", "charger"),
            action: PlugAction::Toggle,
        },
        reading.clone(),
        reading.clone(),
        Command::Plug {
            what: PlugAt::new("charger-jack", "charger"),
            action: PlugAction::In,
        },
        Command::Key { key: lsk, down: false },
    ];
    for c in &given {
        s.command(c.clone());
    }
    // nothing is applied where it is given: the commands wait for their slot
    assert_eq!(said(&mut s), (vec![], vec![]));
    assert!(!s.status().plugs.charger);
    let _ = s.run(GuestDuration::Steps(10));
    let (lines, log) = said(&mut s);
    assert_eq!(
        lines,
        [
            (at, format!("KEY       step {at} (1,1) down")),
            (at, format!("CHARGER   step {at} in")),
            (at, format!("KEY       step {at} (1,1) up")),
        ],
        "the node's lines, at the slot's step; the charger put in again moved nothing; a reading prints nothing"
    );
    let logged: Vec<(u64, Command)> = given.iter().map(|c| (at, c.clone())).collect();
    assert_eq!(
        log, logged,
        "every command logged with the step it landed in, in the order given"
    );
    assert!(s.status().plugs.charger, "the plug moved on the machine");
}

/// A phone of one shape has no position to be brought in: the command is refused, with a line and no record.
#[test]
fn a_phone_of_one_shape_has_no_other_position() {
    let mut s = open(None);
    let _ = s.run(GuestDuration::Steps(1_000));
    let _ = said(&mut s);
    assert!(s.poses().is_empty() && s.pose().is_none());
    assert_eq!(s.light_seen(), None, "its display's light is as its lights have it");
    s.command(Command::Pose(PoseId(String::from("closed"))));
    let _ = s.run(GuestDuration::Steps(10));
    let (lines, log) = said(&mut s);
    assert_eq!(log, []);
    assert!(
        matches!(&lines[..], [(_, line)] if line.contains("a position the phone does not have")),
        "{lines:?}"
    );
}

/// A phone without a touch screen takes no touch: the command is refused, with a line and no record.
#[test]
fn a_display_that_takes_no_touch_refuses_it() {
    let mut s = open(None);
    let _ = s.run(GuestDuration::Steps(1_000));
    let _ = said(&mut s);
    for down in [true, false] {
        s.command(Command::Pointer {
            display: DisplayId(0),
            x: 10,
            y: 20,
            down,
        });
    }
    let _ = s.run(GuestDuration::Steps(10));
    let (lines, log) = said(&mut s);
    assert_eq!(log, []);
    assert_eq!(lines.len(), 2);
    let refused = |l: &(u64, String)| l.1.contains("a touch on a display that takes none");
    assert!(lines.iter().all(refused), "{lines:?}");
}

#[test]
fn a_hold_releases_itself_and_what_the_board_has_not_is_refused() {
    let mut s = open(None);
    let _ = s.run(GuestDuration::Steps(1_000));
    let _ = said(&mut s);
    let at = s.steps() + 1;
    let five = key(&s, "5");
    let hold = s.machine_hz() / 1000 * 2;
    s.command(Command::Hold { key: five, ms: 2 });
    s.command(Command::Key {
        key: KeyId(99),
        down: true,
    });
    let (lines, log) = said(&mut s);
    assert_eq!(
        lines,
        [(
            at - 1,
            String::from(
                "session: a key the board does not have is not supported by this machine; the command is dropped"
            )
        )]
    );
    assert!(log.is_empty());
    let _ = s.run(GuestDuration::Steps(hold + 10));
    let (lines, log) = said(&mut s);
    assert_eq!(
        lines,
        [
            (at, format!("KEY       step {at} (2,3) down")),
            (at + hold, format!("KEY       step {} (2,3) up", at + hold)),
        ]
    );
    assert_eq!(
        log,
        [(at, Command::Hold { key: five, ms: 2 })],
        "logged once, at its press"
    );
    // the key is free again: its release is not the session's to give
    s.command(Command::Key { key: five, down: false });
    assert_eq!(s.dropped_key_ups(), 1);
    // every plug is found by its function
    let at = s.steps() + 1;
    for what in [PlugAt::new("pop-port", "headset"), PlugAt::new("sim", "sim-card")] {
        s.command(Command::Plug {
            what,
            action: PlugAction::Toggle,
        });
    }
    let _ = s.run(GuestDuration::Steps(5));
    let (lines, log) = said(&mut s);
    assert_eq!(
        lines,
        [
            (at, format!("HEADSET   step {at} in")),
            (at, format!("SIM       step {at} card out of the holder")),
        ]
    );
    assert_eq!(log.len(), 2);
    let st = s.status();
    assert!(st.plugs.headset && !st.plugs.sim);
}

#[test]
fn a_load_drops_the_sessions_pending_inputs_and_keeps_the_scripts() {
    // the run's script: a key at step 3,000 and its release at 4,000, known when the machine is built
    let mut s = open(Some("3000:1:1000"));
    let _ = s.run(GuestDuration::Steps(2_000));
    let saved_at = s.steps();
    assert!(saved_at < 3_000, "the script's key is still ahead");
    s.command(Command::SaveSnapshot);
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let snapshot = ev
        .into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) => Some(t.bytes),
            _ => None,
        })
        .expect("a snapshot");
    // a session's key, pending for the next step; a load before it lands: the loaded machine never saw it
    let lsk = key(&s, "lsk");
    s.command(Command::Key { key: lsk, down: true });
    s.command(Command::Plug {
        what: PlugAt::new("charger-jack", "charger"),
        action: PlugAction::In,
    });
    s.command(Command::LoadSnapshot(snapshot));
    let _ = said(&mut s);
    assert_eq!(s.steps(), saved_at);
    let _ = s.run(GuestDuration::Steps(3_000));
    let (lines, log) = said(&mut s);
    assert_eq!(
        lines,
        [
            (3_000, String::from("KEY       step 3000 (1,2) down")),
            (4_000, String::from("KEY       step 4000 (1,2) up")),
        ],
        "the script's keys ran at their steps; the session's were dropped with the load"
    );
    assert!(log.is_empty(), "a command that never landed is never logged");
    assert!(!s.status().plugs.charger);
    // the held-key set was cleared without edges: the key is the session's to press again
    let at = s.steps() + 1;
    s.command(Command::Key { key: lsk, down: true });
    let _ = s.run(GuestDuration::Steps(2));
    let (lines, log) = said(&mut s);
    assert_eq!(lines, [(at, format!("KEY       step {at} (1,1) down"))]);
    assert_eq!(log, [(at, Command::Key { key: lsk, down: true })]);
}

/// A plug names an accessory at a connector, by their ids. One the board's connectors offer moves the plug key that
/// carries it, and what is attached is read back from the machine. A connector the board lacks, or an accessory its
/// connector does not take, is refused with a line and not logged.
#[test]
fn a_plug_names_its_connector_and_accessory() {
    let mut s = open(None);
    let _ = s.run(GuestDuration::Steps(1_000));
    let _ = said(&mut s);
    assert_eq!(
        s.attached(),
        [("charger-jack", None), ("pop-port", None), ("sim", Some("sim-card"))],
        "the SIM card in its holder, nothing else, as a session starts"
    );
    let at = s.steps() + 1;
    for what in [
        PlugAt::new("charger-jack", "charger"),
        PlugAt::new("cover", "charger"),
        PlugAt::new("pop-port", "charger"),
        PlugAt::new("sim", "sim-card"),
    ] {
        let action = if what.connector.0 == "sim" {
            PlugAction::Out
        } else {
            PlugAction::In
        };
        s.command(Command::Plug { what, action });
    }
    let _ = s.run(GuestDuration::Steps(5));
    let (lines, log) = said(&mut s);
    let dropped = |what: &str| format!("session: {what} is not supported by this machine; the command is dropped");
    assert_eq!(
        lines,
        [
            (at - 1, dropped("a connector the board does not have")),
            (at - 1, dropped("an accessory the connector does not take")),
            (at, format!("CHARGER   step {at} in")),
            (at, format!("SIM       step {at} card out of the holder")),
        ]
    );
    assert_eq!(
        log,
        [
            (
                at,
                Command::Plug {
                    what: PlugAt::new("charger-jack", "charger"),
                    action: PlugAction::In
                }
            ),
            (
                at,
                Command::Plug {
                    what: PlugAt::new("sim", "sim-card"),
                    action: PlugAction::Out
                }
            ),
        ],
        "the plugs the board has, logged at their step"
    );
    assert_eq!(
        s.attached(),
        [("charger-jack", Some("charger")), ("pop-port", None), ("sim", None)]
    );
}

/// The scenario's plug words: `plug ACCESSORY [into CONNECTOR]` and `unplug CONNECTOR` move the plug at once, with the
/// node's line and the engine's; `press headset` toggles the plug, as a frontend's key does; a plug key is never
/// released: `release charger` is refused when the script is read, naming the word to use.
#[test]
fn a_scenario_plugs_and_unplugs_by_the_connectors_ids() {
    let open_with = |text: &str| {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from("rm37"));
        o.scripts.scenario = Some(HostPath(String::from("plugs.scn")));
        o.run.interactive = true;
        let inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            scenario: Some(Ok(String::from(text))),
            ..SessionInputs::default()
        };
        Session::open(o, inputs)
    };
    let mut s = open_with(
        "plug charger gap=0\nplug headset into pop-port gap=1M\nunplug sim gap=0\npress headset gap=0\n\
         unplug charger-jack gap=0\nend\n",
    )
    .expect("the script reads");
    let _ = s.run(GuestDuration::Steps(8_000_000));
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let lines: Vec<String> = ev
        .into_iter()
        .filter_map(|e| match e {
            Event::Diagnostic(d) => Some(d.line.text),
            Event::Scenario(e) => Some(e.line.text),
            _ => None,
        })
        .filter(|t| {
            ["SCN ", "CHARGER ", "HEADSET ", "SIM "]
                .iter()
                .any(|p| t.starts_with(p))
        })
        .map(|t| t.split(" step").next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        lines,
        [
            "CHARGER  ",
            "SCN plug   charger",
            "HEADSET  ",
            "SCN plug   headset",
            "SIM      ",
            "SCN unplug sim",
            "HEADSET  ",
            "SCN key    headset",
            "CHARGER  ",
            "SCN unplug charger-jack",
            "SCN result PASS",
        ]
    );
    assert_eq!(
        s.attached(),
        [("charger-jack", None), ("pop-port", None), ("sim", None)]
    );
    // the words a plug key is not released by, and a plug the board cannot take, refused as the script is read
    for (text, why) in [
        (
            "release charger\n",
            "scenario line 1: a plug is not released (write: unplug charger-jack): charger",
        ),
        (
            "release simout\n",
            "scenario line 1: a plug is not released (write: plug sim-card): simout",
        ),
        (
            "plug charger into pop-port\n",
            "scenario line 1: the pop-port does not take: charger",
        ),
        (
            "plug fun-camera\n",
            "scenario line 1: no connector of the board takes: fun-camera",
        ),
        ("unplug cover\n", "scenario line 1: the board has no connector: cover"),
        ("plug headset into\n", "scenario line 1: missing connector after: into"),
    ] {
        let e = open_with(text).err().expect("refused");
        let said = e.to_string();
        assert!(said.ends_with(why), "{said}");
    }
}

/// A snapshot taken with a scenario running and restored without one is refused with the way to restore it; one refused
/// for another reason, carrying no scenario, is not.
#[test]
fn a_snapshot_taken_under_a_scenario_says_to_restore_it_under_one() {
    let open = |scenario: Option<&str>, restore: Option<Vec<u8>>| {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from("rm37"));
        o.run.interactive = true;
        let mut inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        };
        if let Some(text) = scenario {
            o.scripts.scenario = Some(HostPath(String::from("plugs.scn")));
            inputs.scenario = Some(Ok(String::from(text)));
        }
        if let Some(bytes) = restore {
            o.snapshots.restore = Some(HostPath(String::from("s.snap")));
            inputs.restore = Some(Ok(bytes));
        }
        Session::open(o, inputs)
    };
    let mut s = open(
        Some(
            "plug charger gap=0
end
",
        ),
        None,
    )
    .expect("the script reads");
    let _ = s.run(GuestDuration::Steps(1_000));
    s.command(Command::SaveSnapshot);
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let taken = ev
        .into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) => Some(t.bytes),
            _ => None,
        })
        .expect("a snapshot");
    let hint = "ngfxe: it was taken with a --scenario running: restore it under the same --scenario";
    let e = open(None, Some(taken)).err().expect("refused without its scenario");
    assert!(e.lines.iter().any(|l| l == hint), "{e}");
    let e = open(None, Some(b"not a snapshot".to_vec())).err().expect("refused");
    assert!(!e.lines.iter().any(|l| l == hint), "{e}");
}

/// A SIM card's file beside the image: laid where it holds a card, a new card where there is none or it holds none this
/// ngfxe knows (said), and no session where it is there and did not read: the new card would be written over it.
#[test]
fn a_card_that_did_not_read_is_no_new_card() {
    use ngfxe_emu_proto::api::BlobKind;
    use ngfxe_emu_session::inputs::InputError;
    use ngfxe_emu_session::open::media::SIM;
    let open = |read: Result<Vec<u8>, InputError>| {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from("rm37"));
        let inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            media: vec![(MediaSlot(SIM.into()), read)],
            ..SessionInputs::default()
        };
        Session::open(o, inputs).map(|mut s| {
            let mut ev = Vec::new();
            s.drain_events(&mut ev);
            let lines = ev.into_iter().filter_map(|e| match e {
                Event::Diagnostic(d) if d.line.text.starts_with("SIM card") => Some(d.line.text),
                _ => None,
            });
            lines.collect::<Vec<_>>()
        })
    };
    let at = "synthetic.sim";
    let none: [&str; 0] = [];
    assert_eq!(
        open(Err(InputError::missing(BlobKind::Image, at))).expect("a new card"),
        none
    );
    assert_eq!(
        open(Ok(b"NGSC\x01".to_vec())).expect("its card"),
        ["SIM card  laid from synthetic.sim (5 bytes)"]
    );
    let later = open(Ok(b"NGSC\x02".to_vec())).expect("a new card, said");
    assert!(
        matches!(later.as_slice(), [l] if l.ends_with("; a new card")),
        "{later:?}"
    );
    let Err(e) = open(Err(InputError::cannot_open(BlobKind::Image, at))) else {
        panic!("a session over a card that did not read")
    };
    let why = format!("{e:?}");
    assert!(why.contains("the SIM card's file synthetic.sim"), "{why}");
}

/// A start told nothing holds the power key as long as its board says: eight seconds on the 8310, one on the others. A
/// time given is the time taken.
#[test]
fn a_start_holds_the_power_key_as_long_as_its_board_says() {
    let held = |board: &str, hold: Option<u64>| -> Vec<String> {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from(board));
        o.machine.power_hold = hold;
        o.run.interactive = true;
        let inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        };
        let mut s = Session::open(o, inputs).expect("the synthetic program opens");
        let mut ev = Vec::new();
        s.drain_events(&mut ev);
        ev.iter()
            .flat_map(Event::lines)
            .map(|l| l.text.clone())
            .filter(|t| t.starts_with("power "))
            .collect()
    };
    let until = |step: u64| vec![ngfxe_emu_script::keys::power_hold_line(step)];
    assert_eq!(held("nhm7-0801", None), until(208_000_000));
    assert_eq!(held("rm37", None), until(26_000_000));
    assert_eq!(held("nhm7-0801", Some(26_000_000)), until(26_000_000));
    assert_eq!(held("nhm7-0801", Some(0)), until(0));
}

/// What the app's *Switch on or off* asks of the session: how long the board holds the power key at a start (eight
/// seconds on the 8310, one on the others), and while the start's own hold still holds it, when it lets go; nothing
/// where a start held none.
#[test]
fn the_power_press_reads_the_boards_start_and_the_starts_own_hold() {
    let open = |board: &str, hold: Option<u64>| {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from(board));
        o.machine.power_hold = hold;
        o.run.interactive = true;
        let inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        };
        Session::open(o, inputs).expect("the synthetic program opens")
    };
    let s = open("nhm7-0801", None);
    assert_eq!((s.start_hold_ms(), s.start_held_until_ms()), (8_000, Some(8_000)));
    let s = open("rm37", None);
    assert_eq!((s.start_hold_ms(), s.start_held_until_ms()), (1_000, Some(1_000)));
    let s = open("nhm7-0801", Some(0));
    assert_eq!((s.start_hold_ms(), s.start_held_until_ms()), (8_000, None));
}

/// A log says at its start whether it may hold a service message, a text for a port, a special text or a flash text
/// (`net.push`), so a session without the push server takes none: a line says so for each, and nothing is logged.
#[test]
fn what_the_push_server_sends_needs_it() {
    let all = [
        Command::ServiceIn {
            opens: false,
            url: String::from("http://wap.operator/"),
            text: String::from("News"),
        },
        Command::PortIn {
            from: String::from("+15550100"),
            port: 5000,
            text: String::from("Your move"),
        },
        Command::SmartIn {
            from: String::from("+15550100"),
            kind: Smart::Tone,
            content: String::from("Up:d=8:c,e,g"),
        },
        Command::FlashIn {
            from: String::from("+15550100"),
            text: String::from("Look up"),
        },
    ];
    let given = |push: bool| {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from("rm37"));
        o.run.interactive = true;
        let cell = &mut o.net.cell;
        (cell.gprs, cell.internet, cell.push) = (true, Internet::Operator, push);
        let inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        };
        let mut s = Session::open(o, inputs).expect("the synthetic program opens");
        let _ = said(&mut s);
        all.iter().for_each(|c| s.command(c.clone()));
        said(&mut s)
    };
    let (lines, log) = given(true);
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(log.into_iter().map(|(_, c)| c).collect::<Vec<_>>(), all);
    let (lines, log) = given(false);
    assert!(log.is_empty(), "{log:?}");
    assert!(
        lines.len() == 4 && lines.iter().all(|(_, l)| l.contains("no push server: --net push=on")),
        "{lines:?}"
    );
}

/// A log says at its start whether it may hold the network's clock set anew (`net.clock`), so only a session whose host
/// does so takes it, and logs it at the network's next point.
#[test]
fn the_network_s_clock_is_set_anew_only_where_the_session_says_so() {
    let time = Command::TimeIn {
        clock: 1_798_211_531,
        zone_q: 8,
        dst: 0,
        page: true,
    };
    let given = |on: bool| {
        let mut o = SessionOptions::default();
        o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
        o.board.id = Some(String::from("rm37"));
        o.run.interactive = true;
        o.net.cell.clock_again = on;
        let inputs = SessionInputs {
            image: Some(Ok(synthetic::synthetic_image())),
            ..SessionInputs::default()
        };
        let mut s = Session::open(o, inputs).expect("the synthetic program opens");
        let _ = said(&mut s);
        s.command(time.clone());
        said(&mut s)
    };
    let (lines, log) = given(true);
    assert!(lines.is_empty(), "{lines:?}");
    assert_eq!(log, [(4_096, time.clone())]);
    let (lines, log) = given(false);
    assert!(log.is_empty(), "{log:?}");
    assert!(
        lines.len() == 1 && lines[0].1.contains("a clock for the network"),
        "{lines:?}"
    );
}
