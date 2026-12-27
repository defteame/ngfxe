// SPDX-License-Identifier: MPL-2.0

//! Content install (`docs/architecture/apps.md#content-install`): what a person drops onto the phone (a Java app, a
//! tone, a picture, a card) as a queue the frontends show, each item going
//!
//! checked (its kind from its bytes, the suite's check, a JAD made for a lone JAR, the running build's content caps) →
//! waiting for the link (the person's step, when the route needs one: turning infrared on; a PC tool holding the cable)
//! → sending n % → waiting for the phone (it checks and files what it got) → installed (where, and what the phone asks
//! now), or refused with the reason (ours, the phone's, or the link's).
//!
//! This module is the flow's data on every target and feature: the files a frontend hands over ([`ContentFile`]), the
//! commands it gives the queue ([`QueueCmd`]), the view it shows ([`ContentView`]), and what the running phone's cables
//! and the PC module exchange once a slice ([`cable`]). The flow itself (`flow::Flow`, feature `content`) turns dropped
//! files into install plans (`ngfxe-content`) and runs their jobs on the virtual PC (`ngfxe-pc`, through the frontend's
//! `flow::PcPort`): one implementation for the desktop, the CLI and the browser's PC module.
//!
//! The route is the build's first for the kind (`ngfxe_desc::content::ContentCaps`: the cable, through the Phonet file
//! system as the phone files its own content, then infrared folder browsing, then the inbox; the phone's own reader
//! first for a card or a calendar entry \[S\]); where the build offers more than one, the person may choose another
//! ([`QueueCmd::Route`]). The way new items take is the phone's kept *Send by* where their kind has it
//! ([`QueueCmd::Prefer`], `options::PhoneOptions::send_by`), else that first route.

#![cfg_attr(
    feature = "ts",
    allow(
        clippy::large_stack_frames,
        reason = "ts-rs's derive builds a large type's declaration in one frame (Stage, more than 16 KiB); the feature \
                  is the generator's alone"
    )
)]

use serde::{Deserialize, Serialize};

pub mod cable;
#[cfg(feature = "content")]
pub mod changes;
#[cfg(feature = "content")]
pub mod flow;
pub mod headset;
#[cfg(feature = "content")]
pub mod module;
pub mod received;
#[cfg(feature = "content")]
pub mod syncs;
#[cfg(feature = "content")]
pub mod tasks;

/// A content kind by its name's extension ([`KINDS`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ContentKind {
    /// The extension, lower case.
    pub ext: &'static str,
    /// Whether *Install content…*'s picker offers it.
    pub offered: bool,
    /// What it is, in the page's words (`a Java app`).
    pub words: &'static str,
}

const fn kind(ext: &'static str, offered: bool, words: &'static str) -> ContentKind {
    ContentKind { ext, offered, words }
}

/// The content kinds by extension (`ngfxe_content::sniff`'s kinds: a Java app and its descriptor, a Symbian app,
/// pictures, tones, an AMR recording, music and video clips, a card, a calendar entry), and the phones' media no phone
/// here opens (an M4A, a WAV, an MP4, a theme), which are content too: a phone says why it does not take one. The
/// picker offers the kinds a phone takes; a build that takes no kind of them says so in the install flow. Both hosts
/// route a drop by it (the desktop's core, the page's `dropRoute`), the picker offers it, and an import sends matching
/// files to *Install content…*; the page gets them from `gen ts` (`CONTENT_EXTS`, `CONTENT_OFFERED`).
pub static KINDS: [ContentKind; 23] = [
    kind("jar", true, "a Java app"),
    kind("jad", true, "a Java app's descriptor"),
    kind("sis", true, "a Symbian app"),
    kind("jpg", true, "a picture"),
    kind("jpeg", true, "a picture"),
    kind("gif", true, "a picture"),
    kind("png", true, "a picture"),
    kind("bmp", true, "a picture"),
    kind("wbmp", true, "a picture"),
    kind("mid", true, "a ringtone"),
    kind("midi", true, "a ringtone"),
    kind("nrt", true, "a ringtone"),
    kind("ott", true, "a ringtone"),
    kind("amr", true, "a recording"),
    kind("vcf", true, "a business card"),
    kind("vcs", true, "a calendar entry"),
    kind("mp3", true, "music"),
    kind("aac", true, "music"),
    kind("3gp", true, "a video clip"),
    kind("m4a", false, "music"),
    kind("wav", false, "a sound"),
    kind("mp4", false, "a video"),
    kind("nth", false, "a theme"),
];

