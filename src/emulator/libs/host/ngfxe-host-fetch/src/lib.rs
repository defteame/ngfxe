// SPDX-License-Identifier: MPL-2.0

//! The internet port's host side: pages fetched over modern TLS for the emulated gateway, the hosted policy, and the
//! relay. It answers the gateway's requests (the session's `Event::InternetRequest`, [`NetRequest`]: fetch a page,
//! resolve a name) with a [`NetAnswer`], which the frontend returns as `Command::InternetAnswer`, and the relay's asks
//! (`Event::RelayAsk`) through [`relay`]. The machine never touches the network
//! (`docs/architecture/overview.md#host-boundary`); this crate does, for `ngfxe run` and the desktop app's core. The
//! web build reaches `ngfxe-gateway`, whose client sends a fetch's hops by [`plan`] under the hosted policy
//! ([`Hosted`]).
//!
//! [`Fetcher`] (native) speaks HTTP over rustls with the platform's roots (the phone's own TLS is not involved).
//! Redirects are followed up to [`Limits::redirects`], and the answer names the final URL. Trying `https://` first
//! ([`Limits::https_first`]) is off by default, since a site may serve other content on each scheme. Body and time are
//! bounded ([`Limits::body`], [`Limits::time`]). It sends the gateway's headers, with no content coding and no proxy.
//! The gateway's `Cookie` goes to the asked host only, and never over plain `http` when the asked URL was `https`; up
//! to 16 `Set-Cookie` values of at most 4 KiB come back for the jar, and the fetcher keeps none. It has no guard: it
//! reaches what this computer's browser reaches.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub use ngfxe_emu_proto::payload::{NetAnswer, NetAsk, NetFailed, NetFailure, NetMethod, NetOutcome, NetRequest};

pub mod echo;
mod guard;
#[cfg(not(target_arch = "wasm32"))]
pub use guard::Cached;
pub use guard::{Guard, HOSTED_PORTS, Hosted, Lookup, dotted_v4, host_of, hosted_sendable, is_literal, literal};

#[cfg(not(target_arch = "wasm32"))]
mod fetcher;
#[cfg(not(target_arch = "wasm32"))]
pub mod plan;
#[cfg(not(target_arch = "wasm32"))]
pub use fetcher::Fetcher;
#[cfg(not(target_arch = "wasm32"))]
pub mod relay;

/// The address the canned internet gives the relay for every name it holds (and every `*.relay.test`): public, so the
/// relay's rules let it through, and never reached, since the canned relay answers in its place.
pub const CANNED_ADDR: [u8; 4] = [1, 2, 3, 4];

/// The host's bounds on a fetch.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Limits {
    /// The longest body read, octets (past it: [`NetFailure::TooLarge`]).
    pub body: u64,
    /// The longest whole fetch, redirects included (past it: [`NetFailure::Timeout`]).
    pub time: Duration,
    /// The longest wait to connect, TLS included (shorter on the `https://` try of an `http://` URL).
    pub connect: Duration,
    /// The most redirects followed (past them: [`NetFailure::Redirects`]).
    pub redirects: u8,
    /// Try an `http://` URL on port 80 as `https://` first, falling back to the URL as asked when the site offers no
    /// TLS or redirects back. Off in [`LIMITS`]: a site's own redirect to `https://` is followed anyway, and a site may
    /// serve other content on each scheme (`wap.winwap.com` serves a WML deck of 960 octets over `http://` and an HTML
    /// page of 10,589 octets over `https://`) \[C: 2026-09-30\].
    pub https_first: bool,
}

/// The bounds \[S\]: a body of half a mebibyte (`ngfxe_emu_proto::internet::PAGE_MAX`, also the bound of the machine's
/// gateway, which from larger pages and pictures makes the phone's browser a page of at most 10,000 octets and other
/// bodies of at most 256 KiB, `ngfxe-transcode`'s bounds; for a Symbian phone, told by its `User-Agent`, both are 4 MiB,
/// `ngfxe_emu_proto::internet::file_max`), 20 s in all (the gateway waits 45 s of guest time, `inet::WAIT_MS`), 8 s to
/// connect, 5 redirects, no `https://` try ([`Limits::https_first`]).
pub const LIMITS: Limits = Limits {
    body: ngfxe_emu_proto::internet::PAGE_MAX as u64,
    time: Duration::from_secs(20),
    connect: Duration::from_secs(8),
    redirects: 5,
    https_first: false,
};

