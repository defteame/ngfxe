// SPDX-License-Identifier: MPL-2.0

//! The configuration table (`ngfxe_app_model::config`) held to the protocol: a Live setting outside a phone's options,
//! or a kept field a running phone takes by a command (a setting of its world, how many sounds it keeps, how its buzzer
//! sounds), names a command a running phone takes, and what a running phone refuses is On restart. The table's own
//! tests are beside it; these read the protocol, which is written over the model.

use ngfxe_app_model::config::{Applies, ITEMS, Kind, item};
use ngfxe_app_model::input::KeyKind;
use ngfxe_app_model::options::BuzzerChoice;
use ngfxe_app_proto::face::{Face, FaceAccessory, FaceConnector, FaceSensor, KeyFunction};
use ngfxe_app_proto::protocol::{Command, DspMode, PhoneCommand};

/// The protocol's command a Live setting applies by, and its JSON as a page sends it.
fn command_of(a: Applies) -> Option<(Command, &'static str)> {
    Some(match a {
        Applies::View => return None,
        Applies::Record => (
            Command::EditPhone {
                key: "phone:p".into(),
                name: Some("A name".into()),
                dsp: None,
            },
            r#"{"type":"edit_phone","key":"phone:p","name":"A name","dsp":null}"#,
        ),
        Applies::Plug => (
            Command::Phone(PhoneCommand::Plug {
                connector: "sim".into(),
                accessory: "sim-card".into(),
            }),
            r#"{"type":"phone","cmd":"plug","connector":"sim","accessory":"sim-card"}"#,
        ),
        Applies::LiveCamera => (
            Command::LiveCamera {
                name: Some("A camera".into()),
            },
            r#"{"type":"live_camera","name":"A camera"}"#,
        ),
        Applies::LiveMic => (
            Command::LiveMic {
                name: Some("A microphone".into()),
            },
            r#"{"type":"live_mic","name":"A microphone"}"#,
        ),
        Applies::Keymap => (
            Command::WriteConfig {
                name: "keymap.ini".into(),
                text: "[keys]\n".into(),
            },
            r#"{"type":"write_config","name":"keymap.ini","text":"[keys]\n"}"#,
        ),
        Applies::CameraSource => (
            Command::CameraSource {
                scene: "pattern".into(),
                path: String::new(),
            },
            r#"{"type":"camera_source","scene":"pattern","path":""}"#,
        ),
        Applies::Sensor => (
            Command::Phone(PhoneCommand::Sensor {
                name: "heading".into(),
                value: 900,
            }),
            r#"{"type":"phone","cmd":"sensor","name":"heading","value":900}"#,
        ),
        Applies::Links => (
            Command::Phone(PhoneCommand::Links {
                fbus: "6000".into(),
                ir: String::new(),
                log: false,
            }),
            r#"{"type":"phone","cmd":"links","fbus":"6000","ir":"","log":false}"#,
        ),
        Applies::Sounds => (
            Command::Phone(PhoneCommand::KeepSounds { count: 20 }),
            r#"{"type":"phone","cmd":"keep_sounds","count":20}"#,
        ),
        Applies::Buzzer => (
            Command::Phone(PhoneCommand::Buzzer {
                tone: BuzzerChoice::Brighter,
            }),
            r#"{"type":"phone","cmd":"buzzer","tone":"brighter"}"#,
        ),
    })
}

/// A Live setting outside the options names a command a running phone takes: it goes through the protocol's JSON as a
/// page writes it, and a phone's command becomes the session's (the machine's plug keys pressed).
#[test]
fn each_live_setting_names_a_command_the_running_phone_takes() {
    let face = Face {
        names: ["simout", "charger", "headset"].map(String::from).to_vec(),
        kinds: vec![KeyKind::Plug; 3],
        functions: vec![
            vec![KeyFunction::SimOut],
            vec![KeyFunction::Charger],
            vec![KeyFunction::Headset],
        ],
        connectors: vec![FaceConnector {
            id: "sim".into(),
            kind: "sim-holder".into(),
            options: vec![FaceAccessory {
                id: "sim-card".into(),
                title: "SIM card".into(),
                key: Some(0),
                inside: "in the holder".into(),
                identified: false,
            }],
            default: Some("sim-card".into()),
        }],
        sensors: vec![FaceSensor {
            name: "heading".into(),
            id: 0x100,
            unit: "0.1 degree".into(),
            min: 0,
            max: 3599,
            step: 10,
            default: 0,
        }],
        buzzer: true,
        ..Face::default()
    };
    let by_command = |i: &&ngfxe_app_model::config::Item| {
        matches!(i.applies, Some(Applies::Sensor | Applies::Sounds | Applies::Buzzer))
    };
    for i in ITEMS
        .iter()
        .filter(|i| (!i.field || by_command(i)) && i.kind == Kind::Live)
    {
        let a = i
            .applies
            .unwrap_or_else(|| panic!("{}: a Live setting says how it applies", i.id));
        let (c, json) = command_of(a).unwrap_or_else(|| panic!("{}: a setting outside the options is no view", i.id));
        assert_eq!(Command::from_json(json), Ok(c.clone()), "{}: {json}", i.id);
        if let Command::Phone(p) = &c {
            assert!(p.to_cmd(&face).is_ok(), "{}: the session takes it", i.id);
        }
    }
}

/// The battery is On restart because a running session refuses it (the protocol's notice), and the DSP because a phone
/// starts with one (`open.dsp`).
#[test]
fn what_a_running_phone_refuses_is_on_restart() {
    assert!(
        PhoneCommand::Battery { percent: Some(40) }
            .to_cmd(&Face::default())
            .is_err()
    );
    assert_eq!(item("battery").map(|i| i.kind), Some(Kind::OnRestart));
    assert_eq!(item("dsp").map(|i| i.kind), Some(Kind::OnRestart));
    let open = Command::from_json(r#"{"type":"open","key":"k","options":{},"from":"kept","dsp":"lle"}"#);
    assert!(matches!(
        open,
        Ok(Command::Open {
            dsp: Some(DspMode::Lle),
            ..
        })
    ));
    for id in ["model", "board", "firmware"] {
        assert_eq!(item(id).map(|i| i.kind), Some(Kind::Fixed), "{id}");
    }
}
