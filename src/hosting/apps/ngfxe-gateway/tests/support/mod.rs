// SPDX-License-Identifier: MPL-2.0

//! What the gateway's loopback tests share: the app's origin and the code's cookie, a clock moved by hand, a gateway
//! started on its own ports ([`start`]) with prod's configuration ([`prod`]), an answer read off a connection
//! ([`read_one`]), and a wait for what a server does in its own time ([`wait_for`]).

#![allow(dead_code, reason = "each test file uses its own part of the harness")]

use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ngfxe_gateway::{Clock, Config, DAY_MS, Env, Fetching, Gateway, Kept, Server, Source, Spawned};

/// The app's origin.
pub(crate) const APP: &str = "https://app.ngfxe.com";

/// The access code's cookie.
pub(crate) const COOKIE: &str = "__Secure-ngfxe_code_prod";

/// A clock moved by hand.
#[derive(Debug)]
pub(crate) struct Hand(pub(crate) AtomicU64);

impl Clock for Hand {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::SeqCst)
    }
}

impl Hand {
    /// Moves it on `ms`.
    pub(crate) fn add(&self, ms: u64) {
        self.0.fetch_add(ms, Ordering::SeqCst);
    }
}

/// A running gateway: its addresses, its log, its clock, the gateway itself, its stop.
pub(crate) struct Running {
    pub(crate) api: SocketAddr,
    pub(crate) admin: SocketAddr,
    pub(crate) metrics: SocketAddr,
    pub(crate) log: Arc<Kept>,
    pub(crate) clock: Arc<Hand>,
    pub(crate) gw: Arc<Gateway>,
    spawned: Mutex<Option<Spawned>>,
}

impl Running {
    /// Stops the gateway as SIGTERM does, and waits for its end.
    pub(crate) fn stop(&self) {
        if let Some(s) = self.spawned.lock().unwrap().take() {
            s.stop();
        }
    }

    /// The log's lines so far.
    pub(crate) fn lines(&self) -> Vec<String> {
        self.log.0.lock().unwrap().clone()
    }
}

/// Prod's configuration (its origin, cookie and build, a client keyed by `CF-Connecting-IP`) on its own loopback ports,
/// fetching from `source`; the gate off until a test sets it.
pub(crate) fn prod(source: Source) -> Config {
    let any: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let mut c = Config::local("http://127.0.0.1:1", any, any, source);
    c.env = Env::Prod;
    c.origin = APP.to_owned();
    c.cookie = COOKIE.to_owned();
    c.build = format!("sha256:{}", "ab".repeat(32));
    c.trust_cf = true;
    c
}

/// A gateway of `cfg` over `internet`, served on its ports, its log kept, its clock set by hand to 2026-10-24T12:00:00Z.
pub(crate) fn start(cfg: Config, internet: impl Into<Fetching>) -> Running {
    let log = Arc::new(Kept::default());
    // 2026-10-24T12:00:00Z
    let clock = Arc::new(Hand(AtomicU64::new(1_761_307_200_000 + 365 * DAY_MS)));
    let gw = Gateway::new(
        cfg,
        internet,
        Arc::clone(&clock) as Arc<dyn Clock>,
        Box::new(Arc::clone(&log)),
    );
    let server = Server::bind(gw).unwrap();
    let (api, admin, metrics) = (
        server.api_addr().unwrap(),
        server.admin_addr().unwrap(),
        server.metrics_addr().unwrap(),
    );
    let gw = Arc::clone(server.gateway());
    let spawned = Mutex::new(Some(server.spawn()));
    Running {
        api,
        admin,
        metrics,
        log,
        clock,
        gw,
        spawned,
    }
}

/// An answer: its status, its headers (names lower case), its body.
#[derive(Debug)]
pub(crate) struct Got {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

impl Got {
    /// The header `name`'s value (lower case), the first if there are several.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// The body as text.
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// Reads one answer off `s`, its body by its length. An answer without a length has no body only when `lengthless`
/// says so of its status (a `204`, RFC 9110 §15.3.5; a `101`, whose socket follows); else the read fails.
pub(crate) fn read_one(s: &mut TcpStream, lengthless: impl Fn(u16) -> bool) -> Got {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        if s.read(&mut byte).unwrap() == 0 {
            panic!("closed mid-head: {}", String::from_utf8_lossy(&buf));
        }
        buf.push(byte[0]);
    }
    let head = String::from_utf8(buf).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines.next().unwrap().split(' ').nth(1).unwrap().parse().unwrap();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let len: usize = match headers.iter().find(|(k, _)| k == "content-length") {
        Some((_, v)) => v.parse().unwrap(),
        None if lengthless(status) => 0,
        None => panic!("no length: {head}"),
    };
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).unwrap();
    Got { status, headers, body }
}

/// How often [`wait_for`] asks.
const ASK_EVERY: Duration = Duration::from_millis(10);

/// How many times [`wait_for`] asks: ten seconds' worth.
const ASKS: u32 = 1_000;

/// Waits for `f` to hold, asking every 10 ms for ten seconds; `what` names it when it never does.
pub(crate) fn wait_for(what: &str, f: impl Fn() -> bool) {
    for _ in 0..ASKS {
        if f() {
            return;
        }
        std::thread::sleep(ASK_EVERY);
    }
    panic!("{what}: not in time");
}
