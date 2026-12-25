// SPDX-License-Identifier: MPL-2.0

//! The gateway over loopback (no internet): its routes and health checks; the checks in order (a request failing
//! several gets the first one's refusal); CORS for the app's origin only, the preflight; the gate (current and previous
//! code, public, a wrong code); the limits (burst and rate, in flight per client and in all, the environment's day to
//! 00:00 UTC, the scan throttle); the SSRF refusals through the hosted client (literals, the metadata service, private
//! names, ngfxe's own hosts, a port, DNS rebinding); a page asked by address, counted among the client's far addresses;
//! the HTTP framing (chunked, an ambiguous length, keep-alive, a head too large); the log line.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use ngfxe_digest::{Hex, sha256};
use ngfxe_gateway::{API_V1, BlockKey, COUNTS_V1, Clock, Config, Fetching, Gate, HostedClient, Key, SITE_WAIT, Source};
use ngfxe_host_fetch::{
    Canned, Guard, Hosted, Internet, LIMITS, Lookup, NetAnswer, NetAsk, NetFailure, NetMethod, NetOutcome, NetRequest,
};
use ngfxe_testkit::scratch::TempDir;

mod support;

use support::{APP, COOKIE, Got, Running, start, wait_for};

/// Prod's configuration on its own loopback ports, fetching from the network, the gate on two codes.
fn prod() -> Config {
    let mut c = support::prod(Source::Network);
    c.gate = Gate::Hashes(vec![sha256(b"code-now"), sha256(b"code-before")]);
    c
}

fn canned() -> Arc<dyn Internet> {
    Arc::new(
        Canned::new()
            .page("http://wap.example/", "text/vnd.wap.wml", &[b'w'; 200])
            .page("http://wap.example/secret", "text/plain", b"s"),
    )
}

impl Got {
    fn answer(&self) -> NetAnswer {
        assert_eq!(self.status, 200, "{}", self.text());
        ngfxe_emu_proto::decode_value(&self.body).unwrap()
    }
}

/// Reads one answer off `s` (by its length: a 204 carries none, RFC 9110 §8.6).
fn read_one(s: &mut TcpStream) -> Got {
    support::read_one(s, |status| status == 204)
}

/// Sends `raw` on a new connection and reads its answer.
fn send(addr: SocketAddr, raw: &[u8]) -> Got {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    s.write_all(raw).unwrap();
    read_one(&mut s)
}

