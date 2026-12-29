// SPDX-License-Identifier: MPL-2.0

//! The network's text messages and calls as the apps report them: what *Incoming message…* and *Incoming call…*
//! send and answer. The network takes a text from a number or a name, in at most [`PARTS_MAX`] messages, a service
//! message with a page's address ([`ngfxe_emu_proto::push`]), a broadcast on a topic
//! ([`ngfxe_emu_proto::broadcast`]), a request for the phone's position, and a call from a number
//! ([`ngfxe_emu_proto::sms`]). The page checks the same before it sends (`@ngfxe/core`'s `sms.ts`, the twin of the
//! rules); the core checks again for anything else that asks, so it never says a text is on its way that the network
//! will not take.

use ngfxe_emu_proto::broadcast::{NoBroadcast, TOPIC_MAX, broadcast};
use ngfxe_emu_proto::push::{NoService, SERVICE_MAX, service};
use ngfxe_emu_proto::smart::{NoSmart, Smart, smart};
use ngfxe_emu_proto::sms::{NAME_MAX, NoSender, PARTS_MAX, Sender, parts, sender, sender_of};

use crate::command::Notice;

/// The answer to a text when the phone's options have no network (it takes effect at restart).
pub const NO_NETWORK_TEXT: &str = "No network: turn on Emulate operator network, then restart, to get a text message";

/// The answer to a call when the phone's options have no network.
pub const NO_NETWORK_CALL: &str = "No network: turn on Emulate operator network, then restart, to get a call";

/// What the network and the phone are when a text or a call is sent them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Asked {
    /// The phone's options have the operator network.
    pub cell: bool,
    /// … with the operator's push server, which every operator network the app emulates has.
    pub push: bool,
    /// … with cell broadcast, which every cell the app emulates has.
    pub broadcast: bool,
    /// The phone is registered with the network now.
    pub registered: bool,
    /// What is sent for its programs now waits on the network until they are up.
    pub programs_wait: bool,
    /// The calls the phone has now.
    pub calls: u8,
    /// The network answers the subscriber's services (`--net services=on`): it puts a second call through to a phone in
    /// a call, and asks a phone for its position.
    pub second: bool,
}

/// " once the phone is on the network" where it is not yet.
const fn once(a: &Asked) -> &'static str {
    if a.registered {
        ""
    } else {
        " once the phone is on the network"
    }
}

/// Said after a message for one of the phone's programs that the network holds: they are not up yet, and the phone would
/// lose it.
pub(crate) const HELD: &str = " (held until the phone's programs are up)";

/// [`once`], for a message to one of the phone's programs: [`HELD`] where the network holds it.
const fn once_up(a: &Asked) -> &'static str {
    if a.registered && a.programs_wait { HELD } else { once(a) }
}

/// Why a sender is none, in words: the character a name can't hold, a name too long, or what a sender is.
#[must_use]
pub fn no_sender(no: NoSender) -> String {
    match no {
        NoSender::Char(c) => format!("\"{c}\" can't be in a sender's name"),
        NoSender::Long => format!("a sender's name is {NAME_MAX} characters at most"),
        NoSender::Blank => {
            format!("a text comes from a number, or a name of up to {NAME_MAX} characters")
        }
    }
}

/// Whether a text from `from`, a `flash` one or one the phone keeps, goes to the network, and what the command answers.
#[must_use]
pub fn text_in(a: &Asked, from: &str, text: &str, flash: bool) -> (bool, Notice) {
    if !a.cell || (flash && !a.push) {
        return (false, Notice::error(NO_NETWORK_TEXT));
    }
    if let Err(no) = sender_of(from) {
        return (false, Notice::error(format!("Not sent: {}", no_sender(no))));
    }
    if parts(text).count() > PARTS_MAX {
        return (
            false,
            Notice::error(format!("Not sent: a text takes {PARTS_MAX} messages at most")),
        );
    }
    let what = if flash { "Flash" } else { "Text" };
    (
        true,
        Notice::info(format!("{what} message from {from} on its way{}", once(a))),
    )
}

/// Whether a service message with the page `url` and `text` goes to the network, and what the command answers.
#[must_use]
pub fn service_in(a: &Asked, url: &str, text: &str) -> (bool, Notice) {
    if !a.cell || !a.push {
        return (false, Notice::error(NO_NETWORK_TEXT));
    }
    match service(url, text) {
        Ok(()) => (
            true,
            Notice::info(format!("Service message with {url} on its way{}", once_up(a))),
        ),
        Err(NoService::Address) => (
            false,
            Notice::error("Not sent: a page's address starts with http:// or https:// and has no spaces"),
        ),
        Err(NoService::Long) => (
            false,
            Notice::error(format!(
                "Not sent: the page's address and the text take {SERVICE_MAX} bytes at most"
            )),
        ),
    }
}

