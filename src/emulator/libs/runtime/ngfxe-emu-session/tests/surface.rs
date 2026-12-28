// SPDX-License-Identifier: MPL-2.0

//! The user's surface and the inspectors through the session, on the synthetic test program (no firmware byte in
//! git): the status as the nodes report it, the media and RTC a finished session leaves, the inspectors at their
//! board paths, and a snapshot's die and media.

use ngfxe_emu_testkit::synthetic;

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::{HostPath, MediaSlot};
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::PowerState;
use ngfxe_emu_session::surface::{Inspection, InspectorKind, Light, LightKind, SimHolder, names, read_whole};
use ngfxe_emu_session::{GuestDuration, Session, SessionInputs};

/// `ngfxe run synthetic.img --board rm37 --dsp MODE`, interactive.
fn open(dsp: DspChoice) -> Session {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.machine.dsp = dsp;
    o.outputs.quiet = true;
    o.run.interactive = true;
    let inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    Session::open(o, inputs).expect("the synthetic program opens")
}

#[test]
fn the_status_is_the_surface_as_its_node_answers_it() {
    let mut s = open(DspChoice::Hle);
    let _ = s.run(GuestDuration::Steps(250_000));
    let st = s.status();
    let p = s.panel();
    let sup = p.supply.expect("the supply");
    // the lights: the board's list, the display's and the keypad's, by their names and kinds
    let lights = s.lights();
    let listed: Vec<(&str, LightKind)> = lights.iter().map(|l| (l.id, l.kind)).collect();
    assert_eq!(listed, [("display", LightKind::Display), ("keypad", LightKind::Keypad)]);
    assert!(lights.iter().all(|l| l.level <= 100 && l.rgb.is_none()));
    assert_eq!(
        st.lights.display,
        Light::level_of(&lights, LightKind::Display) != Some(0)
    );
    assert_eq!(st.lights.keypad, Light::level_of(&lights, LightKind::Keypad) != Some(0));
    assert_eq!(st.vibra, p.vibra.expect("the vibra").on);
    assert!(
        p.powered.is_some() && p.tone.is_some(),
        "the outputs' power and the tone"
    );
    assert_eq!(st.plugs.charger, sup.charger);
    assert_eq!(st.plugs.headset, p.headset.expect("the headset").present);
    assert_eq!(st.plugs.sim, p.sim == Some(SimHolder::In));
    assert!(st.power != PowerState::On || sup.rails, "on: the rails are up");
    let n = s.network().expect("the radio's network");
    assert_eq!(st.network.registered, n.registered);
    assert!(sup.battery_mv > 0, "VBAT by the default calibration");
    // the streams, each a list with its format: the mixer's sound at the session's rate, the speech codec's microphone,
    // and the camera where the board fits one
    let sounds: Vec<(&str, u32, u8)> = s.sounds().iter().map(|x| (x.name, x.rate, x.channels)).collect();
    assert_eq!(sounds, [("mix", ngfxe_emu_session::AUDIO_RATE, 1)]);
    let mics: Vec<(&str, u32, u8, bool)> = s
        .microphones()
        .iter()
        .map(|m| (m.name, m.rate, m.channels, m.live))
        .collect();
    assert_eq!(mics, [("mic", 8_000, 1, false)]);
    let cameras = s.cameras();
    assert!(
        cameras.len() <= 1
            && cameras
                .iter()
                .all(|c| c.name == "camera" && c.width > 0 && c.height > 0)
    );
}

/// A phone of one display hands out one picture, the main display's, and tells of a new one exactly where its number
/// moved since the last look.
#[test]
fn a_phone_of_one_display_hands_out_one_picture() {
    let mut s = open(DspChoice::Hle);
    let mut events = Vec::new();
    let numbers = |s: &Session| -> Vec<(u8, u64)> {
        let frames = s.frames();
        frames.iter().map(|f| (f.display.0, f.generation)).collect()
    };
    let mut was = numbers(&s);
    s.drain_events(&mut events);
    for _ in 0..50 {
        events.clear();
        let _ = s.run(GuestDuration::Steps(5_000));
        s.drain_events(&mut events);
        let ready = events.iter().filter_map(|e| match e {
            Event::FrameReady { display } => Some(display.0),
            _ => None,
        });
        let ready: Vec<u8> = ready.collect();
        let now = numbers(&s);
        assert_eq!(now.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [0]);
        assert!(ready.iter().all(|n| *n == 0), "{ready:?}");
        assert_eq!(ready.is_empty(), now == was, "{was:?} to {now:?}: {ready:?}");
        was = now;
    }
}

#[test]
fn the_media_and_the_rtc_are_what_a_finished_session_leaves() {
    let mut s = open(DspChoice::Hle);
    let _ = s.run(GuestDuration::Steps(100_000));
    // each medium a view: its slot, its length, its pages
    let media: Vec<(MediaSlot, Vec<u8>)> = s
        .media()
        .into_iter()
        .map(|(k, m)| {
            let mut bytes = Vec::new();
            m.pages(4096, |at, p| {
                assert_eq!(at, bytes.len() as u64, "the pages in order");
                bytes.extend_from_slice(p);
            })
            .expect("its pages");
            assert_eq!(
                (m.name, m.len(), m.as_slice()),
                ("nor", bytes.len() as u64, Some(&bytes[..]))
            );
            (k, bytes)
        })
        .collect();
    assert_eq!(media.len(), 1);
    assert_eq!(media[0].0, MediaSlot(String::from("upp.nor")));
    let rtc = s.rtc();
    s.end();
    let f = s.finish();
    // what it leaves: a handle to each, read on demand once the machine is gone
    let left: Vec<(MediaSlot, Vec<u8>)> = f
        .media
        .iter()
        .map(|(k, m)| (k.clone(), read_whole(&**m).expect("the medium").into_owned()))
        .collect();
    assert_eq!(left, media, "the slot and its bytes");
    assert_eq!(f.rtc, Some(rtc));
}

