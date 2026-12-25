// SPDX-License-Identifier: MPL-2.0

//! A phone's configuration as data (`docs/architecture/apps.md#the-apps-crates`): every option the app shows for a
//! phone, each Live (changes at once while the phone runs), On restart (takes effect when the phone starts again) or
//! Fixed (set when the phone was made). One table both hosts' pages read ([`ITEMS`]; `cargo xtask gen ts` writes it
//! into `@ngfxe/core`'s protocol as `CONFIG_ITEMS`); no page decides a kind.
//!
//! The kinds follow from what a running session can change, and the tests hold the table to the API:
//! - a [`PhoneOptions`] field that [`PhoneOptions::apply`] turns into session options, or that the host reads at open
//!   ([`HOST_READS_AT_OPEN`]), is On restart (Fixed for the phone's identity, [`IDENTITY`]);
//! - a field `apply` ignores and no host reads at the start is the page's own view: Live;
//! - a field the session reads at the start but a running phone takes a command for (what is in front of the camera,
//!   [`Applies::CameraSource`]) is Live by that command;
//! - a setting outside the options is Live only by a command a running phone takes, which its row names ([`Applies`]);
//! - a kept plug (the charger, the headset, the USB cable, the SIM card, the Pop-Port's identified accessory) is Live by
//!   the plug command and restored by a start ([`PhoneOptions::kept_plug`]), never the session's options, so the
//!   phone's identity is the same whatever is plugged in; the kept sensor settings likewise, by the sensor command
//!   ([`Applies::Sensor`]).

use serde::{Deserialize, Serialize};

#[cfg(doc)]
use crate::options::PhoneOptions;

/// When a change to an option takes effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ConfigKind"))]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// At once, while the phone runs.
    Live,
    /// When the phone starts again (the app offers *Restart now*).
    OnRestart,
    /// Set when the phone was made; never changed.
    Fixed,
}

/// The configuration's groups, in the order the app shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ConfigGroup"))]
#[serde(rename_all = "snake_case")]
pub enum Group {
    /// The phone itself: its name, what it was made from, its DSP, its memory.
    Phone,
    /// The operator network and the internet.
    Network,
    /// The SIM card.
    Sim,
    /// The battery and the charger.
    Power,
    /// Sound, the headset, the microphone.
    Audio,
    /// The camera.
    Camera,
    /// The PC tools' links.
    PcTools,
    /// How the phone is shown.
    View,
    /// The PC's keys.
    Keys,
    /// The phone's world: what its parts sense (a compass's heading and field, a thermometer's temperature).
    World,
}

/// How a Live option reaches a running phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ConfigApplies"))]
#[serde(rename_all = "snake_case")]
pub enum Applies {
    /// The page's own view of the phone (its look, its screen's size): nothing reaches the session; `remember` keeps it.
    View,
    /// The phone's own record (`edit_phone`): its name.
    Record,
    /// An accessory plugged into one of the phone's connectors or pulled out (`phone.plug { connector, accessory }`),
    /// on the row of a connector of its kind (from the face's connectors): `sim_holder` a SIM holder's, `charger` a DC
    /// jack's, `headset` and `usb_cable` a Pop-Port's plug keys, `pop_port` the Pop-Port's identified accessories. Kept
    /// and restored at start ([`PhoneOptions::kept_plug`]).
    Plug,
    /// This computer's camera (`live_camera`).
    LiveCamera,
    /// This computer's microphone (`live_mic`).
    LiveMic,
    /// The PC tools' links (`phone.links`): opened, moved or closed while the phone runs.
    Links,
    /// The key map (`write_config` of `keymap.ini`).
    Keymap,
    /// What the running phone's camera sees of its own (`camera_source`: its test card, a picture): a field the session
    /// reads at open, changed while it runs by that command.
    CameraSource,
    /// A setting of the phone's world (`phone.sensor { name, value }`): kept, and given to the machine at start
    /// (`ngfxe_app_shell::launch::Plan::sensors`).
    Sensor,
    /// Whether and how many of LLE mode's whole sounds the phone keeps (`remember`): the page's list at once, and the
    /// phone folder's (a host hands a running phone the number with its options, none while it keeps none,
    /// `ngfxe_app_driver`'s `Phone::keep_sounds`, and keeps that many at open). Never the session's options.
    Sounds,
    /// How the phone's buzzer sounds (`phone.buzzer { tone }`): heard at once, kept by `remember`, and given to the
    /// session after every open. Never the session's options.
    Buzzer,
}

