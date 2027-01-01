// SPDX-License-Identifier: MPL-2.0

//! The phone as the window draws it: the board's keys (names in the board's order, each pressed or plugged, each with
//! what it is for), its displays and screen size, its form and poses, and the words that name the machine (title and
//! about text). The app's shell builds it from the board's card with no machine built (`ngfxe_app_shell::face`); the
//! page lays the phone out from it (`src/emulator/apps/ngfxe-app-ui/src/model/skin/layout.ts`). It never changes while
//! the phone runs; the status does.
//!
//! A key's index is its [`ngfxe_emu_proto::common::KeyId`]: the board's keypad order, which the session's key driver
//! and a replay log's key records use. A key's name is not what it is for: the power button, the headset's button and
//! the plugs find their key by function ([`Face::functions`], [`KeyFunction`]), so a phone that switches on with its
//! End key needs no key named `power`.
//!
//! Skins (`docs/architecture/apps.md#phone-skins`): the face carries, as plain data, every look of every package that
//! fits the phone ([`Face::skins`], the board's default picture look first): [`Skin`] with its views ([`SkinView`]: one
//! side's picture, file and hash, frame, and where it places each display, key, cap, light and move by index in the
//! face's lists) or a generic look's colours. A picture's bytes travel apart. The page chooses a look by the phone's
//! look and its options' reference (`@ngfxe/core`'s `skinFor`).
//!
//! The skin crate draws each outline once ([`SkinOutline`]): the face carries its SVG path data and its chord ring, so
//! the page draws one and hit-tests the other without parsing outlines. A look the app cannot draw (a 3D model) is
//! never in the face; the library names it ([`SkinKind::Model`]).

#![cfg_attr(
    feature = "ts",
    allow(
        clippy::large_stack_frames,
        reason = "ts-rs builds the Face declaration, with its keys' titles, in one frame. The two generated inline \
                  functions reserve 8,496 bytes or more each on x64 Windows in dev builds. Only the generator uses \
                  this feature"
    )
)]

use ngfxe_emu_proto::common::{KeyId, PlugAt};
use ngfxe_emu_proto::smart::Smart;
use serde::{Deserialize, Serialize};

use ngfxe_app_model::content::{SendWay, SendsFiles};
use ngfxe_app_model::input::KeyKind;
use ngfxe_app_model::keymap::Targets;
use ngfxe_app_model::stroke::Stroke;
use ngfxe_app_model::typing::Typing;

pub use crate::glass::{FaceGlass, GlassDetail};
pub use crate::lights::{DrawnLight, FaceEdge, FaceLight, FaceLightKind};

/// What a key is for, apart from its name (the board's key set's `ngfxe_desc::KeyFunction`, as data): what the phone's
/// commands find a key by.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum KeyFunction {
    /// The key that switches the phone on and off.
    Power,
    /// The headset's button.
    Hook,
    /// The charger's plug.
    Charger,
    /// A headset's plug.
    Headset,
    /// The plug of a USB cable.
    UsbCable,
    /// The SIM card out of its holder.
    SimOut,
}

impl KeyFunction {
    /// What a phone without a key for it lacks, as a notice's text.
    #[must_use]
    pub const fn what(self) -> &'static str {
        match self {
            KeyFunction::Power => "power key",
            KeyFunction::Hook => "headset button",
            KeyFunction::Charger => "charger connector",
            KeyFunction::Headset => "headset connector",
            KeyFunction::UsbCable => "USB connector",
            KeyFunction::SimOut => "SIM holder",
        }
    }
}

/// A sign printed on a key where it is its phone's own (the board's key set's `ngfxe_desc::Mark`, as data).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum KeyMark {
    /// Three bars, one under the other, a small wedge before the first.
    Bars,
    /// The programs: a ring, a dot and two bows that go round them.
    Programs,
    /// A dot in the key's middle: on an arm of a navigation key.
    Dot,
    /// A dot in the key's upper half.
    DotHigh,
    /// A dot in its lower half.
    DotLow,
    /// A triangle that points to the left.
    Triangle,
}

/// Where a key is on the phone: what a page that draws the phone without a picture lays the key out by (the board's key
/// set's `ngfxe_desc::KeyPlace`, as data).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum KeyPlace {
    /// On the navigation key.
    Nav {
        /// Which part of it.
        at: NavPart,
    },
    /// Beside the navigation key.
    Beside {
        /// The side of it.
        side: KeySide,
        /// Over or under its middle.
        half: KeyHalf,
    },
    /// On the keypad.
    Pad {
        /// The row: 1 to 4 the digits', 0 the row over them, 5 and on under them.
        row: u8,
        /// The column, 0 to 2 from the left.
        col: u8,
    },
    /// On an edge of the body.
    Edge {
        /// The edge.
        side: KeyEdge,
        /// Its order along it, from the top (on the top edge, from the left).
        slot: u8,
    },
    /// Beside the display, in a column of keys along one side of it.
    Display {
        /// The side of it.
        side: KeySide,
        /// Its order from the top, from 0.
        slot: u8,
    },
    /// On a keyboard, which has a key for each letter.
    Keyboard {
        /// Its row, from 0 at the top; its first row, for a key of several.
        row: u8,
        /// How far from the keyboard's left it begins, in eighths of a letter's key.
        start: u8,
        /// Its width, in eighths of a letter's key.
        width: u8,
        /// How many rows it is high.
        rows: u8,
        /// The part of a navigation key it is, where one stands among the keyboard's keys: its parts share one place.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "ts", ts(optional))]
        part: Option<NavPart>,
    },
}

