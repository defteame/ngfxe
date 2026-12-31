// SPDX-License-Identifier: MPL-2.0

//! A phone's options as the launcher offers them (the operator network, the internet beyond it, the SIM, the battery,
//! the camera, the microphone, sound, the screen's scale, the host links, whether the memory is kept, the look) and the
//! session options each becomes: the choices fill [`SessionOptions`] fields as the command line spells them. The look
//! ([`Look`]) concerns the window only.
//!
//! A phone folder's `options.toml` holds one key per option and nothing derived. A missing key keeps the starting value
//! ([`PhoneOptions::default`] or the launcher's last-used options), except where [`PhoneOptions::from_toml`] says
//! otherwise; unknown keys are ignored.
//!
//! An emulated operator network is a GSM cell with GPRS and the operator's own services (its pages, MMS centre,
//! settings over the air, push-to-talk), all inside the machine; [`PhoneOptions::internet_host`] (*Enable internet*)
//! adds the internet beyond the operator.

#![cfg_attr(
    feature = "ts",
    allow(
        clippy::large_stack_frames,
        reason = "ts-rs's derive builds a large type's declaration in one frame (PhoneOptions, 24-28 KiB); the \
                  feature is the generator's alone"
    )
)]

use std::collections::BTreeMap;

use ngfxe_emu_proto::options::{FarSpeech, NetTime, PdchCoding, PdchSlots, SessionOptions, SpeechCodec};
use serde::{Deserialize, Serialize};

/// The largest scale of the screen ([`PhoneOptions::scale`]) and of a screenshot, in screen pixels per phone pixel; the
/// page's layout (`src/emulator/apps/ngfxe-app-ui/src/model/skin/layout.ts`) reads it as the generated `MAX_SCALE`.
pub const MAX_SCALE: u32 = 8;

/// How many of LLE mode's whole sounds a new phone keeps ([`PhoneOptions::sounds_kept`]).
pub const SOUNDS_KEPT: u32 = 20;
/// The fewest it may keep.
pub const SOUNDS_KEPT_MIN: u32 = 5;
/// The most.
pub const SOUNDS_KEPT_MAX: u32 = 100;

/// *Realistic LCD*'s strength as it starts, percent: the display part's own values ([`PhoneOptions::lcd_strength`]).
pub const LCD_STRENGTH: u32 = 100;
/// The least it may be: the grid, the shadow and the grain are faint, but there.
pub const LCD_STRENGTH_MIN: u32 = 25;
/// The most: the grid and the shadow are twice as strong as the part's own.
pub const LCD_STRENGTH_MAX: u32 = 200;
/// The steps it goes in.
pub const LCD_STRENGTH_STEP: u32 = 25;
/// The strength from which the grain stays as it is: there it is about 8 %, as strong as photographs of such displays
/// show it. Stronger, it is the one thing of the three that no longer looks like a real display, but coarse.
pub const LCD_GRAIN_MAX: u32 = 150;

/// Which SIM.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum SimChoice {
    /// The built-in test SIM, no PIN asked for (`--sim full`, the default).
    #[default]
    Test,
    /// The test SIM with a PIN (`--sim full:NNNN`).
    Pin,
    /// An empty holder (`--sim none`).
    None,
}

/// The battery.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum BatteryChoice {
    /// Full: VBAT pinned at the board's reading.
    #[default]
    Pinned,
    /// A Li-ion cell at `battery_percent` (`--battery N`).
    Cell,
}

/// What the camera sees.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum CameraChoice {
    /// The host's camera, requested when the phone starts using its camera (its viewfinder, a still) and released a few
    /// seconds after it stops (default). Until access is allowed, the phone sees the test card with a message. The
    /// session opens as with the test card (no `--camera` flag).
    #[default]
    Ask,
    /// The built-in moving test card.
    Pattern,
    /// The module off the board (`--camera none`).
    None,
    /// A picture (`--camera FILE`).
    File,
    /// The host's camera, live (`--camera live`); which camera is the host's choice, never kept in a phone folder.
    Live,
}

/// What the operator's gateway does with a page: *Convert pages to be viewable on the phone*, On (adapted) or Off (as
/// served).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ContentChoice {
    /// On (the session's default, `--net content=adapted`): HTML rebuilt as markup the phone's browser reads, long
    /// pages split, pictures converted and shrunk to the screen.
    #[default]
    Adapted,
    /// Off (`--net content=served`): a page's body and content type as its site served them; the gateway does only what
    /// a gateway of the phone's day did (the WAP protocol itself).
    Served,
}

/// How a phone's buzzer sounds (*Buzzer sound*); a phone without one plays the same either way.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum BuzzerChoice {
    /// As behind the phone's case, the notes themselves clearly there.
    Softer,
    /// As makers' data sheets draw such a buzzer on its own: thinner, loudest round its resonance (the default).
    #[default]
    Brighter,
}

/// How the window shows the phone (`docs/architecture/apps.md#phone-skins`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum Look {
    /// A picture look (saved as `photo`); the default where the phone has one.
    #[default]
    Photo,
    /// A generic look, drawn from the face (saved as `drawn`).
    Drawn,
}

/// A phone's options.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PhoneOptions {
    /// *Keep the phone's memory*: the die and the RTC kept in the phone's folder between sessions.
    pub keep_state: bool,
    /// *Emulate operator network*: a cell on the air with GPRS and the operator's own services
    /// (`--net gprs=1,internet=operator`); off: `--net off`.
    pub network: bool,
    /// *Operator name*: the cell's name (empty: the default name).
    pub network_name: String,
    /// *Enable internet*: the internet beyond the operator (`--net internet=host`), fetched through the host (natively
    /// the desktop's own fetcher; in the browser ngfxe's gateway, the relay the page's environment names). Only with
    /// [`PhoneOptions::network`]. On for a new phone where its host has the internet; see [`PhoneOptions::from_toml`]
    /// for files without the key.
    pub internet_host: bool,
    /// *Convert pages to be viewable on the phone* (`--net content=`): On, adapted, or Off, as served. Only with
    /// [`PhoneOptions::network`]. Off for a new phone; a file without the key reads as On.
    pub internet_content: ContentChoice,
    /// The operator's push-to-talk service (`--net poc=on`): its settings over the air carry the client application,
    /// and the operator's network answers it (registrar, groups, test peers). Only with [`PhoneOptions::network`]. On
    /// for a new phone; a file without the key reads as off.
    pub poc: bool,
    /// *Allow direct connections* (the relay, `--net relay=on`): a Java app's own `socket://` and `datagram://`
    /// connections, and those the phone opens to an `https://` site, carried to the public internet by the host's
    /// sockets. Only with [`PhoneOptions::internet_host`], and where the host has the relay (natively; in the browser,
    /// the site's gateway's). On for a new phone where its host has the relay; a file without the key reads as off.
    pub relay: bool,
    /// *SIM card*: which SIM.
    pub sim: SimChoice,
    /// *SIM PIN*, 4 to 8 digits (with [`SimChoice::Pin`]).
    pub pin: String,
    /// *Battery*.
    pub battery: BatteryChoice,
    /// *Battery charge*, percent (with [`BatteryChoice::Cell`]).
    pub battery_percent: u32,
    /// *Camera input*.
    pub camera: CameraChoice,
    /// *Picture file* (with [`CameraChoice::File`]).
    pub camera_file: String,
    /// *Enable phone sound*: the phone heard through the host's speakers.
    pub sound: bool,
    /// The screen's scale, 1 to 8; 0: as large as fits.
    pub scale: u32,
    /// *Microphone input*, one string on the wire, in `options.toml` and in the page ([`MicSource`]'s spellings): `ask`
    /// ([`MIC_ASK`], a new phone's), the host's microphone requested when the phone starts listening (a call, the voice
    /// recorder, a voice tag) and released a few seconds after it stops, the built-in sample heard until access is
    /// allowed (the session opens as with the sample: no `--mic`); a mono 16-bit PCM WAV's path (`--mic`); `live`
    /// (`--mic live`: the host's microphone always, which one being the host's choice); `none` for silence
    /// (`--mic none`); or empty for the built-in sample ("Test phrase", plain tones).
    #[cfg_attr(feature = "ts", ts(type = "string"))]
    pub mic_file: MicSource,
    /// *FBUS cable*: the cable to a PC tool, where it listens, `PORT` or `ADDR:PORT` (`--fbus-tcp`), empty for none.
    pub fbus_tcp: String,
    /// *Infrared (IrDA)*: the air to a PC tool, where it listens (`--ir-tcp`), empty for none.
    pub ir_tcp: String,
    /// *Log their traffic*: the links' frames written to the phone's log (`--link-log`).
    pub link_log: bool,
    /// How the window shows the phone.
    pub look: Look,
    /// The look chosen: `package/look`, or a package id for its first look (`docs/architecture/apps.md#phone-skins`).
    /// Empty or not offered: the look's default.
    pub skin: String,
    /// The views shown (ticked in the View menu's *Views*; the desktop's `--views front,back`; the page's `views`
    /// parameter): their ids, front first. Empty: the look's default view, its first of side `front` in each pose. An
    /// id the look lacks is kept and skipped, so a skin imported again, or another with the same views, shows them
    /// again.
    pub views: Vec<String>,
    /// The hardware revision the phone runs as: a board of its model the firmware is legal on, by the catalogue's board
    /// id (`--board`); empty: the first board the firmware pairs with. Fixed when the phone is made
    /// ([`crate::config`]).
    pub board: String,
    /// *Call speech codec*: the codec the network assigns a call (`--net codec=`: `fr`, `efr`, `amr12.2` … `amr4.75`),
    /// read only by an LLE session's burst-level network; empty: full rate (`fr`, the default).
    pub codec: String,
    /// *Other side of a call*: what a call's far end plays (`--net speech=`). Empty: what the number calls for in the
    /// built-in sounds' dial plan (555 0100 the echo test, 555 0102 music on hold, any other number a tune chosen by
    /// its last digit; the default, `number`); `echo`, the phone's own sound back; `idle`, silence. A file without the
    /// key reads as `idle`.
    pub far_end: String,
    /// The board's clip-on functional cover fitted (`--fit cover=…`): the 3220's Fun Shell, the 5140's GPS shell. Fixed
    /// when the phone is made; honoured on a board with the cover's contacts.
    pub cover: bool,
    /// The charger in the DC jack, kept: plugged in when the phone starts from its memory or image (a restored snapshot
    /// keeps what it holds), and changed as the person plugs it in or out while the phone runs (Live, like the
    /// Pop-Port's accessories). A file without the key reads as out.
    pub charger: bool,
    /// A basic headset in the Pop-Port or a headset socket, kept like the charger ([`PhoneOptions::charger`]). A file
    /// without the key reads as out.
    pub headset: bool,
    /// A USB cable in the Pop-Port, a PC at its other end, kept like the charger ([`PhoneOptions::charger`]). A file
    /// without the key reads as out.
    pub usb_cable: bool,
    /// *Bluetooth headset*: a wireless headset near a phone with Bluetooth, there when the phone starts and changed at
    /// once while it runs (Live). It never reaches the session: it stands beside the virtual PC
    /// ([`crate::content::headset`]), and the phone knows of it only what it finds on the air. A file without the key
    /// reads as none.
    pub bluetooth_headset: bool,
    /// The SIM card in its holder, kept like the charger ([`PhoneOptions::charger`]): taken out, the phone starts with
    /// it out. A file without the key reads as in.
    pub sim_holder: bool,
    /// The identified accessory on the Pop-Port's accessory line, by id (`car-kit`, `loopset` …), kept like the charger
    /// ([`PhoneOptions::pop_port_accessory`]); empty: none. Every phone on a board whose Pop-Port takes identified
    /// accessories has the line, whatever is on it ([`PhoneOptions::apply`]: `--fit pop-port=empty`), so what is
    /// plugged in never changes the phone's identity. See [`PhoneOptions::from_toml`] for older values.
    pub pop_port: String,
    /// This computer's camera for the phone when it uses it: the desktop app's answer, kept with the phone (a page's is
    /// the browser's own). Empty: asked the first time the phone uses it; [`ACCESS_ALLOW`]: taken with no question;
    /// [`ACCESS_DENY`]: never (the test card stays). Changed in Status and in the configuration; it never reaches the
    /// session.
    pub camera_access: String,
    /// The same for this computer's microphone ([`ACCESS_DENY`]: the test sound stays).
    pub mic_access: String,
    /// The settings of the phone's world it was left with, by their names on its face (`heading`, `field`,
    /// `temperature`), kept like the plugs ([`PhoneOptions::charger`]) and changed as the person moves them while it
    /// runs (Live). A setting not listed is the machine's own at start; a name the face lacks, or a value out of range,
    /// is left out at start.
    pub sensors: BTreeMap<String, i32>,
    /// *Captured sounds kept*: how many of LLE mode's whole sounds the phone keeps, the newest (in the page's list and
    /// the folder's `sounds/`, the oldest deleted first); applied at once while the phone runs (Live). Read as
    /// [`SOUNDS_KEPT_MIN`] to [`SOUNDS_KEPT_MAX`] ([`PhoneOptions::kept_sounds`]); a file without the key reads as
    /// [`SOUNDS_KEPT`].
    pub sounds_kept: u32,
    /// *Send by*: the way the install queue sends files where the phone offers more than one, kept with the phone
    /// (`cable`, `infrared`, `bluetooth`; [`crate::content::Via::named`]); empty: the build's first for each kind. An
    /// item whose kind the way does not take goes by the first way that does. It never reaches the session: the queue
    /// takes it ([`crate::content::QueueCmd::Prefer`]).
    pub send_by: String,
    /// *Keep captured sounds*: whether the phone keeps LLE mode's whole sounds at all ([`PhoneOptions::sounds_on`]);
    /// unset, its host's default ([`KEEP_SOUNDS_WEB`], [`KEEP_SOUNDS_DESKTOP`]), a phone kept before the choice
    /// included. Off, the phone takes none and its folder holds none; [`PhoneOptions::sounds_kept`] stays for when it
    /// is on again.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub keep_sounds: Option<bool>,
    /// *Realistic LCD*: a monochrome display drawn with what shows in its glass from near, the fine lines between its
    /// pixels, their shadow and the glass's grain; off, its pixels flat. A colour display is drawn the same either way.
    /// A file without the key reads as on.
    pub realistic_lcd: bool,
    /// *Strength* of *Realistic LCD*: how strong the lines, the shadow and the grain are together, percent of the
    /// display part's own values; changed at once while the phone runs (Live). Drawn as [`LCD_STRENGTH_MIN`] to
    /// [`LCD_STRENGTH_MAX`]; it counts only with [`PhoneOptions::realistic_lcd`]. A file without the key reads as
    /// [`LCD_STRENGTH`].
    pub lcd_strength: u32,
    /// *Buzzer sound*: how the buzzer of a phone that has one sounds, changed at once while the phone runs (Live). It
    /// is the host's own setting: never the session's options, and no snapshot holds it, so a host gives it to the
    /// session after every open. A file without the key reads as brighter.
    pub buzzer: BuzzerChoice,
}