/// One option as the app shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(rename = "ConfigItem"))]
pub struct Item {
    /// Its id: a field of [`PhoneOptions`] (`network`), or a setting outside them (`name`, `dsp`, `charger` …).
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub id: &'static str,
    /// It is a field of [`PhoneOptions`].
    pub field: bool,
    /// Its group.
    pub group: Group,
    /// Its label, for people.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub label: &'static str,
    /// When a change takes effect.
    pub kind: Kind,
    /// What its kind alone does not say, for people (the badge's tooltip): a part that takes effect at another time
    /// than the rest; empty where the kind says it all.
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub why: &'static str,
    /// How a Live one reaches a running phone.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub applies: Option<Applies>,
}

impl Item {
    /// The row with `why`: what its kind alone does not say.
    const fn with_why(self, why: &'static str) -> Item {
        Item { why, ..self }
    }
}

/// The fields a host reads when it opens a session, outside [`PhoneOptions::apply`] (the phone folder's keeper).
pub const HOST_READS_AT_OPEN: [&str; 1] = ["keep_state"];

/// The fields that are the phone's identity: set when it is made.
pub const IDENTITY: [&str; 2] = ["board", "cover"];

const fn field(id: &'static str, group: Group, label: &'static str, kind: Kind) -> Item {
    Item {
        id,
        field: true,
        group,
        label,
        kind,
        why: "",
        applies: None,
    }
}

const fn setting(id: &'static str, group: Group, label: &'static str, kind: Kind, applies: Option<Applies>) -> Item {
    Item {
        id,
        field: false,
        group,
        label,
        kind,
        why: "",
        applies,
    }
}

/// A field the session reads at open that a running phone takes a command for (or the page's own): Live by `applies`.
const fn live_field(id: &'static str, group: Group, label: &'static str, applies: Applies) -> Item {
    Item {
        id,
        field: true,
        group,
        label,
        kind: Kind::Live,
        why: "",
        applies: Some(applies),
    }
}

/// A field that is the page's own view of the phone: Live, changed at once, kept by `remember`.
const fn view(id: &'static str, label: &'static str) -> Item {
    Item {
        id,
        field: true,
        group: Group::View,
        label,
        kind: Kind::Live,
        why: "",
        applies: Some(Applies::View),
    }
}

/// A kept plug, Live.
const fn plug(id: &'static str, group: Group, label: &'static str) -> Item {
    Item {
        id,
        field: true,
        group,
        label,
        kind: Kind::Live,
        why: "",
        applies: Some(Applies::Plug),
    }
}