/// The names the list of phones takes whatever their bytes (the store's image names: a die, an MCU image, a flash file;
/// and a zip, never phone content by its name): a drop's route on both hosts (the page's from `gen ts`,
/// `FIRMWARE_EXTS`).
pub const FIRMWARE_EXTS: [&str; 5] = ["nor", "bin", "fls", "img", "zip"];

/// A firmware package's files by name: an installer, a product file (the desktop's drop; the page tells a package by
/// its bytes).
pub const PACKAGE_EXTS: [&str; 2] = ["exe", "pm"];

/// A file's extension by its name, lower case: what follows the last dot of its last path part; empty for a name with
/// no dot, or whose only dot is its first character (`.nor`).
#[must_use]
pub fn ext_of(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match last.rfind('.') {
        Some(i) if i > 0 => last[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Whether `ext` (a name's extension, lower case) is a content kind's ([`KINDS`]).
#[must_use]
pub fn is_content(ext: &str) -> bool {
    KINDS.iter().any(|k| k.ext == ext)
}

/// The content kinds' extensions the picker offers ([`KINDS`]), in the table's order.
pub fn offered() -> impl Iterator<Item = &'static str> {
    KINDS.iter().filter(|k| k.offered).map(|k| k.ext)
}

/// What an offered content kind is, in the page's words ([`KINDS`]); `None` for an extension the picker does not offer.
#[must_use]
pub fn offered_words(ext: &str) -> Option<&'static str> {
    KINDS.iter().find(|k| k.offered && k.ext == ext).map(|k| k.words)
}

/// A way to the phone, for people.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Via {
    /// The Pop-Port cable (FBUS).
    Cable,
    /// Infrared.
    Infrared,
    /// Bluetooth.
    Bluetooth,
    /// The USB cable.
    Usb,
}

impl Via {
    /// Every way.
    const ALL: [Via; 4] = [Via::Cable, Via::Infrared, Via::Bluetooth, Via::Usb];

    /// Its name as a phone's options keep it ([`crate::options::PhoneOptions::send_by`]).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Via::Cable => "cable",
            Via::Infrared => "infrared",
            Via::Bluetooth => "bluetooth",
            Via::Usb => "usb",
        }
    }

    /// The way a kept name names; `None` for any other.
    #[must_use]
    pub fn named(name: &str) -> Option<Via> {
        Via::ALL.into_iter().find(|v| v.name() == name)
    }
}

/// A way the phone takes content by, as its face says it before anything is queued: the link, and what the person
/// does on the phone first (turn infrared on).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SendWay {
    /// The link.
    pub via: Via,
    /// What the person does on the phone first, in its build's words.
    pub before: Vec<String>,
    /// The kinds that it does not take, a sentence for each other way they go (`Java apps are installed over the
    /// cable.`). Left out where it takes every kind the phone does.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<String>>"))]
    pub others: Vec<String>,
}

/// How the phone sends files to a computer that is there for it, as its face says it: this app's is, on these links,
/// from the phone's start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct SendsFiles {
    /// What a phone that shows a computer's name calls this one ([`received::PC_NAME`]).
    pub pc: String,
    /// The links it sends by.
    pub by: Vec<Via>,
}

/// A file the person handed over: its name (the last component is used), its bytes and its date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentFile {
    /// Its name.
    pub name: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// When it was last changed, milliseconds since 1970 (UTC), where that is known.
    pub modified: Option<u64>,
}

impl ContentFile {
    /// A file, its date not known.
    #[must_use]
    pub fn new(name: &str, bytes: Vec<u8>) -> ContentFile {
        ContentFile {
            name: name.to_owned(),
            bytes,
            modified: None,
        }
    }

    /// The same, last changed at `modified`, milliseconds since 1970 (UTC).
    #[must_use]
    pub fn dated(mut self, modified: Option<u64>) -> ContentFile {
        self.modified = modified;
        self
    }
}

