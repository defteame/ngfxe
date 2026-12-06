// SPDX-License-Identifier: MPL-2.0

//! Converts the internet port's requests and answers between the framework's types (`ngfxe_emu_core::internet`, from
//! a node's `PhoneIo`) and the protocol's ([`NetRequest`], [`NetAnswer`]). A URL goes out as ASCII, any other octet
//! percent-encoded (RFC 3986 §2.1), and a header's value as UTF-8 (lossy). Both conversions are pure, so a replay
//! converts the same.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::percent;
use ngfxe_emu_core::internet::{Answer, Ask, Outcome, Request};
use ngfxe_emu_proto::payload::{NetAnswer, NetAsk, NetOutcome, NetRequest};

/// A URL's octets as ASCII text: printable ASCII as it is, any other octet percent-encoded.
#[must_use]
pub(crate) fn url_text(b: &[u8]) -> String {
    percent::encode(b, |c| (0x21..0x7F).contains(&c))
}

/// A request for the host.
#[must_use]
pub(crate) fn request(r: &Request) -> NetRequest {
    NetRequest {
        id: r.id,
        ask: match &r.ask {
            Ask::Fetch {
                method,
                url,
                headers,
                body,
            } => NetAsk::Fetch {
                method: *method,
                url: url_text(url),
                headers: headers
                    .iter()
                    .map(|(k, v)| {
                        (
                            String::from_utf8_lossy(k).into_owned(),
                            String::from_utf8_lossy(v).into_owned(),
                        )
                    })
                    .collect(),
                body: body.clone(),
            },
            Ask::Resolve { name } => NetAsk::Resolve {
                name: String::from_utf8_lossy(name).into_owned(),
            },
            Ask::Lookup { name } => NetAsk::Lookup {
                name: String::from_utf8_lossy(name).into_owned(),
            },
        },
    }
}

/// The host's answer, as the gateway takes it.
#[must_use]
pub(crate) fn answer(a: &NetAnswer) -> Answer {
    Answer {
        id: a.id,
        outcome: match &a.outcome {
            NetOutcome::Page {
                status,
                url,
                content_type,
                body,
                set_cookies,
            } => Outcome::Page {
                status: *status,
                url: Vec::from(url.as_bytes()),
                content_type: Vec::from(content_type.as_bytes()),
                body: body.clone(),
                set_cookies: set_cookies.iter().map(|c| Vec::from(c.as_bytes())).collect(),
            },
            NetOutcome::Resolved => Outcome::Resolved,
            NetOutcome::Address { addr } => Outcome::Address { addr: *addr },
            NetOutcome::Failed { why, detail } => Outcome::Failed {
                why: *why,
                detail: Vec::from(detail.as_bytes()),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_are_ascii() {
        assert_eq!(url_text(b"http://a.test/caf\xC3\xA9 x"), "http://a.test/caf%C3%A9%20x");
        let all: Vec<u8> = (0..=255u8).collect();
        let want: String = all
            .iter()
            .map(|&c| {
                if (0x21..0x7F).contains(&c) {
                    String::from(char::from(c))
                } else {
                    alloc::format!("%{c:02X}")
                }
            })
            .collect();
        assert_eq!(url_text(&all), want, "printable ASCII kept, every other octet escaped");
    }
}