/// Whether a phone in a browser keeps its captured sounds where it does not say ([`PhoneOptions::keep_sounds`]).
pub const KEEP_SOUNDS_WEB: bool = true;

/// Whether a phone in the desktop app keeps its captured sounds where it does not say: not until a person turns it on.
pub const KEEP_SOUNDS_DESKTOP: bool = false;

/// The network's time as the apps give it, from the computer's: its clock as the phone starts (`unix`, seconds since
/// 1970) and its zone (`offset_min` minutes east of UTC, daylight saving included, of which `dst_min` minutes are
/// daylight saving), sent by the network after each registration. The zone is taken to the nearest quarter hour within
/// −12:00 and +14:00, the daylight saving to whole hours up to 2; a clock outside 2000 to 2099 leaves the network on its
/// own epoch. A phone takes it where its *Auto-update of date and time* says so.
#[must_use]
pub fn computer_time(unix: i64, offset_min: i32, dst_min: i32) -> NetTime {
    let q = (f64::from(offset_min) / 15.0).round();
    let lo = f64::from(*NetTime::ZONE_Q.start());
    let hi = f64::from(*NetTime::ZONE_Q.end());
    NetTime {
        on: true,
        clock: u64::try_from(unix)
            .ok()
            .filter(|t| (NetTime::CLOCK_MIN..=NetTime::CLOCK_MAX).contains(t)),
        zone_q: q.clamp(lo, hi) as i8,
        dst: u8::try_from(((dst_min + 30) / 60).clamp(0, 2)).unwrap_or(0),
    }
}

impl Default for PhoneOptions {
    /// The memory kept; the operator network emulated with the internet on (through this computer, pages not converted,
    /// direct connections and push-to-talk); the test SIM (PIN 1234 if asked for); a pinned battery (80 % if a cell);
    /// this computer's camera and microphone asked for when the phone uses them; sound on; as large as fits.
    fn default() -> Self {
        PhoneOptions {
            keep_state: true,
            network: true,
            network_name: String::new(),
            internet_host: true,
            internet_content: ContentChoice::Served,
            poc: true,
            relay: true,
            sim: SimChoice::Test,
            pin: "1234".to_owned(),
            battery: BatteryChoice::Pinned,
            battery_percent: 80,
            camera: CameraChoice::Ask,
            camera_file: String::new(),
            sound: true,
            scale: 0,
            mic_file: MicSource::Ask,
            fbus_tcp: String::new(),
            ir_tcp: String::new(),
            link_log: false,
            look: Look::Photo,
            skin: String::new(),
            views: Vec::new(),
            board: String::new(),
            codec: String::new(),
            far_end: String::new(),
            cover: false,
            charger: false,
            headset: false,
            usb_cable: false,
            bluetooth_headset: false,
            sim_holder: true,
            pop_port: String::new(),
            camera_access: String::new(),
            mic_access: String::new(),
            sensors: BTreeMap::new(),
            sounds_kept: SOUNDS_KEPT,
            send_by: String::new(),
            keep_sounds: None,
            realistic_lcd: true,
            lcd_strength: LCD_STRENGTH,
            buzzer: BuzzerChoice::Brighter,
        }
    }
}

/// The Pop-Port's accessory line with nothing on it, as `--fit` spells it (`--fit pop-port=empty`): every phone's on a
/// board whose Pop-Port takes identified accessories ([`PhoneOptions::apply`]). As a [`PhoneOptions::pop_port`] value,
/// it means nothing plugged in.
pub const POP_PORT_LINE: &str = "empty";

/// The USB cable among a Pop-Port's accessories, by id: the one a plug key carries beside the headset.
const USB_CABLE: &str = "usb-cable";

/// [`PhoneOptions::camera_access`], [`PhoneOptions::mic_access`]: this computer's camera or microphone is the phone's
/// when it uses it, with no question.
pub const ACCESS_ALLOW: &str = "allow";
/// Or never: the test card, the test sound stays.
pub const ACCESS_DENY: &str = "deny";

/// Whether two links would want the same port, however each is written (`5555`, `127.0.0.1:5555`); port 0 is any free
/// one.
fn same_port(a: &str, b: &str) -> bool {
    let port = |s: &str| {
        s.rsplit(':')
            .next()
            .and_then(|p| p.parse::<u16>().ok())
            .filter(|p| *p != 0)
    };
    port(a).is_some_and(|p| port(b) == Some(p))
}

/// [`PhoneOptions::mic_file`] for the host's own microphone asked for when the phone starts listening.
pub const MIC_ASK: &str = "ask";

/// What the microphone hears ([`PhoneOptions::mic_file`]), one string in `options.toml`, the protocol's JSON and the
/// page: the built-in sample (`""`), the host's microphone when the phone listens (`ask`, [`MIC_ASK`]) or always
/// (`live`, `--mic live`), silence (`none`, `--mic none`), or the person's WAV (its path, `--mic`). Any string other
/// than the four words is a path, and each writes back as read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum MicSource {
    /// The built-in sample (the project's "Test phrase"): `""`.
    #[default]
    Sample,
    /// The host's own microphone, asked for when the phone starts listening: `ask`.
    Ask,
    /// The host's own microphone, always: `live`.
    Live,
    /// Silence: `none`.
    Silent,
    /// A mono 16-bit PCM WAV of the person's: its path.
    Wav(String),
}

