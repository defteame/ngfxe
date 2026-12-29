// SPDX-License-Identifier: MPL-2.0

//! A running phone's commands, states and notices: what the session driver (`ngfxe-app-driver`, in the web's worker and
//! on the desktop's core thread) is asked ([`PhoneCmd`]: the protocol's phone commands as read, and the key tap's
//! edges, [`crate::tap`]), where its session stands ([`PhoneState`]) and the lines it reports ([`Notice`]). Every call
//! returns at once: the driver never blocks its caller.
//!
//! The page sends what the person did (PC keys as W3C codes with modifiers and the OS's repeat flag, a finger or the
//! mouse on a drawn key, a menu's timed hold); the driver's key translator ([`crate::input`]) turns them into the
//! session's key and plug commands in machine time.

use serde::{Deserialize, Serialize};

use ngfxe_emu_proto::payload::{MmsPart, SyncEntry};

use crate::keycode::{Code, Mods};
use crate::keymap::KeyMap;
use crate::options::BuzzerChoice;
use crate::pen::Touch;

/// How long the menus hold a key, milliseconds of machine time.
pub mod hold_ms {
    /// *Switch on or off* on a phone that is off, at least: long enough to switch on (the boot checks the key for
    /// ~0.5 s after the 240.5 ms power-up). How long switches one off, its board says ([`crate::power`]).
    pub const POWER: u64 = 1_500;
    /// *Tap the power key* (Profiles).
    pub const POWER_TAP: u64 = 200;
    /// *Press the headset button*.
    pub const HOOK: u64 = 300;
}

