// SPDX-License-Identifier: MPL-2.0

//! What is logged: one line for each API request that names a site or is refused at the limits. It holds the time,
//! the environment, the client as an HMAC of its address under a key made in memory each day (a day's lines can be told
//! apart by client, never traced back to an address or joined across days), the method, the site's host only, the
//! outcome, the octets and the time taken. Never a path, a query, a header, a cookie or a body. Docker hands standard
//! output to the server's journal, kept seven days. Under Kubernetes (the kubelet rotates standard output by size, not
//! age) the lines go to a file a day in `NGFXE_GW_LOG_DIR` (an `emptyDir`), each kept seven days
//! ([`crate::days::Days`]) and read on the admin port (`/log/<day>`); standard output keeps only the start line and the
//! errors.
//!
//! ```text
//! 2026-10-24T12:34:56Z env=prod client=3f2a9c1b0d4e5f67 method=GET host=wap.example outcome=200 bytes=1234 ms=321
//! ```
//!
//! The relay: one line a link with the time, the environment, the client's hash, TCP or UDP, the far address and port,
//! how it ended, the octet counts each way and the time taken; never the octets themselves ([`Log::link`]).
//!
//! ```text
//! 2026-10-26T12:34:56Z env=prod client=3f2a9c1b0d4e5f67 relay=tcp far=1.2.3.4:7000 end=closed up=13 down=13 ms=842
//! ```
//!
//! An event (a client noted in the abuse store, a development build's diagnostics): the time, then a JSON object
//! ([`Log::event`], [`Log::object`]).
//!
//! ```text
//! 2026-10-26T12:34:56Z {"client":"3f2a9c1b0d4e5f67","env":"prod","event":"abuse","limit":"rate","time":"2026-10-26T12:34:56Z"}
//! ```

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use ngfxe_digest::{Hex, hmac_sha256};
use ngfxe_host::clock::Utc;
use ngfxe_host_fetch::{NetAsk, NetFailure, NetMethod, NetOutcome, NetRequest, host_of};

use crate::limits::DAY_MS;

/// Where the lines go (standard output; a test's list).
pub trait Sink: Send + Sync {
    /// One line, without its end.
    fn line(&self, line: &str);
}

impl<S: Sink + ?Sized> Sink for std::sync::Arc<S> {
    fn line(&self, line: &str) {
        (**self).line(line);
    }
}

/// Standard output.
#[derive(Debug, Default)]
pub struct Stdout;

impl Sink for Stdout {
    #[allow(clippy::print_stdout)]
    fn line(&self, line: &str) {
        println!("{line}");
    }
}

/// The lines, kept (tests).
#[derive(Debug, Default)]
pub struct Kept(pub Mutex<Vec<String>>);

impl Sink for Kept {
    fn line(&self, line: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line.to_owned());
    }
}

/// The log: its sink, the day's key, and the refusals counted this minute.
pub(crate) struct Log {
    env: &'static str,
    sink: Box<dyn Sink>,
    key: Mutex<(u64, [u8; 32])>,
    /// Today's hashes and their clients' keys, in memory only, at most [`SEEN_MAX`], so the operator's `GET /block-id`
    /// can block a log line's client by its hash. Today only: they go with the day's key at midnight.
    seen: Mutex<(u64, BTreeMap<String, String>)>,
    /// A client's (its hash's) refusals of one kind this minute ([`Log::refused`]).
    tallies: Mutex<BTreeMap<(String, String), Tally>>,
}

/// A client's refusals of one kind in one minute after the first, which was written at once.
#[derive(Clone, Copy, Debug)]
struct Tally {
    minute: u64,
    more: u64,
}

/// Clients and kinds counted at once at most \[S\]: past them, a new one's refusals are counted under `client=*`.
pub(crate) const TALLIES_MAX: usize = 4096;

/// A minute, ms.
const MINUTE_MS: u64 = 60_000;

/// Today's clients whose hashes are kept for the operator's `GET /block-id` at most \[S\].
pub(crate) const SEEN_MAX: usize = 65_536;

impl std::fmt::Debug for Log {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Log").field("env", &self.env).finish_non_exhaustive()
    }
}

/// A fresh key from the system's randomness, all zeros if it has none. For the day's key, the hashes are then joinable
/// across days but still never reversible to an address; for the block ids without a block key, ids last until a
/// restart.
pub(crate) fn fresh_key() -> [u8; 32] {
    let mut k = [0u8; 32];
    let _ = getrandom::fill(&mut k);
    k
}