/// A part of the navigation key.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NavPart {
    /// Its upper arm.
    Up,
    /// Its right arm.
    Right,
    /// Its lower arm.
    Down,
    /// Its left arm.
    Left,
    /// Its middle.
    Centre,
}

/// A side of the navigation key or of the display, as a person holding the phone sees it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum KeySide {
    /// The left.
    Left,
    /// The right.
    Right,
}

/// Over or under the navigation key's middle.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum KeyHalf {
    /// Over it.
    Upper,
    /// Under it.
    Lower,
}

/// An edge of the body that a key can be on, as a person holding the phone sees it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum KeyEdge {
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The top edge.
    Top,
}

/// How a phone's navigation key moves (the board's key set's `ngfxe_desc::NavKey`, as data): whether its directions are
/// one key, which a finger can push from one of them to the next without lifting.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum NavKey {
    /// Its directions aren't one key for four: up and down alone, as two keys or as one key's two ends, or none.
    #[default]
    Apart,
    /// One pad for the four directions, with a key in its middle or without.
    Pad,
    /// A joystick: a small stick, pushed towards a direction and pressed down.
    Stick,
}

impl NavKey {
    /// Whether a face leaves it out: it says only what a page can use.
    #[must_use]
    #[allow(clippy::trivially_copy_pass_by_ref, reason = "serde passes a field by reference")]
    pub const fn is_apart(&self) -> bool {
        matches!(self, NavKey::Apart)
    }
}

/// What a phone's power key switches (the board's key set's `ngfxe_desc::PowerKey`, as data).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PowerKey {
    /// The whole phone.
    #[default]
    Phone,
    /// Its telephone alone, which the status then tells of (`PhoneStatus::telephone`): the rest of the phone runs on.
    Telephone,
    /// The whole phone, through a list of the phone's own that the key opens: a person switches the phone off there, or
    /// holds the key on until the phone takes that row by itself. Held on a phone that is off, the key switches it on.
    List,
}

impl PowerKey {
    /// Whether a face leaves it out.
    #[must_use]
    #[allow(clippy::trivially_copy_pass_by_ref, reason = "serde passes a field by reference")]
    pub const fn is_phone(&self) -> bool {
        matches!(self, PowerKey::Phone)
    }
}