/// What a phone's driver is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhoneCmd {
    /// A PC key went down or up: its W3C code, the modifiers held, the character it types, the OS's auto-repeat flag.
    Key {
        /// The key.
        code: Code,
        /// The modifiers held.
        mods: Mods,
        /// The character a press types, for a phone with a keyboard ([`crate::typing`]); `None`: the key counts by its
        /// place.
        typed: Option<char>,
        /// Down or up.
        down: bool,
        /// An OS auto-repeat.
        repeat: bool,
    },
    /// The window lost the keyboard (blur, visibility, a Meta or Control key-up): every PC key it held lets go.
    FocusLost,
    /// A pointer (mouse or finger) pressed a drawn key, or released the key its press went to; a release naming no key
    /// releases every key a pointer holds ([`crate::input::Input::pointer`]).
    Pointer {
        /// The key's index, or none.
        key: Option<usize>,
        /// Down or up.
        down: bool,
    },
    /// A finger on a display that takes a touch, its next place, or its lift ([`crate::pen`]).
    Touch(Touch),
    /// *Switch on or off*: the power key pressed as long and as late as [`crate::power::power_press`] says, which the
    /// driver asks with the phone's state and its board's start hold.
    Power {
        /// The power key's index.
        key: usize,
    },
    /// *Switch the telephone on*, on a phone whose power key switches that alone: whatever position it is in, the
    /// driver holds the key where the phone answers it, for as long as its board says, and brings the phone back once
    /// its modem says that the telephone is on. One that is on stays on. On every other phone it is
    /// [`PhoneCmd::Power`].
    TelephoneOn {
        /// The power key's index.
        key: usize,
    },
    /// A menu holds a key for this long of machine time (a plug: one press).
    Hold {
        /// The key's index.
        key: usize,
        /// Milliseconds of machine time.
        ms: u64,
    },
    /// A new key map (*Reload keyboard map*).
    SetMap(KeyMap),
    /// The service centre has a text message for the phone.
    Sms {
        /// The sender: a number or a name.
        from: String,
        /// The text.
        text: String,
        /// A flash text, which the phone shows as it comes.
        flash: bool,
    },
    /// The operator's push server has a service message for the phone.
    Service {
        /// The phone opens the page by itself; else it shows the text, and the page when its user asks for it.
        opens: bool,
        /// The page's address.
        url: String,
        /// The text.
        text: String,
    },
    /// The cell broadcasts a text on a topic, to every phone in it.
    Broadcast {
        /// The topic's number.
        topic: u16,
        /// The text.
        text: String,
    },
    /// The network sends the phone a special text: a business card, a calendar entry, a tone, a logo, a picture message,
    /// a bookmark.
    Smart {
        /// The sender: a number or a name.
        from: String,
        /// What it is.
        kind: ngfxe_emu_proto::smart::Smart,
        /// What it holds.
        content: String,
    },
    /// Somebody asks the network where the phone is, which asks the phone's user.
    Position {
        /// Who asks: a number or a name.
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
        /// Of two calls, whose far end: its number; empty: the one not through yet, else the one the phone speaks on.
        from: String,
    },
    /// A setting of the phone's world: the session's sensor id and its value.
    Sensor {
        /// The sensor id.
        id: u16,
        /// The value, in its unit.
        value: i32,
    },
    /// The phone brought in another of its positions, by its index in the face's `poses`: its lid opened or closed.
    Pose(usize),
    /// How many of LLE mode's sounds kept whole the phone keeps from now on: the oldest in its folder beyond them let go.
    KeepSounds {
        /// How many.
        count: usize,
    },
    /// How the phone's buzzer sounds from now on.
    Buzzer(BuzzerChoice),
    /// The operator sends its settings: every settings the phone takes, or one kind.
    Settings(crate::settings::SettingsKind),
    /// A multimedia message for the phone into the operator's MMSC: from, subject, text, and its files (the MMSC fits a
    /// picture to the phone).
    Mms {
        /// The sender's number (or e-mail address).
        from: String,
        /// The subject (empty: none).
        subject: String,
        /// The text (empty: none).
        text: String,
        /// The picture, the sounds and the videos, in the order they are shown.
        files: Vec<MmsPart>,
    },
    /// A mail for the phone into its mailbox at the operator's mail service: from, subject, text and attached files.
    Mail {
        /// The sender: an address, or `Name <address>`.
        from: String,
        /// The subject (empty: none).
        subject: String,
        /// The text (empty: none).
        text: String,
        /// The files, each its name and its octets.
        files: Vec<(String, Vec<u8>)>,
    },
    /// Contacts, calendar entries and to-dos into the operator's Sync service, for the phone's next synchronisation.
    Sync {
        /// The entries.
        entries: Vec<SyncEntry>,
        /// Those that may be at the phone already go to it too.
        again: bool,
    },
    /// An identified accessory put on the Pop-Port's accessory line or pulled from it, as the machine has it when
    /// applied: both by id.
    Accessory {
        /// The connector (`pop-port`).
        connector: String,
        /// The accessory (`car-kit`).
        accessory: String,
    },
    /// A Java app offered over the air on the operator's server: its descriptor (JAD) and archive (JAR) octets, for the
    /// phone's browser to fetch and its installer to take.
    OtaOffer {
        /// The descriptor.
        jad: Vec<u8>,
        /// The archive.
        jar: Vec<u8>,
    },
    /// Stop guest time (`true`) or let it run.
    Pause(bool),
    /// Runs this many milliseconds of the phone's own time, then stops, however slowly the host runs the machine; `0`
    /// stops now. For tests, never a person: no notice, and only the time changes.
    RunFor(u32),
    /// As fast as it goes (`true`) or real time.
    FullSpeed(bool),
    /// The PC tools' links as the person has set them: FBUS's and IrDA's `PORT` or `ADDR:PORT` (empty: off), and
    /// whether their frames are logged.
    Links {
        /// FBUS's, then IrDA's.
        listen: [String; 2],
        /// Their frames logged.
        log: bool,
    },
    /// Save the whole machine into the phone's `snapshots/`.
    SaveSnapshot,
    /// Load a saved machine: a file, or the newest in `snapshots/`.
    LoadSnapshot(Option<String>),
    /// The screen alone as a PNG at this scale (exact, undimmed) into `screenshots/`.
    Screenshot {
        /// Screen pixels per phone pixel.
        scale: u32,
    },
    /// Write the kept state now.
    Persist,
    /// Tell the page once the phone has written what it is writing, so that it can be switched off: a paused phone runs on
    /// for it.
    FinishWriting,
    /// End the session: the state is kept, the thread ends.
    Close,
}