/// What one line says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line<'a> {
    /// The method (`GET`, `HEAD`, `POST`, `RESOLVE`), or `-` for a refusal before decoding.
    pub method: &'a str,
    /// The site's host, or `-`.
    pub host: String,
    /// The outcome: a status, a failure's kind, or `refused-<kind>`.
    pub outcome: String,
    /// The page's octets.
    pub bytes: u64,
    /// The time taken, ms.
    pub ms: u64,
}

impl Log {
    /// A log of `env` to `sink`.
    #[must_use]
    pub(crate) fn new(env: &'static str, sink: Box<dyn Sink>) -> Log {
        Log {
            env,
            sink,
            key: Mutex::new((u64::MAX, [0; 32])),
            seen: Mutex::new((u64::MAX, BTreeMap::new())),
            tallies: Mutex::new(BTreeMap::new()),
        }
    }

    /// The client's hash today (`now`, ms): 16 hexadecimal digits of its HMAC under the day's key.
    #[must_use]
    pub(crate) fn client(&self, client: &str, now: u64) -> String {
        let mut k = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        let day = now / DAY_MS;
        if k.0 != day {
            *k = (day, fresh_key());
        }
        let hash = Hex(&hmac_sha256(&k.1, client.as_bytes())[..8]).to_string();
        drop(k);
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.0 != day {
            *seen = (day, BTreeMap::new());
        }
        if seen.1.len() < SEEN_MAX && !seen.1.contains_key(&hash) {
            seen.1.insert(hash.clone(), client.to_owned());
        }
        hash
    }

    /// The key of the client whose hash today (`now`, ms) is `hash`, if one was seen today.
    #[must_use]
    pub(crate) fn who(&self, hash: &str, now: u64) -> Option<String> {
        let seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        (seen.0 == now / DAY_MS).then(|| seen.1.get(hash).cloned()).flatten()
    }

    /// An event at `now` (ms) for the shipped log's alerts: one line, the time, then a JSON object of the time, the
    /// environment, the event's name and `fields` (strings: a client's hash, a limit's kind; never an address).
    pub(crate) fn event(&self, now: u64, event: &str, fields: &[(&str, &str)]) {
        let mut o = serde_json::Map::new();
        for (k, v) in fields {
            o.insert((*k).to_owned(), (*v).into());
        }
        self.json(now, event, o);
    }

    /// An event at `now` (ms) with any JSON fields (a development build's diagnostics, [`crate::diag`]); the caller
    /// keeps out a client's address or hash.
    pub(crate) fn object(&self, now: u64, event: &str, fields: serde_json::Map<String, serde_json::Value>) {
        self.json(now, event, fields);
    }

    /// The time, then the object: `fields` with the time, the environment and the event's name written over theirs.
    /// [`crate::days::Days`] files a line by its first ten characters.
    fn json(&self, now: u64, event: &str, mut fields: serde_json::Map<String, serde_json::Value>) {
        let time = Utc(now / 1000).to_string();
        fields.insert(String::from("time"), time.clone().into());
        fields.insert(String::from("env"), self.env.into());
        fields.insert(String::from("event"), event.into());
        self.sink.line(&format!("{time} {}", serde_json::Value::Object(fields)));
    }

    /// Writes one line at `now` (ms) for `client`.
    pub(crate) fn write(&self, now: u64, client: &str, l: &Line<'_>) {
        let hash = self.client(client, now);
        self.emit(now, &hash, l, "");
    }

    /// One line for the client whose hash (or `*`) is `who`, with `more` after its fields (` count=N`, or nothing).
    fn emit(&self, now: u64, who: &str, l: &Line<'_>, more: &str) {
        let line = format!(
            "{} env={} client={who} method={} host={} outcome={} bytes={} ms={}{more}",
            Utc(now / 1000),
            self.env,
            l.method,
            l.host,
            l.outcome,
            l.bytes,
            l.ms
        );
        self.sink.line(&line);
    }

