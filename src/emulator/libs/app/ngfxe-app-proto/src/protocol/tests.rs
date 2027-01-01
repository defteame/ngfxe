// SPDX-License-Identifier: MPL-2.0

//! The protocol's tests: the JSON a page reads and writes for every command and event, the hand-written reader held to
//! serde's variant by variant, and the tap's verdicts.

use crate::library::{LeftPhone, PhoneLeft, RestartFrom};
use ngfxe_app_model::command::{Notice, PhoneCmd, PhoneState, hold_ms};
use ngfxe_app_model::content::headset::{HeadsetCmd, HeadsetView};
use ngfxe_app_model::content::{QueueCmd, Via};
use ngfxe_app_model::folder::CardFrom;
use ngfxe_app_model::keycode::{Code, Mods};
use ngfxe_app_model::options::{BuzzerChoice, PhoneOptions, SOUNDS_KEPT_MAX, SOUNDS_KEPT_MIN};
use ngfxe_app_model::pen::Touch;
use ngfxe_app_model::personal::{
    NoSim, PersonalData, PersonalFound, PersonalList, PersonalRow, PersonalState, PersonalView,
};
use ngfxe_app_model::settings::SettingsKind;

use super::*;
use crate::face::{Face, FaceAccessory, FaceConnector, FaceDisplay, FaceHold, FacePose, KeyFunction, PowerKey};
use crate::status::PhoneStatus;
use ngfxe_app_model::input::KeyKind;
use ngfxe_emu_proto::smart::Smart;

/// A command as a page writes it, written by hand since the core never writes commands (the desktop's drop has its own
/// envelope, `envelope::drop_json`): serde's internally tagged JSON, `type` the variant's snake_case name (or rename),
/// each field by name, nested choices as their types write them. Every field is written, an empty optional one as
/// `null` and an empty list as `[]`; a page may leave them out, and both readers take either.
fn page_json(c: &Command) -> serde_json::Value {
    use serde_json::json;
    /// A newtype variant's own value, its variant's tag beside its fields.
    fn tagged(tag: &str, inner: &impl serde::Serialize) -> serde_json::Value {
        let mut v = serde_json::to_value(inner).expect("a choice writes itself");
        v.as_object_mut().expect("an object").insert("type".into(), tag.into());
        v
    }
    match c {
        Command::Hello {
            protocol,
            macos,
            store,
            links,
            internet,
            xlat,
            speed,
            log,
            keep_live_inputs,
        } => {
            json!({"type": "hello", "protocol": protocol, "macos": macos, "store": store, "links": links, "internet": internet, "xlat": xlat, "speed": speed, "log": log, "keep_live_inputs": keep_live_inputs})
        }
        Command::Refresh => json!({"type": "refresh"}),
        Command::Import { purpose, paths } => json!({"type": "import", "purpose": purpose, "paths": paths}),
        Command::Remove { key } => json!({"type": "remove", "key": key}),
        Command::Reset { key } => json!({"type": "reset", "key": key}),
        Command::Export { key, without_history } => {
            json!({"type": "export", "key": key, "without_history": without_history})
        }
        Command::ExportImage { key, name, snapshot } => {
            json!({"type": "export_image", "key": key, "name": name, "snapshot": snapshot})
        }
        Command::MakeCard { from, mb } => json!({"type": "make_card", "from": from, "mb": mb}),
        Command::InsertCard { key, from, replace } => {
            json!({"type": "insert_card", "key": key, "from": from, "replace": replace})
        }
        Command::TakeOutCard { key, replace } => json!({"type": "take_out_card", "key": key, "replace": replace}),
        Command::SaveCard { key, name } => json!({"type": "save_card", "key": key, "name": name}),
        Command::PickCardFiles => json!({"type": "pick_card_files"}),
        Command::CardAdd { key, folder } => json!({"type": "card_add", "key": key, "folder": folder}),
        Command::CardFolder { key, folder, name } => {
            json!({"type": "card_folder", "key": key, "folder": folder, "name": name})
        }
        Command::CardDelete { key, files, folders } => {
            json!({"type": "card_delete", "key": key, "files": files, "folders": folders})
        }
        Command::ReadCard { key } => json!({"type": "read_card", "key": key}),
        Command::WriteCard { key, digest } => json!({"type": "write_card", "key": key, "digest": digest}),
        Command::Open {
            key,
            options,
            from,
            dsp,
            fast,
            left,
        } => json!({
            "type": "open", "key": key, "options": options, "from": from, "dsp": dsp, "fast": fast, "left": left
        }),
        Command::Phone(inner) => tagged("phone", inner),
        Command::Display {
            display,
            scale,
            dim,
            margin,
            plain,
            strength,
        } => json!({
            "type": "display", "display": display, "scale": scale, "dim": dim, "margin": margin, "plain": plain,
            "strength": strength
        }),
        Command::Audio => json!({"type": "audio"}),
        Command::WriteConfig { name, text } => json!({"type": "write_config", "name": name, "text": text}),
        Command::CheckKeymap { text } => json!({"type": "check_keymap", "text": text}),
        Command::Probe { request, sliced } => json!({"type": "probe", "request": request, "sliced": sliced}),
        Command::Hash { path } => json!({"type": "hash", "path": path}),
        Command::SkinFile { id, file, draft } => json!({"type": "skin_file", "id": id, "file": file, "draft": draft}),
        Command::SkinList => json!({"type": "skin_list"}),
        Command::SkinExport { package, paths } => json!({"type": "skin_export", "package": package, "paths": paths}),
        Command::SkinDuplicate {
            from,
            id,
            title,
            paths,
            replace,
        } => {
            json!({"type": "skin_duplicate", "from": from, "id": id, "title": title, "paths": paths, "replace": replace})
        }
        Command::SkinRename { package, title } => json!({"type": "skin_rename", "package": package, "title": title}),
        Command::SkinDraft {
            op,
            id,
            package,
            manifest,
            editor,
            files,
            copies,
        } => {
            json!({"type": "skin_draft", "op": op, "id": id, "package": package, "manifest": manifest, "editor": editor, "files": files, "copies": copies})
        }
        Command::SkinOpen { package } => json!({"type": "skin_open", "package": package}),
        Command::SkinSave {
            package,
            manifest,
            files,
            copies,
        } => {
            json!({"type": "skin_save", "package": package, "manifest": manifest, "files": files, "copies": copies})
        }
        Command::SkinSaveCopy {
            from,
            manifest,
            paths,
            replace,
            files,
            copies,
        } => {
            json!({"type": "skin_save_copy", "from": from, "manifest": manifest, "paths": paths, "replace": replace, "files": files, "copies": copies})
        }
        Command::SkinNew { manifest, files } => json!({"type": "skin_new", "manifest": manifest, "files": files}),
        Command::SkinCheck { manifest, board } => json!({"type": "skin_check", "manifest": manifest, "board": board}),
        Command::SkinImportSvg {
            manifest,
            view,
            svg,
            size,
            board,
        } => json!({"type": "skin_import_svg", "manifest": manifest, "view": view, "svg": svg, "size": size,
                    "board": board}),
        Command::SkinExportSvg { manifest, view, size } => {
            json!({"type": "skin_export_svg", "manifest": manifest, "view": view, "size": size})
        }
        Command::Remember { key, options } => json!({"type": "remember", "key": key, "options": options}),
        Command::LiveCamera { name } => json!({"type": "live_camera", "name": name}),
        Command::CameraFrame { width, height } => json!({"type": "camera_frame", "width": width, "height": height}),
        Command::CameraCard { lines } => json!({"type": "camera_card", "lines": lines}),
        Command::CameraSource { scene, path } => json!({"type": "camera_source", "scene": scene, "path": path}),
        Command::WatchUses { on } => json!({"type": "watch_uses", "on": on}),
        Command::PreviewCamera { on } => json!({"type": "preview_camera", "on": on}),
        Command::LiveMic { name } => json!({"type": "live_mic", "name": name}),
        Command::ImageOffer {
            server,
            enabled,
            banner,
            change,
        } => json!({"type": "catalog", "server": server, "enabled": enabled, "banner": banner, "change": change}),
        Command::FetchImage { id, replace } => json!({"type": "fetch_image", "id": id, "replace": replace}),
        Command::CancelImage { id } => json!({"type": "cancel_image", "id": id}),
        Command::Install { names, folder } => json!({"type": "install", "names": names, "folder": folder}),
        Command::Content { cmd } => json!({"type": "content", "cmd": cmd}),
        Command::Pick { what, folder } => json!({"type": "pick", "what": what, "folder": folder}),
        Command::Drop { paths } => json!({"type": "drop", "paths": paths}),
        Command::DropInto { folder, card } => json!({"type": "drop_into", "folder": folder, "card": card}),
        Command::OpenFolder { key } => json!({"type": "open_folder", "key": key}),
        Command::SaveSound { name } => json!({"type": "save_sound", "name": name}),
        Command::SaveText { name, text } => json!({"type": "save_text", "name": name, "text": text}),
        Command::Devices => json!({"type": "devices"}),
        Command::Storage => json!({"type": "storage"}),
        Command::RemoveLeftovers => json!({"type": "remove_leftovers"}),
        Command::ClearData => json!({"type": "clear_data"}),
        Command::ClearCache => json!({"type": "clear_cache"}),
        Command::Dsp { dsp } => json!({"type": "dsp", "dsp": dsp}),
        Command::AudioQueue { ms, floor_ms, adaptive } => {
            json!({"type": "audio_queue", "ms": ms, "floor_ms": floor_ms, "adaptive": adaptive})
        }
        Command::Online { online } => json!({"type": "online", "online": online}),
        Command::MakePhone {
            image,
            name,
            options,
            dsp,
        } => json!({"type": "make_phone", "image": image, "name": name, "options": options, "dsp": dsp}),
        Command::EditPhone { key, name, dsp } => json!({"type": "edit_phone", "key": key, "name": name, "dsp": dsp}),
        Command::CopyPhone { key, name, snapshot } => {
            json!({"type": "copy_phone", "key": key, "name": name, "snapshot": snapshot})
        }
        Command::Snapshots { key } => json!({"type": "snapshots", "key": key}),
        Command::NameSnapshot { key, file, name } => {
            json!({"type": "name_snapshot", "key": key, "file": file, "name": name})
        }
        Command::RemoveSnapshot { key, file } => json!({"type": "remove_snapshot", "key": key, "file": file}),
        Command::Firmware => json!({"type": "firmware"}),
        Command::FirmwareFiles { paths } => json!({"type": "firmware_files", "paths": paths}),
        Command::BuildImage { build, paths, variant } => {
            json!({"type": "build_image", "build": build, "paths": paths, "variant": variant})
        }
        Command::FirmwareVariants { build, paths } => {
            json!({"type": "firmware_variants", "build": build, "paths": paths})
        }
        Command::CancelBuild { build } => json!({"type": "cancel_build", "build": build}),
        Command::LetGoFirmware { paths } => json!({"type": "let_go_firmware", "paths": paths}),
        Command::CloseWindow => json!({"type": "close_window"}),
        Command::HoldClose { hold } => json!({"type": "hold_close", "hold": hold}),
        Command::OpenFiles { key } => json!({"type": "open_files", "key": key}),
        Command::RefreshFiles { key } => json!({"type": "refresh_files", "key": key}),
        Command::CloseFiles { key } => json!({"type": "close_files", "key": key}),
        Command::FileBytes { key, id, max, picture } => {
            json!({"type": "file_bytes", "key": key, "id": id, "max": max, "picture": picture})
        }
        Command::SaveFiles { key, ids, personal } => {
            json!({"type": "save_files", "key": key, "ids": ids, "personal": personal})
        }
        Command::ExportFiles {
            key,
            groups,
            prebuilt,
            drives,
            zip,
            personal,
        } => json!({
            "type": "export_files", "key": key, "groups": groups, "prebuilt": prebuilt, "drives": drives, "zip": zip,
            "personal": personal,
        }),
        Command::ReadPersonal { lists } => json!({"type": "read_personal", "lists": lists}),
        Command::StopPersonal => json!({"type": "stop_personal"}),
        Command::DeleteFiles { files, folders } if folders.is_empty() => {
            json!({"type": "delete_files", "files": files})
        }
        Command::DeleteFiles { files, folders } => {
            json!({"type": "delete_files", "files": files, "folders": folders})
        }
        Command::MakeFolder { folder, name } => json!({"type": "make_folder", "folder": folder, "name": name}),
        Command::StopDelete => json!({"type": "stop_delete"}),
        Command::Synchronise { restart, air, over } => {
            let mut v = json!({"type": "synchronise"});
            if let Some(over) = over {
                v["over"] = json!(over);
            }
            for (said, name) in [(restart, "restart"), (air, "air")] {
                if *said {
                    v[name] = json!(true);
                }
            }
            v
        }
        Command::StopSynchronise => json!({"type": "stop_synchronise"}),
        Command::ClearReceived { ids } => json!({"type": "clear_received", "ids": ids}),
        Command::Headset { cmd } => json!({"type": "headset", "cmd": cmd}),
        Command::CancelFiles { key } => json!({"type": "cancel_files", "key": key}),
    }
}

/// A connector of one accessory carried by the key `key`.
fn connector(id: &str, kind: &str, accessory: &str, key: u16) -> FaceConnector {
    FaceConnector {
        id: id.into(),
        kind: kind.into(),
        options: vec![FaceAccessory {
            id: accessory.into(),
            title: accessory.into(),
            key: Some(key),
            inside: "plugged in".into(),
            identified: false,
        }],
        default: None,
    }
}