/// Where a phone's session stands.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PhoneState {
    /// The session is being opened (the image laid, the machine built).
    #[default]
    Opening,
    /// It runs.
    Running,
    /// The session refused to open: the lines it printed, then its refusal.
    Refused(Vec<String>),
    /// The same, for the picture the phone's camera was to see: with another one it opens. A page says it in its own
    /// words.
    CameraRefused(Vec<String>),
    /// The snapshot the phone was to go on from is another version of ngfxe's or the phone's other DSP's: the phone did
    /// not start and is as it was, and a phone of its own can be made from the memory in the snapshot (`copy_phone` with
    /// it).
    OldSnapshot(OldSnapshot),
    /// The run is over (a model stopped it): why.
    Ended(String),
    /// The run is over because the processor that makes the phone's sounds stopped for good, in a phone that has one of
    /// its own for them: the model's report, as the log has it. A page says it in its own words.
    SoundStopped(String),
    /// The firmware reset the phone by itself: its memory is kept, and the page starts it again.
    Reset {
        /// A PC had just told it something (a tool, or ngfxe's own PC).
        tool: bool,
    },
    /// A load failed and its undo too: the machine is not to be trusted; nothing is written back.
    Broken(String),
    /// The session thread panicked: the message.
    Panicked(String),
    /// Closed: the state kept, the thread done.
    Closed,
}

impl PhoneState {
    /// A failure the window shows with the log's tail and the recovery it offers.
    #[must_use]
    pub fn failed(&self) -> bool {
        matches!(
            self,
            PhoneState::Refused(_)
                | PhoneState::CameraRefused(_)
                | PhoneState::OldSnapshot(_)
                | PhoneState::Ended(_)
                | PhoneState::SoundStopped(_)
                | PhoneState::Broken(_)
                | PhoneState::Panicked(_)
        )
    }
}

/// A snapshot another version of ngfxe took, or this phone with its other DSP or other settings
/// ([`PhoneState::OldSnapshot`], [`Notice::old_snapshot`], [`Notice::other_dsp`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct OldSnapshot {
    /// The phone whose snapshot it is, by its key.
    pub key: String,
    /// The snapshot's file.
    pub file: String,
    /// A later version took it (`false`: an earlier one, or this one with the other DSP, `lle`, or other settings,
    /// `settings`).
    pub later: bool,
    /// This version could go on from it, but it was taken with the other DSP than the phone has now: with LLE (`true`)
    /// or HLE. None where another version took it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub lle: Option<bool>,
    /// The phone had other settings then: which, by their names among its options (`network`, `sim`, `battery`,
    /// `camera`), or none where the snapshot does not tell. None where that is not why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub settings: Option<Vec<String>>,
    /// A phone made from it has no memory card, though this one has or had one: the card is not in the snapshot.
    pub without_card: bool,
    /// A phone made from it gets this phone's SIM card, as the card is now: the snapshot's is not a file.
    pub with_sim: bool,
    /// The lines the session printed, then its refusal, for a log and a report.
    pub lines: Vec<String>,
}

/// A snapshot of the running phone from an earlier run of it ([`Notice::earlier_run`]): it doesn't load into this run, and
/// the phone started again from it goes on from there (`open` from its file).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct EarlierRun {
    /// The phone, by its key.
    pub key: String,
    /// The snapshot's file.
    pub file: String,
    /// The name the person gave it; empty when none.
    pub name: String,
    /// When it was taken, seconds since 1970 (0: unknown).
    pub taken: i64,
    /// The rewind ring's capture a failure left (not the person's).
    pub rewind: bool,
}

/// A line for the window's foot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct Notice {
    /// The words.
    pub text: String,
    /// An error (red) or news.
    pub error: bool,
    /// The phone whose options the core could not keep (`remember`: its `options.toml` not written), by key, so the
    /// page ends only that phone's Save. None on every other notice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub options_not_kept: Option<String>,
    /// A delete the core refused: what it was of, and why. None on every other notice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub not_deleted: Option<NotDeleted>,
    /// The snapshot that did not load into the running phone is another version of ngfxe's or the phone's other DSP's:
    /// the phone runs on as it was, and a phone of its own can be made from the memory in it (`copy_phone` with it). None
    /// on every other notice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub old_snapshot: Option<Box<OldSnapshot>>,
    /// The snapshot that did not load into the running phone is this phone's own, from an earlier run: the phone runs on
    /// as it was, and started again from the snapshot it goes on from there, with the settings and the DSP it has now.
    /// None on every other notice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional = nullable))]
    pub earlier_run: Option<Box<EarlierRun>>,
    /// The answer to a command the person gave, come in the phone's own time (what its user said to a position
    /// request): shown as the answer to a command is.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    #[cfg_attr(feature = "ts", ts(as = "Option<bool>", optional))]
    pub late: bool,
}