/// Every option, in the order the app shows them.
pub const ITEMS: &[Item] = &[
    setting("name", Group::Phone, "Name", Kind::Live, Some(Applies::Record)),
    setting("model", Group::Phone, "Model", Kind::Fixed, None),
    field("board", Group::Phone, "Hardware revision", Kind::Fixed),
    field("cover", Group::Phone, "Fun Shell", Kind::Fixed),
    setting("firmware", Group::Phone, "Firmware", Kind::Fixed, None),
    setting("dsp", Group::Phone, "DSP", Kind::OnRestart, None),
    field("keep_state", Group::Phone, "Keep the phone's memory", Kind::OnRestart),
    field("network", Group::Network, "Emulate operator network", Kind::OnRestart),
    field("network_name", Group::Network, "Operator name", Kind::OnRestart),
    field("internet_host", Group::Network, "Enable internet", Kind::OnRestart),
    field(
        "internet_content",
        Group::Network,
        "Convert pages to be viewable on the phone",
        Kind::OnRestart,
    ),
    field("poc", Group::Network, "Push-to-talk service", Kind::OnRestart),
    field("relay", Group::Network, "Allow direct connections", Kind::OnRestart),
    field("codec", Group::Network, "Call speech codec", Kind::OnRestart),
    field("far_end", Group::Network, "Other side of a call", Kind::OnRestart),
    field("sim", Group::Sim, "SIM card", Kind::OnRestart),
    field("pin", Group::Sim, "SIM PIN", Kind::OnRestart),
    plug("sim_holder", Group::Sim, "SIM card inserted"),
    field("battery", Group::Power, "Battery", Kind::OnRestart),
    field("battery_percent", Group::Power, "Battery charge", Kind::OnRestart),
    plug("charger", Group::Power, "Charger"),
    field("sound", Group::Audio, "Enable phone sound", Kind::OnRestart),
    live_field("buzzer", Group::Audio, "Buzzer sound", Applies::Buzzer),
    live_field("keep_sounds", Group::Audio, "Keep captured sounds", Applies::Sounds),
    live_field("sounds_kept", Group::Audio, "Captured sounds kept", Applies::Sounds),
    plug("headset", Group::Audio, "Headset"),
    plug("usb_cable", Group::Audio, "USB cable"),
    // beside the virtual PC, not in the machine: no session reads it
    live_field("bluetooth_headset", Group::Audio, "Bluetooth headset", Applies::View),
    plug("pop_port", Group::Audio, "Pop-Port accessory"),
    field("mic_file", Group::Audio, "Microphone input", Kind::OnRestart)
        .with_why("read when the phone starts; asking for this device's microphone changes at once"),
    setting(
        "live_mic",
        Group::Audio,
        "Use this computer's microphone",
        Kind::Live,
        Some(Applies::LiveMic),
    ),
    // what is in front of the lens changes at once; a camera fitted or taken away, when the phone restarts
    live_field("camera", Group::Camera, "Camera input", Applies::CameraSource)
        .with_why("changes at once; fitting or removing the camera waits for a restart"),
    live_field("camera_file", Group::Camera, "Picture file", Applies::CameraSource),
    setting(
        "live_camera",
        Group::Camera,
        "Use this computer's camera",
        Kind::Live,
        Some(Applies::LiveCamera),
    ),
    live_field(
        "camera_access",
        Group::Camera,
        "This computer's camera for the phone",
        Applies::View,
    ),
    live_field(
        "mic_access",
        Group::Audio,
        "This computer's microphone for the phone",
        Applies::View,
    ),
    live_field("fbus_tcp", Group::PcTools, "FBUS cable", Applies::Links),
    live_field("ir_tcp", Group::PcTools, "Infrared (IrDA)", Applies::Links),
    live_field("link_log", Group::PcTools, "Log their traffic", Applies::Links),
    // the install queue's own choice, in its head: no session reads it
    live_field("send_by", Group::PcTools, "Send by", Applies::View),
    view("look", "Look"),
    view("skin", "Skin"),
    view("views", "Views"),
    view("scale", "Screen size"),
    view("realistic_lcd", "Realistic LCD"),
    view("lcd_strength", "LCD strength"),
    live_field("sensors", Group::World, "Sensors", Applies::Sensor),
    setting("keymap", Group::Keys, "Keyboard map", Kind::Live, Some(Applies::Keymap)),
];

