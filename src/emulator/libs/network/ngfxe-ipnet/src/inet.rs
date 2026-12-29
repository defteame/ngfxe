// SPDX-License-Identifier: MPL-2.0

//! **The internet port**: where the operator's gateway reaches the internet, a live source like the host's camera
//! (`docs/architecture/apps.md#the-phones-internet`).
//!
//! With `--net internet=host` ([`crate::Services::internet`]) the gateway asks the host instead of answering "not
//! connected":
//!
//! - **A page** outside the operator's zone (over HTTP, [`crate::http::Route::Internet`], or a WSP Get, Head or Post)
//!   becomes an [`Ask::Fetch`]; its TCP connection or WTP transaction waits.
//! - **A name** outside the operator's DNS becomes an [`Ask::Resolve`]. A name that exists resolves to the gateway,
//!   whose proxy then fetches the page. Answers are kept for [`crate::dns::TTL_S`]. With the relay the host is asked
//!   for the name's address instead ([`Ask::Lookup`]), for a DNS query or for a tunnel's CONNECT.
//!
//! Each request goes to the host once ([`Network::take_requests`]; after a load, every pending one again). Its
//! [`Answer`] applies at the top of a later step ([`Network::internet_answer`]): a page goes through the content rules
//! (`ngfxe_transcode::for_phone`) to its [`Waiter`], a failure gets the gateway's own page, and no answer within
//! [`WAIT_MS`] of guest time gets its 504.
//!
//! **The content as served** ([`Content::Served`]) does only what an operator's gateway of the phones' era did: the
//! request goes upstream as the phone made it ([`PASSED`]; the jar is not used), and the answer reaches the phone as
//! its site served it (`ngfxe_transcode::as_served`), cookies included. An HTTP browser does not ask for an
//! `https://` page this way: it sends the proxy a CONNECT and speaks its own TLS through it, which the relay carries
//! ([`crate::relay::tunnel`]); without the relay the CONNECT is refused, and RH-20 04.08 shows *No gateway reply*
//! \[C\]. A WSP browser asks for an `https://` URI itself and is served. A plain `http://` fetch that found nobody is
//! asked once more over `https://`: old sites are plain HTTP, but a modern one may listen on 443 alone. A site that
//! moved a request to another of its addresses over `https://` is asked there from then on ([`Port::secure`]): the
//! phone, sent on to that address over `http://`, would be moved again.
//!
//! **Determinism.** Nothing reads the host: requests are state (`net.inet`, registered only with the option), ids come
//! from a counter, timeouts run on guest time, and each answer applies at the step its log record names, so a replay of
//! the log runs the same machine with no network. Whether a request was handed to the host ([`Pending::announced`]) is
//! not state.

mod answers;
mod delivery;
mod requests;
mod seams;
mod state;

pub use state::{SECTION, STATE_VERSION};

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_core::net_options::Content;
use ngfxe_emu_state::{Skip, Visit, Visitor};
use ngfxe_transcode::{
    APP_ACCEPT, FILE_TOO_LARGE, Profile, Upstream, accepts, as_served, for_phone, is_app, notice, url,
};

use crate::dns::NAME_MAX;
use crate::wire::Ends;
use crate::{GATEWAY, Network, Text, dns, gate, http, tcp, wsp, wtp};

/// The requests and answers, in the framework's types, which a node and the session pass on to the host.
pub use ngfxe_emu_core::internet::{
    Answer, Ask, Failure, Method, Outcome, PAGE_MAX, Request, SYMBIAN_FILE_MAX, file_max, type_of_name,
};

