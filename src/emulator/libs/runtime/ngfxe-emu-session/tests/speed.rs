// SPDX-License-Identifier: MPL-2.0

//! The node's speed switches through the session (`SessionInputs::speed`), on the synthetic test program (no firmware
//! byte in git). The list is set on the node once the session has built it and restored `--snapshot-in`, and again
//! after every load; the MCU's translator (`mcu-xlat`, on in native LLE mode) reports at the MCU's slot only while on.
//! A name the node refuses is the session's refusal at open.

use ngfxe_emu_testkit::synthetic;

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::surface::{Inspection, names};
use ngfxe_emu_session::{GuestDuration, OpenError, Session, SessionInputs};

/// `ngfxe run synthetic.img --board rm37 --dsp MODE`, interactive, the node's speed switches `speed`, from `restore`.
fn open(dsp: DspChoice, speed: &[(&str, bool)], restore: Option<Vec<u8>>) -> Result<Session, OpenError> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.machine.dsp = dsp;
    o.outputs.quiet = true;
    o.run.interactive = true;
    if restore.is_some() {
        o.snapshots.restore = Some(HostPath(String::from("held.snap")));
    }
    let inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        restore: restore.map(Ok),
        speed: speed.iter().map(|&(n, on)| (String::from(n), on)).collect(),
        ..SessionInputs::default()
    };
    Session::open(o, inputs)
}

/// Whether the MCU's translator's report is on the surface (its MCU slot's inspector).
fn translated(s: &Session) -> bool {
    let all = s.inspect_all(names::MCU_XLAT_REPORT);
    assert!(all.len() <= 1, "{all:?}");
    all.iter()
        .all(|(path, i)| path.ends_with(".mcu") && matches!(i, Inspection::Text(t) if t.starts_with("mcuxlat")))
        && !all.is_empty()
}

/// A snapshot of `s` now.
fn snapshot(s: &mut Session) -> Vec<u8> {
    s.command(Command::SaveSnapshot);
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    ev.into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) => Some(t.bytes),
            _ => None,
        })
        .expect("a snapshot")
}

#[test]
fn the_speed_switches_are_set_after_the_build_and_after_every_restore() {
    // the MCU's translator switched off, then on, in LLE mode
    let mut off = open(DspChoice::Lle, &[("mcu-xlat", false)], None).expect("opens");
    assert!(!translated(&off), "switched off: no MCU translator");
    let mut on = open(DspChoice::Lle, &[("mcu-xlat", false), ("mcu-xlat", true)], None).expect("opens");
    assert!(translated(&on), "the list set in its order: the last word on");
    let _ = on.run(GuestDuration::Steps(200_000));
    let _ = off.run(GuestDuration::Steps(200_000));
    let held = snapshot(&mut on);
    // a load: the switches set again (state replaced, never a switch)
    on.command(Command::LoadSnapshot(held.clone()));
    let _ = on.run(GuestDuration::Steps(1_000));
    assert!(translated(&on), "after a load");
    off.command(Command::LoadSnapshot(held.clone()));
    assert!(!translated(&off), "a load leaves the off switch off");
    // `--snapshot-in`: the switches set once the snapshot is restored
    let restored = open(DspChoice::Lle, &[("mcu-xlat", true)], Some(held)).expect("restores");
    assert!(translated(&restored), "after --snapshot-in");
    // none asked: the node as built; HLE mode takes the switch but has no MCU translator
    assert!(open(DspChoice::Lle, &[], None).is_ok());
    let hle = open(DspChoice::Hle, &[("mcu-xlat", true)], None).expect("HLE mode takes the switch");
    assert!(!translated(&hle), "no MCU translator in HLE mode");
}

/// A host that turns a switch once the phone is open: as if it were set at the open, a load included.
#[test]
fn a_speed_switch_turned_on_an_open_session_stays_as_it_is_through_a_load() {
    let mut s = open(DspChoice::Lle, &[("mcu-xlat", true)], None).expect("opens");
    let _ = s.run(GuestDuration::Steps(200_000));
    let held = snapshot(&mut s);
    for on in [false, true, false] {
        assert!(s.set_speed("mcu-xlat", on));
        assert_eq!(translated(&s), on);
        s.command(Command::LoadSnapshot(held.clone()));
        let _ = s.run(GuestDuration::Steps(1_000));
        assert_eq!(translated(&s), on, "after a load");
    }
    assert!(!s.set_speed("no-such-switch", true), "no node has it");
    s.command(Command::LoadSnapshot(held));
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let said: Vec<_> = ev.iter().flat_map(Event::lines).map(|l| l.text.as_str()).collect();
    assert!(
        said.iter().all(|l| !l.contains("no-such-switch")),
        "none was kept: {said:?}"
    );
    assert!(
        !s.joined() && s.app_speed().is_empty(),
        "a phone of one node offers its app none"
    );
}

#[test]
fn a_speed_switch_the_node_refuses_is_the_session_s_refusal() {
    let e = match open(DspChoice::Lle, &[("mcu-xlat", true), ("no-such-switch", true)], None) {
        Err(e) => e,
        Ok(_) => panic!("a switch the node does not have opened a session"),
    };
    let said = e.lines.join("\n");
    assert!(said.contains("refusing speed switch `no-such-switch`"), "{said}");
    assert!(said.contains("mcu-xlat"), "the node's switches listed: {said}");
}