/// The phone as the window draws it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Face {
    /// The keys' names, in the board's order.
    pub names: Vec<String>,
    /// Each key's kind.
    pub kinds: Vec<KeyKind>,
    /// What each key is for, in the same order (none for most keys).
    #[serde(default)]
    pub functions: Vec<Vec<KeyFunction>>,
    /// The words the phone's user guide has for each key where they are the guide's own (a Navi key), in the same
    /// order; `null` for a key it names as the apps do. Omitted when it names none so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Option<String>>>", optional))]
    pub titles: Vec<Option<String>>,
    /// The sign printed on each key where it is the phone's own, in the same order; `null` for a key with the usual one
    /// of its name, which the page knows. Omitted when every key has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Option<KeyMark>>>", optional))]
    pub marks: Vec<Option<KeyMark>>,
    /// Each key's place on the phone where it is not the usual one of its name (a power key on the front), in the same
    /// order; `null` for a key in its usual place, which the page knows. Omitted when every key is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Option<KeyPlace>>>", optional))]
    pub places: Vec<Option<KeyPlace>>,
    /// How its navigation key moves: one pad or one stick for the four directions. Omitted for a phone with neither.
    #[serde(default, skip_serializing_if = "NavKey::is_apart")]
    #[cfg_attr(feature = "ts", ts(as = "Option<NavKey>", optional))]
    pub nav: NavKey,
    /// What its power key switches. Omitted where that is the whole phone.
    #[serde(default, skip_serializing_if = "PowerKey::is_phone")]
    #[cfg_attr(feature = "ts", ts(as = "Option<PowerKey>", optional))]
    pub power_key: PowerKey,
    /// How long the phone's software takes a press for a short one, milliseconds, where it reads one key at a time: a
    /// key pressed while another is down goes unread there. Omitted for a phone that reads both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub one_at_a_time: Option<u32>,
    /// What its keyboard types, for typing on it with the PC's by the character. Omitted for a phone without a key for
    /// each letter. Boxed: few phones have one, and a face is moved about by value on frames `clippy.toml` bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub typing: Option<Box<Typing>>,
    /// What it does with several of its keys, by a name that a line of the key map may have too (Home on a keyboard
    /// without a Home key). Omitted where it does nothing so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<Stroke>>", optional))]
    pub strokes: Vec<Stroke>,
    /// The screen's visible columns (the main display's: [`Face::displays`]' first).
    pub lcd_w: u16,
    /// Its visible rows.
    pub lcd_h: u16,
    /// The window's title (`ngfxe -- <board> -- <product> V <version>`).
    pub title: String,
    /// The machine described, a line each (*About this phone*).
    pub about: String,
    /// The phone's displays a skin places by id, the main one first (one, `main`, of the screen's size); names from the
    /// catalogue.
    #[serde(default)]
    pub displays: Vec<FaceDisplay>,
    /// What kind of body the phone has: a hint for the Generic phone's drawing and the panel's words.
    #[serde(default)]
    pub form: FaceForm,
    /// The phone's poses, its default first; empty for a phone of one shape, held upright.
    #[serde(default)]
    pub poses: Vec<FacePose>,
    /// Every look that fits the phone: its board's default picture look first, then the other built-in picture looks,
    /// the imported picture looks, the built-in Generic phone and generic looks, the imported generic looks, each
    /// package's looks in order. Never a look the app cannot draw (a 3D model).
    #[serde(default)]
    pub skins: Vec<Skin>,
    /// The phone's connectors in the board's order (`Board::connectors`): what a person may attach where, from which
    /// the *Phone* menu's accessory items and the running phone's configuration rows are made.
    #[serde(default)]
    pub connectors: Vec<FaceConnector>,
    /// The phone's lights in the order the lights' reports give them ([`crate::lights`]): the display's and keypad's on
    /// a phone without lights of its own, else its own list. A phone with a signalling light offers the stage's Phone
    /// lights (stored `lights`).
    #[serde(default)]
    pub lights: Vec<FaceLight>,
    /// The lights the phone's fitted accessories show that the machine never drives ([`DrawnLight`]): the app draws
    /// them; they are not in the lights' reports. Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<DrawnLight>>", optional))]
    pub drawn_lights: Vec<DrawnLight>,
    /// What a person may set of the phone's world while it runs (the catalogue's `ngfxe_catalogue::face::FaceSensor`):
    /// the 5140's compass heading and field, its temperature; [`crate::protocol::PhoneCommand::Sensor`] names one.
    /// Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<FaceSensor>>", optional))]
    pub sensors: Vec<FaceSensor>,
    /// The way the phone's menus take its browser to the operator's home page once the operator's settings are saved,
    /// in the menus' words (`Services › Home`, the catalogue's measured fact for the build): where an app offered over
    /// the air appears. Omitted where the build's is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub browser_home: Option<String>,
    /// The ways the phone takes content by (its build's content caps' transports, the cable first), each with what the
    /// person does on the phone first: what the install queue's *Send by* offers before anything is queued. Omitted
    /// where the build's are not known.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SendWay>>", optional))]
    pub send_ways: Vec<SendWay>,
    /// Its person sends files from it to a computer that is there for it (its build's content caps): this app's is, from
    /// the phone's start, and lists them (`received`). Omitted where none was seen to arrive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sends: Option<SendsFiles>,
    /// What it takes from a computer (its build's content caps), as the app says it before anything is chosen (`Java apps,
    /// ringtones, pictures and business cards`). Omitted where the build's are not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub takes: Option<String>,
    /// The way its contacts and calendar are synchronised with a computer ([`crate::protocol::Command::Synchronise`]), with
    /// what the person does on the phone first. Omitted where the build was not seen to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sync_way: Option<SendWay>,
    /// The further ways, each the person's to choose instead ([`crate::protocol::Command::Synchronise`]'s `over`).
    /// Omitted where there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SendWay>>", optional))]
    pub sync_also: Vec<SendWay>,
    /// It shows nothing at the end of such a synchronisation, and takes the next one at once: no result is to be
    /// acknowledged on it.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub sync_quiet: bool,
    /// Why its own Sync program is not used over the network ([`FaceAbilities::sync`] is then `no`), in whole sentences.
    /// Omitted where it is, or where it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub sync_off: Option<String>,
    /// Its own files can be read from its flash (*Phone content*, *Export all content…*).
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub files: bool,
    /// It has a slot for a memory card.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub card_slot: bool,
    /// The letter the phone's programs know that card's drive by (`E`), where they know drives and files go onto it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub card_drive: Option<char>,
    /// The way the phone's menus reach the files of its memory card, in the menus' words (`Menu › Tools › File mngr.,
    /// then press right to reach the memory card`, the catalogue's fact for the model): where a person opens a file an
    /// app put on the card. Omitted where it is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub card_menu: Option<String>,
    /// An app it installs from its memory card can stand in its menu under a number until the phone is restarted, one
    /// sent over Bluetooth does not (the catalogue's fact for the model). Omitted where none has, or it is not known.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub card_apps_numbered: bool,
    /// Where the phone's menus turn the reception of cell broadcasts on and choose their topics, in the menus' words
    /// (`Messages › Info messages`, the catalogue's fact for the model): a phone with it is offered them. Omitted where
    /// it is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub broadcast_menu: Option<String>,
    /// Where the phone's menus clear the pages its browser keeps, in the menus' words (`Services › Clear the cache`, the
    /// catalogue's fact for the model): its browser shows a page it has opened before without asking the network again.
    /// Omitted where it asks again, or it is not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub cache_menu: Option<String>,
    /// The phone shows a broadcast only if that came on the air after its topic was turned on there (the catalogue's
    /// fact for the model). Omitted where one on the air before is shown too, or it is not known.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub broadcast_topic_first: bool,
    /// Where the phone's gallery uploads pictures to a server whose address a person types in there, in the menus' words
    /// (`Gallery › Images › Options › Image uploader`, the catalogue's fact for the model): the operator has a server for
    /// it. Omitted for a phone without such a program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub upload_menu: Option<String>,
    /// The way the menus reach the access point of the phone's streaming player, in the menus' words (`RealOne › Options ›
    /// Settings › Connection › Network`, the catalogue's fact for the model), where a person has to choose one before it
    /// plays. Omitted for a player that takes it from the operator, and where there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub stream_menu: Option<String>,
    /// The special texts the phone takes for what they hold (the catalogue's fact for the model): the ones it is
    /// offered. Omitted where they are not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional, type = "SmartKind[]"))]
    pub special_texts: Option<Vec<Smart>>,
    /// The phone shows a flash text as it comes (the catalogue's fact for the model). Omitted where it keeps one as any
    /// other text, or it is not known.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub flash_texts: bool,
    /// It has a buzzer, whose sound a person may choose (its options' `buzzer`,
    /// [`crate::protocol::PhoneCommand::Buzzer`]). Omitted where it has none.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub buzzer: bool,
    /// It has Bluetooth: a wireless headset may be near it (its options' `bluetooth_headset`,
    /// [`crate::protocol::Command::Headset`]). Omitted where it has none.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub bluetooth: bool,
    /// What the phone can do that not every phone can.
    #[serde(default)]
    pub abilities: FaceAbilities,
}