impl MicSource {
    /// Its spelling: `""`, `ask`, `live`, `none`, or the WAV's path.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            MicSource::Sample => "",
            MicSource::Ask => MIC_ASK,
            MicSource::Live => ngfxe_emu_proto::options::LIVE,
            MicSource::Silent => ngfxe_emu_proto::options::SILENT,
            MicSource::Wav(path) => path,
        }
    }
}

impl From<&str> for MicSource {
    fn from(s: &str) -> MicSource {
        match s {
            "" => MicSource::Sample,
            MIC_ASK => MicSource::Ask,
            ngfxe_emu_proto::options::LIVE => MicSource::Live,
            ngfxe_emu_proto::options::SILENT => MicSource::Silent,
            path => MicSource::Wav(path.to_owned()),
        }
    }
}

impl Serialize for MicSource {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for MicSource {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<MicSource, D::Error> {
        Ok(MicSource::from(String::deserialize(d)?.as_str()))
    }
}

/// What the options need to know of the board they run on.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct BoardTraits {
    /// The board names a battery pack (a cell can be simulated).
    pub battery_pack: bool,
    /// A camera is fitted.
    pub camera: bool,
    /// An IrDA transceiver is fitted.
    pub ir: bool,
    /// The board has a functional cover's contacts.
    pub cover: bool,
    /// The cover those contacts take, by its id (`fun-shell`, `gps-shell`); empty: none.
    pub cover_shell: &'static str,
    /// The board's Pop-Port takes identified accessories on its accessory line.
    pub pop_port: bool,
    /// The phone has an e-mail program: the operator's mail service runs for it.
    pub mail: bool,
    /// The phone has a streaming player: the operator's streaming server runs for it, its clip linked on the home page.
    pub stream: bool,
    /// On how many timeslots the operator network carries the phone's downloads (`--net slots=`).
    pub packet_slots: PdchSlots,
    /// The phone has a Sync program: the operator's Sync service runs for it.
    pub sync: bool,
}

impl PhoneOptions {
    /// The options as a board can honour them, and what was left out, as notices (data-only phones above the session).
    /// An option may name a part the board lacks (a picture or this computer's camera for a phone with no camera, the
    /// IrDA link for one with no transceiver, a cell at N % for one sold with no pack), since a new phone starts from
    /// the last-used options. The session refuses such an option, so a host fits the options to the board first and
    /// reports each one left out. The phone's kept options do not change; only its session's.
    #[must_use]
    pub fn fitted(&self, board: BoardTraits) -> (PhoneOptions, Vec<String>) {
        let mut o = self.clone();
        let mut left_out = Vec::new();
        if !board.camera {
            match self.camera {
                CameraChoice::File => {
                    left_out.push(format!(
                        "This phone has no camera: the picture for it ({}) is left out",
                        if self.camera_file.is_empty() {
                            "none chosen"
                        } else {
                            &self.camera_file
                        }
                    ));
                    o.camera = CameraChoice::Pattern;
                }
                CameraChoice::Live => {
                    left_out.push("This phone has no camera: this computer's camera is left out".to_owned());
                    o.camera = CameraChoice::Pattern;
                }
                // nothing to ask for: the phone never uses a camera it has not
                CameraChoice::Ask | CameraChoice::Pattern | CameraChoice::None => {}
            }
        }
        if !board.ir && !self.ir_tcp.is_empty() {
            left_out.push(format!(
                "This phone has no IrDA: its link to a PC tool ({}) is left out",
                self.ir_tcp
            ));
            o.ir_tcp.clear();
        }
        if !board.cover && self.cover {
            left_out.push("This phone takes no Fun Shell: it is left out".to_owned());
            o.cover = false;
        }
        // an identified accessory kept plugged in, on a board whose Pop-Port takes none
        if !board.pop_port && !self.pop_port.is_empty() {
            if let Some(a) = self.pop_port_accessory() {
                left_out.push(format!(
                    "This phone's Pop-Port takes no identified accessory: the {a} is left out"
                ));
            }
            o.pop_port.clear();
        }
        if !board.battery_pack && self.battery == BatteryChoice::Cell {
            left_out.push(format!(
                "This phone is sold with no battery pack: a battery charge of {} % is left out, its battery stays full",
                self.battery_percent
            ));
            o.battery = BatteryChoice::Pinned;
        }
        (o, left_out)
    }

    /// What is wrong with the options, as a sentence, or `None`: checked before a session opens, so the session never
    /// refuses them. `exists` says whether a file exists (the camera's picture).
    #[must_use]
    pub fn check(&self, exists: impl Fn(&str) -> bool) -> Option<String> {
        if self.network && self.network_name.contains(',') {
            Some("No commas in the operator name.".to_owned())
        } else if self.sim == SimChoice::Pin && !pin_ok(&self.pin) {
            Some("The SIM PIN is 4 to 8 digits.".to_owned())
        } else if self.battery == BatteryChoice::Cell && self.battery_percent > 100 {
            Some("The battery charge is 0 to 100 %.".to_owned())
        } else if self.camera == CameraChoice::File && !exists(&self.camera_file) {
            Some(if self.camera_file.is_empty() {
                "Choose a picture file.".to_owned()
            } else {
                format!("The picture file {} does not exist.", self.camera_file)
            })
        } else if self.scale > MAX_SCALE {
            Some("Size: 1× to 8×.".to_owned())
        } else if let MicSource::Wav(path) = &self.mic_file
            && !exists(path)
        {
            Some(format!("The microphone's sound {path} does not exist."))
        } else if let Some(bad) = [&self.fbus_tcp, &self.ir_tcp]
            .into_iter()
            .find(|a| !a.is_empty() && !listen_ok(a))
        {
            Some(format!("{bad}: use PORT or ADDR:PORT."))
        } else if same_port(&self.fbus_tcp, &self.ir_tcp) {
            Some("The FBUS cable and infrared need different ports.".to_owned())
        } else if !self.codec.is_empty() && SpeechCodec::from_name(&self.codec).is_none() {
            Some(format!(
                "{} is not a speech codec: fr, efr or amr12.2 … amr4.75.",
                self.codec
            ))
        } else {
            None
        }
    }

    /// The session options these choices set: only what differs from `ngfxe run`'s defaults (`--net off` or
    /// `--net name=…`, `--sim full`, `--sim full:NNNN` or `--sim none`, `--battery N` on a board with a pack,
    /// `--camera none`, `--camera FILE` or `--camera live` on a board with a camera, `--mic live` or `--mic FILE`,
    /// `--mute`), and an interactive session. The spellings are the command line's because the options identity hashes
    /// them (a snapshot taken here restores under `ngfxe run` with the same flags). The image, the kept die and the RTC
    /// file are the caller's.
    pub fn apply(&self, o: &mut SessionOptions, board: BoardTraits) {
        if !self.network {
            o.net.cell.on = false;
        } else if !self.network_name.is_empty() {
            o.net.cell.name = self.network_name.clone();
        }
        // the operator network: its GPRS and its own internet, the internet beyond it with *Enable internet*
        if self.network {
            o.net.cell.gprs = true;
            // the phone's services: call divert, call waiting with a second call, call barring, service codes and
            // delivery reports
            o.net.cell.services = true;
            // packet data at the most a radio block carries without EDGE (50 octets; the session's default has 20)
            o.net.cell.air.cs = PdchCoding::Cs4;
            o.net.cell.air.slots = board.packet_slots;
            o.net.cell.internet = if self.internet_host {
                ngfxe_emu_proto::options::Internet::Host
            } else {
                ngfxe_emu_proto::options::Internet::Operator
            };
            // only what differs from the default, so a phone without the setting opens with the same options
            if self.internet_content == ContentChoice::Served {
                o.net.cell.content = ngfxe_emu_proto::options::Content::Served;
            }
            // the operator's mail service, for a phone with an e-mail program, its mailbox kept in the phone's folder: no
            // other phone's options change
            if board.mail {
                o.net.cell.mail = true;
                o.net.cell.mailbox = true;
            }
            // and the operator's streaming server, for a phone with a player for it
            if board.stream {
                o.net.cell.stream = true;
            }
            // and its Sync service, for a phone with a Sync program
            if board.sync {
                o.net.cell.sync = true;
            }
            // the operator's push-to-talk service
            o.net.cell.poc = self.poc;
            // the network's clock is the computer's again after the phone stood still
            o.net.cell.clock_again = true;
            // the operator's push server and the cell's broadcasts: Incoming message… sends both
            o.net.cell.push = true;
            o.net.cell.broadcast = true;
            // the direct connections: with the internet beyond the operator only
            o.net.cell.relay = self.relay && self.internet_host;
        }
        // every phone gets the full card; a phone kept from before gets it at its next start, with what was on its own
        o.sim.spec = match self.sim {
            SimChoice::Test => "full".to_owned(),
            SimChoice::Pin => format!("full:{}", self.pin),
            SimChoice::None => "none".to_owned(),
        };
        if self.battery == BatteryChoice::Cell && board.battery_pack {
            o.battery.cell = Some(self.battery_percent.to_string());
        }
        if board.camera {
            o.camera.scene = self.camera_scene();
        }
        if !self.sound {
            o.outputs.mute = true;
        }
        // `live` and `none` are the command line's spellings; empty is the built-in sample, the session's default, and
        // also `ask`'s until the host allows its microphone (then pushed like a live microphone's sound)
        if !matches!(self.mic_file, MicSource::Sample | MicSource::Ask) {
            o.mic = Some(ngfxe_emu_proto::options::MicOptions {
                wav: ngfxe_emu_proto::common::HostPath(self.mic_file.as_str().to_owned()),
            });
        }
        if !self.fbus_tcp.is_empty() {
            o.links.fbus_tcp = Some(self.fbus_tcp.clone());
        }
        if !self.ir_tcp.is_empty() {
            o.links.ir_tcp = Some(self.ir_tcp.clone());
        }
        o.links.link_log = self.link_log && (!self.fbus_tcp.is_empty() || !self.ir_tcp.is_empty());
        // the hardware revision and the codec: only what differs from the defaults, so the options identity stays the
        // same without them
        if !self.board.is_empty() {
            o.board.id = Some(self.board.clone());
        }
        if let Some(c) = SpeechCodec::from_name(&self.codec) {
            o.net.cell.air.codec = c;
        }
        // the far end: empty is the session's default, what the number calls for
        if let Some(f) = FarSpeech::from_name(&self.far_end) {
            o.net.cell.air.speech = f;
        }
        // the cover the board's contacts take: `--fit cover=fun-shell` on the 3220, `cover=gps-shell` on the 5140
        if self.cover && board.cover && !board.cover_shell.is_empty() {
            o.board
                .fitted
                .push(ngfxe_emu_proto::options::Fitted::new("cover", board.cover_shell));
        }
        // the Pop-Port's accessory line, empty, on every phone whose Pop-Port takes identified accessories: what is
        // plugged in is an input of the run (`pop_port_accessory`), never the options identity
        if board.pop_port {
            o.board
                .fitted
                .push(ngfxe_emu_proto::options::Fitted::new("pop-port", POP_PORT_LINE));
        }
        o.run.interactive = true;
    }