/// What answers the gateway's requests: the network ([`Fetcher`]) or a canned internet ([`Canned`]).
pub trait Internet: Send + Sync {
    /// The answer to `r` (blocking: [`Port`] runs it on its threads).
    fn answer(&self, r: &NetRequest) -> NetAnswer;
}

/// A failed answer.
#[must_use]
pub fn failed(id: u32, why: NetFailure, detail: impl Into<String>) -> NetAnswer {
    NetAnswer {
        id,
        outcome: NetOutcome::Failed {
            why,
            detail: detail.into(),
        },
    }
}

/// `url`'s scheme, lower case, and the rest after `://`.
fn split_scheme(url: &str) -> Option<(String, &str)> {
    let (s, rest) = url.split_once("://")?;
    Some((s.to_ascii_lowercase(), rest))
}

/// `reference` resolved against `base` (RFC 3986 §5.2's common forms: absolute, network-path, absolute-path,
/// relative-path, a query or a fragment alone), for the plan's redirects.
///
/// The phone's own links go through `ngfxe-transcode`'s `url::resolve` on the guest side, a layer this one may not
/// use. The two differ on purpose: this one takes a `Location` as the site gave it, keeping a fragment, the
/// authority's case, another scheme and an absolute path's dot segments.
#[must_use]
pub fn resolve(base: &str, reference: &str) -> String {
    let r = reference.trim();
    if let Some((scheme, _)) = split_scheme(r)
        && scheme
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'+' || c == b'-' || c == b'.')
    {
        return r.to_owned();
    }
    let Some((scheme, rest)) = split_scheme(base) else {
        return r.to_owned();
    };
    let (authority, path) = match rest.find('/') {
        Some(k) => (&rest[..k], &rest[k..]),
        None => (rest, "/"),
    };
    if let Some(net) = r.strip_prefix("//") {
        return format!("{scheme}://{net}");
    }
    if r.starts_with('/') {
        return format!("{scheme}://{authority}{r}");
    }
    let path_only = path.split(['?', '#']).next().unwrap_or("/");
    if r.starts_with('?') {
        return format!("{scheme}://{authority}{path_only}{r}");
    }
    if r.starts_with('#') || r.is_empty() {
        return format!("{scheme}://{authority}{}", path.split('#').next().unwrap_or("/"));
    }
    let dir = &path_only[..path_only.rfind('/').map_or(0, |k| k + 1)];
    let mut segs: Vec<&str> = Vec::new();
    let joined = format!("{dir}{r}");
    let (jpath, tail) = match joined.find(['?', '#']) {
        Some(k) => (&joined[..k], &joined[k..]),
        None => (&joined[..], ""),
    };
    for seg in jpath.split('/').skip(1) {
        match seg {
            "." => {}
            ".." => {
                segs.pop();
            }
            s => segs.push(s),
        }
    }
    let last_dot = jpath.ends_with("/.") || jpath.ends_with("/..");
    let mut out = format!("{scheme}://{authority}/{}", segs.join("/"));
    if last_dot && !out.ends_with('/') {
        out.push('/');
    }
    out.push_str(tail);
    out
}

/// A canned internet: pages by URL (without scheme, query or fragment), no network. A name resolves when a page of its
/// host is there, and every `*.relay.test` name, whose pages are [`echo`]'s web server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Canned {
    /// `host/path` → (status, content type, body).
    pages: BTreeMap<String, (u16, String, Vec<u8>)>,
}

