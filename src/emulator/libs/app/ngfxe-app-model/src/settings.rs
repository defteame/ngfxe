// SPDX-License-Identifier: MPL-2.0

//! The phone command that has the operator send its settings, as the session driver reports it: what it does and
//! answers for the running phone ([`settings`]). It asks for every kind the phone takes or for one ([`SettingsKind`]:
//! internet, MMS client, push-to-talk client). The network sends them in the form the phone's firmware takes (the OTA
//! settings format, or OMA client provisioning authenticated by the network PIN), and the answer says what its screen
//! will show and what to press. A phone that takes another form is sent nothing, and the answer says so; a phone with
//! no network, or with the operator's internet off, is told where to turn it on in the app's words (its Configuration).
//! The form and the note's words come from the running build's descriptor (`ngfxe_desc::content::SettingsOta` and
//! `SettingsNote`), which the driver reads through the session: this module names no descriptor and no product.

use serde::{Deserialize, Serialize};

use crate::command::Notice;

/// Which of the operator's settings the command asks for.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum SettingsKind {
    /// Every settings the phone takes: what the operator sends after the first registration.
    #[default]
    All,
    /// The internet settings: the access point, the gateway, the browser's home page.
    Internet,
    /// The MMS settings: the operator's MMSC.
    Mms,
    /// The push-to-talk client's settings.
    Ptt,
    /// The e-mail program's settings: the operator's mail service and the phone's mailbox.
    Mail,
    /// The Sync program's settings: the operator's Sync service.
    Sync,
}

/// The form of the operator's settings the running phone's firmware takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsForm {
    /// The OTA settings format: the internet, the MMS and the Sync settings each a message of its own, with a note of its
    /// own.
    Ota,
    /// OMA client provisioning: one message, one note, whatever it carries.
    ClientProvisioning,
    /// It takes another form, which the operator does not send.
    Another,
    /// Nobody measured what this build takes.
    Unmeasured,
}

/// The note the phone shows when the settings arrive, and the presses to save them from there, in its own words (its
/// build's measured fact).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct NoteWords {
    /// The note's title: `Connection settings received`.
    pub received: &'static str,
    /// The presses to *Save*: `Options, then Save`.
    pub save: &'static str,
}

/// The note a phone that takes the OTA settings format shows when the MMS settings arrive \[C:run\] (*Options* lists
/// *View*, *Save*, *Discard*).
pub const NOTE_OTA_MMS: &str = "Multimedia settings received";

/// And when its Sync program's arrive (*Options* lists *Details*, *Save*, *Discard*).
pub const NOTE_OTA_SYNC: &str = "Synchronisation settings received";

/// The phone and its network when the command is given.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Asked {
    /// Its options have a cell on the air.
    pub cell: bool,
    /// … with the operator's internet (GPRS: every operator network the app emulates has it; the internet beyond the
    /// operator goes through its gateway too).
    pub internet: bool,
    /// The phone is registered with the network now.
    pub registered: bool,
    /// What is sent for its programs now waits on the network until they are up.
    pub programs_wait: bool,
    /// The network has the operator's MMSC (GPRS too).
    pub mms: bool,
    /// The network has the operator's push-to-talk service.
    pub poc: bool,
    /// The phone has a push-to-talk client.
    pub ptt: bool,
    /// The network has the operator's mail service.
    pub mail: bool,
    /// The phone's e-mail program takes its settings from the operator.
    pub mail_taken: bool,
    /// … and needs something from a person at its first opening.
    pub mail_first: bool,
    /// The network has the operator's streaming server.
    pub stream: bool,
    /// The phone's streaming player takes its access point from the operator.
    pub stream_taken: bool,
    /// The network has the operator's Sync service.
    pub sync: bool,
    /// The phone's Sync program takes its settings from the operator.
    pub sync_taken: bool,
    /// … by themselves alone, not with all the others.
    pub sync_alone: bool,
    /// What a person does on the phone once those are saved beside others, where there is something.
    pub sync_once_saved: Option<&'static str>,
    /// What its firmware takes.
    pub phone: SettingsForm,
    /// Its note in its own words, where they were read on its build.
    pub note: Option<NoteWords>,
    /// What the command asks for.
    pub what: SettingsKind,
}