/// A request to the API: `method`, the extra header lines, a body (its length set).
fn req(method: &str, path: &str, headers: &[String], body: &[u8]) -> Vec<u8> {
    let mut h = format!("{method} {path} HTTP/1.1\r\nHost: gw.ngfxe.com\r\n");
    for l in headers {
        h.push_str(l);
        h.push_str("\r\n");
    }
    if !body.is_empty() || method == "POST" {
        h.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    h.push_str("Connection: close\r\n\r\n");
    let mut out = h.into_bytes();
    out.extend_from_slice(body);
    out
}

fn origin() -> String {
    format!("Origin: {APP}")
}

fn cookie(code: &str) -> String {
    format!("Cookie: theme=dark; {COOKIE}={code}")
}

fn octets() -> String {
    String::from("Content-Type: application/octet-stream")
}

fn from(ip: &str) -> String {
    format!("CF-Connecting-IP: {ip}")
}

fn fetch(id: u32, url: &str) -> Vec<u8> {
    ngfxe_emu_proto::encode_value(&NetRequest {
        id,
        ask: NetAsk::Fetch {
            method: NetMethod::Get,
            url: url.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
        },
    })
    .unwrap()
}

fn resolve(id: u32, name: &str) -> Vec<u8> {
    ngfxe_emu_proto::encode_value(&NetRequest {
        id,
        ask: NetAsk::Resolve { name: name.to_owned() },
    })
    .unwrap()
}

/// A good POST of `body` from client `ip`.
fn post(r: &Running, ip: &str, body: &[u8]) -> Got {
    send(
        r.api,
        &req(
            "POST",
            API_V1,
            &[origin(), cookie("code-now"), octets(), from(ip)],
            body,
        ),
    )
}

fn failure(a: &NetAnswer) -> NetFailure {
    match &a.outcome {
        NetOutcome::Failed { why, .. } => *why,
        o => panic!("not a failure: {o:?}"),
    }
}

#[test]
fn the_routes_and_the_health_checks() {
    let r = start(prod(), canned());
    assert_eq!(send(r.api, &req("GET", "/nope", &[], b"")).status, 404);
    let g = send(r.api, &req("DELETE", API_V1, &[origin()], b""));
    assert_eq!((g.status, g.header("allow")), (405, Some("GET, POST, OPTIONS")));
    // a refusal of the app's request carries the CORS headers, so the page reads it instead of a network failure;
    // another origin's gets none
    assert_eq!(g.header("access-control-allow-origin"), Some(APP));
    let g = send(r.api, &req("POST", "/api/internet/v0", &[origin(), octets()], b"x"));
    assert_eq!((g.status, g.header("access-control-allow-origin")), (404, Some(APP)));
    let g = send(
        r.api,
        &req("GET", "/nope", &[String::from("Origin: https://other.example")], b""),
    );
    assert_eq!((g.status, g.header("access-control-allow-origin")), (404, None));
    // a command's GET: no origin, the code
    let g = send(r.api, &req("GET", API_V1, &[cookie("code-now")], b""));
    assert_eq!(g.status, 200, "{}", g.text());
    let s: serde_json::Value = serde_json::from_slice(&g.body).unwrap();
    assert_eq!(s["proxy"], true);
    assert_eq!(s["build"], format!("sha256:{}", "ab".repeat(32)));
    assert_eq!(s["gate"], Hex(&sha256(b"code-now")[..8]).to_string());
    assert_eq!(s["wire"], serde_json::json!([1]));
    assert_eq!(s["env"], "prod");
    assert_eq!(g.header("cache-control"), Some("no-store"));
    assert_eq!(g.header("access-control-allow-origin"), None, "no origin, no CORS");
    // the page's GET: credentialed, so it also says the gate admits this browser
    let g = send(r.api, &req("GET", API_V1, &[origin(), cookie("code-now")], b""));
    assert_eq!((g.status, g.header("access-control-allow-origin")), (200, Some(APP)));
    assert_eq!(
        send(r.api, &req("GET", API_V1, &[origin()], b"")).status,
        403,
        "the GET passes the gate"
    );
    for (path, want) in [("/livez", 200), ("/readyz", 200), ("/metrics", 200), ("/nothing", 404)] {
        assert_eq!(send(r.admin, &req("GET", path, &[], b"")).status, want, "{path}");
    }
    ngfxe_gateway::health(r.admin).unwrap();
}

#[test]
fn the_checks_refuse_in_order() {
    let mut cfg = prod();
    cfg.limits.burst = 2;
    let r = start(cfg, canned());
    let big = vec![0u8; 1_000];
    let evil = String::from("Origin: https://evil.example");
    // everything wrong: the origin first
    let g = send(
        r.api,
        &req("POST", API_V1, &[evil, String::from("Content-Type: text/plain")], &big),
    );
    assert_eq!(g.status, 403);
    assert!(g.text().contains("its own app only"), "{}", g.text());
    assert_eq!(
        g.header("access-control-allow-origin"),
        None,
        "another origin gets no CORS"
    );
    assert_eq!(g.header("vary"), Some("Origin"));
    // the origin right: the gate
    let g = send(
        r.api,
        &req(
            "POST",
            API_V1,
            &[origin(), String::from("Content-Type: text/plain")],
            &big,
        ),
    );
    assert_eq!(g.status, 403);
    assert!(g.text().contains("access link"), "{}", g.text());
    assert_eq!(g.header("access-control-allow-origin"), Some(APP), "the app reads why");
    // the code: the type
    let g = send(
        r.api,
        &req(
            "POST",
            API_V1,
            &[origin(), cookie("code-now"), String::from("Content-Type: text/plain")],
            &big,
        ),
    );
    assert_eq!(g.status, 415);
    // the type: the size (sent as its head alone: a body past the bound is never read, the connection closes)
    let raw = format!(
        "POST {API_V1} HTTP/1.1\r\n{}\r\n{}\r\n{}\r\nContent-Length: 40000\r\n\r\n",
        origin(),
        cookie("code-now"),
        octets()
    );
    let g = send(r.api, raw.as_bytes());
    assert_eq!((g.status, g.header("connection")), (413, Some("close")));
    // the size: the decoding (a token spent)
    let g = post(&r, "198.51.100.1", b"not a request");
    assert_eq!(g.status, 400, "{}", g.text());
    // the second token: a page
    let a = post(&r, "198.51.100.1", &fetch(7, "http://wap.example/")).answer();
    assert_eq!(a.id, 7, "the answer names the request");
    assert!(matches!(a.outcome, NetOutcome::Page { status: 200, .. }));
    // no token left: the rate, before the body would be read
    let g = post(&r, "198.51.100.1", b"not a request");
    assert_eq!((g.status, g.header("retry-after")), (429, Some("2")));
    assert_eq!(g.header("access-control-expose-headers"), Some("Retry-After"));
    // the refusals at the gate and the limits are logged, without a host
    let lines = r.lines();
    assert!(
        lines.iter().any(|l| l.contains("method=- host=- outcome=refused-gate")),
        "{lines:?}"
    );
    assert!(lines.iter().any(|l| l.contains("outcome=refused-rate")), "{lines:?}");
}

#[test]
fn cors_for_the_app_alone_and_its_preflight() {
    let r = start(prod(), canned());
    let pre = |o: &str, m: &str, h: &str| {
        let mut lines = vec![format!("Access-Control-Request-Method: {m}")];
        if !o.is_empty() {
            lines.push(format!("Origin: {o}"));
        }
        if !h.is_empty() {
            lines.push(format!("Access-Control-Request-Headers: {h}"));
        }
        send(r.api, &req("OPTIONS", API_V1, &lines, b""))
    };
    let g = pre(APP, "POST", "content-type");
    assert_eq!(g.status, 204);
    for (k, v) in [
        ("access-control-allow-origin", APP),
        ("access-control-allow-credentials", "true"),
        ("access-control-allow-methods", "GET, POST"),
        ("access-control-allow-headers", "Content-Type"),
        ("access-control-max-age", "7200"),
        ("vary", "Origin"),
    ] {
        assert_eq!(g.header(k), Some(v), "{k}");
    }
    assert_eq!(pre(APP, "GET", "").status, 204);
    for (o, m, h, why) in [
        ("https://evil.example", "POST", "content-type", "another origin"),
        (
            "https://app-dev.ngfxe.com",
            "POST",
            "content-type",
            "the other environment's app",
        ),
        ("", "POST", "content-type", "no origin"),
        (APP, "DELETE", "", "another method"),
        (APP, "POST", "content-type, x-custom", "another header"),
    ] {
        let g = pre(o, m, h);
        assert_eq!(g.status, 403, "{why}");
        assert_eq!(g.header("access-control-allow-origin"), None, "{why}");
        assert!(g.header("access-control-allow-methods").is_none(), "{why}");
    }
    // an answer to the app carries its CORS; a page's
    let g = post(&r, "198.51.100.2", &fetch(1, "http://wap.example/"));
    assert_eq!(g.header("access-control-allow-origin"), Some(APP));
    assert_eq!(g.header("access-control-allow-credentials"), Some("true"));
    assert_eq!(g.header("content-type"), Some("application/octet-stream"));
    assert_eq!(g.header("x-content-type-options"), Some("nosniff"));
}

#[test]
fn the_gate_takes_the_current_and_the_previous_code() {
    let r = start(prod(), canned());
    for (code, want) in [("code-now", 200), ("code-before", 200), ("code-other", 403), ("", 403)] {
        let g = send(
            r.api,
            &req(
                "POST",
                API_V1,
                &[origin(), cookie(code), octets(), from("198.51.100.3")],
                &fetch(1, "http://wap.example/"),
            ),
        );
        assert_eq!(g.status, want, "{code:?}");
    }
    let g = send(
        r.api,
        &req(
            "POST",
            API_V1,
            &[
                origin(),
                String::from("Cookie: __Secure-ngfxe_code_dev=code-now"),
                octets(),
            ],
            &fetch(1, "http://wap.example/"),
        ),
    );
    assert_eq!(g.status, 403, "another environment's cookie");
    let mut open = prod();
    open.gate = Gate::Public;
    let r = start(open, canned());
    let g = send(
        r.api,
        &req("POST", API_V1, &[origin(), octets()], &fetch(1, "http://wap.example/")),
    );
    assert_eq!(g.status, 200, "public: the limits alone");
    let s: serde_json::Value = serde_json::from_slice(&send(r.api, &req("GET", API_V1, &[], b"")).body).unwrap();
    assert_eq!(s["gate"], "public");
}

#[test]
fn a_client_has_its_burst_then_its_rate() {
    let r = start(prod(), canned());
    for k in 0..60 {
        assert_eq!(
            post(&r, "198.51.100.4", &fetch(k, "http://wap.example/")).status,
            200,
            "{k}"
        );
    }
    let g = post(&r, "198.51.100.4", &fetch(61, "http://wap.example/"));
    assert_eq!((g.status, g.header("retry-after")), (429, Some("2")));
    assert!(g.text().starts_with("Busy"), "{}", g.text());
    assert_eq!(
        post(&r, "198.51.100.5", &fetch(1, "http://wap.example/")).status,
        200,
        "another client"
    );
    r.clock.add(2_000);
    assert_eq!(post(&r, "198.51.100.4", &fetch(62, "http://wap.example/")).status, 200);
}

/// An internet that answers when it is let go.
#[derive(Debug, Default)]
struct Held {
    go: Mutex<bool>,
    cv: Condvar,
    asked: AtomicUsize,
}

impl Internet for Held {
    fn answer(&self, r: &NetRequest) -> NetAnswer {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let mut go = self.go.lock().unwrap();
        while !*go {
            go = self.cv.wait(go).unwrap();
        }
        NetAnswer {
            id: r.id,
            outcome: NetOutcome::Resolved,
        }
    }
}

impl Held {
    fn release(&self) {
        *self.go.lock().unwrap() = true;
        self.cv.notify_all();
    }
}

#[test]
fn fetches_in_flight_are_bounded() {
    let held = Arc::new(Held::default());
    let r = Arc::new(start(prod(), Arc::clone(&held) as Arc<dyn Internet>));
    let mut waiting = Vec::new();
    // four of one client (each at its own site: a site holds eight in all)
    for k in 0..4 {
        let r = Arc::clone(&r);
        waiting.push(std::thread::spawn(move || {
            post(&r, "198.51.100.6", &resolve(k, &format!("a{k}.example"))).status
        }));
    }
    wait_for("four in flight", || r.gw.limiter().in_flight() == 4);
    let g = post(&r, "198.51.100.6", &resolve(9, "wap.example"));
    assert_eq!((g.status, g.header("retry-after")), (429, Some("1")));
    assert!(
        g.text().contains("this address has as many pages in flight"),
        "{}",
        g.text()
    );
    // 28 more from seven others, each in its own network (a network holds sixteen): 32
    for c in 0..7 {
        for k in 0..4 {
            let r = Arc::clone(&r);
            let ip = format!("203.0.{}.10", 100 + c);
            waiting.push(std::thread::spawn(move || {
                post(&r, &ip, &resolve(k, &format!("s{c}-{k}.example"))).status
            }));
        }
    }
    wait_for("32 in flight", || r.gw.limiter().in_flight() == 32);
    let g = post(&r, "198.51.100.99", &resolve(1, "wap.example"));
    assert_eq!(g.status, 429);
    assert!(g.text().contains("as many pages as it may"), "{}", g.text());
    held.release();
    for w in waiting {
        assert_eq!(w.join().unwrap(), 200);
    }
    assert_eq!(
        held.asked.load(Ordering::SeqCst),
        32,
        "the refused never reached the fetcher"
    );
    assert_eq!(post(&r, "198.51.100.99", &resolve(2, "wap.example")).status, 200);
}

#[test]
fn the_environments_day_ends_at_midnight() {
    let mut cfg = prod();
    cfg.limits.day = 300;
    let r = start(cfg, canned());
    assert_eq!(post(&r, "198.51.100.20", &fetch(1, "http://wap.example/")).status, 200);
    assert_eq!(
        post(&r, "198.51.100.21", &fetch(2, "http://wap.example/")).status,
        200,
        "200 + 200 past 300: the next is refused"
    );
    let g = post(&r, "198.51.100.22", &fetch(3, "http://wap.example/"));
    assert_eq!(g.status, 429);
    assert!(g.text().starts_with("Busy until 00:00 UTC"), "{}", g.text());
    assert_eq!(g.header("retry-after"), Some("43200"), "noon: twelve hours to midnight");
    r.clock.add(12 * 3_600_000);
    assert_eq!(
        post(&r, "198.51.100.22", &fetch(4, "http://wap.example/")).status,
        200,
        "a new day"
    );
}

#[test]
fn a_client_whose_sites_keep_failing_is_paused() {
    let r = start(prod(), canned());
    for k in 0..21 {
        let a = post(&r, "198.51.100.30", &fetch(k, &format!("http://nowhere{k}.example/"))).answer();
        assert_eq!(failure(&a), NetFailure::NoSuchName);
        r.clock.add(2_000);
    }
    let g = post(&r, "198.51.100.30", &fetch(30, "http://wap.example/"));
    assert_eq!(g.status, 429);
    assert!(g.text().contains("too many sites failed"), "{}", g.text());
    assert_eq!(g.header("retry-after"), Some("598"));
    assert_eq!(
        post(&r, "198.51.100.31", &fetch(1, "http://wap.example/")).status,
        200,
        "another client is not"
    );
    r.clock.add(598_000);
    assert_eq!(post(&r, "198.51.100.30", &fetch(31, "http://wap.example/")).status, 200);
}

/// A resolver of a fixed table, each name's answers in turn (the last repeated): a name rebound between lookups.
#[derive(Debug)]
struct Table {
    names: Vec<(&'static str, Vec<Vec<IpAddr>>)>,
    asked: Mutex<Vec<String>>,
}

impl Lookup for Table {
    fn lookup(&self, host: &str) -> std::io::Result<Vec<IpAddr>> {
        let mut asked = self.asked.lock().unwrap();
        asked.push(host.to_owned());
        let k = asked.iter().filter(|h| *h == host).count() - 1;
        let Some((_, answers)) = self.names.iter().find(|(n, _)| *n == host) else {
            return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no such name"));
        };
        Ok(answers[k.min(answers.len() - 1)].clone())
    }
}

/// The hosted rules' refusals through the hosted client on the runtime.
#[test]
fn the_hosted_client_refuses_what_is_not_the_public_internet() {
    refusals(&|limits, hosted| Fetching::from(HostedClient::new(limits, hosted).expect("the fetches' runtime")));
}

/// The hosted rules' refusals through a fetcher `make` makes.
fn refusals(make: &dyn Fn(ngfxe_host_fetch::Limits, Hosted) -> Fetching) {
    // a server on loopback the gateway must never reach, on a port the policy allows (so only the guard stops it)
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let reached = Arc::new(AtomicUsize::new(0));
    let r2 = Arc::clone(&reached);
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            r2.fetch_add(1, Ordering::SeqCst);
            drop(c);
        }
    });
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let public = IpAddr::V4(Ipv4Addr::new(93, 184, 215, 14));
    let table = Arc::new(Table {
        names: vec![
            ("rebind.example", vec![vec![public], vec![lo]]),
            (
                "meta.example",
                vec![vec![IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))]],
            ),
            ("inside.example", vec![vec![IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))]]),
            ("mapped.example", vec![vec!["::ffff:127.0.0.1".parse().unwrap()]]),
            ("own.example", vec![vec![IpAddr::V4(Ipv4Addr::new(203, 0, 114, 9))]]),
        ],
        asked: Mutex::default(),
    });
    let mut hosted = Hosted::new(Guard {
        own: vec![IpAddr::V4(Ipv4Addr::new(203, 0, 114, 9))],
        loopback: false,
    })
    .refusing(&["ngfxe.com"]);
    hosted.ports.push(port);
    hosted.lookup = Some(Arc::clone(&table) as Arc<dyn Lookup>);
    // every case is refused before anything connects (by a rule, the guard or the table): bounds no load reaches, so a
    // starved scheduler cannot turn a refusal into a timeout
    let unhurried = ngfxe_host_fetch::Limits {
        connect: Duration::from_secs(60),
        time: Duration::from_secs(120),
        ..LIMITS
    };
    let r = start(prod(), make(unhurried, hosted));
    let ask = |body: Vec<u8>| post(&r, "198.51.100.40", &body).answer().outcome;
    let fails = |id, url: &str| match ask(fetch(id, url)) {
        NetOutcome::Failed { why, detail } => (why, detail),
        o => panic!("{url}: {o:?}"),
    };
    for (url, want) in [
        (format!("http://127.0.0.1:{port}/"), NetFailure::Blocked),
        (
            String::from("http://169.254.169.254/latest/meta-data/"),
            NetFailure::Blocked,
        ),
        (String::from("http://[::1]/"), NetFailure::Blocked),
        (String::from("http://2130706433/"), NetFailure::Blocked),
        (String::from("http://0x7f.1/"), NetFailure::Blocked),
        (String::from("http://ngfxe.com/"), NetFailure::Blocked),
        (
            String::from("https://gw-dev.ngfxe.com/api/internet/v1"),
            NetFailure::Blocked,
        ),
        (String::from("http://wap.example:22/"), NetFailure::Blocked),
        (String::from("gopher://wap.example/"), NetFailure::Blocked),
        (format!("http://meta.example:{port}/"), NetFailure::NoSuchName),
        (format!("http://inside.example:{port}/"), NetFailure::NoSuchName),
        (format!("http://mapped.example:{port}/"), NetFailure::NoSuchName),
        (format!("http://own.example:{port}/"), NetFailure::NoSuchName),
        (format!("http://nowhere.example:{port}/"), NetFailure::NoSuchName),
    ] {
        r.clock.add(2_000);
        let (why, detail) = fails(1, &url);
        assert_eq!(why, want, "{url}: {detail}");
        if want == NetFailure::NoSuchName {
            assert!(
                detail.ends_with(": no such site"),
                "{url}: one answer for every failed lookup: {detail}"
            );
        }
    }
    // DNS rebinding: the name's check sees a public address, the connection's lookup loopback
    r.clock.add(2_000);
    assert_eq!(ask(resolve(2, "rebind.example")), NetOutcome::Resolved);
    r.clock.add(2_000);
    let (why, _) = fails(3, &format!("http://rebind.example:{port}/"));
    assert_eq!(why, NetFailure::NoSuchName);
    assert!(
        table
            .asked
            .lock()
            .unwrap()
            .iter()
            .filter(|h| *h == "rebind.example")
            .count()
            >= 2
    );
    assert_eq!(reached.load(Ordering::SeqCst), 0, "nothing reached the loopback server");
    // the log names the hosts, never a path
    let lines = r.lines();
    assert!(
        lines
            .iter()
            .any(|l| l.contains("method=GET host=169.254.169.254 outcome=blocked")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("method=RESOLVE host=rebind.example outcome=resolved")),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains("meta-data") || l.contains("/api/")),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.contains("198.51.100.40")),
        "the client is hashed: {lines:?}"
    );
}