/// A delete the core refused ([`Notice::not_deleted`]): a phone instance, a flash image or a phone's kept state, and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(tag = "what", content = "why", rename_all = "snake_case")]
pub enum NotDeleted {
    /// A phone instance (its folder).
    Phone(String),
    /// A flash image.
    Image(String),
    /// A phone's kept state (its reset).
    Kept(String),
}

impl Notice {
    /// News.
    #[must_use]
    pub fn info(text: impl Into<String>) -> Notice {
        Notice {
            text: text.into(),
            error: false,
            options_not_kept: None,
            not_deleted: None,
            old_snapshot: None,
            earlier_run: None,
            late: false,
        }
    }

    /// An error.
    #[must_use]
    pub fn error(text: impl Into<String>) -> Notice {
        Notice {
            text: text.into(),
            error: true,
            options_not_kept: None,
            not_deleted: None,
            old_snapshot: None,
            earlier_run: None,
            late: false,
        }
    }

    /// The options of the phone `key` not kept (`remember`), `text` saying why: an error that names the phone.
    #[must_use]
    pub fn options_not_kept(key: &str, text: impl Into<String>) -> Notice {
        Notice {
            text: text.into(),
            error: true,
            options_not_kept: Some(key.to_owned()),
            not_deleted: None,
            old_snapshot: None,
            earlier_run: None,
            late: false,
        }
    }

    /// A delete refused: an error in the core's words (`The phone was not deleted: …`) that carries what and why.
    #[must_use]
    pub fn not_deleted(what: NotDeleted) -> Notice {
        let text = match &what {
            NotDeleted::Phone(why) => format!("The phone was not deleted: {why}"),
            NotDeleted::Image(why) => format!("The flash image was not deleted: {why}"),
            NotDeleted::Kept(why) => format!("The phone was not reset: {why}"),
        };
        Notice {
            text,
            error: true,
            options_not_kept: None,
            not_deleted: Some(what),
            old_snapshot: None,
            earlier_run: None,
            late: false,
        }
    }

    /// A snapshot that did not load into the running phone, taken by a later version of ngfxe or an earlier one: an error
    /// that says which. `old` is that snapshot, where a phone can be made from the memory in it.
    #[must_use]
    pub fn old_snapshot(later: bool, old: Option<OldSnapshot>) -> Notice {
        let which = if later { "a newer" } else { "an older" };
        Notice {
            old_snapshot: old.map(Box::new),
            ..Notice::error(format!(
                "This snapshot can't be loaded: it was made with {which} version of ngfxe"
            ))
        }
    }

    /// A snapshot that did not load into the running phone, taken with the DSP the phone does not have now (`lle`, else
    /// HLE): an error that says so. `old` as [`Notice::old_snapshot`]'s.
    #[must_use]
    pub fn other_dsp(lle: bool, old: Option<OldSnapshot>) -> Notice {
        let (its, now) = if lle { ("LLE", "HLE") } else { ("HLE", "LLE") };
        Notice {
            old_snapshot: old.map(Box::new),
            ..Notice::error(format!(
                "This snapshot can't be loaded: it was made with the {its} DSP, and this phone has the {now} DSP now"
            ))
        }
    }

    /// A snapshot that did not load into the running phone, its own from an earlier run (`run`): an error, `text` saying
    /// so.
    #[must_use]
    pub fn earlier_run(run: EarlierRun, text: impl Into<String>) -> Notice {
        Notice {
            earlier_run: Some(Box::new(run)),
            ..Notice::error(text)
        }
    }