/// The answer when the phone has no network at all.
pub const NO_NETWORK: &str = "Nothing was sent: turn on Emulate operator network (Configuration › Network and \
                              internet), then restart the phone.";

/// The answer when the phone's network has no GPRS (a session opened without it; the app's options never open one).
pub const NO_INTERNET: &str = "Nothing was sent: this phone's network has no GPRS. Turn on Emulate operator network \
                               (Configuration › Network and internet), then restart the phone.";

/// The answer for firmware that takes a settings form the operator does not send (no current build).
pub const NOT_YET: &str = "Nothing was sent: the emulated operator does not send settings in this phone's format. \
                           Enter them in the phone's own menus.";

/// The answer for push-to-talk settings to a phone without the client (or whose client takes no settings the operator
/// sends).
pub const NO_PTT: &str = "Nothing was sent: this phone has no push-to-talk.";

/// The answer for push-to-talk settings on a network without the service.
pub const NO_PTT_SERVICE: &str = "Nothing was sent: turn on Push-to-talk service (Configuration › Network and \
                                  internet), then restart the phone.";

/// The answer for e-mail settings to a phone without an e-mail program that takes them.
pub const NO_MAIL: &str = "Nothing was sent: this phone takes no e-mail settings from the operator.";

/// The answer for Sync settings to a phone without a Sync program that takes them.
pub const NO_SYNC: &str = "Nothing was sent: this phone takes no Sync settings from the operator.";

/// What the settings sent carry: the kind asked, or for every settings what the phone takes here (`ptt`, `mail`,
/// `stream`, `sync`: the push-to-talk client's, the e-mail program's, the streaming player's and the Sync program's
/// go).
fn carried(a: &Asked, ptt: bool, mail: bool, stream: bool, sync: bool) -> String {
    let kinds = match a.what {
        SettingsKind::Internet => vec!["internet"],
        SettingsKind::Mms => vec!["multimedia"],
        SettingsKind::Ptt => vec!["push-to-talk"],
        SettingsKind::Mail => vec!["e-mail"],
        SettingsKind::Sync => vec!["Sync"],
        SettingsKind::All => [
            (true, "internet"),
            (a.mms, "multimedia"),
            (ptt, "push-to-talk"),
            (mail, "e-mail"),
            (stream, "streaming"),
            (sync, "Sync"),
        ]
        .into_iter()
        .filter_map(|(goes, kind)| goes.then_some(kind))
        .collect(),
    };
    match kinds.as_slice() {
        [first @ .., last] if !first.is_empty() => format!("{} and {last} settings", first.join(", ")),
        _ => format!("{} settings", kinds.concat()),
    }
}