/// Whether the cell broadcasts `text` on `topic`, and what the command answers. A phone shows it if its own menu has
/// the topic on; one on the air before that some phones never show, though the cell sends it again and again.
#[must_use]
pub fn broadcast_in(a: &Asked, topic: u16, text: &str) -> (bool, Notice) {
    if !a.cell || !a.broadcast {
        return (false, Notice::error(NO_NETWORK_TEXT));
    }
    let not = |why: String| (false, Notice::error(format!("Not sent: {why}")));
    match broadcast(topic, "", text) {
        Ok(()) => (
            true,
            Notice::info(format!("Cell broadcast on topic {topic} on its way{}", once(a))),
        ),
        Err(NoBroadcast::Topic) => not(format!("a topic is a number from 0 to {TOPIC_MAX}")),
        Err(NoBroadcast::Blank | NoBroadcast::Language) => not(String::from("the broadcast has no text")),
        Err(NoBroadcast::Long) => not(String::from("the text is too long for a cell broadcast")),
    }
}

/// What a special text of `kind` is, as a notice starts.
const fn special(kind: Smart) -> &'static str {
    match kind {
        Smart::Card => "Business card",
        Smart::Entry => "Calendar entry",
        Smart::Tone => "Ringtone",
        Smart::Logo => "Operator logo",
        Smart::GroupLogo => "Group logo",
        Smart::Picture => "Picture message",
        Smart::Bookmark => "Bookmark",
    }
}

/// Whether a special text of `kind` with `content` goes to the network, and what the command answers.
#[must_use]
pub fn smart_in(a: &Asked, from: &str, kind: Smart, content: &str) -> (bool, Notice) {
    if !a.cell || !a.push {
        return (false, Notice::error(NO_NETWORK_TEXT));
    }
    let not = |why: &str| (false, Notice::error(format!("Not sent: {why}")));
    if let Err(why) = sender_of(from) {
        return not(&no_sender(why));
    }
    match (smart(kind, content), kind) {
        (Ok(()), _) => (
            true,
            Notice::info(format!("{} on its way{}", special(kind), once_up(a))),
        ),
        (Err(NoSmart::Content), Smart::Card) => not("the file is no business card (a .vcf file)"),
        (Err(NoSmart::Content), Smart::Entry) => not("the file is no calendar entry (a .vcs file)"),
        (Err(NoSmart::Content), Smart::Tone) => not("the file holds no melody in RTTTL"),
        (Err(NoSmart::Content), Smart::Logo | Smart::GroupLogo) => not("the logo has no picture"),
        (Err(NoSmart::Content), Smart::Picture) => {
            not("a picture message takes a picture, and a text in Latin letters")
        }
        (Err(NoSmart::Content), Smart::Bookmark) => {
            not("a bookmark has a name, and an address that starts with http:// or https:// and has no spaces")
        }
        (Err(NoSmart::Long), _) => not("too long for a text"),
    }
}

/// Whether somebody's request for the phone's position goes to the network, and what the command answers. A request is of
/// the moment: the network keeps none for a phone it does not have yet. What the phone's user says to it comes as a late
/// notice ([`crate::command::Notice::late`]).
#[must_use]
pub fn position_in(a: &Asked, from: &str) -> (bool, Notice) {
    if !a.cell || !a.second {
        return (false, Notice::error(NO_NETWORK_TEXT));
    }
    if !a.registered {
        return (false, Notice::error("Not sent: the phone is not on the network yet"));
    }
    match sender_of(from) {
        Ok(_) => (true, Notice::info(format!("Position request from {from} on its way"))),
        Err(no) => (false, Notice::error(format!("Not sent: {}", no_sender(no)))),
    }
}

/// Whether a call from `from` goes to the network, and what the command answers.
#[must_use]
pub fn call_in(a: &Asked, from: &str) -> (bool, Notice) {
    if !a.cell {
        return (false, Notice::error(NO_NETWORK_CALL));
    }
    if sender(from) != Some(Sender::Number) {
        return (false, Notice::error("Not called: a call comes from a number"));
    }
    let limit = if a.second { 2 } else { 1 };
    let said = if a.calls < limit {
        format!("Call from {from}")
    } else {
        format!("{from} hears the busy tone: the phone is in a call")
    };
    (true, Notice::info(said))
}