/// Requests waiting at once, at most \[S\]; past it a new one is refused at once ([`Port::n_busy`]).
pub const PENDING_MAX: usize = 8;
/// How long the gateway waits for an answer before its own 504, guest milliseconds \[S\]: longer than
/// `ngfxe-host-fetch`'s 20 s limit, shorter than a browser's patience.
pub const WAIT_MS: u64 = 45_000;
/// A URL's length, at most \[S\].
pub const URL_MAX: usize = 2_048;
/// Headers sent upstream, at most: the gateway's five, or with the content as served the phone's ([`PASSED`] and a
/// Post's `Content-Type`).
pub const HEADERS_MAX: usize = 12;
/// The phone's headers sent upstream with the content as served \[S\], as a gateway of the phones' era passed them,
/// each as the phone sent it with several values joined (`Cookie` and `Cookie2` of RFC 2109 and 2965; `x-wap-profile`
/// is WSP's `Profile`, the UAProf URL). Not `Accept-Encoding` (the host asks for no coding, so the logged answer names
/// none), hop-by-hop headers or `Host`.
pub const PASSED: [&str; 8] = [
    "User-Agent",
    "Accept",
    "Accept-Charset",
    "Accept-Language",
    "Cookie",
    "Cookie2",
    "Referer",
    "x-wap-profile",
];
/// A header value's length, at most \[S\] (the jar's `Cookie` is cut below it, between two cookies).
pub const HEADER_MAX: usize = 4_096;
/// A phone header value's length sent upstream, at most \[S\].
pub const PHONE_HEADER_MAX: usize = 1_024;
/// A Post body's length, at most: what the connection's window holds.
pub const POST_MAX: usize = tcp::WINDOW as usize;
/// A DNS query's length kept for its answer, at most.
pub const QUERY_MAX: usize = 512;
/// Names whose resolution is kept, and sites asked over `https://` ([`Port::secure`]), at most \[S\].
pub const CACHE_MAX: usize = 16;
/// The `Set-Cookie` values an answer brings the jar, at most \[S\].
pub const SET_COOKIES_MAX: usize = 16;
/// The `Accept` the gateway sends upstream \[S\]: what its content rules read, then anything else at low weight, so a
/// Java archive or a tone the phone asks for comes through. Not the phone's list: that would bring pictures the rules
/// do not decode, and no HTML from a site that serves WML first.
pub const UPSTREAM_ACCEPT: &str = "text/html, application/xhtml+xml, application/vnd.wap.xhtml+xml, text/vnd.wap.wml, \
                                   text/plain, image/gif, image/jpeg, image/png, image/vnd.wap.wbmp, */*;q=0.1";

/// The headers a request carries upstream, `(name, value)`.
type Headers = Vec<(Vec<u8>, Vec<u8>)>;

/// The gateway's page for a failure: the status, the title, what happened \[S\].
const fn page(why: Failure) -> (u16, &'static str, &'static str) {
    match why {
        Failure::NoSuchName => (502, "No such site", "There is no site of this name."),
        Failure::Refused => (502, "No answer", "The site did not take the connection."),
        Failure::Timeout => (504, "No answer", "The site took too long to answer."),
        Failure::TooLarge => (502, "Too large", FILE_TOO_LARGE),
        Failure::Redirects => (502, "Redirected", "The site redirected too many times."),
        Failure::Blocked => (403, "Not fetched", "The gateway does not fetch this address."),
        Failure::Tls => (502, "Not secure", "The site's secure connection failed."),
        Failure::Busy => (503, "Busy", "The gateway is busy: try again in a moment."),
        Failure::Off => (503, "No internet", "This computer's internet is not connected."),
        Failure::Other => (502, "Failed", "The gateway could not fetch the page."),
    }
}