#[test]
fn the_framing_is_read_as_sent() {
    let mut cfg = prod();
    cfg.limits.request_time = Duration::from_secs(2);
    let r = start(cfg, canned());
    // a chunked body
    let body = fetch(5, "http://wap.example/");
    let (a, b) = body.split_at(body.len() / 2);
    let mut raw = format!(
        "POST {API_V1} HTTP/1.1\r\nHost: gw\r\n{}\r\n{}\r\n{}\r\n{}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
        origin(),
        cookie("code-now"),
        octets(),
        from("198.51.100.50")
    )
    .into_bytes();
    for part in [a, b] {
        raw.extend_from_slice(format!("{:x};ext=1\r\n", part.len()).as_bytes());
        raw.extend_from_slice(part);
        raw.extend_from_slice(b"\r\n");
    }
    raw.extend_from_slice(b"0\r\nTrailer: x\r\n\r\n");
    assert_eq!(send(r.api, &raw).answer().id, 5);
    // a length and a transfer coding: refused, the connection closed
    let raw = format!(
        "POST {API_V1} HTTP/1.1\r\n{}\r\n{}\r\n{}\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
        origin(),
        cookie("code-now"),
        octets()
    );
    let g = send(r.api, raw.as_bytes());
    assert_eq!((g.status, g.header("connection")), (400, Some("close")));
    // keep-alive: two requests on one connection
    let mut s = TcpStream::connect(r.api).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    for _ in 0..2 {
        write!(s, "GET {API_V1} HTTP/1.1\r\nHost: gw\r\n{}\r\n\r\n", cookie("code-now")).unwrap();
        let g = read_one(&mut s);
        assert_eq!((g.status, g.header("connection")), (200, None));
    }
    // a head too large
    let big = format!("GET {API_V1} HTTP/1.1\r\nX-Big: {}\r\n\r\n", "a".repeat(20_000));
    assert_eq!(send(r.api, big.as_bytes()).status, 431);
    // a chunk's size near 2^64 must not wrap the length: its octets are read as they come, so a chunk that never ends is
    // answered when the request's time is up (`408`), or before the gate with the refusal once the drain gives up; the
    // gateway serves on
    for (code, want) in [("code-now", 408), ("wrong", 403)] {
        let raw = format!(
            "POST {API_V1} HTTP/1.1\r\n{}\r\n{}\r\n{}\r\n{}\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\nffffffffffffffff\r\nyy\r\n",
            origin(),
            cookie(code),
            octets(),
            from("198.51.100.51")
        );
        let g = send(r.api, raw.as_bytes());
        assert_eq!((g.status, g.header("connection")), (want, Some("close")), "{code}");
    }
    assert_eq!(send(r.api, &req("GET", API_V1, &[cookie("code-now")], b"")).status, 200);
}