/// The row of `id`.
#[must_use]
pub fn item(id: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|i| i.id == id)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ngfxe_emu_proto::options::{PdchCoding, PdchSlots, SessionOptions};

    use super::*;
    use crate::options::{
        BatteryChoice, BoardTraits, BuzzerChoice, CameraChoice, ContentChoice, Look, PhoneOptions, SimChoice,
    };

    /// The fields of [`PhoneOptions`], as its TOML and JSON name them.
    fn option_fields() -> BTreeSet<String> {
        // the fields left out while unset (the host's default) set
        let every = PhoneOptions {
            keep_sounds: Some(true),
            ..PhoneOptions::default()
        };
        let v = serde_json::to_value(every).unwrap();
        v.as_object().unwrap().keys().cloned().collect()
    }

    /// The options with `id` given a value other than `base`'s, on a base where it counts (the PIN with a PIN asked,
    /// the charge with a cell, the picture with a picture, the log with a link); `None` for an unknown id.
    fn varied(id: &str) -> Option<(PhoneOptions, PhoneOptions)> {
        let mut base = PhoneOptions::default();
        match id {
            "pin" => base.sim = SimChoice::Pin,
            "battery_percent" => base.battery = BatteryChoice::Cell,
            "camera_file" => base.camera = CameraChoice::File,
            "link_log" => base.fbus_tcp = "5555".into(),
            _ => {}
        }
        let mut o = base.clone();
        match id {
            "keep_state" => o.keep_state = !o.keep_state,
            "network" => o.network = !o.network,
            "network_name" => o.network_name = "Other Net".into(),
            "internet_host" => o.internet_host = !o.internet_host,
            "internet_content" => o.internet_content = ContentChoice::Adapted,
            "poc" => o.poc = !o.poc,
            "relay" => o.relay = !o.relay,
            "sim" => o.sim = SimChoice::None,
            "pin" => o.pin = "4321".into(),
            "battery" => o.battery = BatteryChoice::Cell,
            "battery_percent" => o.battery_percent = 10,
            "camera" => o.camera = CameraChoice::None,
            "camera_file" => o.camera_file = "other.png".into(),
            "sound" => o.sound = !o.sound,
            "scale" => o.scale = 3,
            "mic_file" => o.mic_file = "a.wav".into(),
            "fbus_tcp" => o.fbus_tcp = "6000".into(),
            "ir_tcp" => o.ir_tcp = "6001".into(),
            "link_log" => o.link_log = !o.link_log,
            "look" => o.look = Look::Drawn,
            "skin" => o.skin = "my-skin".into(),
            "views" => o.views = vec!["front".into(), "back".into()],
            "board" => o.board = "ab12-0200".into(),
            "codec" => o.codec = "efr".into(),
            "far_end" => o.far_end = "echo".into(),
            "cover" => o.cover = true,
            "charger" => o.charger = !o.charger,
            "headset" => o.headset = !o.headset,
            "usb_cable" => o.usb_cable = !o.usb_cable,
            "bluetooth_headset" => o.bluetooth_headset = !o.bluetooth_headset,
            "sim_holder" => o.sim_holder = !o.sim_holder,
            "pop_port" => o.pop_port = "car-kit".into(),
            "camera_access" => o.camera_access = "deny".into(),
            "mic_access" => o.mic_access = "allow".into(),
            "sensors" => {
                o.sensors.insert("heading".into(), 900);
            }
            "sounds_kept" => o.sounds_kept = 50,
            "send_by" => o.send_by = "infrared".into(),
            "keep_sounds" => o.keep_sounds = Some(false),
            "realistic_lcd" => o.realistic_lcd = !o.realistic_lcd,
            "lcd_strength" => o.lcd_strength = 50,
            "buzzer" => o.buzzer = BuzzerChoice::Softer,
            _ => return None,
        }
        assert_ne!(o, base, "{id}: varied");
        Some((base, o))
    }

    /// The session's options a phone's options open.
    fn session(o: &PhoneOptions) -> SessionOptions {
        let mut s = SessionOptions::default();
        o.apply(
            &mut s,
            BoardTraits {
                battery_pack: true,
                camera: true,
                ir: true,
                cover: true,
                pop_port: true,
                cover_shell: "fun-shell",
                packet_coding: PdchCoding::Cs4,
                mail: true,
                packet_slots: PdchSlots::Three,
                stream: true,
            },
        );
        s
    }

    /// The reference boards' plugs, as `PhoneOptions::kept_plug` reads them: the connector's kind, the accessory, whether
    /// it names itself on the Pop-Port's line.
    const PLUGGED: [(&str, &str, bool); 6] = [
        ("dc-jack", "charger", false),
        ("pop-port", "headset", false),
        ("pop-port", "usb-cable", false),
        ("headset-jack", "headset", false),
        ("sim-holder", "sim-card", false),
        ("pop-port", "car-kit", true),
    ];

    /// Every field of the options is in the table once, and nothing else claims to be one.
    #[test]
    fn every_option_is_in_the_table_once() {
        let fields = option_fields();
        let listed: Vec<&str> = ITEMS.iter().filter(|i| i.field).map(|i| i.id).collect();
        let set: BTreeSet<&str> = listed.iter().copied().collect();
        assert_eq!(set.len(), listed.len(), "a field listed twice: {listed:?}");
        assert_eq!(
            set.iter().map(|s| (*s).to_owned()).collect::<BTreeSet<_>>(),
            fields,
            "the table's fields and PhoneOptions' fields"
        );
        let ids: BTreeSet<&str> = ITEMS.iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), ITEMS.len(), "an id listed twice");
        for i in ITEMS {
            assert!(!i.label.is_empty(), "{}: its label", i.id);
            assert_eq!(item(i.id), Some(i));
        }
        // a why only where the kind alone does not say when a change takes effect: the microphone's (its own sound On
        // restart, this device's asked for at once) and the camera's (what is in front of the lens Live, a camera
        // fitted or removed On restart)
        let explained: Vec<&str> = ITEMS.iter().filter(|i| !i.why.is_empty()).map(|i| i.id).collect();
        assert_eq!(
            explained,
            ["mic_file", "camera"],
            "the rows whose badge says more than its kind"
        );
    }

    /// Each field's kind is what the session makes of it: read at the start, On restart or Fixed; else Live, the page's
    /// own view.
    #[test]
    fn each_field_s_kind_is_what_the_session_reads() {
        for i in ITEMS.iter().filter(|i| i.field) {
            let (base, o) = varied(i.id).unwrap_or_else(|| panic!("{}: no variation for this field", i.id));
            let read_at_open = session(&base) != session(&o) || HOST_READS_AT_OPEN.contains(&i.id);
            match i.kind {
                Kind::OnRestart => assert!(
                    read_at_open && !IDENTITY.contains(&i.id),
                    "{}: On restart, but the session does not read it when it opens",
                    i.id
                ),
                Kind::Fixed => assert!(
                    read_at_open && IDENTITY.contains(&i.id),
                    "{}: Fixed is the phone's identity, read when it opens",
                    i.id
                ),
                Kind::Live if i.applies == Some(Applies::Plug) => {
                    // a kept plug: never the session's options (the phone's identity is the same whatever is in),
                    // restored by a start
                    assert!(
                        !read_at_open,
                        "{}: a kept plug, but the session's options change with it",
                        i.id
                    );
                    let starts = |p: &PhoneOptions| {
                        PLUGGED
                            .iter()
                            .map(|(kind, acc, identified)| p.kept_plug(kind, acc, *identified))
                            .collect::<Vec<_>>()
                    };
                    assert_ne!(
                        starts(&base),
                        starts(&o),
                        "{}: a kept plug a start does not put back",
                        i.id
                    );
                }
                // a kept setting of the phone's world, how many sounds it keeps, or how its buzzer sounds: never the
                // session's options
                Kind::Live if matches!(i.applies, Some(Applies::Sensor | Applies::Sounds | Applies::Buzzer)) => {
                    assert!(
                        !read_at_open,
                        "{}: a kept setting, but the session's options change with it",
                        i.id
                    );
                }
                // read at the start and changed by a command while the phone runs, or the page's own view
                Kind::Live if matches!(i.applies, Some(Applies::CameraSource | Applies::Links)) => assert!(
                    read_at_open,
                    "{}: Live by a running phone's command, but the session does not read it when it opens",
                    i.id
                ),
                Kind::Live => {
                    assert!(
                        !read_at_open,
                        "{}: Live, but the session reads it when it opens and no command changes it",
                        i.id
                    );
                    assert_eq!(i.applies, Some(Applies::View), "{}: the page's own view", i.id);
                }
            }
            assert!(
                i.kind != Kind::Live || i.applies.is_some(),
                "{}: a Live row says how it applies",
                i.id
            );
        }
    }

    #[test]
    fn the_wire_spells_them_as_a_page_reads_them() {
        let j = serde_json::to_string(&item("sim_holder")).unwrap();
        assert_eq!(
            j,
            r#"{"id":"sim_holder","field":true,"group":"sim","label":"SIM card inserted","kind":"live","why":"","applies":"plug"}"#
        );
        assert_eq!(serde_json::to_string(&Kind::OnRestart).unwrap(), r#""on_restart""#);
    }
}