/// What the command does (whether the operator sends) and what it answers. A phone on the network shows its note 11 to
/// 12.5 s after the command \[C\] (measured: the paging and two short messages, each on its own connection, in either
/// DSP mode).
#[must_use]
pub fn settings(a: &Asked) -> (bool, Notice) {
    if !a.cell {
        return (false, Notice::error(NO_NETWORK));
    }
    if !a.internet || (a.what == SettingsKind::Mms && !a.mms) {
        return (false, Notice::error(NO_INTERNET));
    }
    // the client's settings ride in client provisioning alone
    let ptt = a.ptt && a.phone == SettingsForm::ClientProvisioning;
    if a.what == SettingsKind::Ptt {
        if !ptt {
            return (false, Notice::error(NO_PTT));
        }
        if !a.poc {
            return (false, Notice::error(NO_PTT_SERVICE));
        }
    }
    // as the e-mail program's do
    let mail = a.mail_taken && a.phone == SettingsForm::ClientProvisioning;
    if a.what == SettingsKind::Mail {
        if !mail {
            return (false, Notice::error(NO_MAIL));
        }
        if !a.mail {
            return (false, Notice::error(crate::mail::NO_SERVICE));
        }
    }
    // the Sync program's in either form
    let sync = a.sync_taken && matches!(a.phone, SettingsForm::ClientProvisioning | SettingsForm::Ota);
    if a.what == SettingsKind::Sync {
        if !sync {
            return (false, Notice::error(NO_SYNC));
        }
        if !a.sync {
            return (false, Notice::error(crate::mail::NO_SERVICE));
        }
    }
    let when = match (a.registered, a.programs_wait) {
        (false, _) => " once the phone is on the network",
        (true, true) => crate::sms::HELD,
        (true, false) => "",
    };
    // the streaming player's go with everything alone
    let stream = a.stream && a.stream_taken && a.phone == SettingsForm::ClientProvisioning;
    let what = carried(a, ptt && a.poc, mail && a.mail, stream, sync && a.sync && !a.sync_alone);
    let mail_sent = mail && a.mail && matches!(a.what, SettingsKind::All | SettingsKind::Mail);
    let say = |how: &str| {
        let mut answer = format!("The operator sends its {what}{when}: {how}");
        if mail_sent && a.mail_first {
            answer = format!("{answer} {}", crate::mail::FIRST_OPENING);
        }
        if let Some(then) = a.sync_once_saved.filter(|_| a.what == SettingsKind::Sync) {
            answer = format!("{answer} {then}");
        }
        (true, Notice::info(answer))
    };
    let words = match a.phone {
        SettingsForm::Another => return (false, Notice::error(NOT_YET)),
        // whether this build's firmware takes them was never measured
        SettingsForm::Unmeasured => return say("watch the phone's screen."),
        SettingsForm::ClientProvisioning | SettingsForm::Ota => a.note,
    };
    // a form known, its words not read on this build
    let Some(w) = words else {
        return say("the phone says settings were received; save them there.");
    };
    let save = w.save;
    if a.phone == SettingsForm::Ota {
        match a.what {
            SettingsKind::Mms => return say(&format!("on \"{NOTE_OTA_MMS}\", press {save}.")),
            SettingsKind::Sync => return say(&format!("on \"{NOTE_OTA_SYNC}\", press {save}.")),
            // two notes or three, each answered in turn
            SettingsKind::All if a.mms || sync && a.sync && !a.sync_alone => {
                return say(&format!("on each note, press {save}."));
            }
            _ => {}
        }
    }
    say(&format!("on \"{}\", press {save}.", w.received))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A phone of the OTA settings format's note, as read on its builds.
    const OTA: NoteWords = NoteWords {
        received: "Service settings received",
        save: "Options, then Save",
    };

    /// A phone of client provisioning's.
    const CP: NoteWords = NoteWords {
        received: "Connection settings received",
        save: "Options, then Save",
    };

    const ON: Asked = Asked {
        cell: true,
        internet: true,
        registered: true,
        programs_wait: false,
        mms: false,
        poc: false,
        ptt: false,
        mail: false,
        mail_taken: false,
        mail_first: false,
        stream: false,
        stream_taken: false,
        sync: false,
        sync_taken: false,
        sync_alone: false,
        sync_once_saved: None,
        phone: SettingsForm::Ota,
        note: Some(OTA),
        what: SettingsKind::Internet,
    };

    /// Every kind: with the MMSC the MMS settings go too (a second note where they are separate, in the OTA settings
    /// format; one where one message carries them, in client provisioning), and the push-to-talk client's to a phone
    /// with one, on a network with the service.
    #[test]
    fn every_settings_the_phone_takes() {
        let all = Asked {
            mms: true,
            what: SettingsKind::All,
            ..ON
        };
        let (send, n) = settings(&all);
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "The operator sends its internet and multimedia settings: on each note, press Options, then Save."
        );
        let cp = Asked {
            phone: SettingsForm::ClientProvisioning,
            note: Some(CP),
            ..all
        };
        assert_eq!(
            settings(&cp).1.text,
            "The operator sends its internet and multimedia settings: on \"Connection settings received\", press \
             Options, then Save."
        );
        let with_client = Asked {
            poc: true,
            ptt: true,
            ..cp
        };
        assert!(
            settings(&with_client)
                .1
                .text
                .starts_with("The operator sends its internet, multimedia and push-to-talk settings: on \"Connection")
        );
        // the service off, or no client: none of it said
        for a in [
            Asked {
                poc: false,
                ..with_client
            },
            Asked {
                ptt: false,
                ..with_client
            },
        ] {
            assert!(
                settings(&a)
                    .1
                    .text
                    .starts_with("The operator sends its internet and multimedia settings")
            );
        }
        // without the MMSC, the internet's alone: one note
        let (_, n) = settings(&Asked { mms: false, ..all });
        assert_eq!(
            n.text,
            "The operator sends its internet settings: on \"Service settings received\", press Options, then Save."
        );
    }

    /// That the e-mail program needs something at its first opening ends the answer where e-mail settings go to the
    /// phone, and nowhere else.
    #[test]
    fn the_e_mail_programs_first_opening() {
        let sent = Asked {
            mail: true,
            mail_taken: true,
            mail_first: true,
            stream: true,
            stream_taken: true,
            phone: SettingsForm::ClientProvisioning,
            note: Some(CP),
            what: SettingsKind::Mail,
            ..ON
        };
        let then = |a: &Asked| settings(a).1.text.ends_with(crate::mail::FIRST_OPENING);
        assert_eq!(
            settings(&sent).1.text,
            "The operator sends its e-mail settings: on \"Connection settings received\", press Options, then Save. \
             The first time, E-mail says it is invalid: see the Quick guide."
        );
        let all = Asked {
            what: SettingsKind::All,
            ..sent
        };
        assert!(then(&all));
        for no in [
            Asked {
                mail_first: false,
                ..sent
            },
            Asked { mail: false, ..all },
            Asked {
                what: SettingsKind::Internet,
                ..sent
            },
        ] {
            assert!(!then(&no), "{no:?}");
        }
    }

    /// The streaming player's settings go with everything a phone takes, where the network has the server and the player
    /// takes them.
    #[test]
    fn the_streaming_players_settings_go_with_all() {
        let all = Asked {
            stream: true,
            stream_taken: true,
            phone: SettingsForm::ClientProvisioning,
            note: Some(CP),
            what: SettingsKind::All,
            ..ON
        };
        let said = |a: &Asked| settings(a).1.text.contains(" and streaming settings");
        assert!(said(&all), "{}", settings(&all).1.text);
        for no in [
            Asked { stream: false, ..all },
            Asked {
                stream_taken: false,
                ..all
            },
            Asked {
                what: SettingsKind::Internet,
                ..all
            },
            Asked {
                phone: SettingsForm::Ota,
                note: Some(OTA),
                ..all
            },
        ] {
            assert!(!settings(&no).1.text.contains("streaming"), "{no:?}");
        }
    }

    /// One kind asked: its note, the form's.
    #[test]
    fn one_kind_and_its_note() {
        let (send, n) = settings(&ON);
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "The operator sends its internet settings: on \"Service settings received\", press Options, then Save."
        );
        let mms = Asked {
            mms: true,
            what: SettingsKind::Mms,
            ..ON
        };
        assert_eq!(
            settings(&mms).1.text,
            "The operator sends its multimedia settings: on \"Multimedia settings received\", press Options, then Save."
        );
        let sync = Asked {
            sync: true,
            sync_taken: true,
            what: SettingsKind::Sync,
            ..ON
        };
        assert_eq!(
            settings(&sync).1.text,
            "The operator sends its Sync settings: on \"Synchronisation settings received\", press Options, then Save."
        );
        // among all of them, but not to a phone that is to have them by themselves
        let all = Asked {
            what: SettingsKind::All,
            ..sync
        };
        assert_eq!(
            settings(&all).1.text,
            "The operator sends its internet and Sync settings: on each note, press Options, then Save."
        );
        let (_, one) = settings(&Asked {
            sync_alone: true,
            ..all
        });
        assert_eq!(
            one.text,
            "The operator sends its internet settings: on \"Service settings received\", press Options, then Save."
        );
        let alone = Asked {
            sync_alone: true,
            phone: SettingsForm::ClientProvisioning,
            note: Some(CP),
            ..all
        };
        assert!(
            settings(&alone)
                .1
                .text
                .starts_with("The operator sends its internet settings: ")
        );
        let (send, n) = settings(&Asked {
            what: SettingsKind::Sync,
            ..alone
        });
        assert!(
            send && n.text.starts_with("The operator sends its Sync settings: "),
            "{}",
            n.text
        );
        // and what the phone wants then, with these alone
        let then = Asked {
            sync_once_saved: Some("Choose the new ones there."),
            ..alone
        };
        assert_eq!(settings(&then), settings(&alone));
        let (_, n) = settings(&Asked {
            what: SettingsKind::Sync,
            ..then
        });
        assert_eq!(
            n.text,
            "The operator sends its Sync settings: on \"Connection settings received\", press Options, then Save. \
             Choose the new ones there."
        );
        let ptt = Asked {
            poc: true,
            ptt: true,
            phone: SettingsForm::ClientProvisioning,
            note: Some(CP),
            what: SettingsKind::Ptt,
            ..ON
        };
        let (send, n) = settings(&ptt);
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "The operator sends its push-to-talk settings: on \"Connection settings received\", press Options, then \
             Save."
        );
        // not on the network yet: delivered when it is
        let (send, n) = settings(&Asked {
            registered: false,
            ..ON
        });
        assert!(
            send && n.text.contains("once the phone is on the network"),
            "{}",
            n.text
        );
        // on it, its programs still starting: held for them
        let (send, n) = settings(&Asked {
            programs_wait: true,
            ..ON
        });
        assert!(
            send && n.text.contains(" settings (held until the phone's programs are up): "),
            "{}",
            n.text
        );
    }

    /// Push-to-talk settings for a phone without the client, or on a network without the service, and MMS settings
    /// where there is no MMSC: nothing sent, and why.
    #[test]
    fn what_the_phone_or_its_network_lacks_is_not_sent() {
        let ptt = Asked {
            poc: true,
            ptt: true,
            phone: SettingsForm::ClientProvisioning,
            note: Some(CP),
            what: SettingsKind::Ptt,
            ..ON
        };
        for (a, words) in [
            (Asked { ptt: false, ..ptt }, NO_PTT),
            // the OTA settings format carries no client's
            (
                Asked {
                    phone: SettingsForm::Ota,
                    ..ptt
                },
                NO_PTT,
            ),
            (Asked { poc: false, ..ptt }, NO_PTT_SERVICE),
            (
                Asked {
                    mms: false,
                    what: SettingsKind::Mms,
                    ..ON
                },
                NO_INTERNET,
            ),
        ] {
            let (send, n) = settings(&a);
            assert!(!send && n.error, "{a:?}");
            assert_eq!(n.text, words);
        }
    }

    #[test]
    fn a_phone_that_takes_another_form_is_sent_nothing_and_told_so() {
        let (send, n) = settings(&Asked {
            phone: SettingsForm::Another,
            ..ON
        });
        // an action that cannot do what it says refuses, in the tone a page shows where the person looks
        assert!(!send && n.error);
        assert_eq!(n.text, NOT_YET);
        for words in ["Nothing was sent", "does not send", "own menus"] {
            assert!(n.text.contains(words), "{words}: {}", n.text);
        }
    }

    #[test]
    fn a_build_nobody_measured_is_sent_them_without_a_promise() {
        let (send, n) = settings(&Asked {
            phone: SettingsForm::Unmeasured,
            ..ON
        });
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "The operator sends its internet settings: watch the phone's screen."
        );
        assert!(!n.text.contains(OTA.received));
    }

    /// A phone whose note has another title or opens with another key is told in its own words; a build whose note
    /// nobody read is told plainly that the phone says so, and to save them there.
    #[test]
    fn each_phone_is_told_in_its_own_words() {
        let shown = NoteWords {
            received: "Configuration sett. received",
            save: "Show, then Save",
        };
        let (send, n) = settings(&Asked {
            phone: SettingsForm::ClientProvisioning,
            note: Some(shown),
            ..ON
        });
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "The operator sends its internet settings: on \"Configuration sett. received\", press Show, then Save."
        );
        let (send, n) = settings(&Asked { note: None, ..ON });
        assert!(send && !n.error);
        assert_eq!(
            n.text,
            "The operator sends its internet settings: the phone says settings were received; save them there."
        );
        // the multimedia settings' own note, in the format that sends them apart
        let (_, n) = settings(&Asked {
            mms: true,
            what: SettingsKind::Mms,
            ..ON
        });
        assert_eq!(
            n.text,
            "The operator sends its multimedia settings: on \"Multimedia settings received\", press Options, then Save."
        );
    }

    #[test]
    fn without_the_option_nothing_is_sent_and_the_remedy_is_the_apps_own() {
        let off = Asked { internet: false, ..ON };
        let none = Asked {
            cell: false,
            internet: false,
            ..ON
        };
        // a cell that is off has no internet, whatever the option says
        let odd = Asked { cell: false, ..ON };
        for (a, words) in [(off, NO_INTERNET), (none, NO_NETWORK), (odd, NO_NETWORK)] {
            let (send, n) = settings(&a);
            assert!(!send && n.error);
            assert_eq!(n.text, words);
            assert!(n.text.starts_with("Nothing was sent"), "{}", n.text);
            assert!(
                n.text.contains("Configuration \u{203a} Network and internet") && n.text.contains("restart the phone"),
                "{}",
                n.text
            );
        }
    }

    #[test]
    fn no_answer_names_a_command_line() {
        for phone in [
            SettingsForm::Ota,
            SettingsForm::ClientProvisioning,
            SettingsForm::Another,
            SettingsForm::Unmeasured,
        ] {
            for what in [
                SettingsKind::All,
                SettingsKind::Internet,
                SettingsKind::Mms,
                SettingsKind::Mail,
                SettingsKind::Sync,
                SettingsKind::Ptt,
            ] {
                for (cell, internet, registered, poc) in [
                    (true, true, true, true),
                    (true, true, false, false),
                    (true, false, true, true),
                    (false, false, false, false),
                ] {
                    let (_, n) = settings(&Asked {
                        cell,
                        internet,
                        registered,
                        programs_wait: false,
                        mms: cell && internet,
                        mail: cell && internet,
                        mail_taken: true,
                        mail_first: true,
                        stream: true,
                        stream_taken: true,
                        sync: cell && internet,
                        sync_taken: true,
                        sync_alone: true,
                        sync_once_saved: Some("Choose the new ones there."),
                        poc,
                        ptt: true,
                        phone,
                        note: Some(CP),
                        what,
                    });
                    // the remedy is the app's own (its Configuration): a command line's flag is the command line's
                    assert!(!n.text.contains("--net") && !n.text.contains("internet="), "{}", n.text);
                    assert!(n.text.ends_with('.'), "{}", n.text);
                }
            }
        }
    }
}