/// What a frontend asks of the install queue: the protocol's `content` command (`ngfxe_app_proto::protocol`) and the
/// flow's own. The files travel apart (the protocol's `install` command, the flow's `add`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum QueueCmd {
    /// The way new items take where their kind has it (`None`: the build's first route for each kind); the items queued
    /// already keep theirs.
    Prefer {
        /// The way.
        via: Option<Via>,
    },
    /// Another route the build offers for an item: its index in the item's `routes`, taken when the item starts or is
    /// retried.
    Route {
        /// The item.
        item: u32,
        /// The route's index.
        route: u32,
    },
    /// An item that ended (installed, refused) queued again.
    Retry {
        /// The item.
        item: u32,
    },
    /// An item that is not running taken off the list.
    Remove {
        /// The item.
        item: u32,
    },
    /// The items that ended taken off the list.
    Clear,
    /// An item that waits or runs cancelled: a waiting one at once, a running one once the phone's side is cleaned up
    /// (what it wrote deleted, or said to be still there). The queue goes on with the next.
    Cancel {
        /// The item.
        item: u32,
    },
    /// Every item that has not ended cancelled: the queue stops.
    CancelAll,
    /// The answer to a taken name ([`Stage::NameTaken`]): the phone's file replaced, or both kept (the item then goes
    /// under a name of its own). An item that asks nothing keeps going as it does.
    Name {
        /// The item.
        item: u32,
        /// Whether the phone's file is replaced.
        replace: bool,
    },
    /// What the phone's own list of programs says of an item that was sent and that its person installs there
    /// ([`Stage::Sent`], [`RouteView::listed`]). Whoever reads the list says it; any other item stays as it is.
    Listed {
        /// The item.
        item: u32,
        /// The list has it: the item is [`Stage::Installed`]. Else the phone was left alone for a while and has it not: the
        /// item is `late`, until the list has it after all.
        there: bool,
    },
}

/// One of the routes the build offers for an item's kind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct RouteView {
    /// The link it takes.
    pub via: Via,
    /// Where the content lands and by which link (`Games or Applications (cable)`).
    pub words: String,
    /// What the person does on the phone first (turn infrared on).
    pub before: Vec<String>,
    /// What the phone asks of the person once it arrived (an inbox push: show, save).
    pub after: Vec<String>,
    /// Whether it ends in [`Stage::Sent`] until the phone's own list has the program ([`QueueCmd::Listed`]): its person
    /// installs it there. Left out where it does not.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub listed: bool,
    /// Whether it only puts the file into the folder a person chose: the phone keeps it there and opens nothing, so a
    /// program is saved and not installed. Left out where it does not.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<bool>"))]
    pub kept: bool,
}

/// Who said no.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RefusedBy {
    /// The flow's own check before anything was sent: not content this build takes, over one of its limits, a JAD that
    /// disagrees with its JAR.
    Check,
    /// The phone: its file system's result, its OBEX answer, a copy that differs.
    Phone,
    /// The link: the phone did not answer (infrared off, no phone), the protocol stopped.
    Link,
    /// Stopped from outside: the phone went back to a snapshot, the queue was cleared.
    Stopped,
}

/// Why an item was refused, for a frontend that says it in its own words and with what helps.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum RefusedWhy {
    /// The phone is off, or was switched off meanwhile.
    PhoneOff,
    /// The phone did not answer.
    NoAnswer,
    /// The phone never took notice of the USB cable: it may be asking its person something first, as for the time and
    /// the date at its first start.
    Unnoticed,
    /// No room for it where it goes.
    NoRoom,
    /// The phone does not take a file of this kind.
    NotTaken,
    /// The phone's installer is open with something else.
    InstallerOpen,
    /// It was not accepted on the phone: the person said no, or did not answer.
    Declined,
    /// The code the person entered on the phone is not the PC's.
    WrongCode,
    /// It stopped on the way: the link ended, the phone went back to a snapshot.
    Stopped,
    /// Another reason: the item's words say it.
    Other,
}

/// What the phone may be asking of the person while an item waits for it. The PC does not see the phone's screen: it
/// knows what the phone asks at this step, not that the question is still open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case", tag = "what")]
pub enum PhoneAsk {
    /// To accept what comes in.
    Accept,
    /// For a code, the same as the PC's.
    Code {
        /// The code to enter.
        code: String,
    },
    /// Its installer's questions.
    Install,
    /// The message in its Inbox to be opened.
    Inbox,
    /// Nothing: its list of programs is read for the new one.
    List,
}

