// SPDX-License-Identifier: MPL-2.0

//! `ngfxe bridge`: the host links of a web page, hosted or served on this computer, over a loopback port. Its protocol
//! is here for both ends: the server (natively, `Server`) and the machine worker's endpoint (`crate::web`, wasm32).
//!
//! Where it is: the first free port of `ngfxe_site_policy::BRIDGE_PORTS`, where the page looks in the same order. Any
//! program may be on one of them, so a page first learns that it has found the bridge: the WebSocket ([`LINK_PATH`])
//! asks for the subprotocol [`PROTOCOL`], and only the bridge agrees to it. Until then the page says nothing about the
//! phone.
//!
//! A link is one such WebSocket. The worker asks for the cable (`fbus`) or the air (`ir`) to listen where the phone's
//! options say ([`ask`]), on the loopback interface only. A PC tool (gnokii, Gammu, an IrDA peer) connects there over
//! TCP, and the bytes cross between the socket and the WebSocket untouched. One page per link and port (a second gets
//! `busy`), so several phones each have their own; one tool per link (a second is turned away, as the native endpoint
//! does). A connection to a tool's port that starts as a browser's does (HTTP, TLS, WebRTC) is closed before any of it
//! reaches the page (`crate::guard`). The worker hears of the tool coming and going (`new`, `gone`) and prints the run's lines.
//!
//! Against DNS rebinding and other pages: a request whose `Host` is not the bridge's loopback name and port is refused
//! (a hostile name resolving to 127.0.0.1 carries its own name). A link's WebSocket is accepted only from an `Origin`
//! the bridge was given (ngfxe's own pages, and `--allow-origin`); a browser always sends one, and no page can forge it.
//! Connections are capped. Nothing else is answered but what the bridge is ([`ABOUT_PATH`], which a second bridge asks
//! before it starts), and an answer carries the site's headers (`ngfxe_site_policy::base_headers`).
//!
//! Over the WebSocket, binary messages are the cable's bytes, both ways, untouched; text messages are the page's one
//! request ([`ask`]), then the server's [`news`].

#[cfg(not(target_arch = "wasm32"))]
mod server;

#[cfg(not(target_arch = "wasm32"))]
pub use server::{OpenError, Options, Say, Server};

/// The path a link's WebSocket opens.
pub const LINK_PATH: &str = "/link";
/// The path that answers [`PROTOCOL`], for another bridge that finds the port taken.
pub const ABOUT_PATH: &str = "/about";
/// The WebSocket subprotocol: what tells a page that it talks to `ngfxe bridge`, and in which version.
pub const PROTOCOL: &str = "ngfxe-bridge.1";
/// The links a page may ask for: the cable's (FBUS) and the air's (IrDA).
pub const NAMES: [&str; 2] = ["fbus", "ir"];

/// The server's news to a link's page: a word, then one space and the rest where there is one.
pub mod news {
    /// `listening ADDR`: the TCP port a PC tool connects to is open.
    pub const LISTENING: &str = "listening";
    /// `taken WHY`: another program has the port.
    pub const TAKEN: &str = "taken";
    /// `refused WHY`: the port could not be opened (the endpoint's reason).
    pub const REFUSED: &str = "refused";
    /// `busy`: another page has this link on this port.
    pub const BUSY: &str = "busy";
    /// `new PEER`: a tool connected.
    pub const NEW: &str = "new";
    /// `gone`: it left.
    pub const GONE: &str = "gone";
    /// `stalled`: the tool takes nothing any more, and is let go (`gone` follows).
    pub const STALLED: &str = "stalled";
    /// `refused-client`: a second tool was turned away (the cable has one far end).
    pub const REFUSED_CLIENT: &str = "refused-client";
    /// `not-a-tool`: the connection was a browser's, and is closed (`gone` follows).
    pub const NOT_A_TOOL: &str = "not-a-tool";

    /// A message's word and its rest: `word` alone, or `word REST`.
    #[must_use]
    pub fn say(word: &str, rest: &str) -> String {
        format!("{word} {rest}")
    }

    /// The rest of a message that is `word REST`, or `None`.
    #[must_use]
    pub fn rest<'a>(text: &'a str, word: &str) -> Option<&'a str> {
        text.strip_prefix(word)?.strip_prefix(' ')
    }
}

/// The page's request once the server has agreed to [`PROTOCOL`]: the link `name` ([`NAMES`]), listening at `listen`
/// (`PORT` or `ADDR:PORT`; port 0: a free one).
#[must_use]
pub fn ask(name: &str, listen: &str) -> String {
    format!("listen {name} {listen}")
}

/// The request [`ask`] wrote: the link's name and where it is to listen; `None` for anything else.
#[must_use]
pub fn asked(text: &str) -> Option<(&'static str, &str)> {
    let (name, listen) = text.strip_prefix("listen ")?.split_once(' ')?;
    let name = NAMES.into_iter().find(|n| *n == name)?;
    Some((name, listen))
}

/// A link's WebSocket URL at `base` (`ws://127.0.0.1:8432`). It says nothing about the phone.
#[must_use]
pub fn url(base: &str) -> String {
    format!("{}{LINK_PATH}", base.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_links_request_reads_back_and_its_url_says_nothing_of_the_phone() {
        for listen in ["5555", "127.0.0.1:5555", "*:6000"] {
            assert_eq!(asked(&ask("fbus", listen)), Some(("fbus", listen)));
        }
        for bad in [
            "",
            "listen",
            "listen fbus",
            "listen usb 5555",
            "fbus 5555",
            "listening fbus 5555",
        ] {
            assert_eq!(asked(bad), None, "{bad}");
        }
        assert_eq!(url("ws://127.0.0.1:8432/"), "ws://127.0.0.1:8432/link");
    }

    #[test]
    fn the_news_words() {
        assert_eq!(news::say(news::LISTENING, "127.0.0.1:5555"), "listening 127.0.0.1:5555");
        assert_eq!(
            news::rest("listening 127.0.0.1:5555", news::LISTENING),
            Some("127.0.0.1:5555")
        );
        assert_eq!(news::rest("listening", news::LISTENING), None);
        assert_eq!(news::rest("refused-client", news::REFUSED), None, "a word is whole");
        assert_eq!(news::rest("refused why", news::REFUSED), Some("why"));
    }
}