/// A URL's canned page key: its host (lower case, no port, an IPv6 address in its brackets) and path (`/` when empty,
/// `index` added when it ends in `/`).
fn canned_key(url: &str) -> Option<String> {
    let a = ngfxe_host::url::Authority::of(url);
    a.scheme?;
    let path = match a.rest.split(['?', '#']).next() {
        Some(p) if !p.is_empty() => p,
        _ => "/",
    };
    let hp = a.host_port;
    let host = match hp.find(']') {
        Some(end) if hp.starts_with('[') => &hp[..=end],
        _ => hp.split(':').next().unwrap_or(hp),
    }
    .to_ascii_lowercase();
    let path = if path.ends_with('/') {
        format!("{path}index")
    } else {
        path.to_owned()
    };
    Some(format!("{host}{path}"))
}

/// The content type a canned file's extension names: a Java app's descriptor and archive as a site serves them (MIDP
/// 2.0's OTA types), a tone's, a film's and a protected message's (OMA DRM 1.0) as a phone takes them for its Gallery.
#[must_use]
pub fn content_type_of(name: &str) -> &'static str {
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
    match ext.as_str() {
        "wml" => "text/vnd.wap.wml",
        "wmlc" => "application/vnd.wap.wmlc",
        "xhtml" => "application/vnd.wap.xhtml+xml",
        "html" | "htm" => "text/html",
        "txt" => "text/plain",
        "vcf" => "text/x-vcard",
        "vcs" => "text/x-vcalendar",
        "nth" => "application/vnd.nok-s40theme",
        "sis" => "application/vnd.symbian.install",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "wbmp" => "image/vnd.wap.wbmp",
        "jad" => "text/vnd.sun.j2me.app-descriptor",
        "jar" => "application/java-archive",
        "mid" => "audio/midi",
        "amr" => "audio/amr",
        "3gp" => "video/3gpp",
        "dm" => "application/vnd.oma.drm.message",
        _ => "application/octet-stream",
    }
}

impl Canned {
    /// An empty internet.
    #[must_use]
    pub fn new() -> Canned {
        Canned::default()
    }

    /// With a page at `url`, keyed by host and path (a URL ending in `/` is its `index`).
    #[must_use]
    pub fn page(mut self, url: &str, content_type: &str, body: &[u8]) -> Canned {
        if let Some(k) = canned_key(url) {
            self.pages.insert(k, (200, content_type.to_owned(), body.to_vec()));
        }
        self
    }

    /// The pages of a folder `DIR/<host>/<path>`: a directory's page is its `index.<ext>` (the first in name order),
    /// the content type comes from the extension ([`content_type_of`]), and a linked folder inside is not followed.
    /// Native only.
    ///
    /// # Errors
    ///
    /// The folder cannot be read.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn from_dir(dir: &std::path::Path) -> std::io::Result<Canned> {
        fn walk(c: &mut Canned, root: &std::path::Path, d: &std::path::Path) -> std::io::Result<()> {
            let mut entries: Vec<_> = std::fs::read_dir(d)?
                .flatten()
                .map(|e| (e.path(), e.file_type()))
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (p, kind) in entries {
                let kind = kind?;
                if kind.is_dir() {
                    walk(c, root, &p)?;
                    continue;
                }
                if kind.is_symlink() && !p.is_file() {
                    continue;
                }
                let rel = p.strip_prefix(root).unwrap_or(&p);
                let parts: Vec<String> = rel.iter().map(|s| s.to_string_lossy().into_owned()).collect();
                let Some(file) = parts.last() else { continue };
                let ct = content_type_of(file);
                let stem = file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s);
                let mut key = parts[..parts.len() - 1].join("/").to_ascii_lowercase();
                if parts.len() == 1 {
                    continue; // a file beside the hosts' folders
                }
                key.push('/');
                key.push_str(if stem == "index" { "index" } else { file });
                let body = std::fs::read(&p)?;
                c.pages.entry(key).or_insert((200, ct.to_owned(), body));
            }
            Ok(())
        }
        let mut c = Canned::new();
        walk(&mut c, dir, dir)?;
        Ok(c)
    }

    /// The pages it holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// Whether it holds none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
}

