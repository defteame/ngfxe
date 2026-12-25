// SPDX-License-Identifier: MPL-2.0

//! The internet port's requests and answers, as plain data: what a phone's network asks the host for (a page, whether
//! a name exists) and what the host answers (`docs/architecture/apps.md#the-phones-internet`). The operator's gateway
//! (`ngfxe-ipnet`'s `inet`) makes the requests; the assembly's `World` and the session carry them to the host.

use alloc::vec::Vec;

pub use ngfxe_net_vocab::internet::{Failure, Method, PAGE_MAX, SYMBIAN_FILE_MAX, file_max, type_of_name};

/// What the machine asks the host.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Ask {
    /// A page: fetch `url` (`http://` or `https://`) with `method`, `headers` and a Post's `body`.
    Fetch {
        /// The method.
        method: Method,
        /// The URL, absolute.
        url: Vec<u8>,
        /// The headers the gateway sends upstream, `(name, value)`.
        headers: Vec<(Vec<u8>, Vec<u8>)>,
        /// A Post's body.
        body: Vec<u8>,
    },
    /// Whether a name exists on the internet (an address for it).
    Resolve {
        /// The name, dotted.
        name: Vec<u8>,
    },
    /// A name's address on the internet (the relay's, `--net relay=on`, whose phone connects to the site itself):
    /// answered [`Outcome::Address`]. Asked only with the relay on.
    Lookup {
        /// The name, dotted.
        name: Vec<u8>,
    },
}

/// A request for the host: its id and what it asks.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Request {
    /// Its id: the answer names it.
    pub id: u32,
    /// What.
    pub ask: Ask,
}

/// What the host answered.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Outcome {
    /// A page (after the host's redirects).
    Page {
        /// The HTTP status.
        status: u16,
        /// The URL it came from.
        url: Vec<u8>,
        /// Its `Content-Type`.
        content_type: Vec<u8>,
        /// Its body.
        body: Vec<u8>,
        /// Its `Set-Cookie` values, for the phone's jar (the gateway keeps them; the phone never sees them).
        set_cookies: Vec<Vec<u8>>,
    },
    /// The name exists.
    Resolved,
    /// A name's address (the answer to [`Ask::Lookup`]): its first IPv4 address.
    Address {
        /// The address.
        addr: [u8; 4],
    },
    /// Nothing: why, and the host's words.
    Failed {
        /// Why.
        why: Failure,
        /// The host's words (a line).
        detail: Vec<u8>,
    },
}

/// The host's answer to request `id`.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Answer {
    /// The request's id.
    pub id: u32,
    /// What.
    pub outcome: Outcome,
}