/// What a phone can do that not every phone can, from its model's facts, its builds' and its board's: an app leaves out
/// the actions its phone can never use. What is not known counts as able (the default): the app offers it, and the
/// phone or the core answers.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(default)]
pub struct FaceAbilities {
    /// It receives, shows and sends multimedia messages.
    pub multimedia: bool,
    /// It installs and runs Java apps.
    pub java: bool,
    /// It has a browser, which opens WAP pages at least: a service message's page.
    pub browser: bool,
    /// Its browser reads HTML pages. One that reads WML alone opens hardly a site of today's web as served, so a new
    /// phone with it starts with pages converted.
    pub html: bool,
    /// Some HTML pages, as their sites send them, end its browser by themselves, so a new phone with it starts with
    /// pages converted. Not known counts as none.
    pub pages_end_browser: bool,
    /// An article of today's web, as its site sends it, shows no text for a minute and longer, so a new phone with it
    /// starts with pages converted. Not measured counts as no.
    pub pages_slow: bool,
    /// How long it takes from switched on until its idle screen stands, seconds of its own time, where that is a minute and
    /// longer. It then starts fast where the person has not chosen ([`FaceAbilities::starts_fast`]), and that long.
    /// `None`: no such start was seen.
    pub long_start_s: Option<u8>,
    /// It keeps files: it has a file system. One without has its lists alone in *Phone content* ([`FaceAbilities::lists`]).
    pub files: bool,
    /// The lists it gives a computer over its cable. An app leaves the others out, and says so.
    pub lists: CableLists,
    /// It takes content a person installs from a computer (*Install content…*, a dropped file): some build of its model
    /// has a way in for some kind.
    pub content: bool,
    /// A computer reaches its folders over a link while it runs: files are put into them, folders are made, and both are
    /// deleted, and its contacts, messages, calendar and calls are read over it. Otherwise a phone with a slot for a memory
    /// card has files added and deleted there alone, and its lists are read from its files.
    pub folders: bool,
    /// A computer reaches its drives over a link while it runs, its own memory and its memory card: files are put onto
    /// them, folders are made, and both are deleted, with the phone on. Its lists are still read from its files.
    #[serde(skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub drives: bool,
    /// It has a camera.
    pub camera: bool,
    /// It has infrared (IrDA), which a computer's program may reach. One without has the cable alone.
    pub infrared: bool,
    /// It has packet data, so it reaches the internet: its browser, its Java apps, its multimedia messages. One without
    /// has the operator's calls and texts alone, and the app offers no internet for it.
    pub packet_data: bool,
    /// Its battery can start at a given charge and drain (Configuration's *Charged to*). Otherwise its battery stays
    /// full.
    pub battery_charge: bool,
    /// Its own e-mail program, for which the emulated operator has a mailbox. Not known counts as none.
    pub mail: FaceProgram,
    /// Its streaming player, for which the emulated operator's home page has a link to a clip. Not known counts as none.
    pub stream: FaceProgram,
    /// Its own Sync program, for which the emulated operator has a service. Not known counts as none.
    pub sync: FaceProgram,
}

/// A program of the phone's own that uses a service on the network ([`FaceAbilities::mail`],
/// [`FaceAbilities::stream`], [`FaceAbilities::sync`]).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FaceProgram {
    /// None, or none known.
    #[default]
    No,
    /// One whose settings a person types in or chooses in its menus.
    Typed,
    /// One that also takes the operator's settings over the air.
    Sent,
    /// As `sent`, once the phone was made ready for them ([`crate::protocol::Command::Synchronise`] with `air`): they are
    /// asked for by themselves, after that.
    SentAlone,
}

/// Which lists of a person's data a phone gives a computer over its cable, each named as
/// [`PersonalList`](ngfxe_app_model::personal::PersonalList) names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(default)]
pub struct CableLists {
    /// Its contacts, its own at least.
    pub contacts: bool,
    /// Its text messages.
    pub messages: bool,
    /// Its calendar.
    pub calendar: bool,
    /// Its calls.
    pub calls: bool,
}

impl Default for CableLists {
    fn default() -> CableLists {
        CableLists {
            contacts: true,
            messages: true,
            calendar: true,
            calls: true,
        }
    }
}