impl Internet for Canned {
    fn answer(&self, r: &NetRequest) -> NetAnswer {
        match &r.ask {
            NetAsk::Resolve { name } => {
                let host = name.trim_end_matches('.').to_ascii_lowercase();
                let prefix = format!("{host}/");
                if self.pages.keys().any(|k| k.starts_with(&prefix)) || echo::is_echo(&host) {
                    NetAnswer {
                        id: r.id,
                        outcome: NetOutcome::Resolved,
                    }
                } else {
                    failed(
                        r.id,
                        NetFailure::NoSuchName,
                        format!("{host}: not in the canned internet"),
                    )
                }
            }
            // the relay's lookup: every name held is at `CANNED_ADDR`
            NetAsk::Lookup { name } => {
                let host = name.trim_end_matches('.').to_ascii_lowercase();
                let prefix = format!("{host}/");
                if self.pages.keys().any(|k| k.starts_with(&prefix)) || echo::is_echo(&host) {
                    NetAnswer {
                        id: r.id,
                        outcome: NetOutcome::Address { addr: CANNED_ADDR },
                    }
                } else {
                    failed(
                        r.id,
                        NetFailure::NoSuchName,
                        format!("{host}: not in the canned internet"),
                    )
                }
            }
            NetAsk::Fetch { method, url, body, .. } => {
                let Some(key) = canned_key(url) else {
                    return failed(r.id, NetFailure::Blocked, format!("{url}: not an http(s) URL"));
                };
                let host = key.split('/').next().unwrap_or_default().to_owned();
                match self.pages.get(&key) {
                    Some((status, ct, body)) => NetAnswer {
                        id: r.id,
                        outcome: NetOutcome::Page {
                            status: *status,
                            url: url.clone(),
                            content_type: ct.clone(),
                            body: body.clone(),
                            set_cookies: Vec::new(),
                        },
                    },
                    // the canned echo's web server: a GET's text, a POST's body back
                    None if echo::is_echo(&host) => {
                        let (status, body) = echo::page(*method, body);
                        NetAnswer {
                            id: r.id,
                            outcome: NetOutcome::Page {
                                status,
                                url: url.clone(),
                                content_type: String::from(echo::CONTENT_TYPE),
                                body,
                                set_cookies: Vec::new(),
                            },
                        }
                    }
                    None if self.pages.keys().any(|k| k.starts_with(&format!("{host}/"))) => NetAnswer {
                        id: r.id,
                        outcome: NetOutcome::Page {
                            status: 404,
                            url: url.clone(),
                            content_type: String::from("text/plain"),
                            body: b"Not in the canned internet.\n".to_vec(),
                            set_cookies: Vec::new(),
                        },
                    },
                    None => failed(
                        r.id,
                        NetFailure::NoSuchName,
                        format!("{host}: not in the canned internet"),
                    ),
                }
            }
        }
    }
}

/// A line for a host's log about an answer: the status, the type and the size, or the failure.
#[must_use]
pub fn describe(a: &NetAnswer) -> String {
    match &a.outcome {
        NetOutcome::Page {
            status,
            url,
            content_type,
            body,
            ..
        } => format!("{status} {content_type}, {} octets from {url}", body.len()),
        NetOutcome::Resolved => String::from("the name exists"),
        NetOutcome::Address { addr: [a, b, c, d] } => format!("the name's address: {a}.{b}.{c}.{d}"),
        NetOutcome::Failed { why, detail } => format!("failed ({why:?}): {detail}"),
    }
}