    /// What a phone with a camera starts with in front of it (`--camera`); none for the test card.
    #[must_use]
    pub fn camera_scene(&self) -> Option<String> {
        match self.camera {
            // asked for on demand: the session opens with the test card, and the host pushes what the camera sees
            CameraChoice::Ask | CameraChoice::Pattern => None,
            CameraChoice::None => Some("none".to_owned()),
            CameraChoice::File => Some(self.camera_file.clone()),
            CameraChoice::Live => Some(ngfxe_emu_proto::options::LIVE.to_owned()),
        }
    }

    /// Whether the phone keeps LLE mode's whole sounds: its choice ([`PhoneOptions::keep_sounds`]), else its host's
    /// default `host` ([`KEEP_SOUNDS_WEB`], [`KEEP_SOUNDS_DESKTOP`]).
    #[must_use]
    pub fn sounds_on(&self, host: bool) -> bool {
        self.keep_sounds.unwrap_or(host)
    }

    /// How many of LLE mode's whole sounds the phone keeps, its host's default `host` taken where it does not say: none
    /// while it keeps none ([`PhoneOptions::sounds_on`]), else its count ([`PhoneOptions::kept_sounds`]).
    #[must_use]
    pub fn sounds_kept_at(&self, host: bool) -> usize {
        if self.sounds_on(host) { self.kept_sounds() } else { 0 }
    }

    /// How many of LLE mode's whole sounds the phone keeps while it keeps any: [`PhoneOptions::sounds_kept`] within
    /// its range.
    #[must_use]
    pub fn kept_sounds(&self) -> usize {
        self.sounds_kept.clamp(SOUNDS_KEPT_MIN, SOUNDS_KEPT_MAX) as usize
    }

    /// The identified accessory plugged in when the phone starts ([`PhoneOptions::pop_port`]): its id, or `None` for
    /// none (the line alone, [`POP_PORT_LINE`], is none).
    #[must_use]
    pub fn pop_port_accessory(&self) -> Option<&str> {
        let a = self.pop_port.as_str();
        (!a.is_empty() && a != POP_PORT_LINE).then_some(a)
    }

    /// What a start from the phone's memory or image does at a connector of kind `kind` (`dc-jack`, `pop-port`,
    /// `headset-jack`, `sim-holder`) for `accessory` (`identified`: one that names itself on the Pop-Port's line, else
    /// one a plug key carries): `Some(true)` plugs it in, `Some(false)` pulls it out (the SIM card taken out), `None`
    /// leaves it as a phone starts (charger, headset and USB cable out, SIM card in, nothing on the line). This is how a
    /// cold start restores the kept plugs ([`PhoneOptions::charger`], [`PhoneOptions::headset`],
    /// [`PhoneOptions::usb_cable`], [`PhoneOptions::sim_holder`], [`PhoneOptions::pop_port`]).
    #[must_use]
    pub fn kept_plug(&self, kind: &str, accessory: &str, identified: bool) -> Option<bool> {
        match (kind, identified) {
            ("pop-port", true) => (self.pop_port_accessory() == Some(accessory)).then_some(true),
            ("dc-jack", false) => self.charger.then_some(true),
            ("pop-port", false) if accessory == USB_CABLE => self.usb_cable.then_some(true),
            ("pop-port" | "headset-jack", false) => self.headset.then_some(true),
            ("sim-holder", false) => (!self.sim_holder && self.sim != SimChoice::None).then_some(false),
            _ => None,
        }
    }

    /// The microphone hears the host's own, live (`mic_file` is `live`).
    #[must_use]
    pub fn mic_live(&self) -> bool {
        self.mic_file == MicSource::Live
    }

    /// The microphone hears the host's own, asked for when the phone listens (`mic_file` is `ask`).
    #[must_use]
    pub fn mic_ask(&self) -> bool {
        self.mic_file == MicSource::Ask
    }

    /// Whether the host's camera or microphone is asked for when the phone uses it: what the host watches the phone's
    /// use for.
    #[must_use]
    pub fn asks(&self) -> bool {
        self.camera == CameraChoice::Ask || self.mic_ask()
    }

    /// The microphone hears the person's WAV file: `mic_file` is a path, not empty (the built-in sample), `ask`, `live`
    /// or `none` (silence).
    #[must_use]
    pub fn mic_wav(&self) -> bool {
        matches!(self.mic_file, MicSource::Wav(_))
    }

    /// The options as `options.toml` text.
    #[must_use]
    pub fn to_toml(&self) -> String {
        crate::toml_with_header(
            "ngfxe: the options this phone runs with (the launcher writes this file)",
            self,
        )
    }

    /// A new phone's internet (generation 1 of the defaults, `crate::recent::DEFAULTS`): on, through this computer,
    /// pages not converted, with direct connections and push-to-talk.
    pub fn take_internet_defaults(&mut self) {
        let d = PhoneOptions::default();
        self.internet_host = d.internet_host;
        self.internet_content = d.internet_content;
        self.poc = d.poc;
        self.relay = d.relay;
    }

    /// Options of a phone whose file has `internet = false`: no internet beyond the operator, no push-to-talk.
    pub(crate) fn without_operator_internet(&mut self) {
        self.internet_host = false;
        self.poc = false;
    }

    /// A new phone's camera and microphone (generation 2 of the defaults, `crate::recent::DEFAULTS`): this computer's,
    /// asked for when the phone uses them. Applied only where the options hold the generation-1 defaults (the test
    /// card, the built-in sample); a source the person chose is kept.
    pub fn take_media_defaults(&mut self) {
        if self.camera == CameraChoice::Pattern {
            self.camera = CameraChoice::Ask;
        }
        if self.mic_file == MicSource::Sample {
            self.mic_file = MicSource::Ask;
        }
    }

    /// Options read from `options.toml` text over `base`. A missing key keeps `base`'s value, except: without
    /// `far_end`, the far end is `idle` and the built-in sample becomes silence; without `camera` or `mic_file`, `ask`
    /// becomes the test card or the built-in sample; without one of the internet's keys, that option is off (pages
    /// converted); without `charger`, `headset`, `usb_cable` or `sim_holder`, the first three out and SIM in; without
    /// `bluetooth_headset`, none near; without `pop_port`, or with `empty`, nothing plugged in; without `realistic_lcd`,
    /// it is on; without `lcd_strength`, it is the display part's own; without `buzzer`, it is brighter.
    /// `internet = false` (no longer written), or no `internet` and no `internet_host` key, means no internet beyond the
    /// operator and no push-to-talk.
    ///
    /// # Errors
    /// The TOML parser's message.
    #[inline(never)]
    pub fn from_toml(text: &str, base: &PhoneOptions) -> Result<PhoneOptions, String> {
        let table: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
        // no `far_end`: the far end and the microphone stay silent
        let before_sounds = !table.contains_key("far_end");
        // no `pop_port`: nothing plugged in
        let before_pop_port = !table.contains_key("pop_port");
        // no camera or microphone key: the test card and the built-in sample (a default that changed never asks for
        // this computer's devices on a kept phone)
        let camera_had = table.contains_key("camera");
        let mic_had = table.contains_key("mic_file");
        // no plug keys: the charger, the headset and the USB cable out, the SIM card in
        let plugs_had = ["charger", "headset", "usb_cable", "sim_holder"].map(|k| table.contains_key(k));
        // no `bluetooth_headset`: none near, whatever the base says
        let near_said = table.contains_key("bluetooth_headset");
        // no `keep_sounds`: captured sounds kept as the host keeps them, whatever the base says
        let sounds_said = table.contains_key("keep_sounds");
        // no `realistic_lcd`: on, whatever the base says
        let lcd_said = table.contains_key("realistic_lcd");
        // no `lcd_strength`: the display part's own, whatever the base says
        let strength_said = table.contains_key("lcd_strength");
        // no `buzzer`: brighter, whatever the base says
        let buzzer_said = table.contains_key("buzzer");
        // no key for one of the internet's options: it stays off and pages converted; nothing is turned on under an
        // existing phone
        let had = |k: &str| table.contains_key(k);
        let internet_had = [had("internet_host"), had("internet_content"), had("poc"), had("relay")];
        // `internet`: a file without the key has the internet beyond the operator, or none of the internet's keys
        let operator = match table.get("internet") {
            Some(v) => v.as_bool().ok_or("invalid type for `internet`: expected a boolean")?,
            None => had("internet_host"),
        };
        let mut merged = toml::Table::try_from(base).map_err(|e| e.to_string())?;
        for (k, v) in table {
            merged.insert(k, v);
        }
        let mut o: PhoneOptions = merged.try_into().map_err(|e: toml::de::Error| e.to_string())?;
        let [host, content, poc, relay] = internet_had;
        o.internet_host &= host;
        if !content {
            o.internet_content = ContentChoice::Adapted;
        }
        o.poc &= poc;
        o.relay &= relay;
        if !operator {
            o.without_operator_internet();
        }
        // `empty` (the line ready, nothing plugged in): every phone has the line
        if before_pop_port || o.pop_port == POP_PORT_LINE {
            o.pop_port.clear();
        }
        if !camera_had && o.camera == CameraChoice::Ask {
            o.camera = CameraChoice::Pattern;
        }
        if !mic_had && o.mic_ask() {
            o.mic_file = MicSource::Sample;
        }
        let [charger, headset, usb_cable, sim_holder] = plugs_had;
        o.charger &= charger;
        o.headset &= headset;
        o.usb_cable &= usb_cable;
        o.sim_holder |= !sim_holder;
        o.bluetooth_headset &= near_said;
        if !sounds_said {
            o.keep_sounds = None;
        }
        o.realistic_lcd |= !lcd_said;
        if !strength_said {
            o.lcd_strength = LCD_STRENGTH;
        }
        if !buzzer_said {
            o.buzzer = BuzzerChoice::Brighter;
        }
        if before_sounds {
            FarSpeech::Idle.name().clone_into(&mut o.far_end);
            if o.mic_file == MicSource::Sample {
                o.mic_file = MicSource::Silent;
            }
        }
        Ok(o)
    }
}