#[test]
fn connections_past_the_bound_are_refused_at_once() {
    let mut cfg = prod();
    cfg.limits.connections = 2;
    let r = start(cfg, canned());
    let a = TcpStream::connect(r.api).unwrap();
    let b = TcpStream::connect(r.api).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let g = send(r.api, &req("GET", API_V1, &[cookie("code-now")], b""));
    assert_eq!((g.status, g.header("retry-after")), (503, Some("1")));
    assert_eq!(g.header("access-control-allow-origin"), None, "a command's: no CORS");
    // the app's request: the 503 readable by the page, its Retry-After exposed
    let g = send(
        r.api,
        &req("POST", API_V1, &[origin(), cookie("code-now"), octets()], b"x"),
    );
    assert_eq!(
        (
            g.status,
            g.header("access-control-allow-origin"),
            g.header("access-control-expose-headers")
        ),
        (503, Some(APP), Some("Retry-After"))
    );
    drop((a, b));
    wait_for("the slots back", || {
        send(r.api, &req("GET", API_V1, &[cookie("code-now")], b"")).status == 200
    });
}

/// A day's log on the admin port (the files [`ngfxe_gateway::Days`] writes), nothing else in the folder.
#[test]
fn a_days_log_is_read_on_the_admin_port() {
    let scratch = TempDir::new("gw-admin-log").expect("a scratch directory");
    let dir = scratch.path();
    let days = ngfxe_gateway::Days::new(dir);
    use ngfxe_gateway::Sink as _;
    days.line("2026-10-24T12:00:00Z env=prod client=00 method=GET host=wap.example outcome=200 bytes=1 ms=1");
    std::fs::write(dir.join("secret.txt"), b"not a day's").unwrap();
    let mut cfg = prod();
    cfg.log_dir = Some(dir.to_path_buf());
    let r = start(cfg, canned());
    let g = send(r.admin, &req("GET", "/log/2026-10-24", &[], b""));
    assert_eq!(g.status, 200);
    assert!(g.text().contains("host=wap.example outcome=200"), "{}", g.text());
    for path in ["/log/2026-10-23", "/log/secret.txt", "/log/..%2Fsecret.txt", "/log/"] {
        assert_eq!(send(r.admin, &req("GET", path, &[], b"")).status, 404, "{path}");
    }
    // read with GET alone
    assert_eq!(send(r.admin, &req("POST", "/log/2026-10-24", &[], b"")).status, 405);
    assert_eq!(send(r.admin, &req("POST", "/abuse/2026-10-24", &[], b"")).status, 405);
    // without a folder, no such path
    let r = start(prod(), canned());
    assert_eq!(send(r.admin, &req("GET", "/log/2026-10-24", &[], b"")).status, 404);
}

/// The admin port reads a request's whole head, however it arrives: a probe written in two pieces is answered.
#[test]
fn an_admin_request_in_two_writes_is_answered() {
    let r = start(prod(), canned());
    let mut s = TcpStream::connect(r.admin).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    s.write_all(b"GET /livez HTTP/1.1\r\nHo").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    s.write_all(b"st: probe\r\nConnection: close\r\n\r\n").unwrap();
    assert_eq!(read_one(&mut s).status, 200);
}

#[test]
fn a_local_gateway_answers_its_loopback_origin_with_the_gate_off() {
    let any: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let cfg = Config::local("http://127.0.0.1:8431", any, any, Source::Network);
    let r = start(cfg, canned());
    let g = send(
        r.api,
        &req(
            "POST",
            API_V1,
            &[String::from("Origin: http://127.0.0.1:8431"), octets()],
            &fetch(1, "http://wap.example/"),
        ),
    );
    assert_eq!(g.header("access-control-allow-origin"), Some("http://127.0.0.1:8431"));
    assert!(matches!(g.answer().outcome, NetOutcome::Page { status: 200, .. }));
    let s: serde_json::Value = serde_json::from_slice(&send(r.api, &req("GET", API_V1, &[], b"")).body).unwrap();
    assert_eq!(
        (s["gate"].as_str(), s["build"].as_str(), s["env"].as_str()),
        (Some("off"), Some("local"), Some("local"))
    );
}

/// A connection silent from its start holds its slot for the request's time alone; a kept-alive one still waits its idle
/// time between requests; a slow client on the admin port holds no probe behind it.
#[test]
fn a_connection_silent_from_its_start_is_closed_at_the_request_time() {
    let mut cfg = prod();
    cfg.limits.request_time = Duration::from_millis(500);
    let r = start(cfg, canned());
    let mut silent = TcpStream::connect(r.api).unwrap();
    silent.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let t0 = Instant::now();
    let mut b = [0u8; 1];
    assert_eq!(silent.read(&mut b).unwrap_or(0), 0, "closed with nothing said");
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    // kept alive: a second request a second after the first is still answered
    let mut s = TcpStream::connect(r.api).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    for _ in 0..2 {
        write!(s, "GET {API_V1} HTTP/1.1\r\nHost: gw\r\n{}\r\n\r\n", cookie("code-now")).unwrap();
        assert_eq!(read_one(&mut s).status, 200);
        std::thread::sleep(Duration::from_secs(1));
    }
    // a head dripped an octet at a time: let go at the request's time from its first octet, not the keep-alive idle
    let mut drip = TcpStream::connect(r.api).unwrap();
    drip.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    let t0 = Instant::now();
    let head = format!("GET {API_V1} HTTP/1.1\r\nHost: gw\r\nX-Pad: {}", "a".repeat(40));
    for b in head.bytes() {
        if drip.write_all(&[b]).is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
        if t0.elapsed() > Duration::from_secs(5) {
            break;
        }
    }
    assert_eq!(drip.read(&mut b).unwrap_or(0), 0, "the dripped head let go");
    assert!(t0.elapsed() < Duration::from_secs(5), "{:?}", t0.elapsed());
    // the admin port: a client that says nothing, and the probes answered beside it
    let _quiet = TcpStream::connect(r.admin).unwrap();
    let t0 = Instant::now();
    assert_eq!(send(r.admin, &req("GET", "/livez", &[], b"")).status, 200);
    assert!(t0.elapsed() < Duration::from_secs(2), "{:?}", t0.elapsed());
}