/// Where an item stands.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case", tag = "stage")]
pub enum Stage {
    /// Checked and planned: waits its turn.
    Checked,
    /// The PC looks for the phone: nothing for the person to do.
    Connecting,
    /// The PC still looks for the phone, which took no notice of the USB cable as it went in, nor as it went in again: it
    /// may be asking its person something first, as for the time and the date at its first start.
    Unnoticed,
    /// Waiting for the link: why (the person's step; a PC tool holding the cable).
    WaitingLink {
        /// The words.
        words: String,
        /// Whether they are the person's step on the phone (its menu's way to infrared or Bluetooth), not what the PC waits
        /// for.
        step: bool,
    },
    /// Sending: the content's bytes the phone has taken, of how many.
    Sending {
        /// Bytes taken.
        done: u64,
        /// Of.
        total: u64,
    },
    /// The phone has a file of that name: nothing is written until [`QueueCmd::Name`] says what becomes of it.
    NameTaken {
        /// The name.
        name: String,
    },
    /// Waiting for the phone: it checks and files what it got, or asks the person something.
    WaitingPhone {
        /// The words.
        words: String,
        /// What it may be asking; `None` while it works by itself.
        ask: Option<PhoneAsk>,
    },
    /// The phone has the file, and its person does the rest there, whenever they like. A program is not in the phone's list
    /// yet: the item is [`Stage::Installed`] once it is ([`QueueCmd::Listed`]).
    Sent {
        /// How a program is installed from here (the message in the Inbox opened); `None` for any other file, of which the
        /// route's `after` says the rest.
        ask: Option<PhoneAsk>,
        /// Whether the phone was left alone since (no key pressed for a while) and its list still has no such program:
        /// not while the person may still be answering it.
        late: bool,
    },
    /// Installed: where it is, and what the phone asks of the person now.
    Installed {
        /// The words.
        words: String,
    },
    /// Refused: why, and by whom.
    Refused {
        /// The words.
        words: String,
        /// Who said no.
        by: RefusedBy,
        /// Why.
        why: RefusedWhy,
        /// Whether something it wrote is still on the phone.
        left: bool,
    },
    /// Being cancelled: the link stops and the phone's side is cleaned up.
    Cancelling,
    /// Cancelled: what was left on the phone, if anything (empty when nothing was).
    Cancelled {
        /// The words.
        words: String,
    },
}

impl Stage {
    /// An item refused in words alone ([`RefusedWhy::Other`]), nothing of it left on the phone.
    #[must_use]
    pub const fn refused(words: String, by: RefusedBy) -> Stage {
        Stage::Refused {
            words,
            by,
            why: RefusedWhy::Other,
            left: false,
        }
    }

    /// An item this phone does not take ([`RefusedWhy::NotTaken`]), by the flow's own check.
    #[must_use]
    pub const fn not_taken(words: String) -> Stage {
        Stage::Refused {
            words,
            by: RefusedBy::Check,
            why: RefusedWhy::NotTaken,
            left: false,
        }
    }

    /// Whether the item ended (installed, sent, refused or cancelled).
    #[must_use]
    pub const fn ended(&self) -> bool {
        matches!(
            self,
            Stage::Installed { .. } | Stage::Sent { .. } | Stage::Refused { .. } | Stage::Cancelled { .. }
        )
    }

    /// The percentage sent, while sending (100 once waiting for the phone or installed).
    #[must_use]
    pub fn percent(&self) -> Option<u8> {
        match self {
            Stage::Sending { done, total } if *total > 0 => {
                Some(u8::try_from((done.min(total) * 100) / total).unwrap_or(100))
            }
            Stage::Sending { .. } => Some(0),
            Stage::WaitingPhone { .. } | Stage::Sent { .. } | Stage::Installed { .. } => Some(100),
            _ => None,
        }
    }

    /// The stage in a few words, for a list.
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Stage::Checked => "waiting".to_owned(),
            Stage::Connecting => "connecting".to_owned(),
            Stage::Unnoticed => "the phone takes no notice of the USB cable".to_owned(),
            Stage::WaitingLink { words, .. } => format!("waiting for the link: {words}"),
            Stage::Sending { done, total } => {
                format!("sending: {} % ({done} of {total} bytes)", self.percent().unwrap_or(0))
            }
            Stage::NameTaken { name } => format!("the phone has a file named {name}"),
            Stage::WaitingPhone { words, .. } => format!("waiting for the phone: {words}"),
            Stage::Sent {
                ask: Some(PhoneAsk::Inbox),
                ..
            } => "sent: a message in the phone's Inbox".to_owned(),
            Stage::Sent { .. } => "sent".to_owned(),
            Stage::Installed { words } => format!("installed: {words}"),
            Stage::Refused { words, .. } => format!("refused: {words}"),
            Stage::Cancelling => "cancelling".to_owned(),
            Stage::Cancelled { words } if words.is_empty() => "cancelled".to_owned(),
            Stage::Cancelled { words } => format!("cancelled: {words}"),
        }
    }
}