    /// This notice as the late answer to a command ([`Notice::late`]).
    #[must_use]
    pub fn as_late(self) -> Notice {
        Notice { late: true, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notice_names_a_phone_whose_options_were_not_kept_and_no_other_notice_says_more_than_before() {
        // every other notice as it was on the wire, and read as before from one that has no such field
        let plain = serde_json::to_string(&Notice::error("A phone runs already")).unwrap();
        assert_eq!(plain, r#"{"text":"A phone runs already","error":true}"#);
        let late = serde_json::to_string(&Notice::info("Allowed").as_late()).unwrap();
        assert_eq!(late, r#"{"text":"Allowed","error":false,"late":true}"#);
        let read: Notice = serde_json::from_str(r#"{"text":"Saved","error":false}"#).unwrap();
        assert_eq!(read, Notice::info("Saved"));
        let n = Notice::options_not_kept("phone:a", "the disk is full");
        assert_eq!(n.options_not_kept.as_deref(), Some("phone:a"));
        assert!(n.error);
        let back: Notice = serde_json::from_str(&serde_json::to_string(&n).unwrap()).unwrap();
        assert_eq!(back, n);
    }

    #[test]
    fn a_snapshot_of_an_earlier_run_is_named_for_a_start_from_it() {
        let run = EarlierRun {
            key: "phone:a".to_owned(),
            file: "a.snap".to_owned(),
            name: "Before the trip".to_owned(),
            taken: 1_766_750_400,
            rewind: false,
        };
        let n = Notice::earlier_run(run.clone(), "Snapshot not loaded: why");
        let json = serde_json::to_string(&n).unwrap();
        assert_eq!(
            json,
            concat!(
                r#"{"text":"Snapshot not loaded: why","error":true,"earlier_run":{"key":"phone:a","file":"a.snap","#,
                r#""name":"Before the trip","taken":1766750400,"rewind":false}}"#
            )
        );
        assert_eq!(n.earlier_run.as_deref(), Some(&run));
        assert_eq!(serde_json::from_str::<Notice>(&json).unwrap(), n);
    }

    #[test]
    fn a_refused_delete_says_what_and_why() {
        let n = Notice::not_deleted(NotDeleted::Phone("in use".to_owned()));
        assert_eq!(n.text, "The phone was not deleted: in use");
        assert!(n.error);
        assert_eq!(
            serde_json::to_value(&n).unwrap()["not_deleted"],
            serde_json::json!({ "what": "phone", "why": "in use" })
        );
        let i = Notice::not_deleted(NotDeleted::Image("locked".to_owned()));
        assert_eq!(i.text, "The flash image was not deleted: locked");
        let k = Notice::not_deleted(NotDeleted::Kept("in use".to_owned()));
        assert_eq!(k.text, "The phone was not reset: in use");
        assert_eq!(
            serde_json::to_value(&k).unwrap()["not_deleted"],
            serde_json::json!({ "what": "kept", "why": "in use" })
        );
    }

    #[test]
    fn a_snapshot_of_another_version_says_which_and_what_a_phone_can_be_made_from() {
        let old = OldSnapshot {
            key: "phone:a".to_owned(),
            file: "a.snap".to_owned(),
            later: false,
            lle: None,
            settings: None,
            without_card: true,
            with_sim: true,
            lines: vec!["why".to_owned()],
        };
        let n = Notice::old_snapshot(false, Some(old.clone()));
        assert_eq!(
            serde_json::to_string(&n).unwrap(),
            concat!(
                r#"{"text":"This snapshot can't be loaded: it was made with an older version of ngfxe","error":true,"#,
                r#""old_snapshot":{"key":"phone:a","file":"a.snap","later":false,"without_card":true,"#,
                r#""with_sim":true,"lines":["why"]}}"#
            )
        );
        assert_eq!(n.old_snapshot.as_deref(), Some(&old));
        // nothing to make a phone from: the words alone, as every other notice is on the wire
        assert_eq!(
            serde_json::to_string(&Notice::old_snapshot(true, None)).unwrap(),
            r#"{"text":"This snapshot can't be loaded: it was made with a newer version of ngfxe","error":true}"#
        );
        // the other DSP's: both named, and which it was taken with
        let n = Notice::other_dsp(
            false,
            Some(OldSnapshot {
                lle: Some(false),
                ..old
            }),
        );
        assert_eq!(
            serde_json::to_string(&n).unwrap(),
            concat!(
                r#"{"text":"This snapshot can't be loaded: it was made with the HLE DSP, and this phone has the LLE DSP now","#,
                r#""error":true,"old_snapshot":{"key":"phone:a","file":"a.snap","later":false,"lle":false,"#,
                r#""without_card":true,"with_sim":true,"lines":["why"]}}"#
            )
        );
    }
}