/// The stop (SIGTERM's): `/readyz` falls at once and no new connection is taken; the fetch in flight is answered; a
/// kept-alive connection is closed; the server ends once nothing is left, before the drain's time.
#[test]
fn the_stop_answers_what_is_in_flight_and_takes_nothing_new() {
    let held = Arc::new(Held::default());
    let mut cfg = prod();
    cfg.drain = Duration::from_secs(20);
    let r = Arc::new(start(cfg, Arc::clone(&held) as Arc<dyn Internet>));
    let ready = |r: &Running| send(r.admin, &req("GET", "/readyz", &[], b"")).status;
    // wait (bounded) for ready: the admin port's task starts a moment before the server says it is ready, so a first
    // look can get a 503 on a loaded host
    wait_for("the gateway saying it is ready (/readyz 200) after its start", || {
        ready(&r) == 200
    });
    // a kept-alive connection, idle
    let mut kept = TcpStream::connect(r.api).unwrap();
    kept.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    write!(
        kept,
        "GET {API_V1} HTTP/1.1
Host: gw
{}

",
        cookie("code-now")
    )
    .unwrap();
    assert_eq!(read_one(&mut kept).status, 200);
    // a fetch in flight
    let fetching = {
        let r = Arc::clone(&r);
        std::thread::spawn(move || post(&r, "198.51.100.60", &resolve(1, "a.example")).status)
    };
    wait_for("one in flight", || r.gw.limiter().in_flight() == 1);
    let stopping = {
        let r = Arc::clone(&r);
        std::thread::spawn(move || {
            let t0 = Instant::now();
            r.stop();
            t0.elapsed()
        })
    };
    wait_for("unready", || ready(&r) == 503);
    let mut b = [0u8; 1];
    match kept.read(&mut b) {
        Ok(n) => assert_eq!(n, 0, "the kept-alive connection closed"),
        Err(e) => assert!(
            !matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut),
            "the kept-alive connection closed: {e}"
        ),
    }
    assert!(
        TcpStream::connect_timeout(&r.api, Duration::from_secs(3)).is_err(),
        "no new connection taken"
    );
    held.release();
    assert_eq!(fetching.join().unwrap(), 200, "the fetch in flight answered");
    let took = stopping.join().unwrap();
    assert!(took < Duration::from_secs(15), "ended once nothing was left: {took:?}");
}

/// A site's share of the fetches in flight (eight of all clients'), a network's (sixteen), an IPv6 /64 one client:
/// each refusal a 429 the page can read.
#[test]
fn sites_networks_and_64s_have_their_shares() {
    let held = Arc::new(Held::default());
    let r = Arc::new(start(prod(), Arc::clone(&held) as Arc<dyn Internet>));
    let mut waiting = Vec::new();
    // eight clients at one site
    for c in 0..8 {
        let r = Arc::clone(&r);
        waiting.push(std::thread::spawn(move || {
            post(&r, &format!("192.0.{c}.1"), &resolve(1, "busy.example")).status
        }));
    }
    wait_for("eight in flight", || r.gw.limiter().in_flight() == 8);
    let g = post(&r, "192.0.9.1", &resolve(2, "busy.example"));
    assert_eq!((g.status, g.header("access-control-allow-origin")), (429, Some(APP)));
    assert!(
        g.text().contains("this site has as many pages in flight"),
        "{}",
        g.text()
    );
    // sixteen of one /24 elsewhere
    for c in 0..16 {
        let r = Arc::clone(&r);
        waiting.push(std::thread::spawn(move || {
            post(
                &r,
                &format!("198.18.5.{}", c + 1),
                &resolve(1, &format!("n{c}.example")),
            )
            .status
        }));
    }
    wait_for("24 in flight", || r.gw.limiter().in_flight() == 24);
    let g = post(&r, "198.18.5.200", &resolve(3, "other.example"));
    assert!(g.text().contains("network has as many pages in flight"), "{}", g.text());
    held.release();
    for w in waiting {
        assert_eq!(w.join().unwrap(), 200);
    }
    // a /64's addresses share one bucket: 60, then refused, whatever the address
    for n in 0..60 {
        assert_eq!(
            post(&r, &format!("2001:db8:7:7::{n:x}"), &resolve(n, "v6.example")).status,
            200
        );
    }
    let g = post(&r, "2001:db8:7:7:abcd::1", &resolve(99, "v6.example"));
    assert!(g.text().contains("too many pages asked"), "{}", g.text());
    assert_eq!(
        post(&r, "2001:db8:7:8::1", &resolve(1, "v6.example")).status,
        200,
        "another /64"
    );
    // the log's client is the /64's hash, never an address
    assert!(!r.log.0.lock().unwrap().iter().any(|l| l.contains("2001:db8")));
}

/// A large answer (its body written after its head, not copied behind it) arrives whole.
#[test]
fn a_large_answer_arrives_whole() {
    let page: Vec<u8> = (0..300_000u32).map(|k| (k % 251) as u8).collect();
    let r = start(
        prod(),
        Arc::new(Canned::new().page("http://big.example/", "application/octet-stream", &page)),
    );
    let a = post(&r, "198.51.100.70", &fetch(3, "http://big.example/")).answer();
    match a.outcome {
        NetOutcome::Page { status, body, .. } => assert_eq!((status, body), (200, page)),
        o => panic!("{o:?}"),
    }
}

/// The client's hash in a log line.
fn hash_of(line: &str) -> String {
    line.split(" client=")
        .nth(1)
        .unwrap()
        .split(' ')
        .next()
        .unwrap()
        .to_owned()
}

