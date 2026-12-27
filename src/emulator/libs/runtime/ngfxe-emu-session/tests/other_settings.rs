// SPDX-License-Identifier: MPL-2.0

//! A start from a snapshot of this phone with other settings, on the synthetic test program (no firmware byte in git):
//! refused by what was otherwise ([`TakenBy::Settings`]), each setting by its name where the snapshot tells it. With the
//! settings back as they were it goes on, and a load into the running phone is refused as before.

use ngfxe_emu_proto::api::{Command, Event};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_proto::payload::OpenStage;
use ngfxe_emu_session::{GuestDuration, OpenError, Session, SessionInputs, Setting, Settings, TakenBy};
use ngfxe_emu_testkit::synthetic;

/// The options of a phone as the apps make it, then as a person changes them.
type Change = fn(&mut SessionOptions);

/// `ngfxe run synthetic.img --board rm37 --dsp MODE --sim full`, interactive, quiet, with `change`, from the snapshot
/// `restore` (its bytes).
fn open(dsp: &DspChoice, change: Change, restore: Option<&[u8]>) -> Result<Session, OpenError> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.machine.dsp = dsp.clone();
    o.sim.spec = String::from("full");
    o.outputs.quiet = true;
    o.run.interactive = true;
    change(&mut o);
    let mut inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    if let Some(b) = restore {
        o.snapshots.restore = Some(HostPath(String::from("s.snap")));
        inputs.restore = Some(Ok(b.to_vec()));
    }
    Session::open(o, inputs)
}

/// The snapshot of such a phone, 250,000 steps on.
fn kept(dsp: &DspChoice, change: Change) -> Vec<u8> {
    let mut s = open(dsp, change, None).expect("the synthetic program opens");
    let _ = s.run(GuestDuration::Steps(250_000));
    s.command(Command::SaveSnapshot);
    let mut events = Vec::new();
    s.drain_events(&mut events);
    let taken = events.into_iter().find_map(|e| match e {
        Event::Snapshot(t) => Some(t.bytes),
        _ => None,
    });
    taken.expect("a snapshot")
}

fn named(settings: &[Setting]) -> Settings {
    settings.iter().fold(Settings::default(), |all, s| all.with(*s))
}

#[test]
fn a_snapshot_of_other_settings_names_them() {
    let same: Change = |_| {};
    let cases: [(Change, &[Setting]); 9] = [
        (|o| o.net.cell.on = false, &[Setting::Network]),
        (|o| o.sim.spec = String::from("none"), &[Setting::Sim]),
        (|o| o.battery.cell = Some(String::from("37")), &[Setting::Battery]),
        (|o| o.camera.scene = Some(String::from("none")), &[Setting::Camera]),
        (
            |o| {
                o.net.cell.on = false;
                o.battery.cell = Some(String::from("100"));
            },
            &[Setting::Network, Setting::Battery],
        ),
        (
            |o| {
                o.camera.scene = Some(String::from("live"));
                o.sim.spec = String::from("none");
            },
            &[Setting::Sim, Setting::Camera],
        ),
        // the plain card the apps made phones with before is the full one's: the network alone
        (
            |o| {
                o.sim.spec = String::from("mini");
                o.net.cell.on = false;
            },
            &[Setting::Network],
        ),
        // not told by the snapshot: another PIN, and three at once
        (|o| o.sim.spec = String::from("full:4321"), &[]),
        (
            |o| {
                o.net.cell.on = false;
                o.sim.spec = String::from("none");
                o.battery.cell = Some(String::from("5"));
            },
            &[],
        ),
    ];
    for dsp in [DspChoice::Hle, DspChoice::Lle] {
        let now = kept(&dsp, same);
        for (i, (change, names)) in cases.into_iter().enumerate() {
            let file = kept(&dsp, change);
            let by = |r: Result<Session, OpenError>| {
                let e = r.err().unwrap_or_else(|| panic!("{dsp:?}, case {i}: it opens"));
                assert_eq!(e.stage, OpenStage::Restore);
                assert!(
                    e.lines.iter().any(|l| l.contains("different machine options")),
                    "{:?}",
                    e.lines
                );
                e.taken_by
            };
            let says = Some(TakenBy::Settings(named(names)));
            assert_eq!(by(open(&dsp, same, Some(&file))), says, "{dsp:?}, case {i}");
            assert!(open(&dsp, change, Some(&file)).is_ok(), "{dsp:?}, case {i}: set back");
            let mut s = open(&dsp, same, None).expect("the synthetic program opens");
            s.command(Command::LoadSnapshot(file));
            assert_eq!(s.load_taken_by(), None, "{dsp:?}, case {i}: a load says whose it is");
            // the other way round (the plain card is no setting of the apps)
            let says = |names: &[Setting]| Some(TakenBy::Settings(named(names)));
            if i < 6 {
                assert_eq!(
                    by(open(&dsp, change, Some(&now))),
                    says(names),
                    "{dsp:?}, case {i}, back"
                );
            }
        }
    }
}