/// A pool of threads answering requests over an [`Internet`]: asked from the session's thread, drained between slices.
pub struct Port {
    ask: Option<Sender<NetRequest>>,
    answers: Receiver<NetAnswer>,
    outstanding: usize,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Port {
    /// A port of `threads` workers over `internet`.
    #[must_use]
    pub fn new(internet: Arc<dyn Internet>, threads: usize) -> Port {
        let (ask, jobs) = channel::<NetRequest>();
        let (done, answers) = channel::<NetAnswer>();
        let jobs = Arc::new(Mutex::new(jobs));
        let threads = (0..threads.max(1))
            .map(|k| {
                let (jobs, done, internet) = (Arc::clone(&jobs), done.clone(), Arc::clone(&internet));
                std::thread::Builder::new()
                    .name(format!("ngfxe-internet-{k}"))
                    .spawn(move || {
                        loop {
                            let job = match jobs.lock() {
                                Ok(rx) => rx.recv(),
                                Err(_) => return,
                            };
                            let Ok(r) = job else { return };
                            if done.send(internet.answer(&r)).is_err() {
                                return;
                            }
                        }
                    })
                    .ok()
            })
            .collect::<Vec<_>>()
            .into_iter()
            .flatten()
            .collect();
        Port {
            ask: Some(ask),
            answers,
            outstanding: 0,
            threads,
        }
    }

    /// The network: a [`Fetcher`] with [`LIMITS`] on four threads \[S\]. Native only.
    #[cfg(not(target_arch = "wasm32"))]
    #[must_use]
    pub fn network() -> Port {
        Port::new(Arc::new(Fetcher::new(LIMITS)), 4)
    }

    /// Asks `r`.
    pub fn ask(&mut self, r: NetRequest) {
        if let Some(tx) = &self.ask
            && tx.send(r).is_ok()
        {
            self.outstanding += 1;
        }
    }

    /// The answers that have come, oldest first.
    pub fn take(&mut self) -> Vec<NetAnswer> {
        let v: Vec<NetAnswer> = self.answers.try_iter().collect();
        self.outstanding -= v.len().min(self.outstanding);
        v
    }

    /// Every answer outstanding, waiting at most `limit` for them (a headless run's slice boundary), by their requests'
    /// ids: the order asked, whichever thread was done first.
    pub fn wait_all(&mut self, limit: Duration) -> Vec<NetAnswer> {
        let end = Instant::now() + limit;
        let mut v = Vec::new();
        while self.outstanding > 0 {
            let left = end.saturating_duration_since(Instant::now());
            match self.answers.recv_timeout(left) {
                Ok(a) => {
                    self.outstanding -= 1;
                    v.push(a);
                }
                Err(_) => break,
            }
        }
        v.sort_by_key(|a| a.id);
        v
    }

    /// Requests asked and still unanswered.
    #[must_use]
    pub fn outstanding(&self) -> usize {
        self.outstanding
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        // the workers end when the channel closes; a fetch under way is not waited for
        self.ask = None;
        for t in self.threads.drain(..) {
            drop(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_resolve() {
        let b = "https://a.test/x/y/z.wml?q=1#f";
        assert_eq!(resolve(b, "http://b.test/"), "http://b.test/");
        assert_eq!(resolve(b, "//c.test/p"), "https://c.test/p");
        assert_eq!(resolve(b, "/root"), "https://a.test/root");
        assert_eq!(resolve(b, "w.wml"), "https://a.test/x/y/w.wml");
        assert_eq!(resolve(b, "../up?k=v"), "https://a.test/x/up?k=v");
        assert_eq!(resolve(b, "./"), "https://a.test/x/y/");
        assert_eq!(resolve(b, "?r=2"), "https://a.test/x/y/z.wml?r=2");
        assert_eq!(resolve("http://a.test", "b"), "http://a.test/b");
    }

    #[test]
    fn a_canned_key_is_the_host_without_its_port_and_the_path() {
        assert_eq!(canned_key("http://[::1]:80/a").as_deref(), Some("[::1]/a"));
        assert_eq!(canned_key("http://[::1]/").as_deref(), Some("[::1]/index"));
        assert_eq!(canned_key("http://A.example:8080/").as_deref(), Some("a.example/index"));
        assert_eq!(
            canned_key("http://u@wap.test/b.txt?q#f").as_deref(),
            Some("wap.test/b.txt")
        );
        assert_eq!(canned_key("wap.test/"), None);
    }

    /// A canned file's type is its extension's; a Java app's two files are served as a site serves them.
    #[test]
    fn a_canned_files_type_is_its_extensions() {
        assert_eq!(content_type_of("index.WML"), "text/vnd.wap.wml");
        assert_eq!(content_type_of("clock.sis"), "application/vnd.symbian.install");
        assert_eq!(content_type_of("hello.jad"), "text/vnd.sun.j2me.app-descriptor");
        assert_eq!(content_type_of("hello.jar"), "application/java-archive");
        assert_eq!(content_type_of("tune.mid"), "audio/midi");
        assert_eq!(content_type_of("clip.3gp"), "video/3gpp");
        assert_eq!(content_type_of("kept.dm"), "application/vnd.oma.drm.message");
        assert_eq!(content_type_of("README"), "application/octet-stream");
    }

    #[test]
    fn the_canned_internet_answers_from_its_table() {
        let c = Canned::new()
            .page("http://wap.test/", "text/vnd.wap.wml", b"<wml/>")
            .page("http://wap.test/b.txt", "text/plain", b"b");
        let ask = |id, url: &str| NetRequest {
            id,
            ask: NetAsk::Fetch {
                method: NetMethod::Get,
                url: url.to_owned(),
                headers: Vec::new(),
                body: Vec::new(),
            },
        };
        let a = c.answer(&ask(1, "http://WAP.test:80/?x=1"));
        assert!(
            matches!(a.outcome, NetOutcome::Page { status: 200, ref content_type, .. } if content_type == "text/vnd.wap.wml")
        );
        assert!(matches!(
            c.answer(&ask(2, "https://wap.test/c")).outcome,
            NetOutcome::Page { status: 404, .. }
        ));
        assert!(matches!(
            c.answer(&ask(3, "http://nowhere.test/")).outcome,
            NetOutcome::Failed {
                why: NetFailure::NoSuchName,
                ..
            }
        ));
        let r = c.answer(&NetRequest {
            id: 4,
            ask: NetAsk::Resolve {
                name: String::from("wap.test."),
            },
        });
        assert_eq!(r.outcome, NetOutcome::Resolved);
        let mut p = Port::new(Arc::new(c), 2);
        p.ask(ask(5, "http://wap.test/b.txt"));
        let got = p.wait_all(Duration::from_secs(5));
        assert_eq!((got.len(), p.outstanding()), (1, 0));
        assert!(matches!(&got[0].outcome, NetOutcome::Page { body, .. } if body == b"b"));
    }

    /// Two requests of one slice are answered in the order asked, though the first takes longer.
    #[test]
    fn waited_answers_come_in_the_order_asked() {
        struct FirstIsSlow;
        impl Internet for FirstIsSlow {
            fn answer(&self, r: &NetRequest) -> NetAnswer {
                if r.id == 1 {
                    std::thread::sleep(Duration::from_millis(50));
                }
                failed(r.id, NetFailure::NoSuchName, "")
            }
        }
        let mut p = Port::new(Arc::new(FirstIsSlow), 2);
        for id in [1, 2] {
            p.ask(NetRequest {
                id,
                ask: NetAsk::Resolve { name: String::new() },
            });
        }
        let got: Vec<u32> = p.wait_all(Duration::from_secs(5)).iter().map(|a| a.id).collect();
        assert_eq!(got, [1, 2]);
    }

    /// A `*.relay.test` name exists, and its web server answers a GET with the echo's text and a POST with its body.
    #[test]
    fn the_canned_echos_web_server_answers_through_the_gateway() {
        let c = Canned::new();
        let fetch = |method, body: &[u8]| {
            c.answer(&NetRequest {
                id: 1,
                ask: NetAsk::Fetch {
                    method,
                    url: String::from("http://echo.relay.test/post"),
                    headers: Vec::new(),
                    body: body.to_vec(),
                },
            })
            .outcome
        };
        assert!(matches!(
            fetch(NetMethod::Get, b""),
            NetOutcome::Page { status: 200, ref content_type, ref body, .. }
                if content_type == "text/plain" && body == echo::GET_TEXT
        ));
        assert!(matches!(
            fetch(NetMethod::Post, b"ngfxe post"),
            NetOutcome::Page { status: 200, ref body, .. } if body == b"ngfxe post"
        ));
        let resolve = c.answer(&NetRequest {
            id: 2,
            ask: NetAsk::Resolve {
                name: String::from("echo.relay.test"),
            },
        });
        assert_eq!(resolve.outcome, NetOutcome::Resolved);
    }
}