#[test]
fn the_translators_inspectors_are_at_the_dsp_slot_in_lle_mode() {
    // HLE mode: no translator inspectors; the mixer's pitch at the audio block
    let hle = open(DspChoice::Hle);
    let listed: Vec<(String, &str, InspectorKind)> = hle
        .inspectors()
        .into_iter()
        .map(|i| (i.path, i.info.name, i.info.kind))
        .collect();
    let [pitch] = &listed[..] else {
        panic!("one inspector in HLE mode: {listed:?}")
    };
    assert!(pitch.0.ends_with(".audio"), "the node's audio block: {}", pitch.0);
    assert_eq!((pitch.1, pitch.2), (names::SOUND_PITCH, InspectorKind::Counters));
    assert!(matches!(
        hle.inspect(&pitch.0, names::SOUND_PITCH),
        Some(Inspection::Counters(c)) if c.len() == 1 && c[0].0 == names::PITCH_HZ
    ));
    let pitch = pitch.clone();
    assert!(hle.inspect("upp.dsp", names::XLAT_REPORT).is_none());
    assert!(hle.inspect_all(names::XLAT_PROFILE).is_empty());
    // LLE mode natively: the DSP translator's report and profile at the UPP's DSP slot path; the MCU's translator, on
    // as built natively, reports at the node's MCU slot (the node named as in the mixer's `<node>.audio`)
    let node = pitch.0.rsplit_once('.').map_or("", |p| p.0).to_owned();
    let lle = open(DspChoice::Lle);
    let listed: Vec<(String, &str, InspectorKind)> = lle
        .inspectors()
        .into_iter()
        .map(|i| (i.path, i.info.name, i.info.kind))
        .collect();
    assert_eq!(
        listed,
        [
            pitch,
            (String::from("upp.dsp"), names::XLAT_REPORT, InspectorKind::Report),
            (String::from("upp.dsp"), names::XLAT_PROFILE, InspectorKind::Profile),
            (format!("{node}.mcu"), names::MCU_XLAT_REPORT, InspectorKind::Report),
        ]
    );
    assert!(
        matches!(lle.inspect(&format!("{node}.mcu"), names::MCU_XLAT_REPORT), Some(Inspection::Text(t)) if t.starts_with("mcuxlat"))
    );
    assert!(matches!(lle.inspect("upp.dsp", names::XLAT_REPORT), Some(Inspection::Text(t)) if t.starts_with("xlat")));
    assert!(matches!(lle.inspect("upp.dsp", names::XLAT_PROFILE), Some(Inspection::Bytes(b)) if b.starts_with(b"XLP")));
    assert!(lle.inspect("upp.dsp", "no such").is_none());
    assert!(lle.inspect("cmt.dsp", names::XLAT_REPORT).is_none());
    assert_eq!(lle.inspect_all(names::XLAT_REPORT).len(), 1);
    // the first that reads as asked: the profile's bytes, never a report's text under another name
    let profile = |i: Inspection| match i {
        Inspection::Bytes(b) => Some(b),
        _ => None,
    };
    assert!(
        lle.inspect_first(names::XLAT_PROFILE, profile)
            .is_some_and(|b| b.starts_with(b"XLP"))
    );
    assert!(lle.inspect_first(names::XLAT_REPORT, profile).is_none());
    assert!(hle.inspect_first(names::XLAT_PROFILE, profile).is_none());
}

#[test]
fn a_snapshot_is_read_through_the_session() {
    // a snapshot names the die it restores onto
    let mut s = open(DspChoice::Hle);
    let media = |s: &Session| -> Vec<(String, Vec<u8>)> {
        let whole = s.media().into_iter();
        whole
            .map(|(n, m)| (n.0, m.whole().expect("its bytes").into_owned()))
            .collect()
    };
    let laid = media(&s);
    let _ = s.run(GuestDuration::Steps(100_000));
    s.command(Command::SaveSnapshot);
    let mut ev = Vec::new();
    s.drain_events(&mut ev);
    let snap = ev
        .into_iter()
        .find_map(|e| match e {
            Event::Snapshot(t) => Some(t.bytes),
            _ => None,
        })
        .expect("a snapshot");
    let head = &snap[..ngfxe_emu_session::snapshot::HEAD];
    assert_eq!(ngfxe_emu_session::snapshot::die_of(head), Some(s.assembled().id.die));
    // and holds the phone's media over that die, as the session has them
    let die = &laid[0].1;
    let read = ngfxe_emu_session::snapshot::media(&snap, die, &mut |_| None).expect("its media");
    let read: Vec<(String, Vec<u8>)> = read.into_iter().map(|m| (m.slot, m.bytes)).collect();
    assert!(read == media(&s), "{:?}", read.iter().map(|m| &m.0).collect::<Vec<_>>());
    let other = ngfxe_emu_session::snapshot::media(&snap, &die[1..], &mut |_| None);
    assert_eq!(other.expect_err("another die"), "it was not taken on this flash image");
    assert!(ngfxe_emu_session::snapshot::media(b"no snapshot", die, &mut |_| None).is_err());
}