    /// A request of `client` refused (`outcome`: `refused-<kind>`) at `now` (ms), after `ms`. The log's flood guard: a
    /// client's first refusal of a kind in a minute is a line at once; the rest of that minute are counted and written
    /// as one line, `count=N`, when the minute is over ([`Log::flush`]). A flood of refusals is two lines per client
    /// per minute, never one per request, so the folder's bound and the pod's volume hold.
    pub(crate) fn refused(&self, now: u64, client: &str, outcome: &str, ms: u64) {
        let minute = now / MINUTE_MS;
        let hash = self.client(client, now);
        let mut ended = None;
        let who = {
            let mut t = self.tallies.lock().unwrap_or_else(PoisonError::into_inner);
            let mine = (hash, outcome.to_owned());
            let key = if t.len() >= TALLIES_MAX && !t.contains_key(&mine) {
                (String::from("*"), outcome.to_owned())
            } else {
                mine
            };
            match t.get_mut(&key) {
                Some(x) if x.minute == minute => {
                    x.more += 1;
                    return;
                }
                Some(x) => {
                    // an earlier minute's count, written now; this minute begins
                    ended = (x.more > 0).then_some(x.more);
                    *x = Tally { minute, more: 0 };
                }
                None => {
                    t.insert(key.clone(), Tally { minute, more: 0 });
                }
            }
            key.0
        };
        let line = |ms| Line {
            method: "-",
            host: String::from("-"),
            outcome: outcome.to_owned(),
            bytes: 0,
            ms,
        };
        if let Some(n) = ended {
            self.emit(now, &who, &line(0), &format!(" count={n}"));
        }
        self.emit(now, &who, &line(ms), "");
    }

    /// Writes the counts of the minutes over at `now` (ms) and forgets them ([`Log::refused`]); the server calls it
    /// every few seconds.
    pub(crate) fn flush(&self, now: u64) {
        let minute = now / MINUTE_MS;
        let over: Vec<(String, String, u64)> = {
            let mut t = self.tallies.lock().unwrap_or_else(PoisonError::into_inner);
            let old: Vec<(String, String)> = t
                .iter()
                .filter(|(_, x)| x.minute < minute)
                .map(|(k, _)| k.clone())
                .collect();
            old.into_iter()
                .filter_map(|k| {
                    let x = t.remove(&k)?;
                    (x.more > 0).then_some((k.0, k.1, x.more))
                })
                .collect()
        };
        for (who, outcome, n) in over {
            let l = Line {
                method: "-",
                host: String::from("-"),
                outcome,
                bytes: 0,
                ms: 0,
            };
            self.emit(now, &who, &l, &format!(" count={n}"));
        }
    }
}

/// What one relay link's line says ([`Log::link`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LinkLine {
    /// A UDP flow, else a TCP link.
    pub udp: bool,
    /// The far address and port the phone asked for.
    pub far: ([u8; 4], u16),
    /// How it ended: `closed`, a failure's kind (`refused`, `timeout`, `blocked`, `limit`, …), or `gone` (its socket
    /// closed).
    pub end: &'static str,
    /// The phone's octets.
    pub up: u64,
    /// The far end's octets.
    pub down: u64,
    /// UDP: the phone's datagrams dropped (past a flow's rate or size).
    pub dropped: u64,
    /// The time from its opening, ms.
    pub ms: u64,
}

impl Log {
    /// Writes one relay link's line at `now` (ms) for `client`.
    pub(crate) fn link(&self, now: u64, client: &str, l: &LinkLine) {
        let [a, b, c, e] = l.far.0;
        let dropped = if l.dropped > 0 {
            format!(" dropped={}", l.dropped)
        } else {
            String::new()
        };
        let line = format!(
            "{} env={} client={} relay={} far={a}.{b}.{c}.{e}:{} end={} up={} down={}{dropped} ms={}",
            Utc(now / 1000),
            self.env,
            self.client(client, now),
            if l.udp { "udp" } else { "tcp" },
            l.far.1,
            l.end,
            l.up,
            l.down,
            l.ms
        );
        self.sink.line(&line);
    }
}

/// A request's method and host for the log (the host alone: never its path or query).
#[must_use]
pub(crate) fn method_and_host(r: &NetRequest) -> (&'static str, String) {
    match &r.ask {
        NetAsk::Resolve { name } => ("RESOLVE", clean(name)),
        // a name's address, for the relay (the host alone again)
        NetAsk::Lookup { name } => ("LOOKUP", clean(name)),
        NetAsk::Fetch { method, url, .. } => {
            let m = match method {
                NetMethod::Get => "GET",
                NetMethod::Head => "HEAD",
                NetMethod::Post => "POST",
            };
            (m, clean(host_of(url)))
        }
    }
}

/// A host as one token of the line: lower case, nothing but a name's characters (and a port's colon).
fn clean(host: &str) -> String {
    let h: String = host
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']' | '_'))
        .take(255)
        .collect();
    if h.is_empty() { String::from("-") } else { h }
}