impl FaceAbilities {
    /// Whether the phone starts as fast as the host can: as its person `chose` for every phone, else as this phone's own
    /// start asks for ([`FaceAbilities::long_start_s`]).
    #[must_use]
    pub fn starts_fast(&self, chose: Option<bool>) -> bool {
        chose.unwrap_or(self.long_start_s.is_some())
    }
}

impl Default for FaceAbilities {
    fn default() -> FaceAbilities {
        FaceAbilities {
            multimedia: true,
            java: true,
            browser: true,
            html: true,
            pages_end_browser: false,
            pages_slow: false,
            long_start_s: None,
            files: true,
            lists: CableLists::default(),
            content: true,
            folders: true,
            drives: false,
            camera: true,
            infrared: true,
            packet_data: true,
            battery_charge: true,
            mail: FaceProgram::No,
            stream: FaceProgram::No,
            sync: FaceProgram::No,
        }
    }
}

/// A setting of the phone's world ([`Face::sensors`]): its name, the session's sensor id, its unit and its range.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FaceSensor {
    /// Its name, fixed once given (`heading`, `field`, `temperature`): what a command names it by.
    pub name: String,
    /// The session's sensor id (`ngfxe_emu_proto::common::SensorId`).
    pub id: u16,
    /// The value's unit (`0.1 degree`).
    pub unit: String,
    /// The least value.
    pub min: i32,
    /// The greatest value.
    pub max: i32,
    /// A control's step.
    pub step: i32,
    /// The value the machine starts with.
    pub default: i32,
}

impl Face {
    /// The setting of the phone's world named `name` ([`Face::sensors`]).
    #[must_use]
    pub fn sensor(&self, name: &str) -> Option<&FaceSensor> {
        self.sensors.iter().find(|s| s.name == name)
    }
}

/// A connector of the phone: its id, its kind, the accessories it takes and the one in it when the phone is made.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FaceConnector {
    /// Its id, fixed once given (`charger-jack`, `pop-port`, `sim`): what a plug command names.
    pub id: String,
    /// What kind of socket it is (`dc-jack`, `pop-port`, `sim-holder`): where a page shows it.
    pub kind: String,
    /// The accessories it takes, in order.
    pub options: Vec<FaceAccessory>,
    /// The accessory in it when the phone is made, by id; null: empty.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub default: Option<String>,
}

/// An accessory a connector takes: its id, its name, the key that carries it, and the words for it while plugged in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FaceAccessory {
    /// Its id, fixed once given (`charger`, `headset`, `sim-card`).
    pub id: String,
    /// Its name for people (`Charger`, `SIM card`).
    pub title: String,
    /// The plug key that carries it, by its index in [`Face::names`] (the key a person presses for it); null: none.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub key: Option<u16>,
    /// The words for it while it is in (`plugged in`, `in the holder`).
    pub inside: String,
    /// It identifies itself on the Pop-Port's accessory line: plugged in and pulled out by the plug command, not by a
    /// key (every phone whose Pop-Port takes it has the line; its options' `pop_port` keeps the one plugged in).
    #[serde(default)]
    pub identified: bool,
}

/// One display of the phone: its id, what a skin's screen names, and its visible size.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FaceDisplay {
    /// Its id (`main`, `cover`).
    pub id: String,
    /// Its visible columns.
    pub w: u16,
    /// Its visible rows.
    pub h: u16,
    /// A person touches it with a finger or a pen ([`Command`](crate::protocol::Command)'s `touch`). Omitted where not.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub touch: bool,
    /// Its columns at the right edge where the phone's software writes what the keys beside it do. Omitted where it
    /// writes no such words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub commands: Option<u16>,
    /// How its glass looks, on a monochrome display: the shape of its cells and its colours. Omitted on a colour one,
    /// whose square pixels show the phone's own colours.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub glass: Option<FaceGlass>,
}

/// What kind of body a phone has: a hint for the Generic phone's drawing and the panel's words only.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "kebab-case")]
pub enum FaceForm {
    /// A bar: one body, one pose.
    #[default]
    Bar,
    /// A fold (a clamshell).
    Fold,
    /// A slide.
    Slide,
    /// A keypad that opens to a full keyboard (the 6800's).
    FlipKeyboard,
    /// A swivel.
    Swivel,
    /// A twist.
    Twist,
    /// A fold whose display also turns (the N90's).
    FoldTwist,
    /// A communicator: a phone's face closed, another machine to look at open.
    Communicator,
}

/// One pose of the phone: an arrangement of its body as its switches report it, what is seen and reached in it, and the
/// poses one switch away.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct FacePose {
    /// Its id (`closed`, `open`): what a skin's view names.
    pub id: String,
    /// Its name for people (`Closed`).
    pub title: String,
    /// Whether the firmware senses it (an unsensed pose belongs to the look alone, chosen by the person).
    pub sensed: bool,
    /// The displays seen in it, by their index in [`Face::displays`].
    pub displays: Vec<usize>,
    /// The keys reached in it, by their index in [`Face::names`].
    pub keys: Vec<usize>,
    /// The keys the phone's software leaves unanswered in it, by their index in [`Face::names`]: what the page offers
    /// them for says that the phone has to be moved first. Omitted where there is none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<usize>>", optional))]
    pub unanswered: Vec<usize>,
    /// The poses one switch change away (the graph's edges), by their index in [`Face::poses`].
    pub next: Vec<usize>,
    /// How a person holds the phone in it, said for every pose.
    pub hold: FaceHold,
}

