// SPDX-License-Identifier: MPL-2.0

//! What a page says to the core ([`Command`]), and to a running phone ([`PhoneCommand`]).

use core::str::FromStr as _;

use serde::{Deserialize, Serialize};

use super::choices::{DspMode, StoreChoice};
use super::event::{JsonError, MailFile};
use super::files::{ImportFor, PickFor};
use super::phone_files::FileGroup;
use super::probe::{ProbeRequest, SpeedSwitch};
use super::skins::{SkinDraftOp, SkinFileBytes, SkinFileCopy};
#[cfg(doc)]
use super::{Capability, Event, PROTOCOL};
use crate::face::{Face, KeyFunction};
use crate::library::{PhoneLeft, RestartFrom};
use crate::premade::RegistryChange;
use ngfxe_app_model::command::{PhoneCmd, hold_ms};
use ngfxe_app_model::content::headset::HeadsetCmd;
use ngfxe_app_model::content::{QueueCmd, Via};
use ngfxe_app_model::files::{FileHeld, FolderHeld};
use ngfxe_app_model::folder::CardFrom;
use ngfxe_app_model::keycode::{Code, Mods};
use ngfxe_app_model::options::{BuzzerChoice, PhoneOptions, SOUNDS_KEPT_MAX, SOUNDS_KEPT_MIN};
use ngfxe_app_model::pen::Touch;
use ngfxe_app_model::personal::{PersonalData, PersonalList};
use ngfxe_app_model::settings::SettingsKind;
use ngfxe_emu_proto::payload::MmsPart;
use ngfxe_emu_proto::smart::Smart;

/// A sound or a video for a multimedia message ([`PhoneCommand::MmsIn`]): what it is, its octets say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct MmsFile {
    /// Its file's name, which the phone may show.
    pub name: String,
    /// Its octets as a `data:` URL.
    pub url: String,
}

/// A command for the running phone (`{ type: "phone", cmd: … }`), applied between slices.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum PhoneCommand {
    /// A PC key went down or up. The core's translator presses the phone key the key map names, once however long the
    /// PC key is held.
    Key {
        /// `KeyboardEvent.code`.
        code: String,
        /// The modifiers held, as the key map's lines name them (`KeyChord::mods`).
        mods: u8,
        /// Down, or up.
        down: bool,
        /// `KeyboardEvent.repeat` (ignored: the phone repeats a held key itself).
        repeat: bool,
        /// The character a press types, on a phone with a keyboard ([`Face::typing`]): the phone's keys that make it
        /// are pressed (`ngfxe_app_model::typing`). Omitted for a key that counts by its place in the key map.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        typed: Option<char>,
    },
    /// The page lost the keyboard (a blur, the tab hidden, a Meta or Control key-up): every PC key it held is released.
    FocusLost,
    /// A pointer (mouse or finger) pressed or released a drawn key. An up names the key its press went to, so a key two
    /// pointers hold stays down until both release.
    Press {
        /// Index in [`Face::names`]; on an up, `null` releases every key a pointer holds.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        key: Option<u16>,
        /// Down, or up.
        down: bool,
    },
    /// A finger or a pen on a display that takes a touch ([`crate::face::FaceDisplay::touch`]): it came down or went on to another
    /// place, or it left. One at a time; the page sends the places as they come, and the phone is told the newest. A
    /// place outside the display is its nearest edge; a display that takes no touch refuses it.
    Touch {
        /// The display, by its index in the face's `displays`.
        display: u8,
        /// The column, in the display's own pixels.
        x: u16,
        /// The row.
        y: u16,
        /// Touching, or gone.
        down: bool,
    },
    /// A key held for `ms` of machine time (a plug key: one press).
    Hold {
        /// The key's index in [`Face::names`].
        key: u16,
        /// Milliseconds of machine time.
        ms: u32,
    },
    /// Hold the power key (1.5 s of machine time): on, or off.
    Power,
    /// Switch the telephone on, on a phone whose power key switches that alone ([`Face::power_key`]): in whatever
    /// position it is, the key is held where the phone answers it, as long as its board says, and the phone is back in
    /// its position once the telephone is on. One that is on stays on. On every other phone the same as `power`.
    TelephoneOn,
    /// Tap the power key (0.2 s): the profiles.
    PowerTap,
    /// Press the headset's button (0.3 s).
    HeadsetButton,
    /// An accessory plugged into a connector or pulled out of it, both by their ids in [`Face::connectors`].
    Plug {
        /// The connector (`charger-jack`, `pop-port`, `sim`).
        connector: String,
        /// The accessory (`charger`, `headset`, `sim-card`).
        accessory: String,
    },
    /// The service centre has a text message for the phone.
    Sms {
        /// The sender: a number or a name (`ngfxe_emu_proto::sms::sender`).
        from: String,
        /// The text.
        text: String,
        /// A flash text, which the phone shows as it comes (left out: one it keeps).
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        flash: bool,
    },
    /// The operator's push server has a service message for the phone: a page, and the text the phone shows for it.
    Service {
        /// The phone opens the page by itself; else it shows the text, and the page when its user asks for it.
        opens: bool,
        /// The page's address (`ngfxe_emu_proto::push::service`).
        url: String,
        /// The text (empty: the phone shows the address).
        text: String,
    },
    /// The cell broadcasts a text on a topic, to every phone in it.
    Broadcast {
        /// The topic's number, 0 to 999 (`ngfxe_emu_proto::broadcast::broadcast`).
        topic: u16,
        /// The text.
        text: String,
    },
    /// The network sends the phone a special text: a business card, a calendar entry, a tone, a logo, a picture message,
    /// a bookmark.
    Smart {
        /// The sender: a number or a name (`ngfxe_emu_proto::sms::sender`).
        from: String,
        /// What it is.
        #[cfg_attr(feature = "ts", ts(type = "SmartKind"))]
        kind: Smart,
        /// What it holds (`ngfxe_emu_proto::smart::smart`): a file's text, a picture's dots in hexadecimal digits, or a
        /// page's address and its name.
        content: String,
    },
    /// Somebody asks the network where the phone is: the phone's user accepts or refuses it on the phone, and a notice
    /// says what the answer was.
    Position {
        /// Who asks: a number or a name (`ngfxe_emu_proto::sms::sender`).
        from: String,
        /// No answer on the phone allows it; else it refuses it.
        allows: bool,
    },
    /// A call for the phone.
    Call {
        /// The caller's number.
        from: String,
    },
    /// The far end hangs up.
    Hangup {
        /// Of two calls, whose far end: its number (left out or empty: the one not through yet, else the one the phone
        /// speaks on).
        #[serde(default)]
        from: String,
    },
    /// The operator sends its settings in the form the phone takes: every kind, or one.
    Settings {
        /// What it sends (left out: every kind).
        #[serde(default)]
        what: SettingsKind,
    },
    /// A multimedia message for the phone: the emulated operator's MMSC keeps it and notifies the phone, which fetches
    /// it over GPRS. Its files travel as `data:` URLs, at most `ngfxe_app_model::mms::PICTURE_MAX` octets together; the
    /// MMSC fits a picture to the phone, a sound and a video go as they are.
    MmsIn {
        /// The sender's number (or e-mail address); empty: `ngfxe_app_model::mms::DEFAULT_FROM`.
        from: String,
        /// The subject (empty: none).
        subject: String,
        /// The text (empty: none).
        text: String,
        /// The picture as a `data:` URL; null or left out: none.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        picture: Option<String>,
        /// The sounds and videos, in the order they play; left out: none.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<MmsFile>>", optional))]
        clips: Vec<MmsFile>,
    },
    /// A mail for the phone: the emulated operator's mail service keeps it in the phone's mailbox until the phone's own
    /// e-mail program fetches it.
    MailIn {
        /// The sender: an address, or `Name <address>`; empty: `ngfxe_app_model::mail::DEFAULT_FROM`.
        from: String,
        /// The subject (empty: none).
        subject: String,
        /// The text (empty: none).
        text: String,
        /// The files attached (at most `ngfxe_app_model::mail::FILES_MAX` octets together); left out: none.
        #[serde(default)]
        files: Vec<MailFile>,
    },
    /// Contacts and calendar entries for the phone: the emulated operator's Sync service keeps them, and the phone gets
    /// them when its own Sync program next synchronises.
    SyncIn {
        /// The files they are in (.vcf, .vcs, .ics; at most `ngfxe_app_model::sync::FILES_MAX` octets together); none with
        /// `again` alone.
        files: Vec<MailFile>,
        /// The entries that may be at the phone already (`SyncKept::unsure`) go to it too; left out: they don't.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        again: bool,
    },
    /// A Java app offered over the air: the emulated operator's home page lists it, and the phone's browser and
    /// installer take it. Both files travel as `data:` URLs (at most `ngfxe_app_model::ota::JAD_MAX` and `JAR_MAX`
    /// octets); a notice follows once the network has it.
    OtaOffer {
        /// The descriptor (the `.jad` file) as a `data:` URL.
        jad: String,
        /// The archive (the `.jar` file) as a `data:` URL.
        jar: String,
    },
    /// Guest time stops (the kept state is written).
    Pause,
    /// Guest time runs again.
    Resume,
    /// Runs `ms` of the phone's own time, then stops, however slowly the host runs the machine (`0`: stops now). A test
    /// driver's hold (the web app's test hook `runFor`); only the time changes.
    RunFor {
        /// The phone's own milliseconds.
        ms: u32,
    },
    /// As fast as it goes, or real time.
    FullSpeed {
        /// As fast as it goes.
        on: bool,
    },
    /// The PC tools' links as the person has set them: one that changed is opened where it now says, or closed; one that
    /// could not open is tried again. Nothing else opens a link of a running phone.
    Links {
        /// The cable's `PORT` or `ADDR:PORT`; empty: off.
        fbus: String,
        /// Infrared's.
        ir: String,
        /// Their frames written to the phone's log.
        log: bool,
    },
    /// Saves the whole machine into the phone's `snapshots/` and as a download ([`Event::Download`]). With a name, the
    /// name is kept beside it and [`Event::Snapshots`] follows.
    SaveSnapshot {
        /// The name the person gave it; null or left out: none (shown by its time).
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        name: Option<String>,
    },
    /// A saved machine loaded: a file of the phone's folder, or its newest snapshot.
    LoadSnapshot {
        /// The file, or null for the newest.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        path: Option<String>,
    },
    /// The screen alone as an exact, undimmed PNG at this scale, a monochrome one at the next whose cells are whole
    /// pixels ([`crate::glass::FaceGlass::saved_scale`]): into `screenshots/` and a download.
    Screenshot {
        /// Screen pixels per phone pixel, 1 to 8.
        scale: u32,
    },
    /// The battery: pinned (`percent` null) or a Li-ion cell at `percent`. A running phone refuses it with a notice;
    /// the options set it at start.
    Battery {
        /// A cell's charge, percent; null: pinned.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        percent: Option<u32>,
    },
    /// A setting of the phone's world by its name on the face ([`Face::sensors`]): the compass's heading or field, the
    /// thermometer's temperature, in the setting's unit. Applied at once; a value outside the setting's range is
    /// refused.
    Sensor {
        /// The setting's name (`heading`, `field`, `temperature`).
        name: String,
        /// Its value, in its unit.
        value: i32,
    },
    /// The phone brought in another of its positions ([`Face::poses`]): its lid opened or closed. The status tells the one
    /// it is in ([`crate::status::PhoneStatus::pose`]). A position the phone lacks, or one its software is not told of,
    /// is refused.
    Pose {
        /// The position, by its index in the face's list.
        pose: u32,
    },
    /// How many of LLE mode's whole sounds the phone keeps from now on (its options' `sounds_kept`, clamped to its
    /// range; 0: none, *Keep captured sounds* off, none taken and every one kept deleted); older ones beyond it are
    /// deleted at once.
    KeepSounds {
        /// How many.
        count: u32,
    },
    /// How the phone's buzzer sounds from now on (its options' `buzzer`): heard at once, also in the middle of a tone.
    /// A phone without one ([`Face::buzzer`]) refuses it.
    Buzzer {
        /// Softer, or brighter.
        tone: BuzzerChoice,
    },
    /// Writes the kept state now.
    Persist,
    /// Waits until the phone has written what it is writing, so that it can be switched off with nothing cut short: a
    /// paused phone runs on for it. [`super::Event::FinishedWriting`] answers.
    FinishWriting,
    /// The session ends; its state is kept.
    Close,
}

