// SPDX-License-Identifier: MPL-2.0

//! `ngfxe bridge`: the host links of a hosted or locally previewed page, on a loopback port
//! (`ngfxe_site_policy::BRIDGE_PORT`). Its protocol is here for both ends: the server (natively, `Server`) and the
//! machine worker's endpoint (`crate::web`, wasm32).
//!
//! A link is a WebSocket (`/link?name=fbus&listen=5555`, [`url`]; `ngfxe-ws`): the machine worker asks for the cable
//! (`fbus`) or the air (`ir`) to listen where the phone's options say, on the loopback interface only. A PC tool
//! (gnokii, Gammu, an IrDA peer) connects there over TCP, and the bytes cross between the socket and the WebSocket
//! untouched. One page per link (a second gets `busy`) and one tool per link (a second is turned away, as the native
//! endpoint does). The worker hears of the tool coming and going (`new`, `gone`) and prints the run's lines.
//!
//! Against DNS rebinding and other pages: a request whose `Host` is not the bridge's loopback name and port is refused
//! (a hostile name resolving to 127.0.0.1 carries its own name). A link's WebSocket is accepted only from an `Origin`
//! given with `--allow-origin`; a browser always sends one, and no page can forge it. Nothing else is answered, and a
//! refusal carries the site's headers (`ngfxe_site_policy::base_headers`).
//!
//! Over the WebSocket, binary messages are the cable's bytes, both ways, untouched; text messages are the server's
//! [`news`].

use ngfxe_bytes::percent;

#[cfg(not(target_arch = "wasm32"))]
mod server;

#[cfg(not(target_arch = "wasm32"))]
pub use server::{BRIDGE_LIMITS, Options, Say, Server};

/// The path a link's WebSocket opens.
pub const LINK_PATH: &str = "/link";
/// The links a page may ask for: the cable's (FBUS) and the air's (IrDA).
pub const NAMES: [&str; 2] = ["fbus", "ir"];

/// The server's news to a link's page: a word, then one space and the rest where there is one.
pub mod news {
    /// `listening ADDR`: the TCP port a PC tool connects to is open.
    pub const LISTENING: &str = "listening";
    /// `refused WHY`: the port could not be opened (the endpoint's reason).
    pub const REFUSED: &str = "refused";
    /// `busy`: another page has this link.
    pub const BUSY: &str = "busy";
    /// `new PEER`: a tool connected.
    pub const NEW: &str = "new";
    /// `gone`: it left.
    pub const GONE: &str = "gone";
    /// `refused-client`: a second tool was turned away (the cable has one far end).
    pub const REFUSED_CLIENT: &str = "refused-client";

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

/// A link's WebSocket URL from `base` (`ws://127.0.0.1:8432`), the link's name ([`NAMES`]) and where it listens,
/// percent-encoded (the server reads it back with `query` and `unescape`).
#[must_use]
pub fn url(base: &str, name: &str, listen: &str) -> String {
    let esc = percent::encode(listen.as_bytes(), |b| {
        b.is_ascii_alphanumeric() || b == b'.' || b == b'-'
    });
    format!("{}{LINK_PATH}?name={name}&listen={esc}", base.trim_end_matches('/'))
}

/// The value of `key` in a query (the server's side of [`url`]).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn query<'a>(q: &'a str, key: &str) -> Option<&'a str> {
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then_some(v)
    })
}

/// `%XX` decoded; `None` for a bad escape or for text that is not UTF-8.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn unescape(p: &str) -> Option<String> {
    String::from_utf8(percent::decode_strict(p)?).ok()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn a_links_url_reads_back_as_the_server_reads_it() {
        for listen in ["5555", "127.0.0.1:5555", "*:6000"] {
            let u = url("ws://127.0.0.1:8432/", "fbus", listen);
            let (path, q) = u.strip_prefix("ws://127.0.0.1:8432").unwrap().split_once('?').unwrap();
            assert_eq!(path, LINK_PATH);
            assert_eq!(query(q, "name"), Some("fbus"));
            assert_eq!(query(q, "listen").and_then(unescape).as_deref(), Some(listen), "{u}");
        }
        assert_eq!(
            url("ws://h:1", "ir", "127.0.0.1:5"),
            "ws://h:1/link?name=ir&listen=127.0.0.1%3A5"
        );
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