/// The operator's blocks: a client found by its log line's hash (or its address) and blocked at once by its id on the
/// admin port (its requests refused, readable by the app; other clients served), kept across a restart by its
/// `NGFXE_GW_BLOCKS` entry, then lifted; the id never in the log.
#[test]
fn a_client_blocked_by_its_id_is_refused_at_once_and_after_a_restart() {
    let cfg = || {
        let mut c = prod();
        c.block_key = Some(BlockKey([7; 32]));
        c
    };
    let r = start(cfg(), canned());
    assert_eq!(post(&r, "198.51.100.70", &fetch(1, "http://wap.example/")).status, 200);
    let line = r.log.0.lock().unwrap().last().cloned().unwrap();
    let hash = hash_of(&line);
    let id = send(r.admin, &req("GET", &format!("/block-id?client={hash}"), &[], b"")).text();
    let id = id.trim().to_owned();
    assert_eq!(id.len(), 16, "{id}");
    let by_address = send(r.admin, &req("GET", "/block-id?address=198.51.100.70", &[], b"")).text();
    assert_eq!(by_address.trim(), id, "the same client, the same id");
    assert_eq!(
        send(r.admin, &req("GET", "/block-id?client=0000000000000000", &[], b"")).status,
        404
    );
    // blocked at once
    let g = send(r.admin, &req("POST", &format!("/block?id={id}&days=2"), &[], b""));
    assert_eq!(g.status, 200, "{}", g.text());
    // 2026-10-24 noon, two days on: 00:00 UTC of the 26th
    assert!(
        g.text().contains(&format!("NGFXE_GW_BLOCKS's {id}:2026-10-26")),
        "{}",
        g.text()
    );
    let g = post(&r, "198.51.100.70", &fetch(2, "http://wap.example/"));
    assert_eq!(g.status, 403);
    assert!(g.text().contains("blocked"), "{}", g.text());
    assert_eq!(g.header("access-control-allow-origin"), Some(APP), "the app reads why");
    assert_eq!(
        post(&r, "198.51.100.71", &fetch(3, "http://wap.example/")).status,
        200,
        "others served"
    );
    let blocks = send(r.admin, &req("GET", "/blocks", &[], b"")).text();
    assert!(blocks.contains(&format!("{id} until 2026-10-26")), "{blocks}");
    // the log: the refusal, never the id nor the address
    let lines = r.lines();
    assert!(lines.iter().any(|l| l.contains("outcome=refused-blocked")), "{lines:?}");
    assert!(
        !lines.iter().any(|l| l.contains(&id) || l.contains("198.51.100.70")),
        "{lines:?}"
    );
    // a restart: the entry keeps it
    let again = start(
        {
            let mut c = cfg();
            c.blocks = vec![(id.clone(), u64::MAX)];
            c
        },
        canned(),
    );
    assert_eq!(
        post(&again, "198.51.100.70", &fetch(4, "http://wap.example/")).status,
        403
    );
    // another key, another id: nobody blocked
    let other = start(
        {
            let mut c = prod();
            c.block_key = Some(BlockKey([8; 32]));
            c.blocks = vec![(id.clone(), u64::MAX)];
            c
        },
        canned(),
    );
    assert_eq!(
        post(&other, "198.51.100.70", &fetch(5, "http://wap.example/")).status,
        200
    );
    // lifted
    assert_eq!(
        send(r.admin, &req("POST", &format!("/unblock?id={id}"), &[], b"")).status,
        200
    );
    assert_eq!(post(&r, "198.51.100.70", &fetch(6, "http://wap.example/")).status, 200);
    assert_eq!(
        send(r.admin, &req("GET", &format!("/block?id={id}"), &[], b"")).status,
        405
    );
}

/// The operator's store: a client past its rate noted once, with its address and block id, read on the admin port alone;
/// a client past its day (anyone's busy hour) not noted; the log never names an address.
#[test]
fn an_abuser_is_kept_for_the_operator_alone() {
    let mut cfg = prod();
    cfg.limits.burst = 2;
    cfg.limits.client_day = 150;
    let r = start(cfg, canned());
    for k in 0..5 {
        let _ = post(&r, "198.51.100.80", &resolve(k, "wap.example"));
    }
    // a day used up: a page of 200 octets, past 150, then the day refused (within the burst)
    for k in 0..2 {
        let _ = post(&r, "198.51.100.81", &fetch(k, "http://wap.example/"));
    }
    let store = send(r.admin, &req("GET", "/abuse/2026-10-24", &[], b"")).text();
    let lines: Vec<&str> = store.lines().collect();
    assert_eq!(lines.len(), 1, "{store}");
    assert!(lines[0].contains(" address=198.51.100.80 limit=rate"), "{store}");
    let id = send(r.admin, &req("GET", "/block-id?address=198.51.100.80", &[], b"")).text();
    assert!(lines[0].contains(&format!(" block={} ", id.trim())), "{store}");
    assert!(!store.contains("198.51.100.81"), "a day used up is no abuse: {store}");
    // the operator's alone: not on the API's port, never in the log
    assert_eq!(send(r.api, &req("GET", "/abuse/2026-10-24", &[], b"")).status, 404);
    let log = r.lines();
    assert!(log.iter().any(|l| l.contains("outcome=refused-rate")), "{log:?}");
    assert!(log.iter().any(|l| l.contains("outcome=refused-client-day")), "{log:?}");
    // the shipped log's event: its time first, as every line's, then JSON, the day's hash alone
    let events: Vec<&String> = log.iter().filter(|l| l.contains(" {")).collect();
    assert_eq!(events.len(), 1, "{log:?}");
    let (time, json) = events[0].split_once(' ').unwrap();
    assert!(time.starts_with("2026-10-24T") && time.ends_with('Z'), "{}", events[0]);
    let e: serde_json::Value = serde_json::from_str(json).unwrap();
    assert_eq!(e["time"].as_str(), Some(time));
    assert_eq!(
        (e["event"].as_str(), e["limit"].as_str()),
        (Some("abuse"), Some("rate"))
    );
    assert!(
        lines[0].contains(&format!(" client={} ", e["client"].as_str().unwrap())),
        "{store}"
    );
    assert!(
        !events[0].contains(" block=") && !events[0].contains(id.trim()),
        "{}",
        events[0]
    );
    assert!(!log.iter().any(|l| l.contains("198.51.100.8")), "{log:?}");
    assert_eq!(send(r.admin, &req("GET", "/abuse/24-10-2026", &[], b"")).status, 404);
}