/// How a phone lies in a person's hands in a pose, from the way its usual face stands (the board's `ngfxe_desc::Hold`,
/// as data): what an app on a small screen turns it by. Which way it lies is the phone's; which way round a page draws
/// it on a screen held sideways is the page's.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FaceHold {
    /// As its usual face stands.
    #[default]
    Upright,
    /// Tipped a quarter to the right: the top of its usual face at the right hand.
    Right,
}

/// What a look is (`ngfxe_skin::v5::Kind`, as data).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinKind {
    /// Pictures of the phone, a view each: photos or drawings.
    #[default]
    Picture,
    /// The phone drawn from its face in the look's colours (saved as `drawn`).
    Generic,
    /// A 3D model, which this version does not draw: a library's row names it, and no face carries it.
    Model,
}

/// One of a generic look's colours: its name (`ngfxe_skin::v5::Colours::NAMES`) and its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinColour {
    /// Its name (`body_top`, `key`, …).
    pub name: String,
    /// Red, green, blue.
    pub rgb: [u8; 3],
}

/// A picture file's format, as the page loads it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinFormat {
    /// JPEG.
    #[default]
    Jpeg,
    /// PNG.
    Png,
    /// WebP (a built-in skin's cutout: lossless, with an alpha channel).
    Webp,
    /// An SVG drawing: drawn as an image, never put into the page's document.
    Svg,
}

/// A rectangle of a picture's pixels: `[x, y, w, h]`.
pub type SkinRect = [u16; 4];

/// An outline on a picture, in its pixels, as the skin crate draws it (`ngfxe_skin::ring::Ring`): the page draws and
/// hit-tests it without parsing outlines.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinOutline {
    /// Its SVG path data: absolute `M L C Z`, numbers to thousandths of a pixel (`Ring::d`).
    pub d: String,
    /// Its chord ring: the points it is cut into (`Ring::chords`), each to a thousandth of a pixel, the last joined to
    /// the first and not repeated. A point is inside by the even-odd rule over them
    /// (`ngfxe_skin::ring::chords_contain`).
    pub chords: Vec<[f64; 2]>,
}

impl Eq for SkinOutline {}

/// A key a view places.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinKey {
    /// The key's index in [`Face::names`].
    pub key: usize,
    /// Where it is.
    pub outline: SkinOutline,
}

/// Where a view draws a display (`ngfxe_skin::v5::Screen`, as data).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinScreen {
    /// The display's index in [`Face::displays`].
    pub display: usize,
    /// Where the emulated screen is drawn, in the picture's pixels.
    pub rect: SkinRect,
    /// How far the display's picture is turned, clockwise: 0, 90, 180 or 270.
    pub rotate: u16,
}

/// A place on a view that is grabbed to change the pose (`ngfxe_skin::v5::Move`, as data).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinMove {
    /// The pose it leads to, by its index in [`Face::poses`].
    pub to: usize,
    /// Where it is.
    pub outline: SkinOutline,
}

/// Which side of the phone a view shows (`ngfxe_skin::v5::Side`, as data).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum SkinSide {
    /// From its front.
    #[default]
    Front,
    /// From behind.
    Back,
    /// From its left.
    Left,
    /// From its right.
    Right,
    /// From above.
    Top,
    /// From below.
    Bottom,
    /// An oblique picture.
    Angle,
}

/// One view of a picture look as the window needs it: one side's picture (its fields, frame and scale), its screens,
/// keys, caps, lights and moves, where its picture shades the glass, and the picture's credit.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinView {
    /// Its name, unique in its look: its side, then `@` and its poses joined by `+` if it names any (`front`,
    /// `front@open`, `back@closed+open`).
    pub id: String,
    /// The side it shows.
    pub side: SkinSide,
    /// The poses it is shown in, by their index in [`Face::poses`]; empty: every pose.
    pub poses: Vec<usize>,
    /// Its button's label: its side's (`Front`), with its poses if it names any.
    pub title: String,
    /// The picture's credit line, with its year where known (`Nokia press image, 2003`).
    pub credit: String,
    /// The picture's file in its package (`grey-front.webp`); a built-in one is beside the page at
    /// `skins/<package>/<file>`.
    pub file: String,
    /// Its SHA-256, lower-case hex, computed from the file.
    pub sha256: String,
    /// Its size in bytes.
    pub bytes: u64,
    /// Its format.
    pub format: SkinFormat,
    /// Its pixel size, across and down (an SVG drawing's: its `viewBox`).
    pub size: [u16; 2],
    /// The part of the picture the window shows.
    pub frame: SkinRect,
    /// Picture pixels per millimetre of the phone (`8.73`), where the package gives it: what lines up a phone's poses.
    pub scale: Option<f64>,
    /// Where it draws the phone's displays.
    pub screens: Vec<SkinScreen>,
    /// The keys it places.
    pub keys: Vec<SkinKey>,
    /// Where it is grabbed to change the pose.
    pub moves: Vec<SkinMove>,
    /// Where it shows the phone's lights: each a face's light or group, its outline and glow. Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinLight>>", optional))]
    pub lights: Vec<SkinLight>,
    /// The caps that carry several of its keys (a rocker, a navigation key's directions, a soft key and a call key on
    /// one piece): a held or hovered key of one is drawn along the cap's edge, fading across the cuts between its keys.
    /// Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinCap>>", optional))]
    pub caps: Vec<SkinCap>,
    /// Where its picture lays the frame's shade on the glass (its cutout's `shade`, `docs/formats/skin.md#shade`): the
    /// windows it lays it over, each screen's box and the holes round it. A page that draws a monochrome display flat
    /// leaves the picture out there. Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(as = "Option<Vec<SkinOutline>>", optional))]
    pub shade: Vec<SkinOutline>,
}