/// Who waits for a request's answer.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Waiter {
    /// A TCP connection to the proxy or the origin server.
    Http {
        /// The connection's slot.
        conn: u8,
        /// The far end's address; with the two ports, it checks that the slot still holds this connection.
        remote: [u8; 4],
        /// The far end's port.
        rport: u16,
        /// The local port.
        lport: u16,
        /// On the proxy's port.
        proxy: bool,
        /// A HEAD: the head alone.
        head: bool,
        /// Asked in HTTP/1.0, which takes no answer in pieces (`gate::Resp::to`).
        old: bool,
    },
    /// A WTP transaction (WSP over 9201).
    Wtp {
        /// The initiator's address.
        remote: [u8; 4],
        /// The initiator's port.
        rport: u16,
        /// The transaction's TID.
        tid: u16,
        /// A Head.
        head: bool,
        /// The initiator does segmentation and re-assembly (its Invoke's GTR and TTR not both set, WAP-224 §8.2.2).
        sar: bool,
    },
    /// A connectionless WSP method (9200).
    WspCl {
        /// The client's address.
        remote: [u8; 4],
        /// The client's port.
        rport: u16,
        /// The transaction id octet.
        tid: u8,
        /// A Head.
        head: bool,
    },
    /// A DNS query: the latest for the name.
    Dns {
        /// The resolver's address.
        remote: [u8; 4],
        /// The resolver's port.
        rport: u16,
        /// The query as received.
        query: Vec<u8>,
    },
}

/// A request waiting for its answer.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Pending {
    /// Its id.
    pub id: u32,
    /// What it asks.
    pub ask: Ask,
    /// Who waits.
    pub waiter: Waiter,
    /// When it was asked, ticks.
    pub asked_at: u64,
    /// The page the phone asked for (the gateway's `ngfxe-page` parameter; 0 for the first).
    pub page: u16,
    /// The browser's `Accept`, for the content rules' profile.
    pub accept: Vec<u8>,
    /// Handed to the host. Not state: after a load every pending request goes to the host again.
    pub announced: bool,
}

/// The internet port's state (the section `net.inet`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Port {
    /// Whether the port is on ([`crate::Services::internet`]; a build fact, not state).
    pub(crate) on: bool,
    /// The requests waiting, oldest first.
    pub pending: Vec<Pending>,
    /// The next id (from 1).
    pub next_id: u32,
    /// Names resolved, oldest first: whether each exists.
    pub cache: Vec<dns::Kept<bool>>,
    /// Hosts that moved the phone's `http://` to `https://` (lower case, oldest first), asked over `https://` from then
    /// on, like HSTS, so their secure cookies go along. With the content as served, those that moved it to another
    /// address of theirs.
    pub secure: Vec<Vec<u8>>,
    /// Requests made.
    pub n_asked: u32,
    /// Pages delivered.
    pub n_pages: u32,
    /// Failures answered (the host's and the gateway's).
    pub n_failed: u32,
    /// Failures that were the gateway's timeout.
    pub n_timeouts: u32,
    /// Answers dropped: no request with their id waits, or its connection has gone.
    pub n_late: u32,
    /// Requests refused at once for lack of room (503, or a DNS server failure).
    pub n_busy: u32,
    /// Octets of internet pages received.
    pub n_octets: u64,
}

/// Octets as text (a URL, a header); octets that are not UTF-8 become U+FFFD.
fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The host of URL `u`, lower case (`None`: not an absolute URL).
fn host_of(u: &[u8]) -> Option<Vec<u8>> {
    let h = url::parse(core::str::from_utf8(u).ok()?)?.host();
    (!h.is_empty()).then(|| h.to_ascii_lowercase().into_bytes())
}

/// The content rules' answer as a gateway response.
pub(crate) fn resp_of(a: ngfxe_transcode::Answer) -> gate::Resp {
    gate::Resp {
        status: a.status,
        content_type: a.content_type,
        headers: a.headers,
        body: a.body,
        what: a.what,
        in_pieces: false,
    }
}

/// The gateway's page for a failure `why` (the host's message `detail`) fetching `url`, for a browser of profile `p`.
pub(crate) fn failure_page(p: &Profile, why: Failure, detail: &[u8], url: &str) -> gate::Resp {
    let (mut status, title, what) = page(why);
    // for a browser as the content rules answer one: it would show its own words for an error's status, not these
    if why == Failure::TooLarge && !p.is_app() {
        status = 200;
    }
    let detail = text(&detail[..detail.len().min(200)]);
    let mut lines = alloc::vec![what];
    if !detail.is_empty() {
        lines.push(detail.as_str());
    }
    let mut r = resp_of(notice(p, status, title, &lines, Some(url)));
    r.what = String::from(why.name());
    r
}

