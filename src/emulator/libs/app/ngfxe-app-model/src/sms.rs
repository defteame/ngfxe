// SPDX-License-Identifier: MPL-2.0

//! The network's text messages and calls as the apps report them: what *Incoming text message…* and *Incoming call…*
//! send and answer. The network takes a text from a number or a name, in at most [`PARTS_MAX`] messages, and a call
//! from a number ([`ngfxe_emu_proto::sms`]). The page checks the same before it sends (`@ngfxe/core`'s `sms.ts`, the
//! twin of the rules); the core checks again for anything else that asks, so it never says a text is on its way that the
//! network will not take.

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
    /// The phone is registered with the network now.
    pub registered: bool,
}

/// " once the phone is on the network" where it is not yet.
const fn once(a: &Asked) -> &'static str {
    if a.registered {
        ""
    } else {
        " once the phone is on the network"
    }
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

/// Whether a text from `from` goes to the network, and what the command answers.
#[must_use]
pub fn text_in(a: &Asked, from: &str, text: &str) -> (bool, Notice) {
    if !a.cell {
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
    (
        true,
        Notice::info(format!("Text message from {from} on its way{}", once(a))),
    )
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
    (true, Notice::info(format!("Call from {from}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON: Asked = Asked {
        cell: true,
        registered: true,
    };

    fn said(r: (bool, Notice)) -> (bool, String) {
        (r.0, r.1.text)
    }

    #[test]
    fn a_text_goes_where_the_network_takes_it() {
        assert_eq!(
            said(text_in(&ON, "+15551234", "hi")),
            (true, String::from("Text message from +15551234 on its way"))
        );
        assert_eq!(
            said(text_in(&ON, "MyBank", "hi")),
            (true, String::from("Text message from MyBank on its way"))
        );
        let later = Asked {
            registered: false,
            ..ON
        };
        assert!(
            said(text_in(&later, "123", "hi"))
                .1
                .ends_with("on its way once the phone is on the network")
        );
        let off = Asked { cell: false, ..ON };
        assert_eq!(said(text_in(&off, "123", "hi")), (false, String::from(NO_NETWORK_TEXT)));
        assert!(text_in(&ON, "My-Bank", "hi").0, "a name with a sign");
        for (from, why) in [
            ("My€Bank", "Not sent: \"€\" can't be in a sender's name"),
            ("Abcdefghijkl", "Not sent: a sender's name is 11 characters at most"),
            (
                "",
                "Not sent: a text comes from a number, or a name of up to 11 characters",
            ),
        ] {
            assert_eq!(said(text_in(&ON, from, "hi")), (false, String::from(why)), "{from:?}");
        }
        let longest = "a".repeat(153 * PARTS_MAX);
        assert!(text_in(&ON, "123", &longest).0);
        let (sent, words) = said(text_in(&ON, "123", &format!("{longest}a")));
        assert!(!sent && words.starts_with("Not sent: a text takes"), "{words}");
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
}