impl Eq for SkinView {}

/// One cap of a view carrying several keys (`ngfxe_skin::v5::Cap`, as data): its keys, its outline and the hole another
/// key sits in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinCap {
    /// Its keys, by index in [`Face::names`] (each placed in the view, its outline its part of the cap).
    pub keys: Vec<usize>,
    /// Its outline.
    pub outline: SkinOutline,
    /// The hole in it, where another key sits.
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub hole: Option<SkinOutline>,
}

/// Where a view shows a phone light: by the id of a face's light ([`Face::lights`]) or a group of them, an outline on
/// the view's picture and its glow, or a picture of the phone with it on. The page lights it at the level and colour of
/// the lights it names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinLight {
    /// The face's light or group it shows (`grip.upper-left`, `keypad`).
    pub light: String,
    /// Where on the view's picture, in its pixels.
    pub outline: SkinOutline,
    /// How far its glow spreads, picture pixels (0 to 64).
    pub glow: u8,
    /// The phone with this light on: a picture of the view's picture's size, transparent where the light changes
    /// nothing, faded in over the view's picture by the light's level in place of a glow. Omitted where the skin brings
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub lit: Option<SkinPicture>,
}

/// A picture of a skin's package a page loads besides a view's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SkinPicture {
    /// Its file in its package (`blue-front-keypad-lit.webp`), beside the view's.
    pub file: String,
    /// Its SHA-256, lower-case hex, computed from the file.
    pub sha256: String,
    /// Its format.
    pub format: SkinFormat,
}

/// A look as the window needs it (`ngfxe_skin::v5`): its package and look id, kind, names, and its views (a picture
/// look) or colours (a generic look).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Skin {
    /// Its package's id (`rh-20`).
    pub package: String,
    /// Its id in the package (`grey`). A choice names it `package/id`.
    pub id: String,
    /// What it is.
    pub kind: SkinKind,
    /// Imported by the person (the configuration folder's `skins/`, the browser's storage), not built in.
    pub installed: bool,
    /// Its short name in a chooser (`Dark grey`).
    pub title: String,
    /// Its package's title, a line for people (a tooltip, the About box).
    pub package_title: String,
    /// The dot a chooser shows beside its title: red, green, blue.
    pub swatch: Option<[u8; 3]>,
    /// A picture look's views in the package's order (in a pose, its default view is the first of side `front`).
    pub views: Vec<SkinView>,
    /// A generic look's colours (any left out is the window's own).
    pub colours: Vec<SkinColour>,
}

impl Skin {
    /// How a choice names it: `package/id`.
    #[must_use]
    pub fn reference(&self) -> String {
        if self.package.is_empty() {
            self.id.clone()
        } else {
            format!("{}/{}", self.package, self.id)
        }
    }
}

impl Face {
    /// How the main display's glass looks, on a phone with a monochrome one.
    #[must_use]
    pub fn glass(&self) -> Option<&FaceGlass> {
        self.displays.first()?.glass.as_ref()
    }

    /// The display a person touches, by its index in [`Face::displays`]; `None` on a phone without a touch screen.
    #[must_use]
    pub fn touch_screen(&self) -> Option<u8> {
        let at = self.displays.iter().position(|d| d.touch)?;
        u8::try_from(at).ok()
    }

    /// The names as `&str`, for the layout and the translator.
    #[must_use]
    pub fn name_refs(&self) -> Vec<&str> {
        self.names.iter().map(String::as_str).collect()
    }

    /// What the lines of a key map may name on the phone.
    #[must_use]
    pub fn targets(&self) -> Targets {
        let presses = |s: &Stroke| {
            s.is_name_of()
                .and_then(|k| self.names.get(k))
                .unwrap_or(&s.name)
                .clone()
        };
        Targets {
            phone: self.names.clone(),
            strokes: self.strokes.iter().map(|s| (s.name.clone(), presses(s))).collect(),
        }
    }