impl Port {
    /// The id of a new request.
    fn id(&mut self) -> u32 {
        let id = self.next_id.max(1);
        self.next_id = id.wrapping_add(1).max(1);
        id
    }

    /// A kept resolution of `name` at `now`.
    fn cached(&self, name: &[u8], now: u64) -> Option<bool> {
        dns::kept(&self.cache, name, now)
    }

    /// Keeps whether `name` exists until `until` ([`CACHE_MAX`] names at most).
    fn keep(&mut self, name: &[u8], found: bool, until: u64) {
        dns::keep(&mut self.cache, name, found, until, CACHE_MAX);
    }

    /// `url` as the gateway asks it: over `https://` when its host is in [`Port::secure`].
    fn upgraded(&self, url: &str) -> String {
        let b = url.as_bytes();
        if b.len() > 7 && b[..7].eq_ignore_ascii_case(b"http://") && self.moved(b) {
            let mut u = String::from("https://");
            u.push_str(&url[7..]);
            return u;
        }
        String::from(url)
    }

    /// Whether `url`'s host is in [`Port::secure`].
    fn moved(&self, url: &[u8]) -> bool {
        host_of(url).is_some_and(|h| self.secure.contains(&h))
    }

    /// Adds `asked`'s host to [`Port::secure`] when the phone asked over `http://` and the page came from `at`, the
    /// same host over `https://`.
    fn learn(&mut self, asked: &[u8], at: &[u8]) {
        let secure = at.len() > 8 && at[..8].eq_ignore_ascii_case(b"https://");
        let plain = asked.len() > 7 && asked[..7].eq_ignore_ascii_case(b"http://");
        let (Some(a), Some(b)) = (host_of(asked), host_of(at)) else {
            return;
        };
        if secure && plain && a == b && a.len() <= NAME_MAX && !self.secure.contains(&a) {
            if self.secure.len() >= CACHE_MAX {
                self.secure.remove(0);
            }
            self.secure.push(a);
        }
    }

    /// The earliest tick a request's wait runs out.
    #[must_use]
    pub fn next_due(&self, ticks_ms: u64) -> Option<u64> {
        self.pending.iter().map(|p| p.asked_at + WAIT_MS * ticks_ms).min()
    }
}

#[cfg(test)]
mod tests {
    use super::answers::same_resource;
    use super::requests::cookie_header;
    use super::*;

    #[test]
    fn resources_compare_but_for_the_scheme() {
        assert!(same_resource(b"http://a.test", b"https://A.test/"));
        assert!(same_resource(b"http://a.test:80/x?y", b"https://a.test:443/x?y"));
        assert!(!same_resource(b"http://a.test/", b"https://a.test/en/"));
    }

    #[test]
    fn a_site_that_moved_to_https_is_asked_so() {
        let mut p = Port::default();
        p.learn(b"http://A.test/x", b"https://a.test/x");
        p.learn(b"http://b.test/", b"https://c.test/"); // another site: not learned
        assert_eq!(p.secure, alloc::vec![b"a.test".to_vec()]);
        assert_eq!(p.upgraded("http://a.test/y?z"), "https://a.test/y?z");
        assert_eq!(p.upgraded("http://b.test/"), "http://b.test/");
    }

    #[test]
    fn a_long_cookie_header_is_cut_between_cookies() {
        let mut c = String::new();
        for k in 0..400 {
            if k > 0 {
                c.push_str("; ");
            }
            c.push_str(&alloc::format!("n{k}=0123456789"));
        }
        let h = cookie_header(&c);
        assert!(h.len() <= HEADER_MAX && h.ends_with(b"0123456789"), "{}", h.len());
        assert_eq!(cookie_header("a=1; b=2"), b"a=1; b=2");
    }
}