/// An answer's outcome for the log: the status, or the failure's kind.
#[must_use]
pub(crate) fn outcome(o: &NetOutcome) -> (String, u64) {
    match o {
        NetOutcome::Page { status, body, .. } => (status.to_string(), body.len() as u64),
        NetOutcome::Resolved => (String::from("resolved"), 0),
        // the address itself is not logged
        NetOutcome::Address { .. } => (String::from("address"), 0),
        NetOutcome::Failed { why, .. } => (String::from(failure_kind(*why)), 0),
    }
}

/// A failure's kind, one word.
#[must_use]
pub(crate) fn failure_kind(why: NetFailure) -> &'static str {
    match why {
        NetFailure::NoSuchName => "no-such-name",
        NetFailure::Refused => "refused",
        NetFailure::Timeout => "timeout",
        NetFailure::TooLarge => "too-large",
        NetFailure::Redirects => "redirects",
        NetFailure::Blocked => "blocked",
        NetFailure::Tls => "tls",
        NetFailure::Busy => "busy",
        NetFailure::Off => "off",
        NetFailure::Other => "other",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flood of refusals: a client's first of a kind in a minute is a line, the rest one counted line when the minute
    /// is over; each kind, client and minute is counted apart.
    #[test]
    fn refusals_are_counted_a_minute_not_written_each() {
        let kept = std::sync::Arc::new(Kept::default());
        let log = Log::new("prod", Box::new(std::sync::Arc::clone(&kept)));
        let t0 = 1_761_309_240_000; // 2025-10-24T12:34:00Z, a minute's start
        for k in 0..500 {
            log.refused(t0 + k, "198.51.100.7", "refused-rate", 1);
        }
        log.refused(t0 + 10, "198.51.100.7", "refused-gate", 1);
        log.refused(t0 + 20, "198.51.100.8", "refused-rate", 1);
        log.flush(t0 + 59_000); // the minute not over: nothing more
        let lines = |kept: &Kept| kept.0.lock().unwrap().clone();
        assert_eq!(lines(&kept).len(), 3, "{:#?}", lines(&kept));
        log.flush(t0 + 60_000);
        let all = lines(&kept);
        assert_eq!(all.len(), 4, "{all:#?}");
        assert!(
            all[3].ends_with("outcome=refused-rate bytes=0 ms=0 count=499"),
            "{}",
            all[3]
        );
        assert!(!all.iter().any(|l| l.contains("198.51.100")), "no address");
        // the next minute begins again with a line; its count is written by the refusal that ends it too
        log.refused(t0 + 61_000, "198.51.100.7", "refused-rate", 1);
        log.refused(t0 + 61_001, "198.51.100.7", "refused-rate", 1);
        log.refused(t0 + 125_000, "198.51.100.7", "refused-rate", 1);
        let all = lines(&kept);
        assert_eq!(all.len(), 7, "{all:#?}");
        assert!(all[5].ends_with("count=1"), "{}", all[5]);
    }

    #[test]
    fn a_line_names_the_host_alone_and_hashes_the_client() {
        let kept = std::sync::Arc::new(Kept::default());
        let log = Log::new("prod", Box::new(std::sync::Arc::clone(&kept)));
        let r = NetRequest {
            id: 1,
            ask: NetAsk::Fetch {
                method: NetMethod::Get,
                url: String::from("http://User:pw@WAP.Example:8080/secret/path?q=token#f"),
                headers: Vec::new(),
                body: Vec::new(),
            },
        };
        let (method, host) = method_and_host(&r);
        let now = 1_761_309_296_000; // 2025-10-24T12:34:56Z
        log.write(
            now,
            "198.51.100.7",
            &Line {
                method,
                host,
                outcome: String::from("200"),
                bytes: 1234,
                ms: 321,
            },
        );
        let line = kept.0.lock().unwrap()[0].clone();
        assert!(line.starts_with("2025-10-24T12:34:56Z env=prod client="), "{line}");
        assert!(
            line.ends_with(" method=GET host=wap.example:8080 outcome=200 bytes=1234 ms=321"),
            "{line}"
        );
        for never in ["secret", "path", "token", "pw", "198.51.100.7"] {
            assert!(!line.contains(never), "{never} in {line}");
        }
        assert_eq!(log.client("198.51.100.7", now), log.client("198.51.100.7", now + 1000));
        assert_ne!(log.client("198.51.100.7", now), log.client("198.51.100.8", now));
        assert_ne!(
            log.client("198.51.100.7", now),
            log.client("198.51.100.7", now + DAY_MS),
            "a new key each day"
        );
        assert_eq!(clean("a b;c=d"), "abcd", "a host is one token");
    }
}