impl PhoneCommand {
    /// The driver's command for this one on a phone drawn as `face`. The power key, the plugs and the headset's button
    /// are found by their function ([`Face::functions`]), never by name.
    ///
    /// # Errors
    /// A notice's text: a key the phone lacks; [`PhoneCommand::Battery`], always refused while running; a sensor the
    /// phone lacks, or a value outside its range; a position it can't be brought in; the sound of a buzzer it lacks.
    pub fn to_cmd(&self, face: &Face) -> Result<PhoneCmd, String> {
        let key = |f: KeyFunction| {
            face.key_with(f)
                .ok_or_else(|| format!("This phone has no {}", f.what()))
        };
        Ok(match self {
            PhoneCommand::Key {
                code,
                mods,
                down,
                repeat,
                typed,
            } => PhoneCmd::Key {
                code: Code::from_str(code).unwrap_or(Code::Unidentified),
                mods: Mods::from_bits(*mods),
                typed: *typed,
                down: *down,
                repeat: *repeat,
            },
            PhoneCommand::FocusLost => PhoneCmd::FocusLost,
            PhoneCommand::Press { key, down } => PhoneCmd::Pointer {
                key: key.map(usize::from),
                down: *down,
            },
            PhoneCommand::Touch { display, x, y, down } => {
                let at = face.displays.get(usize::from(*display));
                let Some(d) = at.filter(|d| d.touch) else {
                    return Err("This display is not a touch screen".to_owned());
                };
                PhoneCmd::Touch(Touch {
                    display: *display,
                    x: (*x).min(d.w.saturating_sub(1)),
                    y: (*y).min(d.h.saturating_sub(1)),
                    down: *down,
                })
            }
            PhoneCommand::Hold { key, ms } => PhoneCmd::Hold {
                key: usize::from(*key),
                ms: u64::from(*ms),
            },
            PhoneCommand::Power => PhoneCmd::Power {
                key: key(KeyFunction::Power)?,
            },
            PhoneCommand::TelephoneOn => PhoneCmd::TelephoneOn {
                key: key(KeyFunction::Power)?,
            },
            PhoneCommand::PowerTap => PhoneCmd::Hold {
                key: key(KeyFunction::Power)?,
                ms: hold_ms::POWER_TAP,
            },
            PhoneCommand::HeadsetButton => PhoneCmd::Hold {
                key: key(KeyFunction::Hook)?,
                ms: hold_ms::HOOK,
            },
            // an identified accessory: on the Pop-Port's line, not by a key
            PhoneCommand::Plug { connector, accessory }
                if face
                    .accessory_at(connector, accessory)
                    .is_some_and(|(_, a)| a.identified) =>
            {
                PhoneCmd::Accessory {
                    connector: connector.clone(),
                    accessory: accessory.clone(),
                }
            }
            PhoneCommand::Plug { connector, accessory } => PhoneCmd::Hold {
                key: plug_key(face, connector, accessory)?,
                ms: 1,
            },
            PhoneCommand::Sms { from, text, flash } => PhoneCmd::Sms {
                from: from.clone(),
                text: text.clone(),
                flash: *flash,
            },
            PhoneCommand::Service { opens, url, text } => PhoneCmd::Service {
                opens: *opens,
                url: url.clone(),
                text: text.clone(),
            },
            PhoneCommand::Broadcast { topic, text } => PhoneCmd::Broadcast {
                topic: *topic,
                text: text.clone(),
            },
            PhoneCommand::Smart { from, kind, content } => PhoneCmd::Smart {
                from: from.clone(),
                kind: *kind,
                content: content.clone(),
            },
            PhoneCommand::Position { from, allows } => PhoneCmd::Position {
                from: from.clone(),
                allows: *allows,
            },
            PhoneCommand::Call { from } => PhoneCmd::Call { from: from.clone() },
            PhoneCommand::Hangup { from } => PhoneCmd::Hangup { from: from.clone() },
            PhoneCommand::Settings { what } => PhoneCmd::Settings(*what),
            PhoneCommand::MmsIn {
                from,
                subject,
                text,
                picture,
                clips,
            } => {
                use ngfxe_app_model::mms::{PICTURE_MAX, clip, files_fit};
                let mut files = Vec::new();
                files.extend(match picture {
                    Some(url) => {
                        let (content_type, data) = ngfxe_app_model::data_url::decode(url, "picture", PICTURE_MAX)?;
                        let ext = content_type.rsplit('/').next().unwrap_or("bin");
                        let name = format!("picture.{ext}");
                        Some(MmsPart {
                            content_type,
                            name,
                            data,
                        })
                    }
                    None => None,
                });
                for c in clips {
                    let (_, data) = ngfxe_app_model::data_url::decode(&c.url, &c.name, PICTURE_MAX)?;
                    files.push(clip(&c.name, data).map_err(|_| format!("{} is not a sound or a video", c.name))?);
                }
                files_fit(&files)?;
                if files.is_empty() && text.is_empty() {
                    return Err(String::from(
                        "A multimedia message needs a picture, a sound, a video or a text",
                    ));
                }
                PhoneCmd::Mms {
                    from: if from.trim().is_empty() {
                        String::from(ngfxe_app_model::mms::DEFAULT_FROM)
                    } else {
                        from.trim().to_owned()
                    },
                    subject: subject.clone(),
                    text: text.clone(),
                    files,
                }
            }
            PhoneCommand::MailIn {
                from,
                subject,
                text,
                files,
            } => {
                use ngfxe_app_model::mail::{DEFAULT_FROM, FILES_MAX};
                let taken = taken(files, FILES_MAX)?;
                if taken.is_empty() && text.is_empty() && subject.is_empty() {
                    return Err(String::from("An e-mail needs a subject, a text or a file"));
                }
                PhoneCmd::Mail {
                    from: if from.trim().is_empty() {
                        String::from(DEFAULT_FROM)
                    } else {
                        from.trim().to_owned()
                    },
                    subject: subject.clone(),
                    text: text.clone(),
                    files: taken,
                }
            }
            PhoneCommand::SyncIn { files, again } => {
                use ngfxe_app_model::sync::{FILES_MAX, entries};
                PhoneCmd::Sync {
                    entries: entries(&taken(files, FILES_MAX)?, false)?,
                    again: *again,
                }
            }
            PhoneCommand::OtaOffer { jad, jar } => {
                use ngfxe_app_model::ota::{JAD_MAX, JAR_MAX, from_data_url};
                PhoneCmd::OtaOffer {
                    jad: from_data_url(jad, "descriptor (.jad)", JAD_MAX)?,
                    jar: from_data_url(jar, "archive (.jar)", JAR_MAX)?,
                }
            }
            PhoneCommand::Pause => PhoneCmd::Pause(true),
            PhoneCommand::Resume => PhoneCmd::Pause(false),
            PhoneCommand::RunFor { ms } => PhoneCmd::RunFor(*ms),
            PhoneCommand::FullSpeed { on } => PhoneCmd::FullSpeed(*on),
            PhoneCommand::Links { fbus, ir, log } => PhoneCmd::Links {
                listen: [fbus.clone(), ir.clone()],
                log: *log,
            },
            // the host keeps the name beside the file (`Phone::name_next_snapshot`)
            PhoneCommand::SaveSnapshot { .. } => PhoneCmd::SaveSnapshot,
            PhoneCommand::LoadSnapshot { path } => PhoneCmd::LoadSnapshot(path.clone()),
            PhoneCommand::Screenshot { scale } => PhoneCmd::Screenshot {
                scale: (*scale).clamp(1, ngfxe_app_model::options::MAX_SCALE),
            },
            PhoneCommand::Battery { .. } => {
                return Err(
                    "The battery can't change while the phone runs. Stop it, set the battery in Configuration, then \
                     start it again"
                        .to_owned(),
                );
            }
            PhoneCommand::Sensor { name, value } => {
                let Some(sensor) = face.sensor(name) else {
                    return Err(format!("This phone has no {name} to set"));
                };
                if !(sensor.min..=sensor.max).contains(value) {
                    return Err(format!(
                        "The {name} goes from {} to {} ({}): {value} is outside it",
                        sensor.min, sensor.max, sensor.unit
                    ));
                }
                PhoneCmd::Sensor {
                    id: sensor.id,
                    value: *value,
                }
            }
            PhoneCommand::Pose { pose } => {
                let at = *pose as usize;
                let Some(to) = face.poses.get(at) else {
                    return Err("This phone does not open or close".to_owned());
                };
                if !to.sensed {
                    return Err(format!(
                        "This phone's software is not told of the position \"{}\"",
                        to.title
                    ));
                }
                PhoneCmd::Pose(at)
            }
            // none: captured sounds no longer kept; else within the count's range
            PhoneCommand::KeepSounds { count } => PhoneCmd::KeepSounds {
                count: if *count == 0 {
                    0
                } else {
                    (*count).clamp(SOUNDS_KEPT_MIN, SOUNDS_KEPT_MAX) as usize
                },
            },
            PhoneCommand::Buzzer { tone } => {
                if !face.buzzer {
                    return Err("This phone has no buzzer".to_owned());
                }
                PhoneCmd::Buzzer(*tone)
            }
            PhoneCommand::Persist => PhoneCmd::Persist,
            PhoneCommand::FinishWriting => PhoneCmd::FinishWriting,
            PhoneCommand::Close => PhoneCmd::Close,
        })
    }
}