/// Where a link can listen: `PORT` (1..=65535, or 0 for any free one) or `ADDR:PORT`, ADDR an IPv4 address, `localhost`
/// or `*`. A canonical subset of what `ngfxe_emu_spec::spec::parse_listen` reads (the port in plain digits, the address
/// as std's `Ipv4Addr` reads it: no white space, no sign, no octet with a leading zero), so the launcher reports a bad
/// one before a session opens; the desktop folders' test holds it to that.
fn listen_ok(spec: &str) -> bool {
    let (addr, port) = match spec.rsplit_once(':') {
        Some((a, p)) => (Some(a), p),
        None => (None, spec),
    };
    let port_ok = !port.is_empty()
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u32>().is_ok_and(|p| p <= 65_535);
    let addr_ok = addr.is_none_or(|a| a == "localhost" || a == "*" || a.parse::<std::net::Ipv4Addr>().is_ok());
    port_ok && addr_ok
}

/// A PIN the SIM takes: 4 to 8 digits.
fn pin_ok(pin: &str) -> bool {
    (4..=8).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The computer's clock and zone as the network's: the clock as it is, the zone to the quarter hour within the
    /// world's, the daylight saving to whole hours up to 2; a clock before 2000 or after 2099 leaves the epoch.
    #[test]
    fn the_network_s_time_is_the_computer_s() {
        let t = computer_time(1_765_900_000, 120, 0);
        assert_eq!(
            t,
            NetTime {
                on: true,
                clock: Some(1_765_900_000),
                zone_q: 8,
                dst: 0
            }
        );
        assert_eq!(computer_time(1_765_900_000, -300, 60).zone_q, -20);
        assert_eq!(computer_time(1_765_900_000, -300, 60).dst, 1);
        assert_eq!(computer_time(1_765_900_000, 345, 0).zone_q, 23); // Nepal, +05:45
        assert_eq!(computer_time(1_765_900_000, 20 * 60, 0).zone_q, 56);
        assert_eq!(computer_time(1_765_900_000, -13 * 60, 0).zone_q, -48);
        assert_eq!(computer_time(1_765_900_000, 0, 180).dst, 2);
        assert_eq!(computer_time(0, 0, 0).clock, None);
        assert_eq!(computer_time(5_000_000_000, 0, 0).clock, None);
        assert_eq!(computer_time(-1, 0, 0).clock, None);
    }

    /// The microphone's source reads every string and writes it back as it was: the four words and any path.
    #[test]
    fn the_microphones_source_is_its_string() {
        for (text, source) in [
            ("", MicSource::Sample),
            ("ask", MicSource::Ask),
            ("live", MicSource::Live),
            ("none", MicSource::Silent),
            (
                "media/mic/hello.wav",
                MicSource::Wav(String::from("media/mic/hello.wav")),
            ),
            ("C:\\snd\\Ask.wav", MicSource::Wav(String::from("C:\\snd\\Ask.wav"))),
        ] {
            assert_eq!(MicSource::from(text), source, "{text}");
            assert_eq!(source.as_str(), text);
            let json = serde_json::to_string(&source).unwrap();
            assert_eq!(serde_json::from_str::<MicSource>(&json).unwrap(), source, "{json}");
            assert_eq!(json, serde_json::to_string(text).unwrap());
        }
        let o = PhoneOptions::from_toml("mic_file = \"hello.wav\"\n", &PhoneOptions::default()).unwrap();
        assert!(o.mic_wav() && !o.mic_ask() && !o.mic_live());
        assert!(o.to_toml().contains("mic_file = \"hello.wav\""), "{}", o.to_toml());
    }

    /// The operator network has GPRS and the operator's own internet, plus the internet beyond it with *Enable
    /// internet*; no network, no internet. A new phone has both, pages not converted, with direct connections and
    /// push-to-talk.
    #[test]
    fn the_operator_network_has_its_own_internet() {
        use ngfxe_emu_proto::options::{Content, Internet};
        let open = |p: &PhoneOptions| {
            let mut o = SessionOptions::default();
            p.apply(&mut o, BoardTraits::default());
            o
        };
        let own = open(&PhoneOptions {
            internet_host: false,
            ..PhoneOptions::default()
        });
        assert!(own.net.cell.gprs, "the operator's own internet: GPRS");
        assert_eq!(own.net.cell.internet, Internet::Operator);
        assert!(own.net.cell.poc, "the operator's push-to-talk service with it");
        assert!(own.net.cell.push, "and its push server");
        assert!(own.net.cell.broadcast, "and its cell's broadcasts");
        assert!(
            !own.net.cell.relay,
            "direct connections only with the internet beyond the operator"
        );
        let new = open(&PhoneOptions::default());
        assert!(new.net.cell.gprs, "on by default");
        assert_eq!(new.net.cell.internet, Internet::Host);
        assert_eq!(new.net.cell.content, Content::Served);
        assert!(new.net.cell.relay && new.net.cell.poc);
        let none = open(&PhoneOptions {
            network: false,
            ..PhoneOptions::default()
        });
        assert!(!none.net.cell.on && !none.net.cell.gprs, "no network, no GPRS");
        assert_eq!(none.net.cell.internet, Internet::Off, "no network, no internet");
        assert!(!none.net.cell.poc && !none.net.cell.relay && !none.net.cell.push);
    }

    /// The network answers the services of every phone, whatever its traits (`--net services=on`), and of none with the
    /// network off.
    #[test]
    fn the_network_answers_the_services_of_every_phone() {
        let services = |network: bool| {
            let mut o = SessionOptions::default();
            PhoneOptions {
                network,
                ..PhoneOptions::default()
            }
            .apply(&mut o, BoardTraits::default());
            o.net.cell.services
        };
        assert!(services(true));
        assert!(!services(false));
    }

    /// Every phone's packet data goes in CS-4 and its downloads on as many timeslots as its traits name (`--net
    /// cs=4,slots=4`); the session's defaults stay with the network off.
    #[test]
    fn packet_data_goes_as_fast_as_the_phone_takes_it() {
        let air = |network: bool, packet_slots: PdchSlots| {
            let mut o = SessionOptions::default();
            PhoneOptions {
                network,
                ..PhoneOptions::default()
            }
            .apply(
                &mut o,
                BoardTraits {
                    packet_slots,
                    ..BoardTraits::default()
                },
            );
            (o.net.cell.air.cs, o.net.cell.air.slots)
        };
        for slots in PdchSlots::ALL {
            assert_eq!(air(true, slots), (PdchCoding::Cs4, slots));
            assert_eq!(air(false, slots), (PdchCoding::default(), PdchSlots::default()));
        }
    }

    /// The gateway's content setting is `--net content=served` with the operator network (with or without the internet
    /// beyond it), nothing without it; a file without the key keeps the default and opens the same session options.
    #[test]
    fn the_content_is_the_gateways_and_converted_unless_asked() {
        use ngfxe_emu_proto::options::{Content, Internet};
        let open = |p: &PhoneOptions| {
            let mut o = SessionOptions::default();
            p.apply(&mut o, BoardTraits::default());
            o
        };
        for host in [false, true] {
            let served = PhoneOptions {
                internet_host: host,
                internet_content: ContentChoice::Served,
                ..PhoneOptions::default()
            };
            let o = open(&served);
            assert_eq!(o.net.cell.content, Content::Served);
            assert_eq!(
                o.net.cell.internet,
                if host { Internet::Host } else { Internet::Operator }
            );
            let adapted = PhoneOptions {
                internet_content: ContentChoice::Adapted,
                ..served.clone()
            };
            assert_eq!(open(&adapted).net.cell.content, Content::Adapted);
        }
        // without the operator network there is no gateway to set
        let off = PhoneOptions {
            network: false,
            internet_content: ContentChoice::Served,
            ..PhoneOptions::default()
        };
        assert_eq!(open(&off).net.cell.content, Content::Adapted);
        // options.toml: the key as a word; a file without it reads as converted and opens the same session
        let served = PhoneOptions {
            internet_host: true,
            internet_content: ContentChoice::Served,
            ..PhoneOptions::default()
        };
        assert!(
            served.to_toml().contains("internet_content = \"served\""),
            "{}",
            served.to_toml()
        );
        assert_eq!(
            PhoneOptions::from_toml(&served.to_toml(), &PhoneOptions::default()).unwrap(),
            served
        );
        let old = PhoneOptions::from_toml("internet = true\ninternet_host = true\n", &PhoneOptions::default()).unwrap();
        assert_eq!(old.internet_content, ContentChoice::Adapted);
        // (a file without `far_end`: far end and microphone silent; without the direct connections' and push-to-talk
        // keys: both off)
        let before = PhoneOptions {
            internet_host: true,
            internet_content: ContentChoice::Adapted,
            poc: false,
            relay: false,
            far_end: "idle".into(),
            mic_file: "none".into(),
            ..PhoneOptions::default()
        };
        assert_eq!(open(&old), open(&before));
        assert!(PhoneOptions::from_toml("internet_content = \"raw\"", &PhoneOptions::default()).is_err());
    }

    /// A file without one of the internet's keys keeps that option off and pages converted, whatever a new phone's
    /// defaults are; a file with the keys keeps its own.
    #[test]
    fn a_phone_written_before_the_internet_was_on_keeps_it_off() {
        let base = PhoneOptions::default();
        assert!(base.network && base.internet_host && base.poc && base.relay);
        assert_eq!(base.internet_content, ContentChoice::Served);
        let old = PhoneOptions::from_toml("scale = 2\n", &base).unwrap();
        assert!(!old.internet_host && !old.poc && !old.relay);
        assert_eq!((old.internet_content, old.scale), (ContentChoice::Adapted, 2));
        // a file with only `internet` and `internet_host`: its internet kept, the options it has no key for off
        let first = PhoneOptions::from_toml("internet = true\ninternet_host = true\n", &base).unwrap();
        assert!(first.internet_host && !first.poc && !first.relay);
        assert_eq!(first.internet_content, ContentChoice::Adapted);
        // a file with every key reads back as it is, off or on
        for o in [
            PhoneOptions::default(),
            PhoneOptions {
                internet_host: false,
                internet_content: ContentChoice::Adapted,
                poc: false,
                relay: false,
                ..PhoneOptions::default()
            },
        ] {
            assert_eq!(PhoneOptions::from_toml(&o.to_toml(), &base).unwrap(), o);
        }
    }

    /// `internet = false` (no longer written) keeps no internet beyond the operator and no push-to-talk, while the
    /// network keeps the operator's own services; `internet = true` keeps the phone's own choices; `to_toml` never
    /// writes the key.
    #[test]
    fn a_phone_written_with_the_operator_s_internet_off_keeps_no_internet_beyond_it() {
        use ngfxe_emu_proto::options::{Content, Internet};
        let base = PhoneOptions::default();
        let all = "internet_host = true\ninternet_content = \"served\"\npoc = true\nrelay = true\n";
        let off = PhoneOptions::from_toml(&format!("network = true\ninternet = false\n{all}"), &base).unwrap();
        assert!(off.network && !off.internet_host && !off.poc, "{off:?}");
        assert!(off.relay, "kept: it acts only with the internet beyond the operator");
        assert_eq!(off.internet_content, ContentChoice::Served);
        let mut s = SessionOptions::default();
        off.apply(&mut s, BoardTraits::default());
        assert!(s.net.cell.gprs && !s.net.cell.poc && !s.net.cell.relay);
        assert_eq!(
            (s.net.cell.internet, s.net.cell.content),
            (Internet::Operator, Content::Served)
        );
        let on = PhoneOptions::from_toml(&format!("internet = true\n{all}"), &base).unwrap();
        assert!(on.internet_host && on.poc && on.relay);
        // no `internet` key: the choices as they are
        let text = on.to_toml();
        assert!(!text.lines().any(|l| l.starts_with("internet =")), "{text}");
        assert_eq!(PhoneOptions::from_toml(&text, &base).unwrap(), on);
        assert!(PhoneOptions::from_toml("internet = \"yes\"\n", &base).is_err());
    }

    /// A new phone's far end plays what the number calls for and its microphone hears the built-in sample (the
    /// session's defaults, so nothing is written to the session); a file without `far_end` keeps the far end and
    /// microphone silent (`--net speech=idle`, `--mic none`), keeping its own WAV if it names one; a choice written
    /// stands.
    #[test]
    fn the_built_in_sounds_are_a_new_phone_s_and_a_kept_phone_keeps_its_silence() {
        use ngfxe_emu_proto::options::FarSpeech;
        let open = |p: &PhoneOptions| {
            let mut o = SessionOptions::default();
            p.apply(&mut o, BoardTraits::default());
            o
        };
        let new = open(&PhoneOptions::default());
        assert_eq!(new.net.cell.air.speech, FarSpeech::Number);
        assert!(new.mic.is_none(), "the built-in sample: no --mic");
        let kept = PhoneOptions::from_toml("scale = 2\n", &PhoneOptions::default()).unwrap();
        assert_eq!((kept.far_end.as_str(), kept.mic_file.as_str()), ("idle", "none"));
        let s = open(&kept);
        assert_eq!(s.net.cell.air.speech, FarSpeech::Idle);
        assert!(
            s.mic
                .as_ref()
                .is_some_and(ngfxe_emu_proto::options::MicOptions::is_silent)
        );
        let own = PhoneOptions::from_toml("mic_file = \"hello.wav\"\n", &PhoneOptions::default()).unwrap();
        assert_eq!((own.far_end.as_str(), own.mic_file.as_str()), ("idle", "hello.wav"));
        // with the key: the choice stands, the default included
        for (far, speech) in [
            ("", FarSpeech::Number),
            ("echo", FarSpeech::Echo),
            ("idle", FarSpeech::Idle),
        ] {
            let o = PhoneOptions {
                far_end: far.into(),
                ..PhoneOptions::default()
            };
            let back = PhoneOptions::from_toml(&o.to_toml(), &PhoneOptions::default()).unwrap();
            assert_eq!(back, o);
            assert_eq!(open(&back).net.cell.air.speech, speech, "{far:?}");
        }
        // silence is no file to find
        let quiet = PhoneOptions {
            mic_file: "none".into(),
            ..PhoneOptions::default()
        };
        assert!(!quiet.mic_wav());
        assert_eq!(quiet.check(|_| false), None);
    }

    /// The hardware revision is `--board`, the codec `--net codec=`; empty, neither is written, so a phone without them
    /// opens with the same options.
    #[test]
    fn the_revision_and_the_codec_are_the_sessions() {
        let mut o = SessionOptions::default();
        PhoneOptions {
            board: "ab12-0200".into(),
            codec: "efr".into(),
            ..PhoneOptions::default()
        }
        .apply(&mut o, BoardTraits::default());
        assert_eq!(o.board.id.as_deref(), Some("ab12-0200"));
        assert_eq!(o.net.cell.air.codec, SpeechCodec::Efr);
        let mut none = SessionOptions::default();
        PhoneOptions::default().apply(&mut none, BoardTraits::default());
        let mut base = SessionOptions::default();
        base.run.interactive = true;
        // the operator network's services and internet, and the internet beyond it, set apart
        let cell = &mut base.net.cell;
        (cell.gprs, cell.services) = (true, true);
        cell.air.cs = PdchCoding::Cs4;
        cell.internet = ngfxe_emu_proto::options::Internet::Host;
        cell.content = ngfxe_emu_proto::options::Content::Served;
        (cell.poc, cell.broadcast, cell.relay, cell.push) = (true, true, true, true);
        cell.clock_again = true;
        base.sim.spec = "full".into();
        assert_eq!(
            none, base,
            "the defaults but the network's and the full card say nothing new"
        );
        let bad = PhoneOptions {
            codec: "gsm".into(),
            ..PhoneOptions::default()
        };
        assert!(bad.check(|_| true).is_some_and(|w| w.contains("speech codec")));
        let old = PhoneOptions::from_toml("scale = 2", &PhoneOptions::default()).unwrap();
        assert_eq!((old.board.as_str(), old.codec.as_str()), ("", ""));
    }

    /// Every phone has the full SIM card, with the chosen PIN where one is asked for, or an empty holder.
    #[test]
    fn the_sim_choice_is_the_full_card_or_none() {
        for (sim, spec) in [
            (SimChoice::Test, "full"),
            (SimChoice::Pin, "full:2468"),
            (SimChoice::None, "none"),
        ] {
            let mut o = SessionOptions::default();
            PhoneOptions {
                sim,
                pin: "2468".into(),
                ..PhoneOptions::default()
            }
            .apply(&mut o, BoardTraits::default());
            assert_eq!(o.sim.spec, spec);
        }
    }

    #[test]
    fn toml_round_trips_and_missing_keys_keep_their_values() {
        let o = PhoneOptions {
            keep_state: false,
            network: false,
            network_name: "Cell X".into(),
            sim: SimChoice::None,
            battery: BatteryChoice::Cell,
            battery_percent: 12,
            camera: CameraChoice::File,
            camera_file: r"C:\pics\a b.png".into(),
            sound: false,
            scale: 5,
            mic_file: r"C:\snd\hello.wav".into(),
            fbus_tcp: "5555".into(),
            ir_tcp: "127.0.0.1:5556".into(),
            link_log: true,
            look: Look::Drawn,
            skin: "my-drawn".into(),
            views: vec!["front".into(), "back".into()],
            realistic_lcd: false,
            lcd_strength: 175,
            buzzer: BuzzerChoice::Softer,
            ..PhoneOptions::default()
        };
        let back = PhoneOptions::from_toml(&o.to_toml(), &PhoneOptions::default()).unwrap();
        assert_eq!(back, o);
        assert!(o.to_toml().contains("lcd_strength = 175"));
        assert!(o.to_toml().contains("buzzer = \"softer\""));
        assert!(o.to_toml().contains("look = \"drawn\""));
        assert!(o.to_toml().contains("skin = \"my-drawn\""));
        assert!(o.to_toml().contains("views = [\"front\", \"back\"]"));
        // a file without `look`, `skin` or `views` reads as the defaults: the default look, its default skin, its
        // default view
        let old = PhoneOptions::from_toml("scale = 2", &PhoneOptions::default()).unwrap();
        assert_eq!(old.look, Look::Photo);
        assert_eq!(old.skin, "");
        assert!(old.views.is_empty());
        let partial = PhoneOptions::from_toml("scale = 3\nsim = \"pin\"\nunknown = 1\n", &o).unwrap();
        assert_eq!(
            (partial.scale, partial.sim, partial.battery_percent),
            (3, SimChoice::Pin, 12)
        );
        assert!(
            partial.realistic_lcd,
            "on where the file doesn't say, whatever the base does"
        );
        assert_eq!(
            partial.lcd_strength, LCD_STRENGTH,
            "the display's own where the file doesn't say, whatever the base does"
        );
        assert_eq!(
            partial.buzzer,
            BuzzerChoice::Brighter,
            "brighter where the file doesn't say, whatever the base does"
        );
        assert!(PhoneOptions::from_toml("scale = \"big\"", &o).is_err());
    }

    #[test]
    fn the_links_and_the_microphone_become_the_run_options() {
        let o = PhoneOptions {
            mic_file: "m.wav".into(),
            fbus_tcp: "5555".into(),
            ir_tcp: "*:5556".into(),
            link_log: true,
            ..PhoneOptions::default()
        };
        assert_eq!(o.check(|_| true), None);
        let mut so = SessionOptions::default();
        o.apply(&mut so, BoardTraits::default());
        assert_eq!(so.mic.as_ref().map(|m| m.wav.as_str()), Some("m.wav"));
        assert_eq!(so.links.fbus_tcp.as_deref(), Some("5555"));
        assert_eq!(so.links.ir_tcp.as_deref(), Some("*:5556"));
        assert!(so.links.link_log);
        for bad in ["", "x", "70000", "1.2.3:80", "host:5555", "5555:"] {
            let o = PhoneOptions {
                fbus_tcp: bad.into(),
                ..PhoneOptions::default()
            };
            assert_eq!(o.check(|_| true).is_some(), !bad.is_empty(), "{bad:?}");
        }
        for good in ["0", "5555", "localhost:5555", "127.0.0.1:1"] {
            assert!(listen_ok(good), "{good}");
        }
        let same = PhoneOptions {
            fbus_tcp: "5555".into(),
            ir_tcp: "5555".into(),
            ..PhoneOptions::default()
        };
        assert!(same.check(|_| true).is_some());
        let missing = PhoneOptions {
            mic_file: "gone.wav".into(),
            ..PhoneOptions::default()
        };
        assert!(missing.check(|_| false).is_some());
        let mut none = SessionOptions::default();
        PhoneOptions::default().apply(&mut none, BoardTraits::default());
        assert!(none.mic.is_none() && none.links.fbus_tcp.is_none() && !none.links.link_log);
    }

    /// Captured sounds: a phone that does not say (one kept before the choice) keeps them as its host does, on in a
    /// browser and off in the desktop app; off, it keeps none, whatever its count.
    #[test]
    fn captured_sounds_kept_as_the_host_does_where_the_phone_does_not_say() {
        let old = PhoneOptions::from_toml("sounds_kept = 50\n", &PhoneOptions::default()).unwrap();
        assert_eq!(old.keep_sounds, None);
        assert_eq!(old.sounds_kept_at(KEEP_SOUNDS_WEB), 50);
        assert_eq!(old.sounds_kept_at(KEEP_SOUNDS_DESKTOP), 0);
        let off = PhoneOptions {
            keep_sounds: Some(false),
            ..old.clone()
        };
        assert_eq!(off.sounds_kept_at(KEEP_SOUNDS_WEB), 0);
        let on = PhoneOptions {
            keep_sounds: Some(true),
            ..old
        };
        assert_eq!(on.sounds_kept_at(KEEP_SOUNDS_DESKTOP), 50);
        // kept as chosen, and left out where not
        assert!(on.to_toml().contains("keep_sounds = true"), "{}", on.to_toml());
        assert!(!PhoneOptions::default().to_toml().contains("keep_sounds"));
        assert_eq!(
            PhoneOptions::from_toml(&off.to_toml(), &PhoneOptions::default()).unwrap(),
            off
        );
        // a file that does not say takes the host's default, not the base's choice
        assert_eq!(
            PhoneOptions::from_toml("sounds_kept = 50\n", &off).unwrap().keep_sounds,
            None
        );
    }

    /// A phone kept before live media stopped being an option (`keep_live_media`, which kept the live camera and
    /// microphone beside the replay log) opens as any other: the old key read past, never written again.
    #[test]
    fn an_older_file_that_kept_live_media_still_opens() {
        let old = "keep_state = true\ncamera = \"live\"\nmic_file = \"live\"\nkeep_live_media = true\n";
        let o = PhoneOptions::from_toml(old, &PhoneOptions::default()).unwrap();
        assert!(o.keep_state && o.camera == CameraChoice::Live && o.mic_live());
        assert!(!o.to_toml().contains("keep_live_media"), "{}", o.to_toml());
    }

    /// The operator's mail and Sync services run each for a phone with a program for it, and its streaming server for
    /// one with a player, on the operator's network; every other phone's options stay as they were.
    #[test]
    fn a_service_runs_for_a_phone_with_the_program_for_it() {
        let of = |network: bool, mail: bool, stream: bool, sync: bool| {
            let mut s = SessionOptions::default();
            let p = PhoneOptions {
                network,
                ..PhoneOptions::default()
            };
            p.apply(
                &mut s,
                BoardTraits {
                    mail,
                    stream,
                    sync,
                    ..BoardTraits::default()
                },
            );
            assert_eq!(s.net.cell.mailbox_on(), s.net.cell.mail_on(), "a mailbox is kept");
            (s.net.cell.mail_on(), s.net.cell.stream_on(), s.net.cell.sync_on())
        };
        let none = (false, false, false);
        assert_eq!(of(true, true, true, true), (true, true, true), "a phone with all three");
        assert_eq!(of(true, true, false, false), (true, false, false), "e-mail alone");
        assert_eq!(of(true, false, true, false), (false, true, false), "a player alone");
        assert_eq!(of(true, false, false, true), (false, false, true), "Sync alone");
        assert_eq!(of(true, false, false, false), none, "a phone with none of them");
        assert_eq!(of(false, true, true, true), none, "no network");
    }

    #[test]
    fn the_live_camera_and_microphone_become_live_spellings() {
        let o = PhoneOptions {
            camera: CameraChoice::Live,
            mic_file: "live".into(),
            ..PhoneOptions::default()
        };
        assert!(o.mic_live());
        assert_eq!(o.check(|_| false), None, "a live microphone is no WAV on disk");
        let mut so = SessionOptions::default();
        o.apply(
            &mut so,
            BoardTraits {
                camera: true,
                ..BoardTraits::default()
            },
        );
        assert!(so.camera.is_live() && so.camera.file().is_none());
        assert!(
            so.mic
                .as_ref()
                .is_some_and(ngfxe_emu_proto::options::MicOptions::is_live)
        );
        // which camera and microphone is the host's choice: the options name none, and keep what they are
        let back = PhoneOptions::from_toml(&o.to_toml(), &PhoneOptions::default()).unwrap();
        assert_eq!(back, o);
        assert!(!o.to_toml().contains("device"), "{}", o.to_toml());
        // a board without a camera gets no camera option, live or not
        let mut none = SessionOptions::default();
        o.apply(&mut none, BoardTraits::default());
        assert!(none.camera.scene.is_none());
    }

    /// A new phone asks for this computer's camera and microphone when it uses them: its session opens as with the test
    /// card and the built-in sample (no `--camera`, no `--mic`: the same options identity), the source kept as `ask` in
    /// its file; a file without the camera's or microphone's key keeps the earlier source; the defaults' move changes
    /// only the earlier defaults.
    #[test]
    fn a_new_phone_asks_for_the_camera_and_microphone_and_a_kept_one_keeps_its_source() {
        let new = PhoneOptions::default();
        assert_eq!((new.camera, new.mic_file.as_str()), (CameraChoice::Ask, MIC_ASK));
        assert!(new.asks() && new.mic_ask() && !new.mic_wav() && !new.mic_live());
        assert_eq!(new.check(|_| false), None, "asking is no file to find");
        let camera = BoardTraits {
            camera: true,
            ..BoardTraits::default()
        };
        let open = |p: &PhoneOptions| {
            let mut o = SessionOptions::default();
            p.apply(&mut o, camera);
            o
        };
        let card = PhoneOptions {
            camera: CameraChoice::Pattern,
            mic_file: MicSource::Sample,
            ..PhoneOptions::default()
        };
        assert_eq!(
            open(&new),
            open(&card),
            "the session of the test card and the built-in sample"
        );
        assert!(open(&new).camera.scene.is_none() && open(&new).mic.is_none());
        assert!(!card.asks());
        // its file says `ask`, and reads back so
        let text = new.to_toml();
        assert!(
            text.contains("camera = \"ask\"") && text.contains("mic_file = \"ask\""),
            "{text}"
        );
        assert_eq!(PhoneOptions::from_toml(&text, &PhoneOptions::default()).unwrap(), new);
        // a file without the keys: the test card and the built-in sample
        let old = PhoneOptions::from_toml("far_end = \"\"\nscale = 2\n", &PhoneOptions::default()).unwrap();
        assert_eq!((old.camera, old.mic_file.as_str()), (CameraChoice::Pattern, ""));
        let own =
            PhoneOptions::from_toml("camera = \"live\"\nmic_file = \"none\"\n", &PhoneOptions::default()).unwrap();
        assert_eq!((own.camera, own.mic_file.as_str()), (CameraChoice::Live, "none"));
        // the defaults' move: the earlier defaults to `ask`, the rest kept
        for (camera, mic, to) in [
            (CameraChoice::Pattern, "", (CameraChoice::Ask, MIC_ASK)),
            (CameraChoice::Live, "live", (CameraChoice::Live, "live")),
            (CameraChoice::None, "none", (CameraChoice::None, "none")),
            (CameraChoice::File, "a.wav", (CameraChoice::File, "a.wav")),
        ] {
            let mut o = PhoneOptions {
                camera,
                mic_file: mic.into(),
                ..PhoneOptions::default()
            };
            o.take_media_defaults();
            assert_eq!((o.camera, o.mic_file.as_str()), to);
        }
        // a board without a camera: nothing to ask for, nothing said
        let quiet = PhoneOptions {
            pop_port: String::new(),
            ..PhoneOptions::default()
        };
        assert_eq!(quiet.fitted(BoardTraits::default()), (quiet.clone(), Vec::new()));
    }

    /// A kept phone's `options.toml` holds the launcher's choices and no machine option: a file without `--dsp` opens a
    /// session with the HLE behind the MDI, and the options it opens with read back from a replay log's header as
    /// written.
    #[test]
    fn a_kept_phone_s_options_open_an_hle_session() {
        let written = PhoneOptions {
            sim: SimChoice::Pin,
            battery: BatteryChoice::Cell,
            ..PhoneOptions::default()
        }
        .to_toml();
        assert!(!written.contains("dsp"), "{written}");
        let kept = PhoneOptions::from_toml(&written, &PhoneOptions::default()).unwrap();
        let mut o = SessionOptions::default();
        kept.apply(
            &mut o,
            BoardTraits {
                battery_pack: true,
                camera: true,
                ir: true,
                cover: true,
                pop_port: true,
                cover_shell: "fun-shell",
                mail: true,
                stream: true,
                packet_slots: PdchSlots::Three,
                sync: true,
            },
        );
        assert_eq!(o.machine.dsp, ngfxe_emu_proto::options::DspChoice::Hle);
        let header = ngfxe_emu_proto::ReplayHeader {
            headset_jack: false,
            options: o.clone(),
            start_media: Vec::new(),
            rtc: None,
            blobs: Vec::new(),
            machine_behaviour: None,
        };
        let bytes = ngfxe_emu_proto::encode_replay_header(&header).unwrap();
        assert_eq!(ngfxe_emu_proto::decode_replay(&bytes).unwrap().0.options, o);
    }

    /// Options a board cannot honour are left out and reported, never refused; a board that has the parts gets the
    /// options unchanged and nothing reported.
    #[test]
    fn options_are_fitted_to_the_board_and_what_is_left_out_is_said() {
        let o = PhoneOptions {
            camera: CameraChoice::File,
            camera_file: "pictures/cat.png".into(),
            ir_tcp: "47001".into(),
            fbus_tcp: "47000".into(),
            link_log: true,
            battery: BatteryChoice::Cell,
            battery_percent: 40,
            ..PhoneOptions::default()
        };
        let whole = BoardTraits {
            battery_pack: true,
            camera: true,
            ir: true,
            cover: true,
            pop_port: true,
            cover_shell: "fun-shell",
            mail: true,
            stream: true,
            packet_slots: PdchSlots::Three,
            sync: true,
        };
        assert_eq!(o.fitted(whole), (o.clone(), Vec::new()), "a board with the parts");
        // a board with none of them: each left out and reported; the rest unchanged
        let (f, said) = o.fitted(BoardTraits::default());
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(said[0].contains("no camera") && said[0].contains("pictures/cat.png"));
        assert!(said[1].contains("no IrDA") && said[1].contains("47001"));
        assert!(said[2].contains("no battery pack") && said[2].contains("40 %"));
        assert_eq!(
            (f.camera, f.ir_tcp.as_str(), f.battery),
            (CameraChoice::Pattern, "", BatteryChoice::Pinned)
        );
        assert_eq!((f.fbus_tcp.as_str(), f.link_log), ("47000", true), "the cable stays");
        // what is left needs no file and opens a session the board takes: no camera scene, no IrDA link, no cell
        assert_eq!(f.check(|_| false), None);
        let mut so = SessionOptions::default();
        f.apply(&mut so, BoardTraits::default());
        assert!(so.camera.scene.is_none() && so.links.ir_tcp.is_none() && so.battery.cell.is_none());
        assert_eq!(so.links.fbus_tcp.as_deref(), Some("47000"));
        // this computer's camera on a phone without one; the test card and no module need no notice (nor does nothing
        // plugged in at the Pop-Port, a new phone's default, on a board without one)
        let live = PhoneOptions {
            camera: CameraChoice::Live,
            pop_port: String::new(),
            ..PhoneOptions::default()
        };
        assert_eq!(live.fitted(BoardTraits::default()).1.len(), 1);
        for camera in [CameraChoice::Pattern, CameraChoice::None] {
            let quiet = PhoneOptions {
                camera,
                pop_port: String::new(),
                ..PhoneOptions::default()
            };
            assert_eq!(quiet.fitted(BoardTraits::default()), (quiet.clone(), Vec::new()));
        }
    }

    /// The Pop-Port's accessory line is every phone's on a board whose Pop-Port takes identified accessories, empty
    /// whatever is kept plugged in, so the session's options and the phone's identity never depend on it. A file with
    /// `empty`, without the line, or without the key reads as nothing plugged in; a file naming an accessory plugs it
    /// in at each start. On a board whose Pop-Port takes none, a kept accessory is left out and reported.
    #[test]
    fn every_phone_has_the_pop_port_s_line_and_its_accessory_is_kept_plugged_in() {
        assert_eq!(PhoneOptions::default().pop_port, "");
        assert_eq!(PhoneOptions::default().pop_port_accessory(), None);
        let read = |text: &str| PhoneOptions::from_toml(text, &PhoneOptions::default()).unwrap();
        let before = read("sound = true\n");
        let ready = read("pop_port = \"empty\"\n");
        let without = read("pop_port = \"\"\n");
        let fitted = read("pop_port = \"car-kit\"\n");
        for (o, what) in [
            (&before, "before the field"),
            (&ready, "the line ready"),
            (&without, "without it"),
        ] {
            assert_eq!(o.pop_port, "", "{what}: nothing plugged in");
        }
        assert_eq!(
            fitted.pop_port_accessory(),
            Some("car-kit"),
            "fitted when made: plugged in"
        );
        // a folder read over another phone's options takes none of its accessory
        let over = PhoneOptions::from_toml("sound = true\n", &fitted).unwrap();
        assert_eq!(over.pop_port, "");
        let fits = |o: &PhoneOptions, pop_port: bool| {
            let mut s = SessionOptions::default();
            o.apply(
                &mut s,
                BoardTraits {
                    pop_port,
                    ..BoardTraits::default()
                },
            );
            s
        };
        let line = fits(&PhoneOptions::default(), true);
        assert_eq!(
            line.board
                .fitted
                .iter()
                .map(ngfxe_emu_proto::options::Fitted::spelling)
                .collect::<Vec<_>>(),
            ["pop-port=empty"]
        );
        for o in [&before, &ready, &without, &fitted] {
            assert_eq!(fits(o, true).board.fitted, line.board.fitted, "{:?}", o.pop_port);
            assert!(fits(o, false).board.fitted.is_empty());
        }
        // a start puts the kept accessory back, that one alone
        assert_eq!(fitted.kept_plug("pop-port", "car-kit", true), Some(true));
        assert_eq!(fitted.kept_plug("pop-port", "loopset", true), None);
        assert_eq!(ready.kept_plug("pop-port", "car-kit", true), None);
        assert_eq!(
            fitted.fitted(BoardTraits::default()).1.len(),
            1,
            "a car kit left out is said"
        );
        assert!(fitted.fitted(BoardTraits::default()).0.pop_port.is_empty());
        assert!(
            PhoneOptions::default().fitted(BoardTraits::default()).1.is_empty(),
            "nothing plugged in, nothing to say"
        );
        assert_eq!(read(&fitted.to_toml()), fitted);
    }

    /// The plugs a phone is left with are kept and restored at its next start: the charger and the headset plugged in,
    /// the SIM card taken out (only with a card fitted). A file without the plug keys starts with the charger and
    /// headset out and the card in, whatever options it is read over; the plugs never change the session's options.
    #[test]
    fn the_plugs_left_are_kept_and_put_back_at_the_next_start() {
        let d = PhoneOptions::default();
        assert!(!d.charger && !d.headset && !d.usb_cable && d.sim_holder);
        for (kind, acc) in [
            ("dc-jack", "charger"),
            ("pop-port", "headset"),
            ("pop-port", "usb-cable"),
            ("headset-jack", "headset"),
            ("sim-holder", "sim-card"),
        ] {
            assert_eq!(d.kept_plug(kind, acc, false), None, "{kind}: as a phone starts");
        }
        let left = PhoneOptions {
            charger: true,
            headset: true,
            sim_holder: false,
            ..PhoneOptions::default()
        };
        assert_eq!(left.kept_plug("dc-jack", "charger", false), Some(true));
        assert_eq!(left.kept_plug("pop-port", "headset", false), Some(true));
        assert_eq!(
            left.kept_plug("pop-port", "usb-cable", false),
            None,
            "the headset's own"
        );
        let cable = PhoneOptions {
            usb_cable: true,
            ..PhoneOptions::default()
        };
        assert_eq!(cable.kept_plug("pop-port", "usb-cable", false), Some(true));
        assert_eq!(cable.kept_plug("pop-port", "headset", false), None, "the cable's own");
        assert_eq!(PhoneOptions::from_toml(&cable.to_toml(), &d).as_ref(), Ok(&cable));
        assert!(!PhoneOptions::from_toml("sound = true\n", &cable).unwrap().usb_cable);
        assert_eq!(left.kept_plug("headset-jack", "headset", false), Some(true));
        assert_eq!(left.kept_plug("sim-holder", "sim-card", false), Some(false));
        let no_card = PhoneOptions {
            sim: SimChoice::None,
            ..left.clone()
        };
        assert_eq!(no_card.kept_plug("sim-holder", "sim-card", false), None);
        let back = PhoneOptions::from_toml(&left.to_toml(), &PhoneOptions::default()).unwrap();
        assert_eq!(back, left);
        let old = PhoneOptions::from_toml("sound = true\n", &left).unwrap();
        assert!(!old.charger && !old.headset && old.sim_holder, "a folder from before");
        let session = |p: &PhoneOptions| {
            let mut s = SessionOptions::default();
            p.apply(
                &mut s,
                BoardTraits {
                    pop_port: true,
                    ..BoardTraits::default()
                },
            );
            s
        };
        assert_eq!(session(&left), session(&d));
    }

    /// The board's cover: the cover its contacts take (the 3220's Fun Shell, the 5140's GPS shell) is fitted when the
    /// phone is made with it chosen; none on a board without contacts.
    #[test]
    fn the_cover_fitted_is_the_board_s_own() {
        let o = PhoneOptions {
            cover: true,
            pop_port: String::new(),
            ..PhoneOptions::default()
        };
        let fitted = |cover_shell: &'static str| {
            let mut s = SessionOptions::default();
            o.apply(
                &mut s,
                BoardTraits {
                    cover: !cover_shell.is_empty(),
                    cover_shell,
                    ..BoardTraits::default()
                },
            );
            s.board
                .fitted
                .iter()
                .map(ngfxe_emu_proto::options::Fitted::spelling)
                .collect::<Vec<_>>()
        };
        assert_eq!(fitted("fun-shell"), ["cover=fun-shell"]);
        assert_eq!(fitted("gps-shell"), ["cover=gps-shell"]);
        assert!(fitted("").is_empty());
    }
}