/// The metrics: a fetch, a refusal, an abuser counted; never a client, an address, a host or a path.
#[test]
fn the_metrics_count_what_happened_and_name_nobody() {
    let mut cfg = prod();
    cfg.limits.burst = 1;
    let r = start(cfg, canned());
    assert_eq!(post(&r, "198.51.100.110", &fetch(1, "http://wap.example/")).status, 200);
    assert_eq!(post(&r, "198.51.100.110", &fetch(2, "http://wap.example/")).status, 429);
    let text = send(r.admin, &req("GET", "/metrics", &[], b"")).text();
    for line in [
        "# TYPE ngfxe_gw_fetches_total counter",
        "ngfxe_gw_fetches_total{outcome=\"2xx\"} 1",
        "ngfxe_gw_fetch_bytes_total 200",
        "ngfxe_gw_fetch_seconds_count 1",
        "ngfxe_gw_refusals_total{kind=\"rate\"} 1",
        "ngfxe_gw_abuse_total{limit=\"rate\"} 1",
        "ngfxe_gw_ready 1",
        "ngfxe_gw_fetches_in_flight 0",
        "ngfxe_gw_info{version=",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    for never in ["198.51.100", "wap.example", "/api/"] {
        assert!(!text.contains(never), "{never}\n{text}");
    }
}

/// The metrics port: the admin port's `/metrics` and nothing else, so a scraper reaches no client's address and no
/// command; the admin port keeps every path.
#[test]
fn the_metrics_port_serves_the_metrics_alone() {
    let r = start(prod(), canned());
    assert_eq!(post(&r, "198.51.100.120", &fetch(1, "http://wap.example/")).status, 200);
    // the fetch's connection counts as open until the gateway has closed it, a moment after its answer: then every
    // figure stands
    let on_admin = || send(r.admin, &req("GET", "/metrics", &[], b""));
    wait_for("the fetch's connection counted closed", || {
        on_admin().text().contains("\nngfxe_gw_connections_open 0\n")
    });
    let on_admin = on_admin();
    let on_metrics = send(r.metrics, &req("GET", "/metrics", &[], b""));
    assert_eq!((on_admin.status, on_metrics.status), (200, 200));
    assert_eq!(on_metrics.text(), on_admin.text(), "the same text");
    assert!(on_metrics.text().contains("ngfxe_gw_fetches_total{outcome=\"2xx\"} 1"));
    let id = "0123456789abcdef";
    let block = format!("/block?id={id}&days=1");
    let unblock = format!("/unblock?id={id}");
    for (method, path) in [
        ("GET", "/abuse/2026-10-24"),
        ("GET", "/blocks"),
        ("GET", "/block-id?address=198.51.100.120"),
        ("POST", block.as_str()),
        ("POST", unblock.as_str()),
        ("GET", "/log/2026-10-24"),
        ("GET", "/livez"),
        ("GET", "/readyz"),
        ("POST", "/metrics"),
        ("GET", "/metrics/x"),
    ] {
        let g = send(r.metrics, &req(method, path, &[], b""));
        assert_eq!(g.status, 404, "{method} {path} on the metrics port");
        assert!(!g.text().contains("198.51.100"), "{method} {path}");
    }
    assert!(
        r.gw.blocks().list(r.clock.now_ms()).is_empty(),
        "no block through the metrics port"
    );
    // the admin port, unchanged
    for path in [
        "/livez",
        "/readyz",
        "/abuse/2026-10-24",
        "/blocks",
        "/block-id?address=198.51.100.120",
    ] {
        assert_eq!(send(r.admin, &req("GET", path, &[], b"")).status, 200, "{path}");
    }
    assert_eq!(send(r.admin, &req("POST", &block, &[], b"")).status, 200);
    assert_eq!(r.gw.blocks().list(r.clock.now_ms()).len(), 1);
}

/// The app's opt-in counts: a report added to the metrics (`204`, readable by the app), its keys fixed (`400`), its
/// type (`415`), the client's bucket (`429` with its wait), the gate and the method; nothing logged of them.
#[test]
fn the_apps_counts_are_added_and_nothing_logged() {
    let mut cfg = prod();
    cfg.count_models = vec![String::from("m1")];
    let r = start(cfg, canned());
    let body =
        br#"{"wire":1,"period_s":300,"speed":{"realtime":292,"75to97":8},"phones":{"m1":1,"zz":2},"dsp":{"lle":1}}"#;
    let counts = |body: &[u8], ct: &str, gate: bool| {
        let mut h = vec![origin(), format!("Content-Type: {ct}"), from("198.51.100.120")];
        if gate {
            h.push(cookie("code-now"));
        }
        send(r.api, &req("POST", COUNTS_V1, &h, body))
    };
    let g = counts(body, "text/plain;charset=UTF-8", true);
    assert_eq!(g.status, 204, "{}", g.text());
    assert_eq!(g.header("access-control-allow-origin"), Some(APP));
    let g = counts(br#"{"wire":1,"period_s":300,"id":"x"}"#, "application/json", true);
    assert_eq!(g.status, 400);
    assert!(g.text().contains("id: not a key"), "{}", g.text());
    assert_eq!(counts(body, "application/x-www-form-urlencoded", true).status, 415);
    assert_eq!(counts(body, "text/plain", false).status, 403, "the gate");
    assert_eq!(
        send(r.api, &req("GET", COUNTS_V1, &[origin(), cookie("code-now")], b"")).status,
        405
    );
    // three reports at once (the 400 spent one), then a wait
    assert_eq!(counts(body, "text/plain", true).status, 204);
    let g = counts(body, "text/plain", true);
    assert_eq!((g.status, g.header("retry-after")), (429, Some("300")));
    let text = send(r.admin, &req("GET", "/metrics", &[], b"")).text();
    for line in [
        "ngfxe_app_reports_total{outcome=\"ok\"} 2",
        "ngfxe_app_reports_total{outcome=\"bad\"} 2",
        "ngfxe_app_reports_total{outcome=\"refused\"} 1",
        "ngfxe_app_seconds_total 600",
        "ngfxe_app_speed_total{bucket=\"realtime\"} 584",
        "ngfxe_app_phones_total{model=\"m1\"} 2",
        "ngfxe_app_phones_total{model=\"other\"} 4",
        "ngfxe_app_dsp_total{mode=\"lle\"} 2",
    ] {
        assert!(text.contains(line), "{line}\n{text}");
    }
    assert!(!text.contains("zz"), "an unlisted model is other");
    // nothing logged of them but the gate's refusal
    let log = r.lines();
    assert!(log.iter().all(|l| l.contains("outcome=refused-gate")), "{log:?}");
}

/// A site on loopback for the hosted client: `/page`, `/move` (a 302 to it), `/echo` (a POST's body back), `/big`
/// (past a page's bound), every answer kept alive; the connections it took counted.
fn site() -> (u16, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let conns = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&conns);
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            counted.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                let mut c = c;
                loop {
                    let mut head = Vec::new();
                    let mut b = [0u8; 1];
                    while !head.ends_with(b"\r\n\r\n") {
                        if c.read(&mut b).unwrap_or(0) == 0 {
                            return;
                        }
                        head.push(b[0]);
                    }
                    let head = String::from_utf8_lossy(&head).into_owned();
                    let len: usize = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().to_owned())
                        })
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0);
                    let mut body = vec![0u8; len];
                    if c.read_exact(&mut body).is_err() {
                        return;
                    }
                    let path = head.split(' ').nth(1).unwrap_or("/").to_owned();
                    let (status, extra, out): (&str, String, Vec<u8>) = match path.as_str() {
                        "/page" => ("200 OK", String::new(), b"hello".to_vec()),
                        "/move" => ("302 Found", String::from("Location: /page\r\n"), b"moved".to_vec()),
                        "/echo" => ("200 OK", String::new(), body),
                        "/big" => ("200 OK", String::new(), vec![b'b'; 600 * 1024]),
                        _ => ("404 Not Found", String::new(), Vec::new()),
                    };
                    let resp = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nSet-Cookie: s=1\r\n{extra}Content-Length: {}\r\n\r\n",
                        out.len()
                    );
                    if c.write_all(resp.as_bytes()).is_err() || c.write_all(&out).is_err() {
                        return;
                    }
                }
            });
        }
    });
    (port, conns)
}

/// A site that holds every page until `let_go`, counting the pages at it now and the most at once.
fn held_site() -> (u16, Arc<AtomicBool>, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let let_go = Arc::new(AtomicBool::new(false));
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (held, at, top) = (Arc::clone(&let_go), Arc::clone(&now), Arc::clone(&most));
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let (held, at, top) = (Arc::clone(&held), Arc::clone(&at), Arc::clone(&top));
            std::thread::spawn(move || {
                let mut head = Vec::new();
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if c.read(&mut b).unwrap_or(0) == 0 {
                        return;
                    }
                    head.push(b[0]);
                }
                top.fetch_max(at.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                while !held.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                at.fetch_sub(1, Ordering::SeqCst);
                let _ = c.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello");
            });
        }
    });
    (port, let_go, now, most)
}

/// A hosted fetch past its site's share waits a moment on the client's runtime, keeping its place among the fetches in
/// flight: refused `429` when no place comes (counted as a wait refused), served when one does; the site never sees
/// more than its share.
#[test]
fn a_hosted_fetch_past_its_sites_share_waits_its_moment() {
    let (port, let_go, at_site, most) = held_site();
    let mut hosted = Hosted::new(Guard {
        own: Vec::new(),
        loopback: true,
    });
    hosted.ports.push(port);
    hosted.lookup = Some(Arc::new(Table {
        names: vec![("site.example", vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]])],
        asked: Mutex::default(),
    }) as Arc<dyn Lookup>);
    let r = Arc::new(start(
        prod(),
        HostedClient::new(LIMITS, hosted).expect("the fetches' runtime"),
    ));
    let url = format!("http://site.example:{port}/page");
    let mut waiting = Vec::new();
    for c in 0..8 {
        let (r, url) = (Arc::clone(&r), url.clone());
        waiting.push(std::thread::spawn(move || {
            post(&r, &format!("192.0.{c}.1"), &fetch(c, &url)).status
        }));
    }
    wait_for("eight at the site", || at_site.load(Ordering::SeqCst) == 8);
    let t0 = Instant::now();
    let g = post(&r, "192.0.9.1", &fetch(9, &url));
    assert_eq!((g.status, g.header("access-control-allow-origin")), (429, Some(APP)));
    assert!(
        g.text().contains("this site has as many pages in flight"),
        "{}",
        g.text()
    );
    assert!(t0.elapsed() >= SITE_WAIT, "refused after {:?}", t0.elapsed());
    let text = send(r.admin, &req("GET", "/metrics", &[], b"")).text();
    assert!(text.contains("ngfxe_gw_site_waits_total{end=\"refused\"} 1"), "{text}");
    assert!(
        text.contains("ngfxe_gw_refusals_total{kind=\"host-in-flight\"} 1"),
        "{text}"
    );
    // the next waits too, and is served once the site lets go
    let (next, url2) = (Arc::clone(&r), url.clone());
    waiting.push(std::thread::spawn(move || {
        post(&next, "192.0.10.1", &fetch(10, &url2)).status
    }));
    wait_for("nine in flight", || r.gw.limiter().in_flight() == 9);
    let_go.store(true, Ordering::SeqCst);
    for w in waiting {
        assert_eq!(w.join().unwrap(), 200);
    }
    assert_eq!(most.load(Ordering::SeqCst), 8, "the site saw no more than its share");
}