/// An item of the queue, as the frontends show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ItemView {
    /// Its number, from 1.
    pub id: u32,
    /// The files it was made of (a JAD and its JAR are one item).
    pub files: Vec<String>,
    /// What it is called: the suite's name, the file's.
    pub title: String,
    /// Its kind (empty when the bytes are no content the phones take).
    pub kind: String,
    /// The bytes sent.
    pub bytes: u64,
    /// The routes the build offers for its kind; the one it goes by alone where the build takes its links in order (one with
    /// USB or Bluetooth), nobody asked.
    pub routes: Vec<RouteView>,
    /// The route taken: an index in `routes`.
    pub route: Option<usize>,
    /// Where it stands.
    pub stage: Stage,
    /// What it asks that the phone may not give (a later MIDP), what a route drops (a card's second number).
    pub warnings: Vec<String>,
}

/// The queue as the frontends show it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ContentView {
    /// The build the content is for (empty when this phone's content caps are not known).
    pub phone: String,
    /// The items, in the order they were given.
    pub items: Vec<ItemView>,
    /// The links a person turns on in the phone that are on now: a way's steps ([`SendWay::before`]) are done while its
    /// link is among them. Left out while none is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[cfg_attr(feature = "ts", ts(optional, as = "Option<Vec<Via>>"))]
    pub on: Vec<Via>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One table: each kind once, the picker offering what a phone takes, no firmware or package name a content kind's.
    #[test]
    fn the_extension_table_is_one_of_each() {
        let mut kinds: Vec<&str> = KINDS.iter().map(|k| k.ext).collect();
        kinds.sort_unstable();
        kinds.dedup();
        assert_eq!(kinds.len(), KINDS.len(), "a kind twice");
        assert_eq!(offered().count(), 19);
        assert!(is_content("amr") && offered().any(|k| k == "amr"));
        for e in ["mp3", "aac", "3gp", "sis"] {
            assert!(offered().any(|k| k == e), "{e}");
        }
        // content, though no phone here opens it: a drop goes to the phone, which says why it turns it down
        for e in ["m4a", "wav", "mp4", "nth"] {
            assert!(is_content(e) && !offered().any(|k| k == e), "{e}");
        }
        for e in FIRMWARE_EXTS.iter().chain(&PACKAGE_EXTS) {
            assert!(!is_content(e), "{e}");
        }
        assert_eq!(offered_words("jpeg"), Some("a picture"));
        assert_eq!(offered_words("amr"), Some("a recording"));
    }

    #[test]
    fn an_extension_is_the_last_parts_after_its_last_dot() {
        for (name, ext) in [
            ("Poly3D.JAR", "jar"),
            ("cache/junk-0100/r1/final.nor", "nor"),
            ("dir.v2/notes", ""),
            (r"C:\phones\a.b\die.NOR", "nor"),
            (".nor", ""),
            ("noname", ""),
            ("x.", ""),
        ] {
            assert_eq!(ext_of(name), ext, "{name}");
        }
    }

    #[test]
    fn a_stage_says_where_it_stands() {
        let s = Stage::Sending {
            done: 600,
            total: 1_391,
        };
        assert_eq!(s.percent(), Some(43));
        assert_eq!(s.words(), "sending: 43 % (600 of 1391 bytes)");
        assert!(!s.ended());
        assert!(Stage::refused("x".to_owned(), RefusedBy::Check).ended());
        assert!(Stage::Sent { ask: None, late: false }.ended() && !Stage::Connecting.ended());
        let taken = Stage::NameTaken {
            name: "Game.jar".to_owned(),
        };
        assert!(!taken.ended() && taken.percent().is_none());
        assert_eq!(Stage::Sending { done: 0, total: 0 }.percent(), Some(0));
        let json = serde_json::to_string(&Stage::WaitingLink {
            words: "Turn on infrared".to_owned(),
            step: true,
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"stage":"waiting_link","words":"Turn on infrared","step":true}"#
        );
        let json = serde_json::to_string(&Stage::WaitingPhone {
            words: "the code 1234".to_owned(),
            ask: Some(PhoneAsk::Code {
                code: "1234".to_owned(),
            }),
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"stage":"waiting_phone","words":"the code 1234","ask":{"what":"code","code":"1234"}}"#
        );
    }
}
