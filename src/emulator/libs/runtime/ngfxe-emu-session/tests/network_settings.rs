// SPDX-License-Identifier: MPL-2.0

//! Snapshots of a phone whose network settings a person has changed since, on the synthetic test program (no firmware
//! byte in git): another operator's name, the internet through the host or the operator's own, direct connections,
//! push-to-talk, and in LLE mode a call's codec and its other side. The phone goes on from each of them on the network
//! as it is set now, through `--snapshot-in` (the apps' Restore) and the in-session load (their Load snapshot file), and
//! what it is kept with then restores without the change. A network with no internet at all is another one.

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{CellOptions, DspChoice, FarSpeech, ImageSource, Internet, SessionOptions, SpeechCodec};
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// A board of each step node LLE mode runs on, the 6220's in HLE mode too.
const PHONES: [(&str, DspChoice); 3] = [
    ("rh20-0910", DspChoice::Hle),
    ("rh20-0910", DspChoice::Lle),
    ("nhm7-0801", DspChoice::Lle),
];

/// The network the apps give a phone with every setting on.
fn all(cell: &mut CellOptions) {
    (cell.on, cell.gprs, cell.internet) = (true, true, Internet::Host);
    (cell.relay, cell.poc, cell.name) = (true, true, String::from("First"));
}

/// Sets the network's options.
type Set = fn(&mut CellOptions);

/// Each setting changed alone, and all of them.
const CHANGES: [(&str, Set); 7] = [
    ("the name", |c| {
        (c.name, c.short_name) = (String::from("Another name"), String::from("Other"));
    }),
    ("the internet", |c| (c.internet, c.relay) = (Internet::Operator, false)),
    ("direct connections", |c| c.relay = false),
    ("push-to-talk", |c| c.poc = false),
    ("the codec", |c| c.air.codec = SpeechCodec::Efr),
    ("the other side", |c| c.air.speech = FarSpeech::Echo),
    ("all", |c| {
        (c.name, c.internet, c.relay) = (String::from("Another name"), Internet::Operator, false);
        (c.poc, c.air.codec, c.air.speech) = (false, SpeechCodec::Efr, FarSpeech::Echo);
    }),
];

fn open(phone: &(&str, DspChoice), set: &[Set], restore: Option<&[u8]>) -> Result<Session, Vec<String>> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from(phone.0));
    o.machine.dsp = phone.1.clone();
    o.outputs.quiet = true;
    o.run.interactive = true;
    for f in set {
        f(&mut o.net.cell);
    }
    let mut inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    if let Some(bytes) = restore {
        o.snapshots.restore = Some(HostPath(String::from("before.snap")));
        inputs.restore = Some(Ok(bytes.to_vec()));
    }
    Session::open(o, inputs).map_err(|e| e.lines)
}

fn kept(s: &mut Session) -> Vec<u8> {
    s.schema().expect("a snapshot").0
}

/// The names of a snapshot's sections.
fn sections(file: &[u8]) -> Vec<String> {
    let f = ngfxe_emu_state::d4sn::File::parse(file, "a snapshot").expect("it frames");
    f.sections.iter().map(|s| s.name.clone()).collect()
}

#[test]
fn a_phone_goes_on_whatever_setting_changed() {
    for phone in &PHONES {
        for (what, change) in CHANGES {
            for (before, after) in [(&[all as fn(&mut _)][..], &[all, change][..]), (&[all, change], &[all])] {
                let at = || format!("{} {:?}, {what}, to {} settings", phone.0, phone.1, after.len());
                let mut s = open(phone, before, None).unwrap_or_else(|l| panic!("{}: {l:#?}", at()));
                let _ = s.run(GuestDuration::Steps(2_000));
                let (old, step) = (kept(&mut s), s.steps());
                let mut on = open(phone, after, Some(&old)).unwrap_or_else(|l| panic!("{}: {l:#?}", at()));
                assert_eq!(on.steps(), step, "{}", at());
                let _ = on.run(GuestDuration::Steps(1_000));
                // it has the sections of the network it goes on in
                let (new, step) = (kept(&mut on), on.steps());
                let mut fresh = open(phone, after, None).unwrap();
                assert_eq!(sections(&new), sections(&kept(&mut fresh)), "{}", at());
                // a running phone loads it too, and what was kept after the change restores
                fresh.command(Command::LoadSnapshot(old));
                let mut ev = Vec::new();
                fresh.drain_events(&mut ev);
                assert!(ev.iter().any(|e| matches!(e, Event::Restored { .. })), "{}", at());
                let _ = fresh.run(GuestDuration::Steps(1_000));
                assert!(kept(&mut fresh) == new, "{}: the same run", at());
                let again = open(phone, after, Some(&new)).unwrap_or_else(|l| panic!("{}: {l:#?}", at()));
                assert_eq!(again.steps(), step, "{}", at());
            }
        }
    }
}

#[test]
fn a_network_without_an_internet_is_another() {
    let none: Set = |c| (c.internet, c.relay, c.poc) = (Internet::Off, false, false);
    let phone = &PHONES[1];
    for (before, after) in [(&[all as fn(&mut _)][..], &[all, none][..]), (&[all, none], &[all])] {
        let mut s = open(phone, before, None).unwrap_or_else(|l| panic!("{l:#?}"));
        let _ = s.run(GuestDuration::Steps(2_000));
        let old = kept(&mut s);
        assert!(open(phone, after, Some(&old)).is_err());
    }
}