/// The hosted client's fetches run on its own runtime: a task awaited on another runtime (the front's; here a test's)
/// runs on one of the client's threads; dropping the client on another runtime's thread shuts its own down without
/// waiting.
#[test]
fn the_hosted_clients_fetches_run_on_its_own_runtime() {
    let (port, _) = site();
    let mut hosted = Hosted::new(Guard {
        own: Vec::new(),
        loopback: true,
    });
    hosted.ports.push(port);
    hosted.lookup = Some(Arc::new(Table {
        names: vec![("site.example", vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]])],
        asked: Mutex::default(),
    }) as Arc<dyn Lookup>);
    let c = HostedClient::new(LIMITS, hosted).expect("the fetches' runtime");
    let front = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let req = NetRequest {
        id: 7,
        ask: NetAsk::Fetch {
            method: NetMethod::Get,
            url: format!("http://site.example:{port}/page"),
            headers: Vec::new(),
            body: Vec::new(),
        },
    };
    let fetcher = c.fetcher();
    let (thread, a) = front
        .block_on(c.apart(async move {
            let a = fetcher.answer(&req).await;
            (std::thread::current().name().map(str::to_owned), a)
        }))
        .expect("the fetch's task");
    assert_eq!((thread.as_deref(), a.id), (Some("ngfxe-gateway-fetch"), 7));
    match a.outcome {
        NetOutcome::Page { status, body, .. } => assert_eq!((status, body.as_slice()), (200, &b"hello"[..])),
        o => panic!("{o:?}"),
    }
    front.block_on(async move { drop(c) });
}

/// A page asked by its address (`http://a.b.c.d/`, as a person types one on a phone) is fetched through the guard like
/// a name's addresses and counted among the client's far addresses, the relay's bound: past it the fetch is refused
/// `429` (a scan's mark, logged and noted as the relay's is), and the relay's own check of the same client refuses
/// too. A page asked by name is not counted. A local gateway's loopback (`Guard::loopback`) reaches the test's site by
/// `127.0.0.1` on its own port.
#[test]
fn a_page_asked_by_its_address_is_one_of_the_clients_far_addresses() {
    let (port, _) = site();
    let table = Arc::new(Table {
        names: vec![("site.example", vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]])],
        asked: Mutex::default(),
    });
    let mut hosted = Hosted::new(Guard {
        own: Vec::new(),
        loopback: true,
    });
    hosted.ports.push(port);
    hosted.lookup = Some(Arc::clone(&table) as Arc<dyn Lookup>);
    let mut cfg = prod();
    cfg.limits.burst = 1000;
    cfg.limits.relay_destinations = 3;
    let r = start(cfg, HostedClient::new(LIMITS, hosted).expect("the fetches' runtime"));
    let client = "198.51.100.140";
    let ask = |id: u32, url: String| post(&r, client, &fetch(id, &url));
    // the page by its address: fetched; again: the same far address, counted once
    for id in [1, 2] {
        match ask(id, format!("http://127.0.0.1:{port}/page")).answer().outcome {
            NetOutcome::Page { status, body, .. } => assert_eq!((status, body.as_slice()), (200, &b"hello"[..])),
            o => panic!("{o:?}"),
        }
    }
    // two more addresses (nobody listens there: refused), the bound's three
    for (id, a) in [(3, "127.0.0.2"), (4, "127.0.0.3")] {
        let got = ask(id, format!("http://{a}:{port}/page"));
        assert_eq!(got.status, 200, "{a}: {}", got.text());
    }
    // a fourth: refused before any fetch, as the relay refuses a fourth far address
    let past = ask(5, format!("http://127.0.0.4:{port}/page"));
    assert_eq!(past.status, 429, "{}", past.text());
    assert!(past.text().contains("too many sites"), "{}", past.text());
    assert!(past.header("retry-after").is_some());
    // the relay's own check of the client sees the same bound
    let now = r.clock.now_ms();
    assert!(
        r.gw.limiter()
            .admit_far(&Key::from(client), [127, 0, 0, 5], now)
            .is_err(),
        "the relay's links share the bound"
    );
    assert!(
        r.gw.limiter()
            .admit_far(&Key::from(client), [127, 0, 0, 2], now)
            .is_ok(),
        "an address reached already"
    );
    // a page asked by a name is no far address of the bound
    match ask(6, format!("http://site.example:{port}/page")).answer().outcome {
        NetOutcome::Page { status, .. } => assert_eq!(status, 200),
        o => panic!("{o:?}"),
    }
    // the log's refusal and the abuse store's line, as the relay's
    let log = r.lines();
    assert!(
        log.iter().any(|l| l.contains("outcome=refused-destinations")),
        "{log:?}"
    );
    let store = send(r.admin, &req("GET", "/abuse/2026-10-24", &[], b"")).text();
    assert!(
        store.contains(&format!(" address={client} limit=destinations")),
        "{store}"
    );
}

/// The hosted client on the runtime: a page, a redirect followed, a POST's body, a page past its bound, a connection
/// kept for the next fetch to its site.
#[test]
fn the_hosted_client_fetches_pages_follows_redirects_and_keeps_its_connections() {
    let (port, conns) = site();
    let table = Arc::new(Table {
        names: vec![("site.example", vec![vec![IpAddr::V4(Ipv4Addr::LOCALHOST)]])],
        asked: Mutex::default(),
    });
    let mut hosted = Hosted::new(Guard {
        own: Vec::new(),
        loopback: true,
    });
    hosted.ports.push(port);
    hosted.lookup = Some(Arc::clone(&table) as Arc<dyn Lookup>);
    let mut cfg = prod();
    cfg.limits.burst = 1000;
    let r = start(cfg, HostedClient::new(LIMITS, hosted).expect("the fetches' runtime"));
    let page = |id: u32, url: String| match post(&r, "198.51.100.130", &fetch(id, &url)).answer().outcome {
        NetOutcome::Page {
            status,
            url,
            body,
            set_cookies,
            ..
        } => (status, url, body, set_cookies),
        o => panic!("{url}: {o:?}"),
    };
    let base = format!("http://site.example:{port}");
    let (status, _, body, cookies) = page(1, format!("{base}/page"));
    assert_eq!(
        (status, body.as_slice(), cookies.as_slice()),
        (200, &b"hello"[..], &[String::from("s=1")][..])
    );
    let (status, url, body, _) = page(2, format!("{base}/move"));
    assert_eq!(
        (status, url.as_str(), body.as_slice()),
        (200, format!("{base}/page").as_str(), &b"hello"[..])
    );
    let echoed = NetRequest {
        id: 3,
        ask: NetAsk::Fetch {
            method: NetMethod::Post,
            url: format!("{base}/echo"),
            headers: vec![(String::from("Content-Type"), String::from("text/plain"))],
            body: b"posted".to_vec(),
        },
    };
    match post(&r, "198.51.100.130", &ngfxe_emu_proto::encode_value(&echoed).unwrap())
        .answer()
        .outcome
    {
        NetOutcome::Page { body, .. } => assert_eq!(body, b"posted"),
        o => panic!("{o:?}"),
    }
    assert_eq!(
        failure(&post(&r, "198.51.100.130", &fetch(4, &format!("{base}/big"))).answer()),
        NetFailure::TooLarge
    );
    // the GETs shared a kept connection (the POST's is its own, the page past its bound's dropped)
    let before = conns.load(Ordering::SeqCst);
    for k in 0..5 {
        let _ = page(10 + k, format!("{base}/page"));
    }
    assert!(
        conns.load(Ordering::SeqCst) <= before + 1,
        "{} connections for five pages",
        conns.load(Ordering::SeqCst) - before
    );
}