/// A phone whose keys are named otherwise than what they are for: its End key switches it on; its plugs are its
/// connectors' (a DC jack, a SIM holder, no Pop-Port).
fn face() -> Face {
    Face {
        names: ["1", "end", "button", "dc", "card"].map(String::from).to_vec(),
        kinds: vec![
            KeyKind::Press,
            KeyKind::Press,
            KeyKind::Press,
            KeyKind::Plug,
            KeyKind::Plug,
        ],
        functions: vec![
            vec![],
            vec![KeyFunction::Power],
            vec![KeyFunction::Hook],
            vec![KeyFunction::Charger],
            vec![KeyFunction::SimOut],
        ],
        lcd_w: 128,
        lcd_h: 128,
        connectors: vec![
            connector("charger-jack", "dc-jack", "charger", 3),
            connector("sim", "sim-holder", "sim-card", 4),
        ],
        ..Face::default()
    }
}

#[test]
fn commands_read_from_the_json_a_page_writes() {
    let c = Command::from_json(
        r#"{"type":"phone","cmd":"key","code":"NumpadMultiply","mods":1,"down":true,"repeat":false}"#,
    )
    .unwrap();
    assert_eq!(
        c,
        Command::Phone(PhoneCommand::Key {
            code: "NumpadMultiply".into(),
            mods: 1,
            down: true,
            repeat: false,
            typed: None
        })
    );
    assert_eq!(Command::from_json(&page_json(&c).to_string()), Ok(c));
    // one character, or none: never a word
    let typed = |word: &str| {
        let key = r#"{"type":"phone","cmd":"key","code":"KeyQ","mods":0,"down":true,"repeat":false,"typed":"#;
        Command::from_json(&format!("{key}{word}}}"))
    };
    for (word, character) in [("\"@\"", Some('@')), ("\"й\"", Some('й')), ("null", None)] {
        let Ok(Command::Phone(PhoneCommand::Key { typed, .. })) = typed(word) else {
            panic!("{word}");
        };
        assert_eq!(typed, character);
    }
    for word in ["\"Enter\"", "\"\"", "5"] {
        assert!(typed(word).is_err(), "{word}");
    }
    // unit variants, optional fields left out, the nested tags
    assert_eq!(
        Command::from_json(r#"{"type":"phone","cmd":"pause"}"#),
        Ok(Command::Phone(PhoneCommand::Pause))
    );
    assert_eq!(
        Command::from_json(r#"{"type":"phone","cmd":"load_snapshot"}"#),
        Ok(Command::Phone(PhoneCommand::LoadSnapshot { path: None }))
    );
    assert_eq!(
        Command::from_json(r#"{"type":"phone","cmd":"press","down":false}"#),
        Ok(Command::Phone(PhoneCommand::Press { key: None, down: false }))
    );
    assert_eq!(Command::from_json(r#"{"type":"refresh"}"#), Ok(Command::Refresh));
    let open = Command::Open {
        key: "images/x.nor".into(),
        options: PhoneOptions::default(),
        from: RestartFrom::Snapshot("phones/p/snapshots/a.snap".into()),
        dsp: Some(DspMode::Lle),
        fast: None,
        left: None,
    };
    let j = page_json(&open).to_string();
    assert!(j.contains(r#""from":{"snapshot":"phones/p/snapshots/a.snap"}"#), "{j}");
    assert!(j.contains(r#""dsp":"lle""#), "{j}");
    assert_eq!(Command::from_json(&j), Ok(open));
    // a page that names no DSP starts the stand-in, and as fast as the phone's face says where nobody chose
    assert!(matches!(
        Command::from_json(r#"{"type":"open","key":"k","options":{},"from":"kept"}"#),
        Ok(Command::Open {
            dsp: None,
            fast: None,
            left: None,
            ..
        })
    ));
    assert_eq!(DspMode::default().choice(), ngfxe_emu_proto::options::DspChoice::Hle);
    assert_eq!(DspMode::Lle.choice(), ngfxe_emu_proto::options::DspChoice::Lle);
    let probe = Command::from_json(r#"{"type":"probe","request":{"steps":5,"image":"x.nor"},"sliced":true}"#).unwrap();
    assert!(matches!(probe, Command::Probe { request, sliced: true } if request.steps == 5));
    assert!(Command::from_json(r#"{"type":"fly"}"#).is_err());
}

/// Every phone command, one of each variant.
fn every_phone_command() -> Vec<PhoneCommand> {
    let all = vec![
        PhoneCommand::Key {
            code: "KeyS".into(),
            mods: 255,
            down: true,
            repeat: true,
            typed: Some('€'),
        },
        PhoneCommand::FocusLost,
        PhoneCommand::Press {
            key: Some(65535),
            down: false,
        },
        PhoneCommand::Press { key: None, down: true },
        PhoneCommand::Hold { key: 3, ms: u32::MAX },
        PhoneCommand::Power,
        PhoneCommand::TelephoneOn,
        PhoneCommand::PowerTap,
        PhoneCommand::HeadsetButton,
        PhoneCommand::Plug {
            connector: "charger-jack".into(),
            accessory: "charger".into(),
        },
        PhoneCommand::Plug {
            connector: "pop-port".into(),
            accessory: "headset".into(),
        },
        PhoneCommand::Plug {
            connector: "sim".into(),
            accessory: "sim-card".into(),
        },
        PhoneCommand::Sms {
            from: "+100".into(),
            text: "hi \"there\"\n".into(),
            flash: false,
        },
        PhoneCommand::Sms {
            from: "Ann".into(),
            text: "Look up".into(),
            flash: true,
        },
        PhoneCommand::Service {
            opens: true,
            url: "http://wap.operator/".into(),
            text: "News \"today\"".into(),
        },
        PhoneCommand::Broadcast {
            topic: 40,
            text: "Roads \"closed\"".into(),
        },
        PhoneCommand::Smart {
            from: "Ann".into(),
            kind: Smart::GroupLogo,
            content: "0f".into(),
        },
        PhoneCommand::Position {
            from: "Ann".into(),
            allows: true,
        },
        PhoneCommand::Call { from: "+200".into() },
        PhoneCommand::Hangup { from: String::new() },
        PhoneCommand::Hangup { from: "+200".into() },
        PhoneCommand::Settings {
            what: SettingsKind::All,
        },
        PhoneCommand::Settings {
            what: SettingsKind::Ptt,
        },
        PhoneCommand::MmsIn {
            from: String::new(),
            subject: "A \"subject\"".into(),
            text: "Hello
"
            .into(),
            picture: None,
            clips: vec![MmsFile {
                name: "voice.amr".into(),
                url: "data:audio/amr;base64,IyFBTVIK".into(),
            }],
        },
        PhoneCommand::MmsIn {
            from: "+15551234".into(),
            subject: String::new(),
            text: String::new(),
            picture: Some("data:image/png;base64,iVBORw0KGgo=".into()),
            clips: Vec::new(),
        },
        PhoneCommand::MailIn {
            from: String::new(),
            subject: "Lunch".into(),
            text: "At one?\n".into(),
            files: Vec::new(),
        },
        PhoneCommand::MailIn {
            from: "Ann \"A\" <ann@example.com>".into(),
            subject: String::new(),
            text: String::new(),
            files: vec![MailFile {
                name: "Sky.jpg".into(),
                data_url: "data:image/jpeg;base64,/9g=".into(),
            }],
        },
        PhoneCommand::SyncIn {
            files: vec![MailFile {
                name: "Ann.vcf".into(),
                data_url: "data:text/vcard;base64,QkVHSU46VkNBUkQKTjpBbm4KRU5EOlZDQVJECg==".into(),
            }],
            again: true,
        },
        PhoneCommand::OtaOffer {
            jad: "data:text/vnd.sun.j2me.app-descriptor;base64,TUlEbGV0LU5hbWU6IEE=".into(),
            jar: "data:application/java-archive;base64,UEsDBA==".into(),
        },
        PhoneCommand::Pause,
        PhoneCommand::Resume,
        PhoneCommand::RunFor { ms: 200 },
        PhoneCommand::RunFor { ms: 0 },
        PhoneCommand::FullSpeed { on: true },
        PhoneCommand::Links {
            fbus: "6000".into(),
            ir: String::new(),
            log: true,
        },
        PhoneCommand::SaveSnapshot { name: None },
        PhoneCommand::SaveSnapshot {
            name: Some("Before the \"call\"".into()),
        },
        PhoneCommand::LoadSnapshot { path: None },
        PhoneCommand::LoadSnapshot {
            path: Some("phones/p/snapshots/a.snap".into()),
        },
        PhoneCommand::Screenshot { scale: 4 },
        PhoneCommand::Battery { percent: None },
        PhoneCommand::Battery { percent: Some(50) },
        PhoneCommand::Sensor {
            name: "temperature".into(),
            value: -400,
        },
        PhoneCommand::Sensor {
            name: "heading".into(),
            value: 3599,
        },
        PhoneCommand::Pose { pose: 1 },
        PhoneCommand::Touch {
            display: 0,
            x: 10,
            y: 20,
            down: true,
        },
        PhoneCommand::KeepSounds { count: 20 },
        PhoneCommand::Buzzer {
            tone: BuzzerChoice::Softer,
        },
        PhoneCommand::Buzzer {
            tone: BuzzerChoice::Brighter,
        },
        PhoneCommand::Persist,
        PhoneCommand::FinishWriting,
        PhoneCommand::Close,
    ];
    for c in &all {
        // a variant added to the enum fails to compile here until it is listed above (and read by `read`)
        match c {
            PhoneCommand::Key { .. }
            | PhoneCommand::FocusLost
            | PhoneCommand::Press { .. }
            | PhoneCommand::Hold { .. }
            | PhoneCommand::Power
            | PhoneCommand::TelephoneOn
            | PhoneCommand::PowerTap
            | PhoneCommand::HeadsetButton
            | PhoneCommand::Plug { .. }
            | PhoneCommand::Sms { .. }
            | PhoneCommand::Service { .. }
            | PhoneCommand::Broadcast { .. }
            | PhoneCommand::Smart { .. }
            | PhoneCommand::Position { .. }
            | PhoneCommand::Call { .. }
            | PhoneCommand::Hangup { .. }
            | PhoneCommand::Settings { .. }
            | PhoneCommand::MmsIn { .. }
            | PhoneCommand::MailIn { .. }
            | PhoneCommand::SyncIn { .. }
            | PhoneCommand::OtaOffer { .. }
            | PhoneCommand::Pause
            | PhoneCommand::Resume
            | PhoneCommand::RunFor { .. }
            | PhoneCommand::FullSpeed { .. }
            | PhoneCommand::Links { .. }
            | PhoneCommand::SaveSnapshot { .. }
            | PhoneCommand::LoadSnapshot { .. }
            | PhoneCommand::Screenshot { .. }
            | PhoneCommand::Battery { .. }
            | PhoneCommand::Sensor { .. }
            | PhoneCommand::Pose { .. }
            | PhoneCommand::Touch { .. }
            | PhoneCommand::KeepSounds { .. }
            | PhoneCommand::Buzzer { .. }
            | PhoneCommand::Persist
            | PhoneCommand::FinishWriting
            | PhoneCommand::Close => {}
        }
    }
    all
}

/// The commands of a phone's own files, with what each may leave out.
fn every_files_command() -> Vec<Command> {
    let key = || "phone:p1".to_owned();
    vec![
        Command::OpenFiles { key: key() },
        Command::OpenFiles { key: String::new() },
        Command::RefreshFiles { key: key() },
        Command::CloseFiles { key: key() },
        Command::FileBytes {
            key: key(),
            id: "a".into(),
            max: None,
            picture: true,
        },
        Command::FileBytes {
            key: key(),
            id: "a".into(),
            max: Some(4096),
            picture: false,
        },
        Command::SaveFiles {
            key: key(),
            ids: vec!["a".into(), "b".into()],
            personal: None,
        },
        Command::SaveFiles {
            key: key(),
            ids: vec![],
            personal: Some(Box::default()),
        },
        Command::ExportFiles {
            key: key(),
            groups: vec![
                FileGroup::Photos,
                FileGroup::Pictures,
                FileGroup::Sounds,
                FileGroup::Music,
                FileGroup::Apps,
                FileGroup::Themes,
                FileGroup::Messages,
                FileGroup::Other,
            ],
            prebuilt: true,
            drives: true,
            zip: false,
            personal: None,
        },
        Command::ExportFiles {
            key: String::new(),
            groups: Vec::new(),
            prebuilt: false,
            drives: false,
            zip: true,
            personal: Some(Box::new(personal())),
        },
        Command::ReadPersonal {
            lists: PersonalList::ALL.to_vec(),
        },
        Command::StopPersonal,
        Command::Synchronise {
            restart: false,
            air: false,
            over: None,
        },
        Command::Synchronise {
            restart: true,
            air: false,
            over: None,
        },
        Command::Synchronise {
            restart: false,
            air: true,
            over: None,
        },
        Command::Synchronise {
            restart: false,
            air: false,
            over: Some(Via::Bluetooth),
        },
        Command::StopSynchronise,
        Command::DeleteFiles {
            files: vec![
                held(),
                FileHeld { id: None, ..held() },
                app_held(),
                FileHeld {
                    id: None,
                    folder: vec!["Music files".into()],
                    card: true,
                    ..held()
                },
            ],
            folders: Vec::new(),
        },
        Command::DeleteFiles {
            files: Vec::new(),
            folders: vec![folder()],
        },
        Command::MakeFolder {
            folder: folder(),
            name: "Holiday".into(),
        },
        Command::StopDelete,
        Command::ClearReceived {
            ids: vec!["received/1".into(), "received/2".into()],
        },
        Command::Headset {
            cmd: HeadsetCmd::Near { on: true },
        },
        Command::Headset { cmd: HeadsetCmd::Press },
        Command::CancelFiles { key: key() },
    ]
}

/// A file of the phone's as a delete names it.
fn held() -> FileHeld {
    FileHeld {
        id: Some(0x0001_006C),
        folder: vec!["Gallery".into(), "Images".into()],
        name: "Image001.jpg".into(),
        store_type: Some(0x20001),
        size: Some(0),
        time: ngfxe_media::personal::When::new(2026, 12, 7, 10, 30, 0),
        crc: Some(0xBEEF),
        app: None,
        card: false,
    }
}

/// A Java app of the phone's as a delete names it.
fn app_held() -> FileHeld {
    FileHeld {
        id: Some(0x0001_0050),
        folder: vec!["java".into(), "games".into()],
        name: "Chess".into(),
        store_type: None,
        size: None,
        time: None,
        crc: None,
        app: Some(AppHeld {
            name: "Chess".into(),
            files: vec![held()],
        }),
        card: false,
    }
}

/// A folder of the phone's as an install names it.
fn folder() -> FolderHeld {
    FolderHeld {
        id: None,
        path: vec!["predefgallery".into(), "predefphotos".into()],
        words: "Gallery › Images".into(),
        card: false,
    }
}

/// A folder of a phone's memory card, `path` its names from the card's top.
fn card_folder(path: &[&str]) -> FolderHeld {
    FolderHeld {
        id: None,
        path: path.iter().map(|p| (*p).to_owned()).collect(),
        words: format!("Memory card › {}", path.join(" › ")),
        card: true,
    }
}

/// A phone's personal data of invented people.
fn personal() -> PersonalData {
    use ngfxe_media::personal::{Bitmap, Contact, Keeper, Personal, TextMessage, When};
    PersonalData {
        found: Personal {
            contacts: Some(vec![Contact {
                keeper: Keeper::Sim,
                location: 3,
                name: "Ada Example".into(),
                picture: vec![0x47, 0x49, 0x46],
                ..Contact::default()
            }]),
            messages: Some(vec![TextMessage {
                text: "Ready?".into(),
                time: When::new(2026, 12, 7, 10, 30, 0),
                picture: Some(Bitmap {
                    width: 8,
                    height: 2,
                    rows: vec![0xF0, 0x0F],
                }),
                ..TextMessage::default()
            }]),
            ..Personal::default()
        },
        no_sim: Some(NoSim::Pin),
        lost: 1,
        unread: vec![PersonalList::Calls],
    }
}

/// Every command, one of each variant (and every phone command, every name of the enums in them).
fn every_command() -> Vec<Command> {
    let options = PhoneOptions::default();
    let mut all: Vec<Command> = read::STORES
        .iter()
        .map(|&(_, store)| Command::Hello {
            protocol: PROTOCOL,
            macos: true,
            store,
            links: "ws://127.0.0.1:1".into(),
            internet: None,
            xlat: None,
            speed: Vec::new(),
            log: Vec::new(),
            keep_live_inputs: false,
        })
        .collect();
    // the hosted page's: a relay cross-origin, and the links off
    all.push(Command::Hello {
        protocol: PROTOCOL,
        macos: false,
        store: StoreChoice::Auto,
        links: String::new(),
        internet: Some(ngfxe_app_model::internet::InternetWay::Gateway {
            relay: "https://gw.ngfxe.com/api/internet/v1".into(),
            cookie: Some("__Secure-ngfxe_code_prod".into()),
            code: true,
        }),
        xlat: None,
        speed: Vec::new(),
        log: Vec::new(),
        keep_live_inputs: false,
    });
    all.push(Command::Hello {
        protocol: PROTOCOL,
        macos: false,
        store: StoreChoice::Auto,
        links: String::new(),
        internet: Some(ngfxe_app_model::internet::InternetWay::Off {
            reason: ngfxe_app_model::internet::NO_SITE_RELAY.into(),
        }),
        xlat: None,
        speed: Vec::new(),
        log: Vec::new(),
        keep_live_inputs: false,
    });
    all.push(Command::Hello {
        protocol: PROTOCOL,
        macos: false,
        store: StoreChoice::Auto,
        links: String::new(),
        internet: Some(ngfxe_app_model::internet::InternetWay::Gateway {
            relay: "http://127.0.0.1:8441/api/internet/v1".into(),
            cookie: None,
            code: true,
        }),
        xlat: Some(false),
        speed: vec![
            SpeedSwitch {
                name: "mcu-xlat".into(),
                on: true,
            },
            SpeedSwitch {
                name: "mcu-wait".into(),
                on: false,
            },
        ],
        log: vec![ngfxe_app_model::flags::TRACE_PORTS.into()],
        // a test entry's: its live inputs kept
        keep_live_inputs: true,
    });
    all.extend(read::PURPOSES.iter().map(|&(_, purpose)| Command::Import {
        purpose,
        paths: vec!["dies/ab12-0100/r3/final.nor".into(), "a b.jpg".into()],
    }));
    all.extend([
        Command::Import {
            purpose: ImportFor::Images,
            paths: Vec::new(),
        },
        Command::Refresh,
        Command::Remove { key: "k".into() },
        Command::Reset { key: "k".into() },
        Command::MakeCard {
            from: CardFrom::Folder,
            mb: 64,
        },
        Command::InsertCard {
            key: "phone:a".into(),
            from: CardFrom::Folder,
            replace: true,
        },
        Command::TakeOutCard {
            key: "phone:a".into(),
            replace: false,
        },
        Command::SaveCard {
            key: String::new(),
            name: "Card.img".into(),
        },
        Command::PickCardFiles,
        Command::CardAdd {
            key: "phone:a".into(),
            folder: Some(card_folder(&["Music files"])),
        },
        Command::CardAdd {
            key: "phone:a".into(),
            folder: None,
        },
        Command::CardFolder {
            key: "phone:a".into(),
            folder: card_folder(&["Music files"]),
            name: "New ones".into(),
        },
        Command::CardDelete {
            key: "phone:a".into(),
            files: vec![FileHeld {
                id: None,
                folder: vec!["Music files".into()],
                card: true,
                ..held()
            }],
            folders: vec![card_folder(&["Music files", "New ones"])],
        },
        Command::ReadCard { key: "phone:a".into() },
        Command::WriteCard {
            key: "phone:a".into(),
            digest: "00c0ffee00c0ffee".into(),
        },
        Command::Export {
            key: String::new(),
            without_history: false,
        },
        Command::Export {
            key: String::new(),
            without_history: true,
        },
        Command::ExportImage {
            key: "images/x.nor".into(),
            name: "XX-1 V 04.08.nor".into(),
            snapshot: None,
        },
        Command::ExportImage {
            key: "phone:p".into(),
            name: "p a.nor".into(),
            snapshot: Some("phones/p/snapshots/a.snap".into()),
        },
        Command::Open {
            key: "images/x.nor".into(),
            options: options.clone(),
            from: RestartFrom::Kept,
            dsp: None,
            fast: Some(true),
            left: Some(PhoneLeft {
                pose: Some(1),
                telephone: Some(false),
            }),
        },
        Command::Open {
            key: "images/x.nor".into(),
            options: options.clone(),
            from: RestartFrom::NewestSnapshot,
            dsp: Some(DspMode::Hle),
            fast: Some(false),
            left: Some(PhoneLeft::default()),
        },
        Command::Open {
            key: "phone:p".into(),
            options: options.clone(),
            from: RestartFrom::Resume,
            dsp: None,
            fast: None,
            left: Some(PhoneLeft::default()),
        },
        Command::Open {
            key: "images/x.nor".into(),
            options: options.clone(),
            from: RestartFrom::Snapshot("phones/p/snapshots/a.snap".into()),
            dsp: Some(DspMode::Lle),
            fast: None,
            left: None,
        },
        Command::Display {
            display: None,
            scale: 8,
            dim: true,
            margin: None,
            plain: None,
            strength: None,
        },
        Command::Display {
            display: Some(1),
            scale: 3,
            dim: true,
            margin: Some(25),
            plain: Some(true),
            strength: Some(150),
        },
        Command::Audio,
        Command::WriteConfig {
            name: "keymap.ini".into(),
            text: "[keys]\n".into(),
        },
        Command::CheckKeymap {
            text: "[keys]\nx = 5\n".into(),
        },
        Command::Probe {
            request: ProbeRequest {
                steps: 5,
                image: "x.nor".into(),
                fold_at: Some("1,1M".into()),
                ..ProbeRequest::default()
            },
            sliced: false,
        },
        Command::Probe {
            request: ProbeRequest {
                steps: 5,
                image: "x.nor".into(),
                dsp: Some(DspMode::Lle),
                speed: vec![SpeedSwitch {
                    name: "mcu-xlat".into(),
                    on: true,
                }],
                ..ProbeRequest::default()
            },
            sliced: true,
        },
    ]);
    // (arrays each under clippy's `large_stack_arrays` threshold: commands holding `PhoneOptions` are large)
    all.extend([
        Command::Hash { path: "p".into() },
        Command::SkinFile {
            id: "my-skin".into(),
            file: "front.png".into(),
            draft: false,
        },
        Command::SkinFile {
            id: "my-skin".into(),
            file: "front.png".into(),
            draft: true,
        },
        Command::SkinList,
        Command::SkinExport {
            package: "my-skin".into(),
            paths: Vec::new(),
        },
        Command::SkinExport {
            package: "built-in".into(),
            paths: vec!["skin.json".into(), "front.webp".into()],
        },
        Command::SkinDuplicate {
            from: "built-in".into(),
            id: "built-in-copy".into(),
            title: "Mine".into(),
            paths: vec!["front.webp".into()],
            replace: true,
        },
        Command::SkinDuplicate {
            from: "my-skin".into(),
            id: "my-skin-copy".into(),
            title: "Mine too".into(),
            paths: Vec::new(),
            replace: false,
        },
        Command::SkinRename {
            package: "my-skin".into(),
            title: "Silver".into(),
        },
        Command::SkinDraft {
            op: SkinDraftOp::Discard,
            id: "my-skin".into(),
            package: None,
            manifest: None,
            editor: None,
            files: Vec::new(),
            copies: Vec::new(),
        },
        Command::SkinDraft {
            op: SkinDraftOp::Keep,
            id: "built-in-copy".into(),
            package: Some("built-in".into()),
            manifest: Some(r#"{"id":"built-in-copy","title":"Mine"}"#.into()),
            editor: Some(r#"{"format":5,"mirror":{"on":true,"axes":{},"locked":false}}"#.into()),
            files: vec![SkinFileBytes {
                name: "front.png".into(),
                bytes: "iVBORw0KGgo=".into(),
            }],
            copies: vec![SkinFileCopy {
                name: "back.png".into(),
                from: "front.png".into(),
            }],
        },
        Command::SkinDraft {
            op: SkinDraftOp::Read,
            id: "my-skin".into(),
            package: None,
            manifest: None,
            editor: None,
            files: Vec::new(),
            copies: Vec::new(),
        },
        Command::SkinOpen {
            package: "my-skin".into(),
        },
        Command::SkinSave {
            package: "my-skin".into(),
            manifest: r#"{"schema":"ngfxe.skin/5","id":"my-skin","version":3}"#.into(),
            files: Vec::new(),
            copies: Vec::new(),
        },
        Command::SkinSave {
            package: "my-skin".into(),
            manifest: r#"{"schema":"ngfxe.skin/5","id":"my-skin","version":3}"#.into(),
            files: vec![SkinFileBytes {
                name: "front-2.png".into(),
                bytes: "iVBORw0KGgo=".into(),
            }],
            copies: vec![SkinFileCopy {
                name: "back-2.webp".into(),
                from: "back.webp".into(),
            }],
        },
        Command::SkinSaveCopy {
            from: "built-in".into(),
            manifest: r#"{"schema":"ngfxe.skin/5","id":"built-in-copy"}"#.into(),
            paths: vec!["front.webp".into()],
            replace: true,
            files: vec![SkinFileBytes {
                name: "front.webp".into(),
                bytes: "UklGRg==".into(),
            }],
            copies: Vec::new(),
        },
        Command::SkinSaveCopy {
            from: "my-skin".into(),
            manifest: r#"{"schema":"ngfxe.skin/5","id":"my-skin-copy"}"#.into(),
            paths: Vec::new(),
            replace: false,
            files: Vec::new(),
            copies: Vec::new(),
        },
        Command::SkinNew {
            manifest: r#"{"schema":"ngfxe.skin/5","id":"my-phone"}"#.into(),
            files: vec![SkinFileBytes {
                name: "front.png".into(),
                bytes: "iVBORw0KGgo=".into(),
            }],
        },
        Command::SkinNew {
            manifest: r#"{"schema":"ngfxe.skin/5","id":"my-colours"}"#.into(),
            files: Vec::new(),
        },
        Command::SkinCheck {
            manifest: r#"{"schema":"ngfxe.skin/5"}"#.into(),
            board: Some("a-board".into()),
        },
        Command::SkinCheck {
            manifest: "{".into(),
            board: None,
        },
        Command::SkinImportSvg {
            manifest: r#"{"schema":"ngfxe.skin/5"}"#.into(),
            view: "grey/front".into(),
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 624 1020\"/>".into(),
            size: [624, 1020],
            board: Some("a-board".into()),
        },
        Command::SkinImportSvg {
            manifest: "{".into(),
            view: "silver/front@open".into(),
            svg: String::new(),
            size: [1, 1],
            board: None,
        },
        Command::SkinExportSvg {
            manifest: r#"{"schema":"ngfxe.skin/5"}"#.into(),
            view: "grey/front".into(),
            size: [624, 1020],
        },
        Command::Remember {
            key: "images/x.nor".into(),
            options,
        },
        Command::LiveCamera {
            name: Some("A \"camera\" (front)".into()),
        },
        Command::LiveCamera { name: None },
        Command::CameraFrame {
            width: 640,
            height: u32::MAX,
        },
        Command::LiveMic {
            name: Some("Default - Microphone".into()),
        },
        Command::LiveMic { name: None },
    ]);
    all.extend([
        Command::ImageOffer {
            server: "http://127.0.0.1:8431/images/".into(),
            enabled: None,
            banner: None,
            change: None,
        },
        Command::FetchImage {
            id: "ab12-0100-r3-m2".into(),
            replace: true,
        },
        Command::FetchImage {
            id: "ab12-0100-r3-m2".into(),
            replace: false,
        },
        Command::CancelImage {
            id: "ab12-0100-r3-m2".into(),
        },
        Command::Install {
            names: vec!["Game.jad".into(), "Game.jar".into()],
            folder: None,
        },
        Command::Install {
            names: Vec::new(),
            folder: Some(folder()),
        },
        Command::Content {
            cmd: QueueCmd::Prefer {
                via: Some(Via::Infrared),
            },
        },
        Command::Content {
            cmd: QueueCmd::Prefer { via: None },
        },
        Command::Content {
            cmd: QueueCmd::Route { item: 1, route: 2 },
        },
        Command::Content {
            cmd: QueueCmd::Retry { item: u32::MAX },
        },
        Command::Content {
            cmd: QueueCmd::Remove { item: 3 },
        },
        Command::Content { cmd: QueueCmd::Clear },
        Command::Content {
            cmd: QueueCmd::Cancel { item: 2 },
        },
        Command::Content {
            cmd: QueueCmd::CancelAll,
        },
        Command::Content {
            cmd: QueueCmd::Name { item: 4, replace: true },
        },
        Command::Content {
            cmd: QueueCmd::Listed { item: 4, there: false },
        },
        Command::Drop {
            paths: vec![r"C:\Users\a b\x.nor".into(), "/home/a/skin-folder".into()],
        },
        Command::Drop { paths: Vec::new() },
        Command::DropInto {
            folder: None,
            card: false,
        },
        Command::DropInto {
            folder: None,
            card: true,
        },
    ]);
    all.extend([
        Command::OpenFolder { key: String::new() },
        Command::OpenFolder {
            key: "phone:ab12-0100-x".into(),
        },
        Command::SaveSound {
            name: "sound-lle-20261209-092732.wav".into(),
        },
        Command::SaveText {
            name: "skin-front.svg".into(),
            text: "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n".into(),
        },
        Command::Devices,
        Command::Storage,
        Command::RemoveLeftovers,
        Command::ClearData,
        Command::ClearCache,
        Command::Dsp { dsp: DspMode::Lle },
        Command::Dsp { dsp: DspMode::Hle },
        Command::AudioQueue {
            ms: 800,
            floor_ms: None,
            adaptive: None,
        },
        Command::AudioQueue {
            ms: 0,
            floor_ms: None,
            adaptive: None,
        },
        Command::AudioQueue {
            ms: 1_500,
            floor_ms: Some(250),
            adaptive: Some(true),
        },
        Command::Online { online: false },
        Command::Online { online: true },
    ]);
    all.extend([
        Command::MakePhone {
            image: "dies/ab12-0100/r3/final.nor".into(),
            name: "My \"phone\"".into(),
            options: PhoneOptions {
                board: "ab12-0200".into(),
                ..PhoneOptions::default()
            },
            dsp: DspMode::Lle,
        },
        Command::EditPhone {
            key: "phone:my-phone".into(),
            name: Some("Another".into()),
            dsp: Some(DspMode::Hle),
        },
        Command::EditPhone {
            key: "phone:my-phone".into(),
            name: None,
            dsp: None,
        },
        Command::CopyPhone {
            key: "phone:my-phone".into(),
            name: "Copy of My phone".into(),
            snapshot: None,
        },
        Command::CopyPhone {
            key: "phone:my-phone".into(),
            name: String::new(),
            snapshot: Some("phones/my-phone/snapshots/snap-20261225-100000.snap".into()),
        },
        Command::Snapshots { key: String::new() },
        Command::Snapshots {
            key: "phone:my-phone".into(),
        },
        Command::NameSnapshot {
            key: String::new(),
            file: "phones/my-phone/snapshots/snap-20260930-101500.snap".into(),
            name: "Before the call".into(),
        },
        Command::RemoveSnapshot {
            key: "phone:my-phone".into(),
            file: "phones/my-phone/snapshots/snap-20260930-101500.snap".into(),
        },
        Command::Firmware,
        Command::FirmwareFiles {
            paths: vec![r"C:\fw\ab12_100.exe".into(), "ab12.pm".into()],
        },
        Command::BuildImage {
            build: "ab12-0100".into(),
            paths: vec!["a.exe".into(), "a.pm".into()],
            variant: None,
        },
        Command::BuildImage {
            build: "ab12-0100".into(),
            paths: vec!["a.exe".into()],
            variant: Some("0510960".into()),
        },
        Command::FirmwareVariants {
            build: "ab12-0100".into(),
            paths: vec!["a.exe".into()],
        },
        Command::CancelBuild {
            build: "ab12-0100".into(),
        },
        Command::LetGoFirmware {
            paths: vec!["a.exe".into()],
        },
        Command::CloseWindow,
        Command::HoldClose { hold: true },
        Command::HoldClose { hold: false },
    ]);
    // a phone's own files
    all.extend(every_files_command());
    // the camera's card (beside the array: its frame is the stack's bound)
    all.push(Command::CameraCard {
        lines: vec!["CAMERA".into(), "WAITING FOR".into(), "PERMISSION".into()],
    });
    all.push(Command::CameraCard { lines: Vec::new() });
    all.push(Command::CameraSource {
        scene: "file".into(),
        path: "phones/p1/media/card.png".into(),
    });
    all.push(Command::CameraSource {
        scene: "pattern".into(),
        path: String::new(),
    });
    all.push(Command::WatchUses { on: true });
    all.push(Command::PreviewCamera { on: false });
    all.push(Command::DropInto {
        folder: Some(folder()),
        card: false,
    });
    all.extend(read::PICKS.iter().map(|&(_, what)| Command::Pick {
        what,
        folder: (what == PickFor::Content).then(folder),
    }));
    all.extend(every_phone_command().into_iter().map(Command::Phone));
    // (the host's pre-built image settings: an array of their own, under the same threshold)
    all.extend([
        Command::ImageOffer {
            server: String::new(),
            enabled: Some(false),
            banner: Some(false),
            change: Some(crate::premade::RegistryChange::Remove {
                id: "https://r.example/".into(),
            }),
        },
        Command::ImageOffer {
            server: "https://files.ngfxe.com/manifest.json".into(),
            enabled: Some(true),
            banner: None,
            change: Some(crate::premade::RegistryChange::Add {
                url: "https://r.example/registry.json".into(),
                key: "ab".repeat(32),
            }),
        },
    ]);
    for c in &all {
        // a variant added to the enum fails to compile here until it is listed above (and read by `read`)
        match c {
            Command::Hello { .. }
            | Command::Refresh
            | Command::Import { .. }
            | Command::Remove { .. }
            | Command::Reset { .. }
            | Command::MakeCard { .. }
            | Command::InsertCard { .. }
            | Command::TakeOutCard { .. }
            | Command::SaveCard { .. }
            | Command::PickCardFiles
            | Command::CardAdd { .. }
            | Command::CardFolder { .. }
            | Command::CardDelete { .. }
            | Command::ReadCard { .. }
            | Command::WriteCard { .. }
            | Command::Export { .. }
            | Command::ExportImage { .. }
            | Command::Open { .. }
            | Command::Phone(_)
            | Command::Display { .. }
            | Command::Audio
            | Command::WriteConfig { .. }
            | Command::CheckKeymap { .. }
            | Command::Probe { .. }
            | Command::Hash { .. }
            | Command::SkinFile { .. }
            | Command::SkinList
            | Command::SkinExport { .. }
            | Command::SkinDuplicate { .. }
            | Command::SkinRename { .. }
            | Command::SkinDraft { .. }
            | Command::SkinOpen { .. }
            | Command::SkinSave { .. }
            | Command::SkinSaveCopy { .. }
            | Command::SkinNew { .. }
            | Command::SkinCheck { .. }
            | Command::SkinImportSvg { .. }
            | Command::SkinExportSvg { .. }
            | Command::Remember { .. }
            | Command::LiveCamera { .. }
            | Command::CameraFrame { .. }
            | Command::CameraCard { .. }
            | Command::CameraSource { .. }
            | Command::WatchUses { .. }
            | Command::PreviewCamera { .. }
            | Command::LiveMic { .. }
            | Command::ImageOffer { .. }
            | Command::FetchImage { .. }
            | Command::CancelImage { .. }
            | Command::Install { .. }
            | Command::Content { .. }
            | Command::Pick { .. }
            | Command::Drop { .. }
            | Command::DropInto { .. }
            | Command::OpenFolder { .. }
            | Command::SaveSound { .. }
            | Command::SaveText { .. }
            | Command::Devices
            | Command::Storage
            | Command::RemoveLeftovers
            | Command::ClearData
            | Command::ClearCache
            | Command::Dsp { .. }
            | Command::AudioQueue { .. }
            | Command::Online { .. }
            | Command::MakePhone { .. }
            | Command::EditPhone { .. }
            | Command::CopyPhone { .. }
            | Command::Snapshots { .. }
            | Command::NameSnapshot { .. }
            | Command::RemoveSnapshot { .. }
            | Command::Firmware
            | Command::FirmwareFiles { .. }
            | Command::BuildImage { .. }
            | Command::FirmwareVariants { .. }
            | Command::CancelBuild { .. }
            | Command::LetGoFirmware { .. }
            | Command::CloseWindow
            | Command::HoldClose { .. }
            | Command::OpenFiles { .. }
            | Command::RefreshFiles { .. }
            | Command::CloseFiles { .. }
            | Command::FileBytes { .. }
            | Command::SaveFiles { .. }
            | Command::ExportFiles { .. }
            | Command::ReadPersonal { .. }
            | Command::StopPersonal
            | Command::DeleteFiles { .. }
            | Command::MakeFolder { .. }
            | Command::StopDelete
            | Command::Synchronise { .. }
            | Command::StopSynchronise
            | Command::ClearReceived { .. }
            | Command::Headset { .. }
            | Command::CancelFiles { .. } => {}
        }
    }
    for p in [
        PickFor::Images,
        PickFor::Folder,
        PickFor::Instance,
        PickFor::Camera,
        PickFor::Mic,
        PickFor::Snapshot,
        PickFor::Content,
        PickFor::Skin,
        PickFor::SkinFolder,
        PickFor::Firmware,
    ] {
        // a dialog's purpose added fails to compile here until it is listed above (and read by `read`)
        match p {
            PickFor::Images
            | PickFor::Folder
            | PickFor::Instance
            | PickFor::Camera
            | PickFor::Mic
            | PickFor::Snapshot
            | PickFor::Content
            | PickFor::Skin
            | PickFor::SkinFolder
            | PickFor::Firmware
            | PickFor::FirmwareFolder => {}
        }
    }
    assert_eq!(read::PICKS.len(), 11, "every dialog's purpose's name");
    for q in [
        QueueCmd::Prefer { via: Some(Via::Cable) },
        QueueCmd::Route { item: 1, route: 2 },
        QueueCmd::Retry { item: 1 },
        QueueCmd::Remove { item: 1 },
        QueueCmd::Clear,
        QueueCmd::Cancel { item: 1 },
        QueueCmd::CancelAll,
        QueueCmd::Name { item: 1, replace: true },
        QueueCmd::Listed { item: 1, there: true },
    ] {
        // a queue command added fails to compile here until it is listed above (and read by `read`)
        match q {
            QueueCmd::Prefer { .. }
            | QueueCmd::Route { .. }
            | QueueCmd::Retry { .. }
            | QueueCmd::Remove { .. }
            | QueueCmd::Clear
            | QueueCmd::Cancel { .. }
            | QueueCmd::CancelAll
            | QueueCmd::Name { .. }
            | QueueCmd::Listed { .. } => {}
        }
    }
    for s in [
        StoreChoice::Auto,
        StoreChoice::Opfs,
        StoreChoice::Idb,
        StoreChoice::Memory,
    ] {
        match s {
            StoreChoice::Auto | StoreChoice::Opfs | StoreChoice::Idb | StoreChoice::Memory => {}
        }
    }
    for p in [
        ImportFor::Images,
        ImportFor::Camera,
        ImportFor::Mic,
        ImportFor::Snapshot,
        ImportFor::Probe,
        ImportFor::Skins,
    ] {
        match p {
            ImportFor::Images
            | ImportFor::Camera
            | ImportFor::Mic
            | ImportFor::Snapshot
            | ImportFor::Probe
            | ImportFor::Skins => {}
        }
    }
    assert_eq!(read::STORES.len(), 4, "every store's name");
    assert_eq!(read::PURPOSES.len(), 6, "every purpose's name");
    for d in [DspMode::Hle, DspMode::Lle] {
        // a DSP added fails to compile here until it is listed above (and read by `read`)
        match d {
            DspMode::Hle | DspMode::Lle => {}
        }
    }
    assert_eq!(read::DSPS.len(), 2, "every DSP's name");
    all
}

#[test]
fn the_hand_reader_reads_every_command_as_serde_does() {
    for c in every_command() {
        let j = page_json(&c).to_string();
        let derived: Command = serde_json::from_str(&j).unwrap();
        assert_eq!(derived, c, "{j}");
        assert_eq!(Command::from_json(&j), Ok(c), "{j}");
    }
    // the names of the enums inside, as serde writes them
    for (name, s) in read::STORES {
        assert_eq!(serde_json::to_value(s).unwrap(), serde_json::Value::from(name));
    }
    for (name, p) in read::PURPOSES {
        assert_eq!(serde_json::to_value(p).unwrap(), serde_json::Value::from(name));
    }
    for (name, d) in read::DSPS {
        assert_eq!(serde_json::to_value(d).unwrap(), serde_json::Value::from(name));
    }
    for (name, k) in read::SETTINGS_KINDS {
        assert_eq!(serde_json::to_value(k).unwrap(), serde_json::Value::from(name));
    }
}

/// The settings command with no `what` asks for every kind the phone takes, as serde's default has it; an unknown kind
/// is refused.
#[test]
fn the_settings_command_asks_for_all_when_it_names_no_kind() {
    let all = PhoneCommand::Settings {
        what: SettingsKind::All,
    };
    let bare = r#"{"type":"phone","cmd":"settings"}"#;
    assert_eq!(
        serde_json::from_str::<Command>(bare).unwrap(),
        Command::Phone(all.clone())
    );
    assert_eq!(Command::from_json(bare), Ok(Command::Phone(all)));
    for k in [
        SettingsKind::All,
        SettingsKind::Internet,
        SettingsKind::Mms,
        SettingsKind::Ptt,
        SettingsKind::Mail,
        SettingsKind::Sync,
    ] {
        // a kind added fails to compile here until it is listed in `read::SETTINGS_KINDS`
        match k {
            SettingsKind::All
            | SettingsKind::Internet
            | SettingsKind::Mms
            | SettingsKind::Ptt
            | SettingsKind::Mail
            | SettingsKind::Sync => {}
        }
    }
    assert_eq!(read::SETTINGS_KINDS.len(), 6, "every kind's name");
    assert!(Command::from_json(r#"{"type":"phone","cmd":"settings","what":"wap"}"#).is_err());
}

#[test]
fn the_hand_reader_refuses_and_takes_what_serde_does() {
    let serde_reads = |j: &str| serde_json::from_str::<Command>(j).ok();
    let hand_reads = |j: &str| Command::from_json(j).ok();
    for j in [
        // taken: optional fields left out or null, unknown fields ignored, the tag anywhere
        r#"{"type":"phone","cmd":"press","down":true}"#,
        r#"{"type":"phone","cmd":"press","key":null,"down":true}"#,
        r#"{"type":"phone","cmd":"load_snapshot","path":null}"#,
        r#"{"type":"phone","cmd":"battery"}"#,
        r#"{"type":"refresh","extra":[1,{"a":2}]}"#,
        r#"{"key":"k","type":"remove"}"#,
        r#"{"type":"display","scale":2,"dim":false,"canvas":null}"#,
        r#"{"type":"display","scale":2,"dim":false,"margin":17}"#,
        r#"{"type":"display","scale":2,"dim":false,"plain":true}"#,
        r#"{"type":"display","display":1,"scale":2,"dim":false}"#,
        r#"{"type":"display","display":null,"scale":2,"dim":false}"#,
        r#"{"type":"probe","request":{"steps":9},"sliced":true}"#,
        r#"{"type":"probe","request":{},"sliced":true}"#,
        r#"{"type":"phone","cmd":"key","code":"Fly","mods":0,"down":true,"repeat":false}"#,
        r#"{"type":"live_camera"}"#,
        r#"{"type":"live_mic","name":null,"port":{}}"#,
        r#"{"type":"camera_frame","width":2,"height":1,"pixels":null}"#,
        // refused: the tag's, a field missing, of another type or out of range
        r#"{"type":"fly"}"#,
        r#"{"type":"phone","cmd":"fly"}"#,
        r#"{"type":"phone"}"#,
        r#"{"cmd":"pause"}"#,
        r#"{"type":7}"#,
        r#"[]"#,
        r#""refresh""#,
        r#"{"type":"remove"}"#,
        r#"{"type":"remove","key":null}"#,
        r#"{"type":"remove","key":5}"#,
        r#"{"type":"display","scale":2}"#,
        r#"{"type":"display","scale":2.5,"dim":false}"#,
        r#"{"type":"display","scale":-1,"dim":false}"#,
        r#"{"type":"display","scale":4294967296,"dim":false}"#,
        r#"{"type":"display","scale":2,"dim":1}"#,
        r#"{"type":"display","scale":2,"dim":true,"margin":-1}"#,
        r#"{"type":"display","scale":2,"dim":true,"plain":0}"#,
        r#"{"type":"display","display":256,"scale":2,"dim":true}"#,
        r#"{"type":"display","display":"cover","scale":2,"dim":true}"#,
        r#"{"type":"phone","cmd":"key","code":"KeyS","mods":256,"down":true,"repeat":false}"#,
        r#"{"type":"phone","cmd":"key","code":"KeyS","mods":0,"down":true}"#,
        r#"{"type":"phone","cmd":"press","key":65536,"down":true}"#,
        r#"{"type":"phone","cmd":"press","key":"1","down":true}"#,
        r#"{"type":"phone","cmd":"plug","what":"usb"}"#,
        r#"{"type":"phone","cmd":"battery","percent":-5}"#,
        r#"{"type":"import","purpose":"images","paths":["a",1]}"#,
        r#"{"type":"import","purpose":"music","paths":[]}"#,
        r#"{"type":"import","purpose":"images","paths":"a"}"#,
        r#"{"type":"hello","protocol":1,"macos":false,"store":"disk","links":""}"#,
        r#"{"type":"open","key":"k","options":{},"from":"later"}"#,
        r#"{"type":"open","key":"k","options":{},"from":{"snapshot":5}}"#,
        r#"{"type":"open","key":"k","from":"kept"}"#,
        r#"{"type":"open","key":"k","options":{},"from":"kept","dsp":null}"#,
        r#"{"type":"open","key":"k","options":{},"from":"kept","dsp":"lle"}"#,
        r#"{"type":"open","key":"k","options":{},"from":"kept","dsp":"shadow"}"#,
        r#"{"type":"open","key":"k","options":{},"from":"kept","dsp":1}"#,
        r#"{"type":"probe","request":{"steps":9,"dsp":"lle"},"sliced":false}"#,
        r#"{"type":"probe","request":{"steps":9,"dsp":"shadow"},"sliced":false}"#,
        r#"{"type":"probe","request":{"steps":"x"},"sliced":true}"#,
        r#"{"type":"live_camera","name":5}"#,
        r#"{"type":"camera_frame","width":2}"#,
        r#"{"type":"camera_frame","width":2,"height":-1}"#,
        r#"{"type":"live_mic","name":["a"]}"#,
        r#"{"type":"install","names":[]}"#,
        r#"{"type":"install","names":"Game.jar"}"#,
        r#"{"type":"install"}"#,
        r#"{"type":"content","cmd":{"op":"clear","item":7}}"#,
        r#"{"cmd":{"item":7,"op":"retry"},"type":"content"}"#,
        r#"{"type":"content","cmd":{"op":"retry"}}"#,
        r#"{"type":"content","cmd":{"op":"route","item":1,"route":-1}}"#,
        r#"{"type":"content","cmd":{"op":"fly"}}"#,
        r#"{"type":"content","cmd":{"op":"prefer","via":"pigeon"}}"#,
        r#"{"type":"content","cmd":{"op":"prefer","via":1}}"#,
        r#"{"type":"content","cmd":"clear"}"#,
        r#"{"type":"content"}"#,
    ] {
        assert_eq!(hand_reads(j), serde_reads(j), "{j}");
    }
    assert!(Command::from_json("{").is_err(), "not JSON");
}

/// The files offered for a build: a package's file given loose is a flash file with its members, each with the builds
/// it serves and, for a pack, its id and whether it is the reference variant's; a file without members writes none.
/// Each event reads back as written.
#[test]
fn firmware_files_carry_a_loose_file_s_members() {
    use crate::support::{FileKind, FileRole, FirmwareFile, FlashMember, MemberKind};
    let file = |role, members| FirmwareFile {
        path: "C:/x/xx0_01.00e".into(),
        name: "xx0_01.00e".into(),
        size: 3,
        what: "a language pack".into(),
        role,
        builds: vec!["xx1-0634".into()],
        members,
        without_variant: Vec::new(),
        without_software: Vec::new(),
        loader_of: Vec::new(),
        modem_of: Vec::new(),
        kind: None,
        unlisted: Vec::new(),
    };
    let loose = Event::FirmwareFiles {
        files: vec![file(
            Some(FileRole::FlashFile),
            vec![
                FlashMember {
                    kind: MemberKind::LanguagePack,
                    name: "xx0_01.00e".into(),
                    builds: vec!["xx1-0634".into()],
                    pack: Some("E".into()),
                    reference: Some(false),
                },
                FlashMember {
                    kind: MemberKind::MainImage,
                    name: "xx0pra01.000".into(),
                    builds: vec!["xx1-0634".into()],
                    pack: None,
                    reference: None,
                },
            ],
        )],
    };
    let j = loose.to_json().unwrap();
    assert!(
        j.contains(r#""role":"flash_file""#)
            && j.contains(
                r#""members":[{"kind":"language_pack","name":"xx0_01.00e","builds":["xx1-0634"],"pack":"E","reference":false},{"kind":"main_image","name":"xx0pra01.000","builds":["xx1-0634"]}]"#
            ),
        "{j}"
    );
    assert_eq!(Event::from_json(&j), Ok(loose));
    let installer = Event::FirmwareFiles {
        files: vec![file(Some(FileRole::Installer), Vec::new())],
    };
    let j = installer.to_json().unwrap();
    assert!(!j.contains("members"), "{j}");
    assert_eq!(Event::from_json(&j), Ok(installer));
    // what a file is, by its content: an update package, no build's file; absent where not said
    let mut update = file(None, Vec::new());
    update.builds.clear();
    update.kind = Some(FileKind::UpdatePackage);
    let e = Event::FirmwareFiles { files: vec![update] };
    let j = e.to_json().unwrap();
    assert!(j.contains(r#""kind":"update_package""#), "{j}");
    assert_eq!(Event::from_json(&j), Ok(e));
    assert!(!installer_json().contains("\"kind\""));
}

/// An installer's file without a kind.
fn installer_json() -> String {
    use crate::support::{FileRole, FirmwareFile};
    Event::FirmwareFiles {
        files: vec![FirmwareFile {
            path: "x.exe".into(),
            name: "x.exe".into(),
            size: 1,
            what: "an installer".into(),
            role: Some(FileRole::Installer),
            builds: vec!["xx1-0634".into()],
            members: Vec::new(),
            without_variant: Vec::new(),
            without_software: Vec::new(),
            loader_of: Vec::new(),
            modem_of: Vec::new(),
            kind: None,
            unlisted: Vec::new(),
        }],
    }
    .to_json()
    .unwrap()
}

/// A version no build registers: its file carries its model's row alone, the build marked `not_tested`; a registered
/// build's file writes neither, and its row no mark. Each reads back as written.
#[test]
fn an_unlisted_build_s_row_comes_with_its_file() {
    use crate::library::Trial;
    use crate::support::{BuildSupport, FileRole, FirmwareFile, ModelSupport};
    let row = |trial| BuildSupport {
        build: "xx1-v0515".into(),
        firmware: "V 05.15".into(),
        boards: vec!["xx1-0901".into()],
        files: Vec::new(),
        no_content: false,
        nai: None,
        package_files: Vec::new(),
        engine: None,
        die: String::new(),
        dies: Vec::new(),
        dsp: vec!["lle".into()],
        trial,
    };
    let e = Event::FirmwareFiles {
        files: vec![FirmwareFile {
            path: "x.exe".into(),
            name: "x.exe".into(),
            size: 1,
            what: "an installer".into(),
            role: Some(FileRole::Installer),
            builds: vec!["xx1-v0515".into()],
            members: Vec::new(),
            without_variant: Vec::new(),
            without_software: Vec::new(),
            loader_of: Vec::new(),
            modem_of: Vec::new(),
            kind: None,
            unlisted: vec![ModelSupport {
                product: "XX-1".into(),
                model: "Demo".into(),
                also: Vec::new(),
                skin: String::new(),
                revisions: Vec::new(),
                builds: vec![row(Some(Trial::NotTested))],
            }],
        }],
    };
    let j = e.to_json().unwrap();
    assert!(
        j.contains(r#""unlisted":[{"product":"XX-1""#) && j.contains(r#""trial":"not_tested""#),
        "{j}"
    );
    assert_eq!(Event::from_json(&j), Ok(e));
    assert!(!installer_json().contains("unlisted"));
    assert!(!serde_json::to_string(&row(None)).unwrap().contains("trial"));
    assert_eq!(serde_json::to_string(&Trial::NotTested).unwrap(), r#""not_tested""#);
}

/// The forms a page lays out, with the factory's words; forms without words read with empty words.
#[test]
fn the_forms_carry_their_words() {
    use crate::support::FormSupport;
    let f = FormSupport {
        id: "update-package".into(),
        taken: false,
        words: "An update package (language or content packs only)".into(),
        names: Vec::new(),
        holds: None,
        instead: Some("it has no phone software — add the full package".into()),
        examples: vec!["xx00_0100_update.exe".into()],
    };
    let j = serde_json::to_string(&f).unwrap();
    assert_eq!(
        j,
        r#"{"id":"update-package","taken":false,"words":"An update package (language or content packs only)","names":[],"holds":null,"instead":"it has no phone software — add the full package","examples":["xx00_0100_update.exe"]}"#
    );
    assert_eq!(serde_json::from_str::<FormSupport>(&j).unwrap(), f);
    let old: FormSupport = serde_json::from_str(r#"{"id":"zip","taken":true}"#).unwrap();
    assert_eq!(
        (
            old.words.as_str(),
            old.names.len(),
            old.holds,
            old.instead,
            old.examples.len()
        ),
        ("", 0, None, None, 0)
    );
}

#[test]
fn events_write_the_json_a_page_reads() {
    let e = Event::Headset(HeadsetView {
        near: true,
        connected: true,
        call: false,
    });
    assert_eq!(
        e.to_json().unwrap(),
        r#"{"type":"headset","near":true,"connected":true,"call":false}"#
    );
    let e = Event::State {
        state: PhoneState::Refused(vec!["why".into()]),
    };
    assert_eq!(e.to_json().unwrap(), r#"{"type":"state","state":{"refused":["why"]}}"#);
    let e = Event::State {
        state: PhoneState::CameraRefused(vec!["why".into()]),
    };
    assert_eq!(
        e.to_json().unwrap(),
        r#"{"type":"state","state":{"camera_refused":["why"]}}"#
    );
    let e = Event::State {
        state: PhoneState::Running,
    };
    assert_eq!(e.to_json().unwrap(), r#"{"type":"state","state":"running"}"#);
    let e = Event::State {
        state: PhoneState::OldSnapshot(ngfxe_app_model::command::OldSnapshot {
            key: "phone:a".into(),
            file: "a.snap".into(),
            later: false,
            lle: None,
            settings: None,
            without_card: true,
            with_sim: false,
            lines: vec!["why".into()],
        }),
    };
    assert_eq!(
        e.to_json().unwrap(),
        r#"{"type":"state","state":{"old_snapshot":{"key":"phone:a","file":"a.snap","later":false,"without_card":true,"with_sim":false,"lines":["why"]}}}"#
    );
    let n = Event::Notice(Notice::info("x"));
    assert_eq!(n.to_json().unwrap(), r#"{"type":"notice","text":"x","error":false}"#);
    let lib = Event::Library(Box::default());
    let j = lib.to_json().unwrap();
    assert!(j.starts_with(r#"{"type":"library","panels":[]"#), "{j}");
    let storage = Event::Storage(Box::new(StorageUse {
        parts: vec![StoragePart {
            kind: StorageKind::Downloads,
            bytes: 6_000_000,
            files: 1,
        }],
        leftovers: 6_000_000,
        leftover_files: 1,
        folders: Vec::new(),
        busy: None,
    }));
    assert_eq!(
        storage.to_json().unwrap(),
        r#"{"type":"storage","parts":[{"kind":"downloads","bytes":6000000,"files":1}],"leftovers":6000000,"leftover_files":1,"folders":[]}"#
    );
    for e in [
        storage,
        lib,
        n,
        Event::Status(Box::default()),
        Event::Stats(Box::default()),
        Event::Keys(Box::new(KeyBindings::web_default(false))),
        Event::KeymapChecked(Box::new(KeyBindings {
            errors: vec!["line 2: no such key".into()],
            ..KeyBindings::web_default(true)
        })),
        Event::Probe(Box::default()),
        Event::Opened {
            face: Box::new(face()),
            folder: "f".into(),
        },
        Event::NeedFrame {
            width: 352,
            height: 288,
        },
        Event::CameraPreview {
            width: 2,
            height: 1,
            rgb: "AAAA//8A".into(),
        },
        Event::SkinFile {
            id: "my-skin".into(),
            file: "front.png".into(),
            error: None,
        },
        Event::SkinFile {
            id: "my-skin".into(),
            file: "front.png".into(),
            error: Some("front.png is not in the package".into()),
        },
        Event::SkinLibrary(Box::new(SkinLibrary {
            packages: vec![SkinPackage {
                id: "my-skin".into(),
                title: "Mine".into(),
                built_in: false,
                skins: vec![SkinEntry {
                    id: "grey".into(),
                    title: "Grey".into(),
                    kind: crate::face::SkinKind::Picture,
                    swatch: Some([1, 2, 3]),
                    front: Some("front.webp".into()),
                    frame: Some([10, 20, 300, 600]),
                    glass: None,
                }],
                fits: vec!["AB-12".into()],
                description: Some("Mine, from my own photos.".into()),
                findings: Vec::new(),
                files: vec!["front.webp".into()],
                front: Some("front.webp".into()),
                pictures: Some(vec![PictureCredit {
                    credit: "Jane Doe, 2024".into(),
                    licence: Some("CC-BY-4.0".into()),
                    terms: None,
                    sources: vec![PictureSource {
                        url: "https://example.com/mine".into(),
                        archive: None,
                    }],
                }]),
            }],
            drafts: vec![SkinDraft {
                id: "my-skin".into(),
                package: "my-skin".into(),
                title: "Mine".into(),
                fits: vec!["AB-12".into()],
                changed: 1_763_200_000_000,
            }],
            used: 6_200_000,
            notices: vec!["Your skin x is hidden".into()],
            running: Some(vec![crate::face::Skin {
                package: "my-skin".into(),
                id: "grey".into(),
                installed: true,
                ..crate::face::Skin::default()
            }]),
        })),
        Event::SkinSaved {
            package: "my-skin-copy".into(),
            error: None,
            mine: false,
            version: None,
        },
        Event::SkinSaved {
            package: "my-skin".into(),
            error: None,
            mine: false,
            version: Some(4),
        },
        Event::SkinDoc {
            package: "my-skin".into(),
            manifest: r#"{"schema":"ngfxe.skin/5","id":"my-skin"}"#.into(),
            files: vec!["front.webp".into(), "back.webp".into()],
            builtin: vec!["front.webp".into()],
        },
        Event::SkinDraftKept {
            id: "my-skin".into(),
            changed: 1_763_200_000_000,
        },
        Event::SkinDraftRead(Box::new(SkinDraftDoc {
            id: "built-in-copy".into(),
            package: "built-in".into(),
            changed: 1_763_200_000_000,
            manifest: r#"{"id":"built-in-copy","title":"Mine"}"#.into(),
            editor: Some(r#"{"format":5,"mirror":{"on":true,"axes":{},"locked":false}}"#.into()),
            files: vec!["front.png".into()],
            copies: vec![SkinFileCopy {
                name: "back.png".into(),
                from: "front.png".into(),
            }],
        })),
        Event::SkinDraftRead(Box::default()),
        Event::SkinChecked(Box::default()),
        Event::SkinSvgImported(Box::default()),
        Event::SkinSvgImported(Box::new(SkinSvgImported {
            manifest: "{}
"
            .into(),
            rows: vec![
                SkinSvgRow {
                    name: "key-1".into(),
                    item: "key 1".into(),
                    outcome: SkinSvgOutcome::Replaced,
                    reason: "from the rect on line 17".into(),
                    line: Some(17),
                    outline: Some("[[100, 420, 6], [160, 420, 6], [160, 460, 6], [100, 460, 6]]".into()),
                    rect: None,
                },
                SkinSvgRow {
                    name: "screen-main".into(),
                    item: "screen main".into(),
                    outcome: SkinSvgOutcome::Added,
                    reason: "from the rect on line 16".into(),
                    line: Some(16),
                    outline: None,
                    rect: Some([100, 100, 210, 120]),
                },
                SkinSvgRow {
                    name: "key-11".into(),
                    item: "key 11".into(),
                    outcome: SkinSvgOutcome::Refused,
                    reason: "the XX-1 has no key 11 (line 34)".into(),
                    line: Some(34),
                    ..SkinSvgRow::default()
                },
                SkinSvgRow {
                    name: "key-up".into(),
                    item: "key up".into(),
                    outcome: SkinSvgOutcome::LeftAlone,
                    reason: "not in the drawing: kept as it was".into(),
                    ..SkinSvgRow::default()
                },
            ],
            unknown: vec![SkinSvgUnknown {
                name: "path12".into(),
                element: "path".into(),
                line: 51,
            }],
            lines: vec!["1 replaced, 1 added, 1 refused, 1 left alone".into()],
        })),
        Event::SkinSvgExported(Box::new(SkinSvgExported {
            svg: "<svg/>".into(),
            notes: vec!["key vol_up is left out".into()],
        })),
        Event::SkinChecked(Box::new(SkinChecked {
            findings: vec![
                SkinFinding {
                    words: "view `front`: the key `5` leaves the frame".into(),
                    error: true,
                    skin: Some(0),
                    view: Some(0),
                    shape: Some(SkinShapeAt {
                        kind: SkinShapeKind::Key,
                        index: 4,
                    }),
                    field: None,
                    about: None,
                },
                SkinFinding {
                    words: "Grey has no place for the keys charger and simout. The phone's menu still offers them."
                        .into(),
                    error: false,
                    skin: Some(0),
                    about: Some(SkinAbout {
                        kind: SkinAboutKind::Keys,
                        names: vec!["charger".into(), "simout".into()],
                    }),
                    ..SkinFinding::default()
                },
                SkinFinding {
                    words: "`title` is empty".into(),
                    error: true,
                    field: Some("title".into()),
                    ..SkinFinding::default()
                },
            ],
            board: Some("a-board".into()),
            views: vec![SkinViewRows {
                skin: 0,
                view: 0,
                rows: vec![
                    SkinFaceRow {
                        kind: SkinRowKind::Key,
                        name: "end".into(),
                        function: Some("power".into()),
                        state: SkinRowState::Twice,
                        shapes: vec![2, 7],
                    },
                    SkinFaceRow {
                        kind: SkinRowKind::Display,
                        name: "cover".into(),
                        function: None,
                        state: SkinRowState::NotOnPhone,
                        shapes: vec![1],
                    },
                ],
            }],
        })),
        Event::SkinSaved {
            package: "my-skin".into(),
            error: Some("`my-skin` is one of your skins already".into()),
            mine: true,
            version: None,
        },
        Event::Devices {
            cameras: vec!["OBS Virtual Camera".into()],
            mics: vec!["Microphone (Realtek)".into(), "Line In".into()],
            error: None,
        },
        Event::Devices {
            cameras: Vec::new(),
            mics: Vec::new(),
            error: Some("no audio host".into()),
        },
        Event::LiveRight {
            device: LiveDevice::Camera,
            right: LiveRight::Asked,
        },
        Event::LiveRight {
            device: LiveDevice::Mic,
            right: LiveRight::Refused,
        },
        Event::Saved {
            name: "ab12-0100-x.zip".into(),
            path: Some(r"C:\Users\a b\ab12-0100-x.zip".into()),
        },
        Event::Saved {
            name: "ab12-0100-x.zip".into(),
            path: None,
        },
        Event::Drag {
            guess: Some(DragGuess::Content),
        },
        Event::Drag {
            guess: Some(DragGuess::Unknown),
        },
        Event::Drag { guess: None },
        Event::MemoryCard {
            key: "phone:a".into(),
            done: true,
            put: vec!["Images/Beach.jpg".into(), "Game.jar".into()],
        },
        Event::FinishedWriting { still: true },
        Event::CardFiles {
            folder: Some(card_folder(&["Music files"])),
        },
        Event::CardFiles { folder: None },
        Event::CardRead {
            key: "phone:a".into(),
            digest: "00c0ffee00c0ffee".into(),
        },
        Event::CloseAsked,
        Event::StorageSilent(StorageSilence { silent: true }),
        Event::Gateway {
            health: ngfxe_app_model::gateway::health::Health::Busy { seconds: 12 },
            internet_off: None,
            relay_off: Some(ngfxe_app_model::gateway::NO_RELAY_GATEWAY.to_owned()),
        },
        Event::Gateway {
            health: ngfxe_app_model::gateway::health::Health::Working,
            internet_off: None,
            relay_off: None,
        },
    ] {
        assert_eq!(Event::from_json(&e.to_json().unwrap()), Ok(e));
    }
    assert_eq!(Event::CloseAsked.to_json().unwrap(), r#"{"type":"close_asked"}"#);
    assert_eq!(
        Event::Drag {
            guess: Some(DragGuess::Content)
        }
        .to_json()
        .unwrap(),
        r#"{"type":"drag","guess":"content"}"#
    );
    assert_eq!(
        Event::Drag { guess: None }.to_json().unwrap(),
        r#"{"type":"drag","guess":null}"#
    );
    assert_eq!(
        Event::Saved {
            name: "p.zip".into(),
            path: None
        }
        .to_json()
        .unwrap(),
        r#"{"type":"saved","name":"p.zip","path":null}"#
    );
    assert_eq!(
        Event::NeedFrame {
            width: 352,
            height: 288
        }
        .to_json()
        .unwrap(),
        r#"{"type":"need_frame","width":352,"height":288}"#
    );
}

/// Personal data's words on the wire: the lists by name, times as a calendar writes them, bytes as Base64, and the
/// records out of every log.
#[test]
fn personal_data_on_the_wire() {
    use serde_json::json;
    let view = Event::Personal(Box::new(PersonalView {
        rows: vec![PersonalRow {
            list: PersonalList::Messages,
            state: PersonalState::Reading,
            done: 3,
            total: 20,
            why: None,
        }],
    }));
    assert_eq!(
        serde_json::to_value(&view).unwrap(),
        json!({"type": "personal", "rows": [{"list": "messages", "state": "reading", "done": 3, "total": 20}]})
    );
    let data = personal();
    let v = serde_json::to_value(&data).unwrap();
    assert_eq!(v["found"]["contacts"][0]["picture"], "R0lG");
    assert_eq!(v["found"]["messages"][0]["time"], "2026-12-07T10:30:00");
    assert_eq!(
        v["found"]["messages"][0]["picture"],
        json!({"width": 8, "height": 2, "rows": "8A8="})
    );
    let found = Event::PersonalFound(Box::new(PersonalFound {
        list: PersonalList::Contacts,
        found: data.found.clone(),
        no_sim: None,
        lost: 0,
    }));
    let v = serde_json::to_value(&found).unwrap();
    assert_eq!((&v["type"], &v["list"]), (&json!("personal_found"), &json!("contacts")));
    let c = Command::ExportFiles {
        key: String::new(),
        groups: Vec::new(),
        prebuilt: false,
        drives: false,
        zip: false,
        personal: Some(Box::new(data)),
    };
    for said in [format!("{found:?}"), format!("{c:?}")] {
        assert!(!said.contains("Ada") && !said.contains("Ready"), "{said}");
    }
}

#[test]
fn a_phones_files_are_written_as_a_page_reads_them() {
    use ngfxe_media::personal::{Contact, Personal};
    let files = Event::Files(Box::new(FilesView {
        key: String::new(),
        state: FilesState::Ready,
        source: FilesSource::Kept,
        at: Some(1_100_000_000_000),
        prebuilt: true,
        files: vec![PhoneFile {
            view: FileView {
                id: "fm-6c".into(),
                name: Some("Image001.jpg".into()),
                kind: ngfxe_media::Kind::Jpeg,
                kind_by: ngfxe_media::By::Magic,
                size: 4251,
                time: Some("2004-12-07T18:03:00".into()),
                store_type: Some(0x20001),
                stored_as: None,
                marks: vec![FileMark::BeingWritten],
            },
            group: FileGroup::Photos,
            folder: vec!["Gallery".into(), "Images".into()],
            from: Some(FileFrom::Camera),
            crc: 0x1234,
            held: None,
        }],
        folders: vec![PhoneFolder {
            folder: vec!["Gallery".into(), "Images".into()],
            held: folder(),
            stays: false,
        }],
        apps: vec![PhoneApp {
            id: "fm-70".into(),
            name: "Chess".into(),
            vendor: Some("Maker".into()),
            version: None,
            kind: Some(AppKind::Game),
            files: vec!["fm-70".into(), "fm-71".into()],
            jar: Some("fm-70".into()),
            jad: Some("fm-71".into()),
            size: 61_616,
            time: None,
            marks: vec![FileMark::Prebuilt],
            crc: 9,
            icon: Some(FileView {
                id: "fm-70.icon".into(),
                name: Some("icon.png".into()),
                kind: ngfxe_media::Kind::Png,
                kind_by: ngfxe_media::By::Magic,
                size: 177,
                time: None,
                store_type: None,
                stored_as: None,
                marks: vec![],
            }),
            held: Some(app_held()),
        }],
        messages: vec![MultimediaMessage {
            id: "fm-6d".into(),
            folder: "Inbox".into(),
            from: Some("+15550100".into()),
            to: vec![],
            cc: vec![],
            subject: Some("Hello".into()),
            at: Some(1_100_000_000_000),
            time: None,
            size: 90,
            marks: vec![],
            crc: 7,
            parts: vec![MultimediaPart {
                view: FileView {
                    id: "fm-6d.0".into(),
                    name: Some("Text 1".into()),
                    kind: ngfxe_media::Kind::Text,
                    kind_by: ngfxe_media::By::Extension,
                    size: 2,
                    time: None,
                    store_type: None,
                    stored_as: None,
                    marks: vec![],
                },
                text: Some("Hi".into()),
            }],
        }],
        memory: Some(Space {
            used: 1_000_000,
            size: 3_000_000,
        }),
        drives: vec![DriveView {
            drive: DriveName::BuiltIn,
            letter: 'Z',
            files: 2,
            bytes: 9,
            list: "drive-Z-1".into(),
        }],
        personal: vec![PersonalKept {
            row: PersonalRow {
                list: PersonalList::Contacts,
                state: PersonalState::Ready,
                done: 1,
                total: 1,
                why: None,
            },
            found: Some(PersonalFound {
                list: PersonalList::Contacts,
                found: Personal {
                    contacts: Some(vec![Contact {
                        name: "Ada".into(),
                        ..Contact::default()
                    }]),
                    ..Personal::default()
                },
                no_sim: Some(NoSim::Unread),
                lost: 0,
            }),
        }],
        card: Some(Space {
            used: 3_100_000,
            size: 32_030_720,
        }),
        error: None,
    }));
    let said = format!("{files:?}");
    assert!(
        !said.contains("+1555") && !said.contains("Hello") && !said.contains("Hi") && !said.contains("Ada"),
        "{said}"
    );
    assert_eq!(
        files.to_json().unwrap(),
        r#"{"type":"files","key":"","state":"ready","source":"kept","at":1100000000000,"prebuilt":true,"files":[{"id":"fm-6c","name":"Image001.jpg","kind":"jpeg","kind_by":"magic","size":4251,"time":"2004-12-07T18:03:00","store_type":131073,"marks":["being-written"],"group":"photos","folder":["Gallery","Images"],"from":"camera","crc":4660}],"messages":[{"id":"fm-6d","folder":"Inbox","from":"+15550100","to":[],"cc":[],"subject":"Hello","at":1100000000000,"size":90,"marks":[],"crc":7,"parts":[{"id":"fm-6d.0","name":"Text 1","kind":"text","kind_by":"extension","size":2,"marks":[],"text":"Hi"}]}],"personal":[{"row":{"list":"contacts","state":"ready","done":1,"total":1},"found":{"list":"contacts","found":{"contacts":[{"keeper":"phone","location":0,"name":"Ada","numbers":[],"emails":[],"addresses":[],"urls":[],"chats":[],"notes":[],"group":""}],"messages":null,"calendar":null,"calls":null},"no_sim":"unread","lost":0}}],"apps":[{"id":"fm-70","name":"Chess","vendor":"Maker","kind":"game","files":["fm-70","fm-71"],"jar":"fm-70","jad":"fm-71","size":61616,"marks":["prebuilt"],"crc":9,"icon":{"id":"fm-70.icon","name":"icon.png","kind":"png","kind_by":"magic","size":177,"marks":[]},"held":{"id":65616,"folder":["java","games"],"name":"Chess","app":{"name":"Chess","files":[{"id":65644,"folder":["Gallery","Images"],"name":"Image001.jpg","store_type":131073,"size":0,"time":"2026-12-07T10:30:00","crc":48879}]}}}],"folders":[{"folder":["Gallery","Images"],"held":{"path":["predefgallery","predefphotos"],"words":"Gallery › Images"}}],"memory":{"used":1000000,"size":3000000},"drives":[{"drive":"built_in","letter":"Z","files":2,"bytes":9,"list":"drive-Z-1"}],"card":{"used":3100000,"size":32030720}}"#
    );
    let list = DriveList {
        drive: DriveName::Phone,
        folders: vec![DriveFolder {
            path: vec!["System".into()],
            files: vec![DriveFile {
                id: "@1-2".into(),
                name: "a.dat".into(),
                size: 9,
                time: None,
                kind: ngfxe_media::Kind::Unknown,
                crc: 7,
            }],
        }],
    };
    assert_eq!(
        serde_json::to_string(&list).unwrap(),
        r#"{"drive":"phone","folders":[{"path":["System"],"files":[{"id":"@1-2","name":"a.dat","size":9,"kind":"unknown","crc":7}]}]}"#
    );
    let json = serde_json::to_string(&held()).unwrap();
    assert_eq!(
        json,
        r#"{"id":65644,"folder":["Gallery","Images"],"name":"Image001.jpg","store_type":131073,"size":0,"time":"2026-12-07T10:30:00","crc":48879}"#
    );
    assert!(
        !format!("{:?}{:?}", held(), folder()).contains("Image"),
        "no name in a log"
    );
    let deleted = Event::FilesDeleted(Box::new(FilesDeleted {
        files: 2,
        folders: 0,
        left_out: vec![LeftOut::new("a.jpg", "why")],
        error: None,
    }));
    assert_eq!(
        deleted.to_json().unwrap(),
        r#"{"type":"files_deleted","files":2,"left_out":[{"name":"a.jpg","why":"why"}]}"#
    );
    let made = Event::FolderMade(Box::new(FolderMade {
        path: Some("Images/Holiday".into()),
        error: None,
    }));
    assert_eq!(
        made.to_json().unwrap(),
        r#"{"type":"folder_made","path":"Images/Holiday"}"#
    );
    let ends = |stage, air| PcSync {
        stage,
        why: None,
        air,
        over: None,
    };
    for (view, json) in [
        (ends(PcSyncStage::Done, false), r#"{"type":"pc_sync","stage":"done"}"#),
        (
            ends(PcSyncStage::Ready, true),
            r#"{"type":"pc_sync","stage":"ready","air":true}"#,
        ),
        (
            PcSync::failed("Why."),
            r#"{"type":"pc_sync","stage":"failed","why":"Why."}"#,
        ),
    ] {
        assert_eq!(Event::PcSync(Box::new(view)).to_json().unwrap(), json);
    }
    let saved = Event::FilesSaved(Box::new(FilesSaved {
        key: "phone:p1".into(),
        name: "Anna photos.zip".into(),
        files: 2,
        bytes: 9,
        left_out: vec![LeftOut::new("a.jpg", "why")],
        missed: vec!["fm-6c".into()],
        ..FilesSaved::default()
    }));
    assert_eq!(
        saved.to_json().unwrap(),
        r#"{"type":"files_saved","key":"phone:p1","name":"Anna photos.zip","files":2,"bytes":9,"left_out":[{"name":"a.jpg","why":"why"}],"missed":["fm-6c"]}"#
    );
    let bytes = Event::FileBytes {
        key: String::new(),
        id: "fm-6c".into(),
        mime: None,
        total: None,
        error: None,
    };
    assert_eq!(
        bytes.to_json().unwrap(),
        r#"{"type":"file_bytes","key":"","id":"fm-6c"}"#
    );
    let saving = Event::FilesSaving(Box::new(FilesSaving {
        key: String::new(),
        done: 12,
        of: 46,
        waiting: Vec::new(),
    }));
    assert_eq!(
        saving.to_json().unwrap(),
        r#"{"type":"files_saving","key":"","done":12,"of":46}"#
    );
    for e in [files, saved, bytes, saving] {
        assert_eq!(Event::from_json(&e.to_json().unwrap()), Ok(e));
    }
}

#[test]
fn ready_says_where_the_core_runs_and_what_its_host_can_do() {
    let r = Event::Ready {
        protocol: PROTOCOL,
        version: "0.1.0".into(),
        storage: "memory".into(),
        host: "the web core, in its worker".into(),
        capabilities: vec![Capability::HostAudio, Capability::HostFiles],
        dsp: None,
        audio_queue: None,
        audio_adaptive: None,
        unavailable: vec![Unavailable {
            capability: Capability::Internet,
            reason: "no proxy".into(),
        }],
        resume: None,
    };
    assert_eq!(
        r.to_json().unwrap(),
        format!(
            r#"{{"type":"ready","protocol":{PROTOCOL},"version":"0.1.0","storage":"memory","host":"the web core, in its worker","capabilities":["host_audio","host_files"],"unavailable":[{{"capability":"internet","reason":"no proxy"}}]}}"#
        )
    );
    assert_eq!(Event::from_json(&r.to_json().unwrap()), Ok(r));
    // a core that reports neither reads as reporting nothing
    assert_eq!(
        Event::from_json(r#"{"type":"ready","protocol":1,"version":"x","storage":"s"}"#),
        Ok(Event::Ready {
            protocol: 1,
            version: "x".into(),
            storage: "s".into(),
            host: String::new(),
            capabilities: Vec::new(),
            dsp: None,
            audio_queue: None,
            audio_adaptive: None,
            unavailable: Vec::new(),
            resume: None,
        })
    );
    // a host that keeps the DSP choice says it; the new capabilities' names
    let d = Event::Ready {
        protocol: PROTOCOL,
        version: "0.1.0".into(),
        storage: "folders".into(),
        host: "the desktop".into(),
        capabilities: vec![
            Capability::HostDialogs,
            Capability::HostCapture,
            Capability::HostDsp,
            Capability::ImageServer,
            Capability::TcpLinks,
        ],
        dsp: Some(DspMode::Lle),
        audio_queue: Some(400),
        audio_adaptive: Some(true),
        unavailable: Vec::new(),
        resume: Some(LeftPhone {
            key: "phone:p".into(),
            left_unix: 1_790_000_000,
        }),
    };
    let j = d.to_json().unwrap();
    assert!(
        j.ends_with(
            r#""capabilities":["host_dialogs","host_capture","host_dsp","image_server","tcp_links"],"dsp":"lle","audio_queue":400,"audio_adaptive":true,"unavailable":[],"resume":{"key":"phone:p","left_unix":1790000000}}"#
        ),
        "{j}"
    );
    assert_eq!(Event::from_json(&j), Ok(d));
    // the web's list is sorted, each once, and plays its sound in the page
    assert!(Capability::WEB.windows(2).all(|w| w[0] < w[1]));
    assert!(Capability::WEB.contains(&Capability::PageAudio) && !Capability::WEB.contains(&Capability::HostAudio));
}

#[test]
fn the_desktops_capabilities_are_sorted_and_its_own() {
    let d = Capability::DESKTOP;
    assert!(d.windows(2).all(|w| w[0] < w[1]));
    assert!(d.contains(&Capability::HostAudio) && !d.contains(&Capability::PageAudio));
    // files by their paths, never the page's bytes: no `import`, no `downloads`, no page capture
    for page in [
        Capability::Import,
        Capability::Downloads,
        Capability::PageCapture,
        Capability::PersistStorage,
    ] {
        assert!(!d.contains(&page), "{page:?}");
    }
}

/// The Android app offers nothing the desktop's core has not, and none of what only a PC has; its system asks the person
/// itself before the camera and the microphone open.
#[test]
fn the_android_apps_capabilities_are_sorted_and_no_pcs() {
    let a = Capability::ANDROID;
    assert!(a.windows(2).all(|w| w[0] < w[1]));
    let (asks, rest): (Vec<Capability>, Vec<Capability>) = a.iter().partition(|c| **c == Capability::HostAsks);
    assert!(rest.iter().all(|c| Capability::DESKTOP.contains(c)));
    for pc in [Capability::HostLinks, Capability::TcpLinks] {
        assert!(!a.contains(&pc), "{pc:?}");
    }
    assert!(a.contains(&Capability::HostCapture) && asks.len() == 1);
    assert!(a.contains(&Capability::PhoneFiles));
    // the native core keeps the registries wherever it runs: a page not told so asks for a list on its own address
    assert!(a.contains(&Capability::ImageServer));
}

/// The buzzer's sound reaches a phone that has a buzzer by each choice's name; a phone without one refuses it.
#[test]
fn the_buzzer_s_sound_is_for_a_phone_with_a_buzzer() {
    let with = Face { buzzer: true, ..face() };
    for (name, tone) in read::BUZZER_CHOICES {
        // a choice added fails to compile here until it is listed in `read::BUZZER_CHOICES`
        match tone {
            BuzzerChoice::Softer | BuzzerChoice::Brighter => {}
        }
        let said = format!(r#"{{"type":"phone","cmd":"buzzer","tone":"{name}"}}"#);
        let Ok(Command::Phone(c)) = Command::from_json(&said) else {
            panic!("{said}: not a phone's command");
        };
        assert_eq!(c, PhoneCommand::Buzzer { tone });
        assert_eq!(c.to_cmd(&with), Ok(PhoneCmd::Buzzer(tone)));
        assert_eq!(c.to_cmd(&face()), Err("This phone has no buzzer".to_owned()));
    }
    for bad in [
        r#"{"type":"phone","cmd":"buzzer"}"#,
        r#"{"type":"phone","cmd":"buzzer","tone":"loud"}"#,
    ] {
        assert!(Command::from_json(bad).is_err(), "{bad}");
    }
    // a face says so only where it has one
    let wire = |f: &Face| serde_json::to_value(f).unwrap().get("buzzer").cloned();
    assert_eq!(
        (wire(&with), wire(&face())),
        (Some(serde_json::Value::Bool(true)), None)
    );
}

/// A touch screen takes a touch in its own pixels, one beyond its edge at the edge. A display that is none refuses it in
/// words, and so does one the phone lacks. The face says which is one, and says nothing of another.
#[test]
fn a_touch_is_for_a_touch_screen() {
    assert_eq!(face().touch_screen(), None);
    let display = |id: &str, touch| FaceDisplay {
        id: id.into(),
        w: 640,
        h: 320,
        touch,
        commands: None,
        glass: None,
    };
    let face = Face {
        displays: vec![display("main", true), display("cover", false)],
        ..face()
    };
    assert_eq!(face.touch_screen(), Some(0));
    let read = |display: u8, x: u16, y: u16| {
        let json = format!(r#"{{"type":"phone","cmd":"touch","display":{display},"x":{x},"y":{y},"down":true}}"#);
        match Command::from_json(&json) {
            Ok(Command::Phone(c)) => c.to_cmd(&face),
            other => panic!("{other:?}"),
        }
    };
    let touch = |x, y| {
        Ok(PhoneCmd::Touch(Touch {
            display: 0,
            x,
            y,
            down: true,
        }))
    };
    assert_eq!((read(0, 10, 20), read(0, 640, 900)), (touch(10, 20), touch(639, 319)));
    let none = Err(String::from("This display is not a touch screen"));
    assert_eq!((read(1, 10, 20), read(2, 10, 20)), (none.clone(), none));
    let told: Vec<_> = face
        .displays
        .iter()
        .map(|d| serde_json::to_value(d).unwrap().get("touch").cloned())
        .collect();
    assert_eq!(told, [Some(serde_json::json!(true)), None]);
}

/// A phone that opens and closes is brought in one of its positions, by its place in the face's list. One the phone lacks
/// and one its software is not told of are refused in words, and any on a phone of one shape. The status names the
/// position of such a phone alone.
#[test]
fn a_phone_is_opened_and_closed_where_it_can_be() {
    let pose = |id: &str, title: &str, sensed| FacePose {
        id: id.into(),
        title: title.into(),
        sensed,
        ..FacePose::default()
    };
    let folds = Face {
        poses: vec![
            pose("open", "Open", true),
            pose("closed", "Closed", true),
            pose("half", "Half open", false),
        ],
        ..face()
    };
    let read = |n: u32| match Command::from_json(&format!(r#"{{"type":"phone","cmd":"pose","pose":{n}}}"#)) {
        Ok(Command::Phone(c)) => c,
        other => panic!("{other:?}"),
    };
    assert_eq!(read(1), PhoneCommand::Pose { pose: 1 });
    assert_eq!(read(1).to_cmd(&folds), Ok(PhoneCmd::Pose(1)));
    assert_eq!(
        read(2).to_cmd(&folds),
        Err(String::from(
            "This phone's software is not told of the position \"Half open\""
        ))
    );
    let none = Err(String::from("This phone does not open or close"));
    assert_eq!((read(3).to_cmd(&folds), read(0).to_cmd(&face())), (none.clone(), none));

    let wire = |pose| {
        let status = PhoneStatus {
            pose,
            ..PhoneStatus::default()
        };
        serde_json::to_value(status).unwrap().get("pose").cloned()
    };
    assert_eq!((wire(Some(1)), wire(None)), (Some(serde_json::json!(1)), None));
}

/// Every pose says how a person holds the phone, upright too: a page tests no field for being there.
#[test]
fn every_pose_says_how_it_is_held() {
    let wire = |hold| {
        let pose = FacePose {
            hold,
            ..FacePose::default()
        };
        serde_json::to_value(pose).unwrap().get("hold").cloned()
    };
    assert_eq!(
        (wire(FaceHold::Right), wire(FaceHold::Upright)),
        (Some(serde_json::json!("right")), Some(serde_json::json!("upright")))
    );
}

/// A phone whose power key switches its telephone alone says so, with the positions in which its software doesn't
/// answer the key, and its status whether the telephone is on. Any other phone says nothing of it.
#[test]
fn a_telephone_switched_apart_is_told_of() {
    let of = |v: serde_json::Value, field: &str| v.get(field).cloned();
    let face_of = |power_key| serde_json::to_value(Face { power_key, ..face() }).unwrap();
    let key = |power_key| of(face_of(power_key), "power_key");
    assert_eq!(
        (key(PowerKey::Telephone), key(PowerKey::Phone)),
        (Some(serde_json::json!("telephone")), None)
    );
    let pose = |unanswered| {
        let pose = FacePose {
            unanswered,
            ..FacePose::default()
        };
        of(serde_json::to_value(pose).unwrap(), "unanswered")
    };
    assert_eq!((pose(vec![1]), pose(vec![])), (Some(serde_json::json!([1])), None));
    let status = |telephone| {
        let status = PhoneStatus {
            telephone,
            ..PhoneStatus::default()
        };
        of(serde_json::to_value(status).unwrap(), "telephone")
    };
    assert_eq!(status(Some(false)), Some(serde_json::json!(false)));
    assert_eq!(status(None), None);
}

/// Captured sounds kept: a count within its range, or none at all (*Keep captured sounds* off).
#[test]
fn captured_sounds_are_kept_within_the_range_or_not_at_all() {
    let f = face();
    let kept = |count: u32| PhoneCommand::KeepSounds { count }.to_cmd(&f);
    assert_eq!(kept(0), Ok(PhoneCmd::KeepSounds { count: 0 }), "off: none");
    assert_eq!(
        kept(1),
        Ok(PhoneCmd::KeepSounds {
            count: SOUNDS_KEPT_MIN as usize
        })
    );
    assert_eq!(kept(20), Ok(PhoneCmd::KeepSounds { count: 20 }));
    assert_eq!(
        kept(1_000),
        Ok(PhoneCmd::KeepSounds {
            count: SOUNDS_KEPT_MAX as usize
        })
    );
}

#[test]
fn phone_commands_become_the_drivers() {
    let f = face();
    assert_eq!(PhoneCommand::Power.to_cmd(&f), Ok(PhoneCmd::Power { key: 1 }));
    assert_eq!(
        PhoneCommand::TelephoneOn.to_cmd(&f),
        Ok(PhoneCmd::TelephoneOn { key: 1 })
    );
    let plug = |connector: &str, accessory: &str| PhoneCommand::Plug {
        connector: connector.into(),
        accessory: accessory.into(),
    };
    assert_eq!(plug("sim", "sim-card").to_cmd(&f), Ok(PhoneCmd::Hold { key: 4, ms: 1 }));
    assert_eq!(
        PhoneCommand::HeadsetButton.to_cmd(&f),
        Ok(PhoneCmd::Hold {
            key: 2,
            ms: hold_ms::HOOK
        })
    );
    assert_eq!(
        PhoneCommand::PowerTap.to_cmd(&f),
        Ok(PhoneCmd::Hold {
            key: 1,
            ms: hold_ms::POWER_TAP
        })
    );
    assert_eq!(
        plug("charger-jack", "charger").to_cmd(&f),
        Ok(PhoneCmd::Hold { key: 3, ms: 1 })
    );
    // a connector the phone has not, an accessory its connector does not take: named in words
    assert_eq!(
        plug("pop-port", "headset").to_cmd(&f),
        Err(String::from("This phone has no pop-port"))
    );
    assert_eq!(
        plug("sim", "charger").to_cmd(&f),
        Err(String::from("This phone's sim does not take a charger"))
    );
    // a phone whose keys carry no function has no power button, whatever a key is named
    let named = Face {
        names: vec![String::from("power")],
        kinds: vec![KeyKind::Press],
        functions: vec![vec![]],
        ..Face::default()
    };
    assert_eq!(
        PhoneCommand::Power.to_cmd(&named),
        Err(String::from("This phone has no power key"))
    );
    assert!(PhoneCommand::Battery { percent: Some(50) }.to_cmd(&f).is_err());
    assert_eq!(
        PhoneCommand::Key {
            code: "KeyS".into(),
            mods: 2 | 0x40,
            down: true,
            repeat: false,
            typed: Some('s')
        }
        .to_cmd(&f),
        Ok(PhoneCmd::Key {
            code: Code::KeyS,
            mods: Mods::CTRL,
            typed: Some('s'),
            down: true,
            repeat: false
        })
    );
    assert_eq!(PhoneCommand::Resume.to_cmd(&f), Ok(PhoneCmd::Pause(false)));
    assert_eq!(PhoneCommand::RunFor { ms: 200 }.to_cmd(&f), Ok(PhoneCmd::RunFor(200)));
    assert_eq!(
        PhoneCommand::Screenshot { scale: 99 }.to_cmd(&f),
        Ok(PhoneCmd::Screenshot { scale: 8 })
    );
}

/// A running phone whose keyboard nobody reaches: it has none, or its lid is closed.
const KEYPAD: Option<&dyn Fn(&str) -> bool> = Some(&|_| false);

#[test]
fn the_web_defaults_bind_the_web_keys_and_shortcuts() {
    let b = KeyBindings::web_default(false);
    let keypad = |code: &str, mods: Mods| b.target(code, mods.bits(), &|_| false);
    let keyboard = |code: &str, mods: Mods| b.target(code, mods.bits(), &|t| t != "kb-tab");
    assert_eq!(keypad("NumpadMultiply", Mods::NONE), Some("*"));
    assert_eq!(
        keypad("Digit5", Mods::SHIFT),
        Some("5"),
        "Shift alone takes the key's own line"
    );
    assert_eq!(keypad("Escape", Mods::NONE), None, "[keys.web] unbinds Escape");
    // a keyboard's line where a person reaches its key, else the keypad's
    assert_eq!(keyboard("Digit5", Mods::SHIFT), Some("kb-5"));
    assert_eq!(keyboard("Digit5", Mods::ALT), Some("kb-program-5"));
    assert_eq!(keyboard("NumpadMultiply", Mods::NONE), Some("*"));
    assert_eq!(keyboard("Tab", Mods::NONE), None);
    let [first, last] = [b.keys.first(), b.keys.last()].map(|k| serde_json::to_value(k).expect("a chord"));
    assert_eq!((first.get("keyboard"), &last["keyboard"]), (None, &true.into()));
    assert!(
        b.shortcuts
            .iter()
            .any(|s| s.command == "pause" && s.text == "Alt+Shift+P")
    );
    let back = table_of(&b);
    let w = ngfxe_app_model::keymap::parse(&ngfxe_app_model::keymap::web_default_text(), None, false);
    assert_eq!(back, w.shortcuts, "the table travels whole");
}

#[test]
fn a_key_edge_goes_as_the_tap_rule_says() {
    let b = KeyBindings::web_default(false);
    let mut held = ngfxe_app_model::tap::Held::default();
    let v = verdict(&b, &mut held, "NumpadMultiply", true, false, KEYPAD, false);
    assert!(v.prevent && v.shortcut.is_none());
    assert_eq!(v.send.len(), 1);
    // the web's pause: Alt+Shift+P
    let _ = verdict(&b, &mut held, "AltLeft", true, false, KEYPAD, false);
    let _ = verdict(&b, &mut held, "ShiftLeft", true, false, KEYPAD, false);
    let v = verdict(&b, &mut held, "KeyP", true, false, KEYPAD, false);
    assert_eq!(v.shortcut.as_deref(), Some("pause"));
    assert!(v.prevent && v.send.is_empty());
    // Control's key-up lets every key go
    let mut held = ngfxe_app_model::tap::Held::default();
    let _ = verdict(&b, &mut held, "ControlLeft", true, false, KEYPAD, false);
    let v = verdict(&b, &mut held, "ControlLeft", false, false, KEYPAD, false);
    assert_eq!(v.send.last(), Some(&PhoneCommand::FocusLost));
    assert!(!verdict(&b, &mut held, "Fly", true, false, KEYPAD, false).prevent);
    // a key-up is kept from the browser only when the phone holds its press: a bound key pressed while the phone has
    // the keyboard is kept, press and release; pressed while a control has it, both are the control's (Space activates
    // a focused button on its key-up)
    let mut held = ngfxe_app_model::tap::Held::default();
    assert!(verdict(&b, &mut held, "Digit5", true, false, KEYPAD, false).prevent);
    assert!(verdict(&b, &mut held, "Digit5", false, false, KEYPAD, false).prevent);
    assert!(!verdict(&b, &mut held, "Digit5", true, false, KEYPAD, true).prevent);
    assert!(!verdict(&b, &mut held, "Digit5", false, false, KEYPAD, false).prevent);
    // Space presses `select` while the phone has the keyboard, and a focused control keeps its Space, press and release
    assert_eq!(b.target("Space", 0, &|_| false), Some("select"));
    assert!(verdict(&b, &mut held, "Space", true, false, KEYPAD, false).prevent);
    assert!(verdict(&b, &mut held, "Space", false, false, KEYPAD, false).prevent);
    assert!(!verdict(&b, &mut held, "Space", true, false, KEYPAD, true).prevent);
    assert!(!verdict(&b, &mut held, "Space", false, false, KEYPAD, false).prevent);
}
