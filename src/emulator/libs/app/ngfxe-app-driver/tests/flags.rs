// SPDX-License-Identifier: MPL-2.0

//! A feature flag never changes what a phone is (`docs/architecture/apps.md#feature-flags`): a phone opened under every
//! value of every flag (`every_value`), through the host switches the flags make (`flags::switches`) and the driver's
//! way onto the session's inputs (`ngfxe_app_driver::switches`), has the same replay header, canonical options
//! included, as under the defaults, in HLE and LLE mode, on the synthetic test program (no firmware byte in git). Flags
//! that never reach the session (the page's, the worker's, the store's, the links') pass by construction. A switch the
//! node did not take would be refused at open, which fails the test too.

use ngfxe_app_model::flags::{FLAGS, Flag, Given, Switches, Value, switches};
use ngfxe_emu_proto::common::HostPath;
use ngfxe_emu_proto::options::{DspChoice, ImageSource, SessionOptions};
use ngfxe_emu_session::{Session, SessionInputs};
use ngfxe_emu_testkit::synthetic;

/// Every value this test runs a flag under: a boolean's two, every choice, an int's ends and default, a text's empty
/// and one.
fn every_value(f: &Flag) -> Vec<Given> {
    match f.value {
        Value::Bool { .. } => vec![Given::Bool(false), Given::Bool(true)],
        Value::Choice { choices, .. } => choices.iter().map(|c| Given::String((*c).to_owned())).collect(),
        Value::Int { min, max, default } => {
            let mut v = vec![min, default, max];
            v.dedup();
            v.into_iter().map(Given::from).collect()
        }
        Value::Text { .. } => vec![
            Given::String(String::new()),
            Given::String(String::from("ws://127.0.0.1:1")),
        ],
    }
}

/// `ngfxe run synthetic.img --board rm37 --dsp MODE` with the host switches `sw` set as the driver sets them: its
/// replay header's bytes (the canonical options and what the session pinned).
fn opened(dsp: &DspChoice, sw: &Switches) -> Vec<u8> {
    let mut o = SessionOptions::default();
    o.media.image = Some(ImageSource::Firmware(HostPath(String::from("synthetic.img"))));
    o.board.id = Some(String::from("rm37"));
    o.machine.dsp = dsp.clone();
    o.outputs.quiet = true;
    o.run.interactive = true;
    let mut inputs = SessionInputs {
        image: Some(Ok(synthetic::synthetic_image())),
        ..SessionInputs::default()
    };
    ngfxe_app_driver::switches::apply(&mut inputs, sw.xlat != Some(false), &sw.speed);
    let s = match Session::open(o, inputs) {
        Ok(s) => s,
        Err(e) => panic!("the session refused {sw:?}: {:?}", e.lines),
    };
    ngfxe_emu_proto::encode_replay_header(&s.replay_header()).expect("the header encodes")
}

#[test]
fn a_phone_opens_with_the_same_options_under_every_flag() {
    for dsp in [DspChoice::Hle, DspChoice::Lle] {
        let base = opened(&dsp, &switches(&|_| None));
        let mut runs = 0;
        for f in FLAGS {
            for v in every_value(f) {
                let sw = switches(&|k| (k == f.key).then(|| v.clone()));
                assert_eq!(
                    opened(&dsp, &sw),
                    base,
                    "{dsp:?}: {} = {v} moved the phone's options ({sw:?})",
                    f.key
                );
                runs += 1;
            }
        }
        assert!(runs > FLAGS.len(), "every value of every flag: {runs}");
    }
}