/// The index of the plug key that carries `accessory` at `connector` on `face`; `Err` holds a notice's text.
fn plug_key(face: &Face, connector: &str, accessory: &str) -> Result<usize, String> {
    if !face.connectors.iter().any(|c| c.id == connector) {
        return Err(format!("This phone has no {connector}"));
    }
    let Some((_, a)) = face.accessory_at(connector, accessory) else {
        return Err(format!("This phone's {connector} does not take a {accessory}"));
    };
    a.key
        .map(usize::from)
        .ok_or_else(|| format!("No key of this phone carries the {accessory}"))
}

/// [`Command::OpenFolder`]'s key for the host's data folder (*Storage…*'s *Open folder*).
pub const DATA_FOLDER: &str = "data:";

/// [`Command::OpenFolder`]'s key for the folder the program came in, where its licence and notices are beside it
/// (*Credits and notices*' *Show the files*, the desktop app's).
pub const PROGRAM_FOLDER: &str = "program:";

/// What a page asks of the core: `{ type: … }` on the wire.
// Deserialize only: pages write commands and the core reads them (`Command::from_json`). The desktop's drop, the one
// command a host writes, has its own envelope (`envelope::drop_json`).
#[allow(
    clippy::large_stack_frames,
    reason = "the derived Debug has a place for every field of every command; only tests and a log print one"
)]
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// The page is up: the core opens its storage and answers [`Event::Ready`], then the key map
    /// ([`Event::Config`], [`Event::Keys`]) and the library ([`Event::Library`]).
    Hello {
        /// The page's protocol: [`PROTOCOL`].
        protocol: u32,
        /// The page runs on macOS (a shortcut's Ctrl is the Command key).
        macos: bool,
        /// Where to keep the phones.
        store: StoreChoice,
        /// Where the host links' WebSockets go: `ngfxe bridge` (`ws://127.0.0.1:8432` by default). Empty: off (a hosted
        /// site: `env.json`'s `links: null`).
        links: String,
        /// How the phone reaches the internet (the page's `env.json`); left out or null: none
        /// ([`ngfxe_app_model::internet::InternetWay::default`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        internet: Option<ngfxe_app_model::internet::InternetWay>,
        /// LLE mode's DSP translator: `false` turns it off and interprets the DSP code alone (diagnostic, the page's
        /// `?xlat=off`). Left out or null: on where the core has one.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        xlat: Option<bool>,
        /// The node's speed switches for its phones and probes, in order (diagnostic: the page's `?mcuxlat=on|off`, the
        /// MCU's translator). Left out or empty: the node as built.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SpeedSwitch>>", optional))]
        speed: Vec<SpeedSwitch>,
        /// The host's log switches turned on, by name ([`ngfxe_app_model::flags::Carrier::Log`], e.g.
        /// [`ngfxe_app_model::flags::TRACE_PORTS`]): the host's log only, never the node's or the session's. Left out
        /// or empty: none. The desktop's core ignores `xlat`, `speed` and `log`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
        log: Vec<String>,
        /// The live camera frames and microphone sound the phones take in kept beside their replay logs, as a
        /// log-taking tool asks (`ngfxe run --log`'s rule): a test entry's alone (the live trial's), never an app's,
        /// since they are personal data. Left out: never. The desktop's core ignores it.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        keep_live_inputs: bool,
    },
    /// List and identify everything again ([`Event::Library`] answers).
    Refresh,
    /// Files taken into storage. Their handles travel beside the message (`files`) in the order of `paths`, each path
    /// relative to what was picked or dropped (`dies/ab12-0100/r3/final.nor`). Every import ends with
    /// [`Event::ImportReport`]; images and folders also bring a new library, and a picture, sound or snapshot an
    /// [`Event::Imported`] each (a snapshot is loaded into the running phone at once).
    Import {
        /// What they are for.
        purpose: ImportFor,
        /// Their relative paths.
        paths: Vec<String>,
    },
    /// Deletes an image and its stored file (storage holds the only copy), or with the key `skin:<id>` an imported skin
    /// (its folder `skins/<id>/`); the library follows.
    Remove {
        /// The row's key, or `skin:<id>`.
        key: String,
    },
    /// Forgets a phone's kept state (its die and clock; snapshots and screenshots stay).
    Reset {
        /// The row's key.
        key: String,
    },
    /// A row's phone folder (an empty key: the running phone's) as a zip ([`Event::Download`]), snapshots and
    /// screenshots included; the core writes what it holds first. No path of this computer goes with it.
    Export {
        /// The row's key, or empty.
        key: String,
        /// *Leave out snapshots and replays*: they keep files the person deleted since.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        without_history: bool,
    },
    /// A flash image saved as a file (*Export flash image…*), its bytes as kept, under `name`: in a browser an
    /// [`Event::Download`], on the desktop where its save dialog says ([`Event::Saved`]). A NAND kept beside the image
    /// (the 6230's) goes out with it, beside it under the same name with its own extension (`RH-12 V 05.50.nand`): in a
    /// browser a second download of the same request just after the first, on the desktop written beside the file. The
    /// files import again like any image's, the NAND picked with its image. With `snapshot`, a phone's flash image as
    /// that snapshot of it holds it, its NAND too.
    ExportImage {
        /// The image's key (as the library lists it); with `snapshot`, the phone's (an empty key: the running phone's).
        key: String,
        /// The file's name proposed (`RH-20 V 04.08.nor`).
        name: String,
        /// The snapshot's file ([`crate::library::SnapshotInfo::file`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        snapshot: Option<String>,
    },
    /// Makes a memory card, which the next [`Command::InsertCard`] puts in; a running phone runs on meanwhile. The desktop's host asks
    /// for the files, the folder or the image. [`Event::MemoryCard`] answers. A browser's page makes its cards itself.
    MakeCard {
        /// What it is made of.
        from: CardFrom,
        /// Its size in megabytes (32, 64 or 128); 0 for one that has its own.
        #[serde(default)]
        mb: u32,
    },
    /// Puts a memory card into the slot of a phone that does not run ([`crate::library::PhoneCard::card_slot`]): the one made last
    /// ([`Command::MakeCard`]; a browser gives its file beside the message, `files`), or the one taken out. The card that was in
    /// becomes the one taken out. [`Event::MemoryCard`] answers, and the library follows.
    InsertCard {
        /// The phone's key.
        key: String,
        /// Where the card comes from.
        from: CardFrom,
        /// The card taken out before may be deleted: the person was asked.
        #[serde(default)]
        replace: bool,
    },
    /// Takes the memory card out of a phone that does not run; it is kept to be put back. [`Event::MemoryCard`] answers.
    TakeOutCard {
        /// The phone's key.
        key: String,
        /// As [`Command::InsertCard`]'s.
        #[serde(default)]
        replace: bool,
    },
    /// A phone's memory card as a raw image, as a card reader makes one (*Save card image…*), under `name`: an
    /// [`Event::Download`], or written where the host's dialog says ([`Event::Saved`]). A running phone's as it is kept.
    SaveCard {
        /// The phone's key (empty: the running phone's).
        key: String,
        /// The file's name proposed.
        name: String,
    },
    /// The host's own dialog for files to put on a memory card ([`Capability::HostDialogs`]): what is picked is kept for the
    /// next [`Command::CardAdd`], a running phone running on meanwhile. [`Event::MemoryCard`] answers (`done`: files were
    /// picked).
    PickCardFiles,
    /// Puts files onto the memory card of a phone that does not run, as a card reader does: those the host's dialog gave
    /// last ([`Command::PickCardFiles`]), or those dropped for it ([`Event::CardFiles`]). A folder that is not there is made,
    /// and a file beside one of its name gets a number: nothing on the card is written over. A running phone is switched
    /// off by the page first ([`PhoneCommand::FinishWriting`]) and on again after, as for [`Command::InsertCard`].
    /// [`Event::MemoryCard`] answers, with where the files went, and the phone's files follow. A browser's page changes the
    /// card itself ([`Command::ReadCard`]).
    CardAdd {
        /// The phone's key.
        key: String,
        /// The card's folder ([`super::PhoneFolder::held`], on the card); null or left out: each file goes into its kind's
        /// own (pictures into `Images`, sounds into `Sounds`, videos into `Videos`, the rest onto the card's top).
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        folder: Option<FolderHeld>,
    },
    /// Makes a folder on the memory card of a phone that does not run, as a card reader does, with nothing in it.
    /// [`Event::MemoryCard`] answers, with the folder's path, and the phone's files follow. A browser's page changes the card
    /// itself ([`Command::ReadCard`]).
    CardFolder {
        /// The phone's key.
        key: String,
        /// The card's folder it goes into ([`super::PhoneFolder::held`], on the card).
        folder: FolderHeld,
        /// Its name.
        name: String,
    },
    /// Deletes files and folders from the memory card of a phone that does not run, as a card reader does, all of them or
    /// none; a running phone's files are deleted over its cable ([`Command::DeleteFiles`]). [`Event::MemoryCard`] answers,
    /// and the phone's files follow. A browser's page changes the card itself ([`Command::ReadCard`]).
    CardDelete {
        /// The phone's key.
        key: String,
        /// The files ([`super::PhoneFile::held`], on the card).
        files: Vec<FileHeld>,
        /// The folders ([`super::PhoneFolder::held`], on the card), each with all there is in it.
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<FolderHeld>>", optional))]
        folders: Vec<FolderHeld>,
    },
    /// The memory card of a phone that does not run, as its file, for a browser's page to change as a card reader does, in a
    /// files worker of its own, and put back ([`Command::WriteCard`]): the page's core links no reader of a card's files.
    /// [`Event::CardRead`] answers, the file beside it.
    ReadCard {
        /// The phone's key.
        key: String,
    },
    /// Puts back the memory card a browser's page changed ([`Command::ReadCard`]): the card's file it gives beside the
    /// message (`files`), written whole where the card in the slot is still the one read. [`Event::MemoryCard`] answers, and
    /// the phone's files follow.
    WriteCard {
        /// The phone's key.
        key: String,
        /// The card read, as [`Event::CardRead`] told it: another one there now is not written over.
        digest: String,
    },
    /// Starts a row's phone with these options (kept as its options and as the last used), from its kept state, its
    /// newest snapshot or a snapshot file. [`Event::Opened`] then [`Event::State`] (running, or refused) answer.
    Open {
        /// The row's key.
        key: String,
        /// Its options.
        options: PhoneOptions,
        /// Where it starts from.
        from: RestartFrom,
        /// The DSP it runs with: the page's choice, never kept in the phone's options; null or left out: the stand-in.
        /// A module without LLE mode refuses `lle` (the page loads the LLE module for it).
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        dsp: Option<DspMode>,
        /// It starts as fast as the host can while it makes no sound, then goes at a phone's own speed; false: at a
        /// phone's own speed from the first. The page's choice for every phone, never kept in the phone's options.
        /// Left out: nobody chose, and the phone's face says which ([`FaceAbilities::starts_fast`]). A start from a
        /// snapshot takes no notice of it.
        ///
        /// [`FaceAbilities::starts_fast`]: crate::face::FaceAbilities::starts_fast
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        fast: Option<bool>,
        /// How the phone was, where this start goes on from it with nobody touching it. Left out: a start from
        /// switched off. A start from a snapshot takes no notice of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        left: Option<PhoneLeft>,
    },
    /// A command for the running phone.
    Phone(PhoneCommand),
    /// A display: the `OffscreenCanvas` travels beside its first message (`canvas`); later ones change how it is drawn.
    /// The core sizes the canvas at the LCD's pixels × `scale` (a monochrome display's: as high as its cells are,
    /// [`crate::glass::FaceGlass::rows`], with its `margin`) and answers [`Event::Display`].
    Display {
        /// Which of the phone's displays, by its index in [`crate::face::Face::displays`]: each has a canvas of its own.
        /// Null or left out: the main one.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        display: Option<u8>,
        /// Canvas pixels per LCD pixel, 1 to 8.
        scale: u32,
        /// Dimmed as the display's light leaves it (down to 40 % unlit); false draws the LCD's pixels as they are, a
        /// monochrome display fully lit.
        dim: bool,
        /// How far a monochrome display's glass goes on round its cells, canvas pixels on every side: the page shows as
        /// much of it as the phone's window leaves. Null or left out: the cells alone; a colour display has none.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        margin: Option<u32>,
        /// A monochrome display's cells flat. Null, left out or false: with what shows in its glass from near, the lines
        /// between the cells, their shadow and the glass's grain ([`crate::glass::GlassDetail`]).
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        plain: Option<bool>,
        /// How strongly those are drawn, percent of the display part's own values
        /// ([`PhoneOptions::lcd_strength`]). Null or left out: 100.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        strength: Option<u32>,
    },
    /// The sound: the audio worklet node's `MessagePort` travels beside the message (`port`); the core posts PCM
    /// there and reads the worklet's counters from it.
    Audio,
    /// Writes a configuration file (`keymap.ini`, the key map as the web reads it). [`Event::Config`] and
    /// [`Event::Keys`] answer, naming any errors; a map with errors is not used.
    WriteConfig {
        /// The file's name (`keymap.ini`).
        name: String,
        /// Its text.
        text: String,
    },
    /// Checks a key map's text without writing or using it (an editor as its text changes). [`Event::KeymapChecked`]
    /// answers at once: it never waits behind a request.
    CheckKeymap {
        /// The text, as `keymap.ini` would hold it.
        text: String,
    },
    /// A measurement: a session run unpaced to a step count, with the image and, when the request names them, the
    /// snapshot and camera picture beside the message. [`Event::Probe`] answers.
    Probe {
        /// What to run.
        request: ProbeRequest,
        /// In slices with a yield between them, as a phone runs (false: all at once).
        sliced: bool,
    },
    /// A stored file's size and SHA-256 ([`Event::Hash`]; tests).
    Hash {
        /// Its path in storage.
        path: String,
    },
    /// An imported skin's picture: read from storage's `skins/<id>/`, held to the manifest's size and SHA-256, and sent
    /// back as [`Event::SkinFile`] with its bytes beside (`blob`). With `draft`, a new picture a draft keeps, from
    /// `skin-drafts/<id>/`. A built-in skin's pictures are beside the page (`skins/<id>/<file>`).
    SkinFile {
        /// The package's id (with `draft`, the draft's).
        id: String,
        /// The picture's file in the package.
        file: String,
        /// A draft's new picture, not an imported skin's.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        draft: bool,
    },
    /// The person's skin library again ([`Event::SkinLibrary`], which also follows every change: an import, a deletion,
    /// a duplicate, a rename, a discarded draft).
    SkinList,
    /// A skin as a `.ngfxe-skin` (`ngfxe-skin`'s zip of it, the same bytes): in a browser an [`Event::Download`]
    /// (`<id>.ngfxe-skin`), on the desktop where its save dialog says ([`Event::Saved`]). An imported skin's files are
    /// read from storage; a built-in skin's come from the page as for [`Command::SkinDuplicate`] (the desktop reads the
    /// copy it embeds), the package as it ships.
    SkinExport {
        /// The package's id.
        package: String,
        /// The built-in skin's files beside the message, by name (empty for an imported skin).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
        paths: Vec<String>,
    },
    /// Copies a skin as one of the person's own under `id` and `title` ([`Event::SkinSaved`]). An imported skin's files
    /// are read from storage; a built-in skin's come from the page, their handles beside the message (`files`) in the
    /// order of `paths`, each picture held to the built-in manifest's size and SHA-256. An id an imported skin may not
    /// take is refused; one of the person's own is replaced only with `replace`.
    SkinDuplicate {
        /// The package copied.
        from: String,
        /// The copy's id.
        id: String,
        /// The copy's title.
        title: String,
        /// The built-in skin's files beside the message, by name (empty for an imported skin).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
        paths: Vec<String>,
        /// One of the person's packages with the id `id` is replaced.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        replace: bool,
    },
    /// Changes an imported skin's title, keeping its id and files ([`Event::SkinSaved`]).
    SkinRename {
        /// The package's id.
        package: String,
        /// Its new title.
        title: String,
    },
    /// A skin draft's operation, by its id (the package's, or that of a copy not saved yet); [`Event::SkinLibrary`]
    /// follows each change:
    /// - `discard`: deletes its folder;
    /// - `keep`: writes the draft whole, replacing the previous one, timed by the core ([`Event::SkinDraftKept`]):
    ///   `package` (the package it edits), the document `manifest` (the manifest's JSON as the editor holds it,
    ///   unchecked), the editor's block `editor` (JSON, stored as given, never read), new pictures with their bytes
    ///   (`files`) and copies (`copies`, each a new name for a file the package or `files` has). Refused, with nothing
    ///   written: no `package` or `manifest`, a document that is not a JSON object, a block that is not JSON, a
    ///   built-in package's id (edited as a copy), a picture name a draft may not use, bytes that are not base64, or a
    ///   storage failure;
    /// - `read`: reads the draft back ([`Event::SkinDraftRead`]), its pictures each by [`Command::SkinFile`] with
    ///   `draft`. Refused: no such draft, or a record that does not read.
    SkinDraft {
        /// What is done.
        op: SkinDraftOp,
        /// The draft's id.
        id: String,
        /// `keep`: the package the draft edits (a copy's: the package it is copied from).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        package: Option<String>,
        /// `keep`: the document, its manifest's JSON text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        manifest: Option<String>,
        /// `keep`: the editor's own block, JSON text.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        editor: Option<String>,
        /// `keep`: the new pictures, each with its bytes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinFileBytes>>", optional))]
        files: Vec<SkinFileBytes>,
        /// `keep`: the copies, each a new name for a file the package or `files` has.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinFileCopy>>", optional))]
        copies: Vec<SkinFileCopy>,
    },
    /// Opens a skin for the editor ([`Event::SkinDoc`]): a built-in one from the core's copy, else an imported one; its
    /// manifest in canonical text (the core is the only reader of an imported package) and the files a frontend loads.
    /// Refused: no package of that id.
    SkinOpen {
        /// The package's id.
        package: String,
    },
    /// Saves an imported skin with the manifest an editor kept ([`Event::SkinSaved`], its new version). The version
    /// goes up by one; the files are the package's, plus the new and replaced ones it brings (`files`) and the copies
    /// it makes (`copies`), minus any the manifest no longer names. Checked whole, then written in place of the
    /// package; its draft is deleted and the library follows. Refused, with nothing written: a built-in package (saved
    /// as a copy), a version other than the installed one (saved since it was opened), a file the manifest names that
    /// neither the package nor the save holds, a file brought that the manifest does not name, a name brought twice, a
    /// copy of a missing file, bytes that are not base64, a check error.
    SkinSave {
        /// The package's id.
        package: String,
        /// The manifest's text (`skin.json`), of the version the editor opened.
        manifest: String,
        /// The files it brings: each a new picture, or one replacing the package's file of that name, with its bytes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinFileBytes>>", optional))]
        files: Vec<SkinFileBytes>,
        /// The files it makes, byte for byte, from a file the package has (or one `files` brings): each under its own
        /// name, replacing the package's file of that name if any.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinFileCopy>>", optional))]
        copies: Vec<SkinFileCopy>,
    },
    /// Saves a skin as a copy with the manifest an editor kept ([`Event::SkinSaved`], the copy's id and version), under
    /// the manifest's id and title. Its pictures are the package `from`'s: an imported one's from storage, a built-in
    /// one's from the page (handles beside the message in the order of `paths`, each held to the built-in manifest's
    /// size and SHA-256); plus the new and replaced ones it brings (`files`) and the copies it makes (`copies`), minus
    /// any the manifest does not name. A built-in picture keeps the credit and terms its publisher gave. Checked whole,
    /// then written. Refused, with nothing written: the id it is copied from, an id the person's packages may not take,
    /// one of the person's own without `replace`, a file the manifest names that neither holds, a file brought that the
    /// manifest does not name, a name brought twice, a copy of a missing file, bytes that are not base64, a built-in
    /// picture's terms changed, a check error.
    SkinSaveCopy {
        /// The package copied.
        from: String,
        /// The copy's manifest's text (`skin.json`): its id and title the copy's.
        manifest: String,
        /// The built-in package's files beside the message, by name (empty for an imported package).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<String>>", optional))]
        paths: Vec<String>,
        /// One of the person's packages with the copy's id is replaced.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        replace: bool,
        /// The files it brings: each a new picture, or one replacing the package's file of that name, with its bytes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinFileBytes>>", optional))]
        files: Vec<SkinFileBytes>,
        /// The files it makes, byte for byte, from a file the package has (or one `files` brings): each under its own
        /// name, replacing the package's file of that name if any.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinFileCopy>>", optional))]
        copies: Vec<SkinFileCopy>,
    },
    /// Makes a new skin of the person's own from a manifest a page made and the pictures it names
    /// ([`Event::SkinSaved`], its id and version): under the manifest's id and title, its files exactly those it
    /// brings, checked whole, then written. Refused, with nothing written: an id the person's packages may not take (a
    /// built-in skin's), one of the person's own, a file the manifest names that it does not bring, a file brought
    /// that the manifest does not name, a built-in picture's terms changed, a check error.
    SkinNew {
        /// The new skin's manifest's text (`skin.json`).
        manifest: String,
        /// The pictures it names, each with its bytes.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinFileBytes>>", optional))]
        files: Vec<SkinFileBytes>,
    },
    /// Checks a skin's manifest as an editor keeps it, without writing or using it ([`Event::SkinChecked`]): the
    /// format's reader and check, each look fitted to every registered board the package names, and each picture view's
    /// rows against the face of `board`, else of the running phone's board if the package names it, else of the first
    /// registered board it names. Answered at once: it never waits behind a request.
    SkinCheck {
        /// The manifest's text (`skin.json`).
        manifest: String,
        /// The board whose face the rows are of (its id).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        board: Option<String>,
    },
    /// Imports outlines from an SVG drawing into one view of a manifest as an editor keeps it
    /// ([`Event::SkinSvgImported`]). Shapes named by the face's names (`key-5`, `cap-up_down`, `screen-main`,
    /// `light-torch`, `move-open`, `hole-1`) become the view's outlines; only the named items change. The names are
    /// those of `board`'s face, chosen as [`Command::SkinCheck`] chooses it. Neither written nor used: the editor takes
    /// the answered manifest as one step. Refused: a manifest that does not read, a view it lacks, a drawing that does
    /// not read or whose units are not the picture's pixels, no board the package names. Answered at once.
    SkinImportSvg {
        /// The manifest's text (`skin.json`).
        manifest: String,
        /// The view: `<look>/<side>`, or `<look>/<side>@<pose>` on a phone of several poses.
        view: String,
        /// The drawing's text.
        svg: String,
        /// The view's picture's size in pixels, `[width, height]`: the drawing's units are held to it.
        size: [u16; 2],
        /// The board whose face the names are of (its id).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        board: Option<String>,
    },
    /// Exports one view's outlines of a manifest as an editor keeps it as an SVG drawing ([`Event::SkinSvgExported`]):
    /// sized to the picture, each item a shape named as the import reads it, rounded corners as arcs, no picture.
    /// Refused: a manifest that does not read, a view it lacks. Answered at once.
    SkinExportSvg {
        /// The manifest's text (`skin.json`).
        manifest: String,
        /// The view: `<look>/<side>`, or `<look>/<side>@<pose>`.
        view: String,
        /// The view's picture's size in pixels, `[width, height]`.
        size: [u16; 2],
    },
    /// A row's options changed while its phone runs (the window's look): kept as its options (`options.toml`) and as
    /// the last used.
    Remember {
        /// The row's key.
        key: String,
        /// Its options now.
        options: PhoneOptions,
    },
    /// Attaches a live camera by name (the page's `getUserMedia` stream, whose frames it sends when the core asks:
    /// [`Event::NeedFrame`]), or detaches it (null): the phone's camera sees its options' scene again. The core keeps
    /// it across phones: one started later sees it from its first frame. Applied at once.
    LiveCamera {
        /// The camera's name (its track's label), or null: detached.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        name: Option<String>,
    },
    /// A frame of the live camera: `width × height` RGBA pixels, a byte per channel, rows without padding, beside the
    /// message (`pixels`, a transferred `ArrayBuffer`). Applied at once, never queued behind a request; a frame for no
    /// attached camera is dropped.
    CameraFrame {
        /// Pixels across.
        width: u32,
        /// Pixels down.
        height: u32,
    },
    /// The text the running phone's camera sees on its test card while no live camera is attached: while the page asks
    /// the host for its camera ([`crate::status::PhoneStatus::camera_in_use`]) or the host refuses it. Drawn large at
    /// the sensor's size and put in front of the lens like a live frame (logged as what the camera saw). No lines: the
    /// phone's own scene again. A live camera attached later replaces the card, which comes back when it is detached.
    /// Applied at once; a phone without a camera ignores it.
    CameraCard {
        /// The lines, the first a title (a few short words each, drawn in capitals).
        lines: Vec<String>,
    },
    /// What the running phone's camera sees from now on when no live camera is attached and no card is shown:
    /// `pattern`, the camera's moving test card; `file`, the picture at `path` in storage (the options' `camera_file`),
    /// decoded as at start. Logged as what the camera saw (the replay log keeps it). A phone without a camera ignores
    /// it; a picture that does not read is reported in a notice and the scene stays.
    CameraSource {
        /// `pattern` or `file`.
        scene: String,
        /// The picture's path in storage, with `file`; empty otherwise.
        #[serde(default)]
        path: String,
    },
    /// Watches the running phone's use of its camera and microphone from now on (`on`), or stops: reported in its
    /// status ([`crate::status::PhoneStatus::camera_in_use`], [`crate::status::PhoneStatus::mic_in_use`]) so the page
    /// can ask for a source when the phone uses it, as a start does for one in the options. Applied at once.
    WatchUses {
        /// Watched.
        on: bool,
    },
    /// Turns previews of the running phone's camera view on (`on`: [`Event::CameraPreview`], twice a second at most) or
    /// off. A phone without a camera sends none.
    PreviewCamera {
        /// Wanted.
        on: bool,
    },
    /// Attaches a live microphone by name, or detaches it (null): the phone hears its options' sound (a WAV file, or
    /// silence) again. Its worklet node's `MessagePort` travels beside the message (`port`); the worklet posts its
    /// sound there as ngfxe-emu-proto's PCM messages (a 16-byte header: the tag `0x11`, the channels, the rate, the
    /// first sample's index; then signed 16-bit little-endian samples). Applied at once.
    LiveMic {
        /// The microphone's name (its track's label), or null: detached.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        name: Option<String>,
    },
    /// The pre-built images' offer: the manifest at `server` (an absolute `http(s)://` URL of the images' folder or its
    /// `manifest.json`; `@ngfxe/core` resolves the page's own `images/`) read, checked, and listed with what storage
    /// holds of each image. [`Event::ImageOffer`] answers; a failure is its `error`. This and the next two are answered
    /// by `@ngfxe/core`'s worker script, before the core's module (which answers [`Event::Error`] when started without
    /// that script).
    ///
    /// A host that keeps the server itself ([`Capability::ImageServer`]) lists its own for an empty `server` and keeps
    /// another as its own from now on (unless its environment names one: the offer's `fixed`). It also keeps whether
    /// images are on (`enabled`: off, it asks nothing and the offer says so) and whether the list's banner was closed
    /// (`banner`: `false` closes it for good); a field left out keeps its value. `enabled` is for ngfxe's own registry;
    /// a host that lists several registries (the offer's `registries`) also takes one change to that list (`change`:
    /// added, removed, turned on or off, moved), and adds a `server` it does not list. On the wire it is `catalog`, the
    /// word pages send.
    #[serde(rename = "catalog")]
    ImageOffer {
        /// The server.
        server: String,
        /// The pre-built images on or off (a host that keeps the server itself); left out: unchanged.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        enabled: Option<bool>,
        /// The banner offering to turn the registry on (a host that keeps the server itself): `false` closes it for
        /// good; left out: unchanged.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        banner: Option<bool>,
        /// One change of the host's list of registries (a host that lists several); left out: none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        change: Option<RegistryChange>,
    },
    /// Fetches an image of the last offer into storage's die cache (`dies/<build>/r<N>/`): downloaded into
    /// `dies/.partial/` (a partial file resumed), checked (SHA-256), inflated, checked, its factory stamp checked, then
    /// installed through [`Command::Import`] like a dropped die cache. [`Event::Image`] reports progress and the end;
    /// the library follows an install.
    FetchImage {
        /// The image's id.
        id: String,
        /// Replaces another die of its build in storage (without it, such an image is refused).
        replace: bool,
    },
    /// Cancels an image's download ([`Event::Image`] says `cancelled`); the partial file stays for the next download to
    /// resume.
    CancelImage {
        /// The image's id.
        id: String,
    },
    /// Installs content on the running phone as a PC does over the phone's cable
    /// (`docs/architecture/apps.md#content-install`): a Java app (a JAR, with or without its JAD), a picture, a tone, a
    /// card. The bytes travel beside the message (`files`) in the order of `names`; each is checked against the running
    /// build's content caps, queued, and sent one at a time by the browser's virtual PC over the phone's link, where
    /// the firmware receives, checks and files it. [`Event::Content`] reports the queue. This and the next are answered
    /// by `@ngfxe/core`'s worker script (its content layer, which loads the PC's module the first time), before the
    /// core's module, which answers [`Event::Error`] when started without that script.
    Install {
        /// The files' names (a JAD and its JAR go together: `Game.jad`, `Game.jar`).
        names: Vec<String>,
        /// The folder of the phone's they were put into, where the person chose one: a picture or a sound goes there,
        /// over the cable; anything else where the phone keeps its kind.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        folder: Option<FolderHeld>,
    },
    /// A change to the install queue: another route for an item, an item resent or removed, the finished ones cleared
    /// ([`Event::Content`] answers).
    Content {
        /// What.
        cmd: QueueCmd,
    },
    /// Files the running phone sent ([`Event::Received`], which answers), let go; one that is coming stays.
    ClearReceived {
        /// Their ids.
        ids: Vec<String>,
    },
    /// The wireless headset beside the running phone, one with Bluetooth ([`Face::bluetooth`]): it comes near or goes, or
    /// its button is pressed ([`Event::Headset`] answers). A phone just opened has none near: the page says so again as
    /// each opens, by the phone's options.
    Headset {
        /// What.
        cmd: HeadsetCmd,
    },
    /// The host's own file dialog ([`Capability::HostDialogs`]): what is picked is taken in by path as [`PickFor`] says
    /// and ends as the page's picker does: images and folders with [`Event::ImportReport`] and the library, a picture
    /// or a WAV with [`Event::Imported`], a snapshot loaded into the running phone, content on the install queue
    /// ([`Event::Content`]), a skin with [`Event::ImportReport`] and the library. A cancelled dialog answers nothing.
    Pick {
        /// What for.
        what: PickFor,
        /// With [`PickFor::Content`], the folder of the phone's they go into ([`Command::Install`]).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        folder: Option<FolderHeld>,
    },
    /// Files and folders dropped onto the host's window, by path ([`Capability::HostDialogs`]: sent by the desktop's
    /// shell, never by a page). Each goes by what it holds, as a page's drop does: a skin (a `.ngfxe-skin`, or a folder
    /// with its `skin.json`) is imported, content is installed on the running phone, anything else goes to the list of
    /// phones.
    Drop {
        /// Their paths, as the host's window was given them.
        paths: Vec<String>,
    },
    /// Where content dropped onto the host's window goes from now on ([`Command::Drop`]), as the page shows a folder of the
    /// phone's or no longer does, and as a phone starts that takes its content by its memory card.
    DropInto {
        /// The folder; none: where the phone keeps its kind.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        folder: Option<FolderHeld>,
        /// Everything dropped but a skin goes onto the running phone's memory card ([`Event::CardFiles`]).
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        card: bool,
    },
    /// Opens a row's phone folder (an empty key: the running phone's), or the host's data folder ([`DATA_FOLDER`]), in
    /// the system's file manager ([`Capability::HostFiles`]).
    OpenFolder {
        /// The row's key, empty, or [`DATA_FOLDER`].
        key: String,
    },
    /// A sound the running phone kept whole (*Captured sounds*' Save), copied from its folder to where the host's save
    /// dialog says, the Downloads folder and the sound's own name proposed ([`Capability::HostDialogs`]):
    /// [`Event::Saved`], else [`Event::Failed`]. A browser's page keeps its own download.
    SaveSound {
        /// The sound's file name (`sound-lle-…wav`).
        name: String,
    },
    /// A text file the page made (*Export outlines as SVG…*'s drawing), written where the host's save dialog says, the
    /// Downloads folder and `name` proposed ([`Capability::HostDialogs`]): [`Event::Saved`], else [`Event::Failed`]. A
    /// browser's page keeps its own download.
    SaveText {
        /// The file's name proposed.
        name: String,
        /// Its text.
        text: String,
    },
    /// The host's cameras and microphones listed ([`Capability::HostCapture`]): [`Event::Devices`] answers.
    Devices,
    /// What the host keeps, by kind (*Storage…*): [`Event::Storage`] answers.
    Storage,
    /// Removes what no phone uses (downloads stopped part way, temporaries, empty folders, a phone folder left
    /// without a phone or an image); [`Event::Storage`] answers.
    RemoveLeftovers,
    /// Deletes everything the core keeps (every phone, flash image, skin and setting): the browser's storage of the
    /// core, the desktop's data folders. Refused while a phone runs. [`Event::Storage`] answers.
    ClearData,
    /// Clears the start-up cache (*Storage…*'s row: the translators' stores, `xlat/`, and the DSP programs'
    /// translator profiles, `dsp-xlat/`): nothing of the person's, each phone's next start only slower. A phone running
    /// runs on and writes its own again, at its next quiet minute and as it stops. [`Event::Storage`] answers.
    ClearCache,
    /// The DSP the page's phones run with from now on (the launcher's choice), kept by a host that keeps it
    /// ([`Capability::HostDsp`]: the desktop's `dsp.toml`); other hosts ignore it.
    Dsp {
        /// The choice.
        dsp: DspMode,
    },
    /// How long the sound is queued before it plays when it starts after a silence: 0 (off), 400, 800, 1,500 or 2,000
    /// ms. A host that plays the sound itself ([`Capability::HostAudio`]: the desktop's `audio.toml`) keeps it and
    /// applies it to its output; other hosts' outputs ignore it (a page keeps its own and tells its worklet). Every
    /// core gives it to the driver's model of the ring.
    AudioQueue {
        /// The milliseconds.
        ms: u32,
        /// What a key leaves queued of a held cushion, milliseconds; null or left out: the target
        /// ([`super::sound_ring::KEY_FLOOR_MS`], the key's sound at once). A run's own setting (the timing legs').
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        floor_ms: Option<u32>,
        /// Adaptive (`true`): the sound at once, in step with the picture, while the machine keeps up; the first run
        /// dry, trim or stall arms the queue, `ms` long ([`super::sound_ring::ADAPTIVE_ARMED_MS`] the app's), and it
        /// goes again once the machine keeps up. Null or left out: the queue as set, from the first sound.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        adaptive: Option<bool>,
    },
    /// The page went offline or online, or was shown again (`online` as it is): the web core's requests to the site's
    /// gateway fail at once while offline and retry at once when back ([`Event::Gateway`]). A core that reaches no
    /// gateway ignores it.
    Online {
        /// The page is online (`navigator.onLine`).
        online: bool,
    },
    /// Makes a new phone from a firmware image: its folder (`phones/<slug>/`, the slug from its name), its record
    /// (`phone.toml`: the name, made unique among the phones', the DSP, the image) and its options (`options.toml`). It
    /// has no memory yet and starts from its image. [`Event::Made`] answers with its key, after the library that lists
    /// it; a refusal is a notice.
    MakePhone {
        /// The firmware image's key ([`crate::library::ImageCard::key`]).
        image: String,
        /// Its name.
        name: String,
        /// Its options.
        options: PhoneOptions,
        /// The DSP it runs with.
        dsp: DspMode,
    },
    /// A phone's record changed: its name and DSP (null: unchanged); the library follows.
    EditPhone {
        /// The phone's key.
        key: String,
        /// Its new name.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        name: Option<String>,
        /// Its new DSP.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        dsp: Option<DspMode>,
    },
    /// Duplicates a phone: its memory, clock, options and snapshots copied into a new folder under a new name (not its
    /// logs, replays or screenshots). [`Event::Made`] answers with the copy's key.
    ///
    /// With one of the phone's snapshots, the copy has the memory in that snapshot in place of the phone's own (its
    /// flash and, where the snapshot has it, its memory card), its options, clock and SIM card, and no snapshots: what a
    /// snapshot another version of ngfxe took still gives. The copy keeps its memory, whatever the phone's options say.
    CopyPhone {
        /// The phone's key.
        key: String,
        /// The copy's name.
        name: String,
        /// The snapshot's file ([`crate::library::SnapshotInfo::file`]); none: the phone's own memory.
        #[cfg_attr(feature = "ts", ts(optional = nullable))]
        snapshot: Option<String>,
    },
    /// A phone's snapshots listed ([`Event::Snapshots`]); an empty key, the running phone's.
    Snapshots {
        /// The phone's key, or empty.
        key: String,
    },
    /// Names or renames a snapshot (the name is kept beside its file); [`Event::Snapshots`] follows.
    NameSnapshot {
        /// The phone's key, or empty for the running phone's.
        key: String,
        /// The snapshot's file ([`crate::library::SnapshotInfo::file`]).
        file: String,
        /// Its name; empty: none.
        name: String,
    },
    /// Deletes a snapshot and its name; [`Event::Snapshots`] follows.
    RemoveSnapshot {
        /// The phone's key, or empty for the running phone's.
        key: String,
        /// The snapshot's file.
        file: String,
    },
    /// The firmware this ngfxe runs and builds ([`Event::Firmware`]): answered in a browser by `@ngfxe/core`'s worker
    /// script (the table `cargo xtask gen ts` writes), on the desktop by the factory itself.
    Firmware,
    /// Identifies files offered for a build ([`Event::FirmwareFiles`]; [`Capability::BuildImages`]): in a browser their
    /// handles travel beside (`files`) in the order of `paths`, the names; natively `paths` are the host's paths.
    FirmwareFiles {
        /// Their names or paths.
        paths: Vec<String>,
    },
    /// Builds a firmware image from files identified before ([`Command::FirmwareFiles`]) into the die cache, where the
    /// factory makes its dies. [`Event::Build`] reports its stages and end; the library follows.
    BuildImage {
        /// The factory's build ([`crate::support::BuildSupport::build`]).
        build: String,
        /// The package's files, as [`Command::FirmwareFiles`] named them.
        paths: Vec<String>,
        /// The variant to build, by its slug ([`crate::support::VariantOffer::slug`]); left out: the product's
        /// reference variant, the one the emulator's tests run.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        variant: Option<String>,
    },
    /// The variants a build of the files given offers ([`Event::FirmwareVariants`]): the package's table, or the packs
    /// among loose files.
    FirmwareVariants {
        /// The factory's build.
        build: String,
        /// The package's files, as [`Command::FirmwareFiles`] named them.
        paths: Vec<String>,
    },
    /// Cancels a build ([`Event::Build`] says `cancelled`).
    CancelBuild {
        /// The factory's build.
        build: String,
    },
    /// The page shows these files for a build no more. A host whose picker copied them deletes its copies once no build
    /// reads them; a person's own files stay. Nothing answers.
    LetGoFirmware {
        /// The files, as [`Event::FirmwareFiles`] named them.
        paths: Vec<String>,
    },
    /// Opens a phone's files (*Phone content*; [`Capability::PhoneFiles`]): an empty key, the running phone's, which is
    /// kept at once and then followed, its files sent again whenever a keep changed them; another key, a phone that
    /// does not run here, as it was last kept. [`Event::Files`] answers, first as being read, until
    /// [`Command::CloseFiles`]. Asked again, it answers again.
    OpenFiles {
        /// The phone's key, or empty.
        key: String,
    },
    /// Reads a phone's files again now (*Refresh*): the running phone is kept first, at most once every few seconds.
    /// [`Event::Files`] answers.
    RefreshFiles {
        /// The phone's key, or empty.
        key: String,
    },
    /// Closes a phone's files: nothing more is read for them.
    CloseFiles {
        /// The phone's key, or empty.
        key: String,
    },
    /// A file's bytes, for a thumbnail or a preview ([`Event::FileBytes`], its bytes beside). Its files must be open.
    FileBytes {
        /// The phone's key, or empty.
        key: String,
        /// The file's id ([`super::FileView::id`]).
        id: String,
        /// At most this many of its first bytes; left out: the whole file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        max: Option<u32>,
        /// Its picture instead, decoded by the host (an animated GIF's frames, a wireless bitmap): the bytes
        /// `ngfxe_media_image`'s `Picture::pack` gives; refused with one of its words (`kind`, `too-large`, `damaged`). A
        /// browser's page has a decoder of its own for them.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        picture: bool,
    },
    /// Saves files of a phone ([`Event::FilesSaved`] answers, [`Event::FilesSaving`] on the way). In a browser one file
    /// is one download, several are one zip. On the desktop the host asks first: where one file goes, or into which
    /// folder several go, remembered for the phone. Nothing is ever overwritten: a name already there gets a number. A
    /// file the phone is writing is waited for, and left out with the reason if it never settles.
    SaveFiles {
        /// The phone's key, or empty.
        key: String,
        /// The files' ids, in the order shown: files, multimedia messages and their parts; or files the running phone
        /// sent ([`Event::Received`]), with no key and nothing else beside them.
        ids: Vec<String>,
        /// A list or some messages of its personal data beside them, as the page was given them
        /// ([`Event::PersonalFound`]), in the forms address books, calendars and browsers open. Contacts beside messages or
        /// calls are there for the names alone.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        personal: Option<Box<PersonalData>>,
    },
    /// *Export all content…*: a phone's files of the kinds given, by the phone's folders, with a README
    /// ([`Event::FilesSaved`] answers, [`Event::FilesSaving`] on the way). In a browser one zip; on the desktop a new
    /// folder in the one the person picks, or a zip there. A phone whose files are not open is read for it.
    ExportFiles {
        /// The phone's key, or empty.
        key: String,
        /// The kinds.
        groups: Vec<FileGroup>,
        /// The files that came with the phone too (*Include pre-built content*).
        prebuilt: bool,
        /// The phone's drives whole, the system's files too, each under its letter, where its listing has them
        /// ([`crate::protocol::FilesView::drives`]).
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        drives: bool,
        /// A zip where the host would write a folder.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        zip: bool,
        /// Its contacts, messages, calendar and calls, as the page was given them ([`Event::PersonalFound`]): written
        /// beside the files in the forms address books, calendars and browsers open. The page leaves out what the person
        /// did not choose.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        personal: Option<Box<PersonalData>>,
    },
    /// Reads lists of the running phone's personal data over its cable, as a PC does, one after another and between the
    /// install queue's items: [`Event::Personal`] says how far each is and [`Event::PersonalFound`] carries it once it is
    /// read. Nothing on the phone changes; a text not opened yet stays so. The host keeps none of it.
    ReadPersonal {
        /// The lists, in the order they are read.
        lists: Vec<PersonalList>,
    },
    /// Stops the reads of personal data that wait or are under way ([`Event::Personal`] answers).
    StopPersonal,
    /// Deletes files of the running phone, asked over its cable as a PC does, between the install queue's items:
    /// [`Event::FilesDeleted`] answers, [`Event::FilesDeleting`] on the way. Each is compared with what was listed first,
    /// and another file in its place is left alone. A Java app goes with its folder and all that is in it, and one that was
    /// begun is finished before a stop. The page has asked the person. One delete at a time.
    DeleteFiles {
        /// The files ([`super::PhoneFile::held`]) and the apps ([`super::PhoneApp::held`]).
        files: Vec<FileHeld>,
        /// Folders ([`super::PhoneFolder::held`]) of a phone that shows its drives over a link: each, with every folder in
        /// it named too and every file in them in `files`. A folder that holds anything else by now is left whole.
        #[serde(default)]
        #[cfg_attr(feature = "ts", ts(as = "Option<Vec<FolderHeld>>", optional))]
        folders: Vec<FolderHeld>,
    },
    /// Makes a folder on the running phone, of a phone that shows its drives over a link, as a PC does.
    /// [`Event::FolderMade`] answers.
    MakeFolder {
        /// The folder it goes into ([`super::PhoneFolder::held`]).
        folder: FolderHeld,
        /// Its name.
        name: String,
    },
    /// Stops the delete that waits or is under way ([`Event::FilesDeleted`] says so).
    StopDelete,
    /// Synchronises the running phone's contacts and calendar with what its operator's Sync service keeps, over a cable,
    /// infrared or Bluetooth, as a PC does ([`crate::face::Face::sync_way`]): [`Event::PcSync`] says how it goes,
    /// [`Event::Sync`] what changed. One at a time.
    Synchronise {
        /// The person agreed to the restart the phone needs first (`PcSync`'s `needs_restart`): it gets what it lacks and
        /// switches itself off. The page switches it on, and asks again without this.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        restart: bool,
        /// The phone's own Sync program is to synchronise, over the network (a face whose `sync` is `sent_alone`): the phone
        /// is only made ready for the settings. `PcSync`'s `ready` says that it is, and the page then asks for them.
        #[serde(default, skip_serializing_if = "core::ops::Not::not")]
        #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
        air: bool,
        /// The link, one of [`crate::face::Face::sync_way`]'s and [`crate::face::Face::sync_also`]'s; none: the first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        over: Option<Via>,
    },
    /// Stops the synchronisation that waits or is under way ([`Event::PcSync`] answers). Nothing is lost or doubled: the
    /// next one compares everything.
    StopSynchronise,
    /// Stops the save or export of a phone's files under way ([`Event::FilesSaved`] says it was cancelled).
    CancelFiles {
        /// The phone's key, or empty.
        key: String,
    },
    /// Closes the host's window (the desktop's): the page's answer to [`Event::CloseAsked`] once the person has stopped
    /// the phone, or at once when none runs. A phone still running is closed first, as `close` does. A core whose host
    /// has no window (a browser page) answers with an error.
    CloseWindow,
    /// Holds the host window's close while the page finishes what a close would lose (a skin draft still to be kept),
    /// or releases it. While held, a close asks the page ([`Event::CloseAsked`]) even with no phone running, and the
    /// page sends [`Command::CloseWindow`] when done. A core whose host has no window (a browser page, which holds its
    /// own leaving) answers with an error.
    HoldClose {
        /// Held, or released.
        hold: bool,
    },
}

impl Command {
    /// A command from its JSON: [`Command::from_value`]'s reading, serde's derive rule written by hand.
    ///
    /// # Errors
    /// The JSON's, in serde's words; a command it does not make, in [`Command::from_value`]'s.
    pub fn from_json(text: &str) -> Result<Command, JsonError> {
        let v: serde_json::Value = serde_json::from_str(text).map_err(|e| JsonError(e.to_string()))?;
        Command::from_value(&v)
    }
}

/// The octets of `files` under their names, `max` altogether, or why not.
fn taken(files: &[MailFile], max: usize) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut taken = Vec::with_capacity(files.len());
    let mut octets = 0;
    for f in files {
        let (_, data) = ngfxe_app_model::data_url::decode(&f.data_url, "file", max)?;
        octets += data.len();
        if octets > max {
            return Err(ngfxe_app_model::data_url::larger("file", max));
        }
        taken.push((f.name.clone(), data));
    }
    Ok(taken)
}