/// What *The caller hangs up* answers: `calls` are the numbers of the calls there are, `from` the one asked for (empty:
/// whichever the network takes).
#[must_use]
pub fn hangup(calls: &[&str], from: &str) -> (bool, Notice) {
    match calls {
        [] => (false, Notice::error("There is no call to hang up")),
        _ if from.is_empty() => (true, Notice::info("The other party hung up")),
        _ if calls.contains(&from) => (true, Notice::info(format!("{from} hung up"))),
        _ => (false, Notice::error(format!("There is no call with {from}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Asked = Asked {
        cell: true,
        push: true,
        broadcast: true,
        registered: true,
        programs_wait: false,
        calls: 0,
        second: false,
    };

    fn said(r: (bool, Notice)) -> (bool, String) {
        (r.0, r.1.text)
    }

    #[test]
    fn a_text_goes_where_the_network_takes_it() {
        assert_eq!(
            said(text_in(&ON, "+15551234", "hi", false)),
            (true, String::from("Text message from +15551234 on its way"))
        );
        assert_eq!(
            said(text_in(&ON, "MyBank", "hi", false)),
            (true, String::from("Text message from MyBank on its way"))
        );
        let later = Asked {
            registered: false,
            ..ON
        };
        assert!(
            said(text_in(&later, "123", "hi", false))
                .1
                .ends_with("on its way once the phone is on the network")
        );
        let off = Asked { cell: false, ..ON };
        assert_eq!(
            said(text_in(&off, "123", "hi", false)),
            (false, String::from(NO_NETWORK_TEXT))
        );
        assert!(text_in(&ON, "My-Bank", "hi", false).0, "a name with a sign");
        for (from, why) in [
            ("My€Bank", "Not sent: \"€\" can't be in a sender's name"),
            ("Abcdefghijkl", "Not sent: a sender's name is 11 characters at most"),
            (
                "",
                "Not sent: a text comes from a number, or a name of up to 11 characters",
            ),
        ] {
            assert_eq!(
                said(text_in(&ON, from, "hi", false)),
                (false, String::from(why)),
                "{from:?}"
            );
        }
        let longest = "a".repeat(153 * PARTS_MAX);
        assert!(text_in(&ON, "123", &longest, false).0);
        let (sent, words) = said(text_in(&ON, "123", &format!("{longest}a"), false));
        assert!(!sent && words.starts_with("Not sent: a text takes"), "{words}");
    }

    /// While the phone's programs start, the network holds what is for them, and the answer says so; a text for its user
    /// goes at once.
    #[test]
    fn what_is_for_the_phone_s_programs_is_said_to_be_held() {
        let up_later = Asked {
            programs_wait: true,
            ..ON
        };
        let held = " on its way (held until the phone's programs are up)";
        let card = |a: &Asked| {
            said(smart_in(
                a,
                "123",
                Smart::Card,
                "BEGIN:VCARD\r\nVERSION:2.1\r\nN:A\r\nEND:VCARD\r\n",
            ))
        };
        assert_eq!(card(&up_later), (true, format!("Business card{held}")));
        let service = |a: &Asked| said(service_in(a, "http://wap.operator/", "News"));
        assert_eq!(
            service(&up_later),
            (true, format!("Service message with http://wap.operator/{held}"))
        );
        for flash in [false, true] {
            assert_eq!(text_in(&up_later, "123", "hi", flash), text_in(&ON, "123", "hi", flash));
        }
        let off = Asked {
            registered: false,
            ..up_later
        };
        assert!(card(&off).1.ends_with("once the phone is on the network"));
    }

    #[test]
    fn a_flash_text_is_named_and_needs_the_push_server() {
        assert_eq!(
            said(text_in(&ON, "123", "hi", true)),
            (true, String::from("Flash message from 123 on its way"))
        );
        let off = Asked { push: false, ..ON };
        assert_eq!(
            said(text_in(&off, "123", "hi", true)),
            (false, String::from(NO_NETWORK_TEXT))
        );
        assert!(text_in(&off, "123", "hi", false).0);
    }

    #[test]
    fn a_service_message_has_a_page() {
        assert_eq!(
            said(service_in(&ON, "http://wap.operator/", "News")),
            (
                true,
                String::from("Service message with http://wap.operator/ on its way")
            )
        );
        let (sent, words) = said(service_in(&ON, "wap.operator", "News"));
        assert!(!sent && words.starts_with("Not sent: a page's address"), "{words}");
        let (sent, words) = said(service_in(&ON, "http://wap.operator/", &"x".repeat(SERVICE_MAX)));
        assert!(
            !sent && words.contains(&format!("{SERVICE_MAX} bytes at most")),
            "{words}"
        );
        for off in [Asked { cell: false, ..ON }, Asked { push: false, ..ON }] {
            assert_eq!(
                said(service_in(&off, "http://a/", "")),
                (false, String::from(NO_NETWORK_TEXT))
            );
        }
    }

    #[test]
    fn a_broadcast_has_a_topic_and_a_text() {
        assert_eq!(
            said(broadcast_in(&ON, 40, "Roads are closed today")),
            (true, String::from("Cell broadcast on topic 40 on its way"))
        );
        let (sent, words) = said(broadcast_in(&ON, 1000, "x"));
        assert!(!sent && words.ends_with("a number from 0 to 999"), "{words}");
        assert!(!broadcast_in(&ON, 40, " ").0);
        let (sent, words) = said(broadcast_in(&ON, 40, &"x".repeat(1396)));
        assert!(!sent && words.ends_with("too long for a cell broadcast"), "{words}");
        for a in [Asked { cell: false, ..ON }, Asked { broadcast: false, ..ON }] {
            assert_eq!(said(broadcast_in(&a, 40, "x")), (false, String::from(NO_NETWORK_TEXT)));
        }
    }

    #[test]
    fn a_special_text_holds_what_it_is() {
        let tone = |t: &str| said(smart_in(&ON, "+15550100", Smart::Tone, t));
        assert_eq!(tone("Up:d=8:c,e,g"), (true, String::from("Ringtone on its way")));
        assert!(tone("Up").1.starts_with("Not sent: the file holds no melody"));
        assert!(
            tone(&format!("Up:d=8:{}", "c,".repeat(121)))
                .1
                .ends_with("too long for a text")
        );
        assert!(!smart_in(&ON, "", Smart::Tone, "Up:d=8:c").0, "from nobody");
        for kind in Smart::ALL {
            let (sent, words) = said(smart_in(&ON, "Ann", kind, ""));
            assert!(!sent && words.starts_with("Not sent: "), "{words}");
        }
    }

    #[test]
    fn a_position_request_comes_from_a_number_or_a_name() {
        let on = Asked { second: true, ..ON };
        assert_eq!(
            said(position_in(&on, "Ann")),
            (true, String::from("Position request from Ann on its way"))
        );
        let (sent, words) = said(position_in(&on, ""));
        assert!(!sent && words.starts_with("Not sent: "), "{words}");
        let early = Asked {
            registered: false,
            ..on
        };
        assert_eq!(
            said(position_in(&early, "Ann")),
            (false, String::from("Not sent: the phone is not on the network yet"))
        );
        for a in [Asked { cell: false, ..on }, ON] {
            assert_eq!(said(position_in(&a, "1")), (false, String::from(NO_NETWORK_TEXT)));
        }
    }

    #[test]
    fn a_call_comes_from_a_number() {
        assert_eq!(
            said(call_in(&ON, "+15550123")),
            (true, String::from("Call from +15550123"))
        );
        assert_eq!(
            said(call_in(&ON, "MyBank")),
            (false, String::from("Not called: a call comes from a number"))
        );
        let off = Asked { cell: false, ..ON };
        assert_eq!(said(call_in(&off, "1")), (false, String::from(NO_NETWORK_CALL)));
    }

    /// A phone in a call takes a second one where the network offers it, and no third; the caller turned away is said.
    #[test]
    fn a_call_beside_another_is_said_as_the_network_takes_it() {
        let busy = (true, String::from("1 hears the busy tone: the phone is in a call"));
        let through = (true, String::from("Call from 1"));
        for (calls, second, want) in [(1, false, &busy), (1, true, &through), (2, true, &busy)] {
            assert_eq!(
                &said(call_in(&Asked { calls, second, ..ON }, "1")),
                want,
                "{calls} {second}"
            );
        }
    }

    #[test]
    fn a_caller_hangs_up_by_its_number() {
        assert_eq!(
            said(hangup(&[], "")),
            (false, String::from("There is no call to hang up"))
        );
        assert_eq!(
            said(hangup(&["1"], "")),
            (true, String::from("The other party hung up"))
        );
        assert_eq!(said(hangup(&["1", "2"], "2")), (true, String::from("2 hung up")));
        assert_eq!(
            said(hangup(&["1"], "2")),
            (false, String::from("There is no call with 2"))
        );
    }
}