    /// A key's index by name.
    #[must_use]
    pub fn key(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// The index of the key that holds `function` (the first, if two do).
    #[must_use]
    pub fn key_with(&self, function: KeyFunction) -> Option<usize> {
        self.functions.iter().position(|f| f.contains(&function))
    }

    /// Whether the key at `index` holds `function`.
    #[must_use]
    pub fn has(&self, index: usize, function: KeyFunction) -> bool {
        self.functions.get(index).is_some_and(|f| f.contains(&function))
    }

    /// The plug the plug key at `index` moves (the accessory at its connector, by their ids; the window flips it from
    /// the machine's own state); `None` for a key no connector's accessory names.
    #[must_use]
    pub fn plug_of(&self, index: usize) -> Option<PlugAt> {
        self.connectors.iter().find_map(|c| {
            c.options
                .iter()
                .find(|a| a.key.is_some_and(|k| usize::from(k) == index))
                .map(|a| PlugAt::new(&c.id, &a.id))
        })
    }

    /// The accessory `accessory` at the connector `connector`, both by id, with the connector: what a plug command
    /// names.
    #[must_use]
    pub fn accessory_at(&self, connector: &str, accessory: &str) -> Option<(&FaceConnector, &FaceAccessory)> {
        let c = self.connectors.iter().find(|c| c.id == connector)?;
        c.options.iter().find(|a| a.id == accessory).map(|a| (c, a))
    }

    /// The session's id of a key.
    #[must_use]
    pub fn key_id(index: usize) -> KeyId {
        KeyId(u16::try_from(index).unwrap_or(u16::MAX))
    }

    /// The keys of the keymat as the launcher counts "N keys": every pressed key but the power key and the headset's
    /// button (found by function), never a plug.
    #[must_use]
    pub fn key_count(&self) -> usize {
        self.kinds
            .iter()
            .enumerate()
            .filter(|(i, k)| {
                **k == KeyKind::Press && !self.has(*i, KeyFunction::Power) && !self.has(*i, KeyFunction::Hook)
            })
            .count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key is found by what it is for, whatever it is named: here the End key switches the phone on, and the plugs
    /// have names of their own.
    #[test]
    fn keys_and_accessories() {
        let f = Face {
            names: ["1", "lsk", "end", "button", "dc", "card"].map(String::from).to_vec(),
            kinds: vec![
                KeyKind::Press,
                KeyKind::Press,
                KeyKind::Press,
                KeyKind::Press,
                KeyKind::Plug,
                KeyKind::Plug,
            ],
            functions: vec![
                vec![],
                vec![],
                vec![KeyFunction::Power],
                vec![KeyFunction::Hook],
                vec![KeyFunction::Charger],
                vec![KeyFunction::SimOut],
            ],
            ..Face::default()
        };
        assert_eq!(f.key("end"), Some(2));
        assert_eq!(f.key("power"), None);
        assert_eq!(f.key_with(KeyFunction::Power), Some(2));
        assert_eq!(f.key_with(KeyFunction::Hook), Some(3));
        assert_eq!(f.key_with(KeyFunction::Headset), None);
        assert!(f.has(2, KeyFunction::Power) && !f.has(2, KeyFunction::Hook) && !f.has(9, KeyFunction::Power));
        assert_eq!(Face::key_id(4), KeyId(4));
        assert_eq!(
            f.key_count(),
            2,
            "the keymat's: not the power key, the headset's button or a plug"
        );
        // the plugs, by the face's connectors: each accessory with the key that carries it
        let f = Face {
            connectors: vec![
                FaceConnector {
                    id: "dc".into(),
                    kind: "dc-jack".into(),
                    options: vec![FaceAccessory {
                        id: "charger".into(),
                        title: "Charger".into(),
                        key: Some(4),
                        inside: "plugged in".into(),
                        identified: false,
                    }],
                    default: None,
                },
                FaceConnector {
                    id: "holder".into(),
                    kind: "sim-holder".into(),
                    options: vec![FaceAccessory {
                        id: "sim-card".into(),
                        title: "SIM card".into(),
                        key: Some(5),
                        inside: "in the holder".into(),
                        identified: false,
                    }],
                    default: Some("sim-card".into()),
                },
            ],
            ..f
        };
        assert_eq!(f.plug_of(4), Some(PlugAt::new("dc", "charger")));
        assert_eq!(f.plug_of(5), Some(PlugAt::new("holder", "sim-card")));
        assert_eq!(f.plug_of(3), None);
        assert_eq!(f.plug_of(0), None);
        assert_eq!(f.plug_of(9), None);
        assert_eq!(f.accessory_at("holder", "sim-card").map(|(_, a)| a.key), Some(Some(5)));
        assert!(f.accessory_at("holder", "charger").is_none() && f.accessory_at("cover", "charger").is_none());
        // a face read without its functions has none: its keys still press by index
        let old: Face =
            serde_json::from_str(r#"{"names":["1"],"kinds":["press"],"lcd_w":1,"lcd_h":1,"title":"","about":""}"#)
                .expect("the older shape reads");
        assert_eq!((old.functions.len(), old.key_with(KeyFunction::Power)), (0, None));
    }

    /// A face that does not say what its phone can do (an older one) counts as able to do all of it, and one that says
    /// a part of it as able to do the rest.
    #[test]
    fn what_a_face_does_not_say_counts_as_able() {
        let read = |abilities: &str| -> FaceAbilities {
            let face =
                format!(r#"{{"names":["1"],"kinds":["press"],"lcd_w":1,"lcd_h":1,"title":"","about":""{abilities}}}"#);
            serde_json::from_str::<Face>(&face).expect("a face").abilities
        };
        let all = FaceAbilities::default();
        assert!(all.multimedia && all.java && all.browser && all.html && all.files);
        assert!(all.content && all.folders && all.camera);
        assert_eq!(read(""), all);
        assert_eq!(
            read(r#","abilities":{"java":false}"#),
            FaceAbilities { java: false, ..all }
        );
        let CableLists {
            contacts,
            messages,
            calendar,
            calls,
        } = all.lists;
        assert!(contacts && messages && calendar && calls);
        let lists = read(r#","abilities":{"lists":{"calls":false}}"#).lists;
        assert_eq!(
            lists,
            CableLists {
                calls: false,
                ..all.lists
            }
        );
    }
}
