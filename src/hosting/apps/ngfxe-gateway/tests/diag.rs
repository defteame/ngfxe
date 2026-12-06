// SPDX-License-Identifier: MPL-2.0

//! A development build's diagnostics over loopback (`POST /api/diag/v1`, `src/diag.rs`): unknown (`404`) unless the
//! gateway takes them; taken in dev through the gate and from the app's origin, each event one JSON line in the log
//! (its kind, its session, its fields; an unread field dropped; never the client's address or hash); refused past
//! its size (`413`), past the client's bucket (`429` with `Retry-After`), of another type (`415`), or not a batch
//! (`400`); each answer to the app's origin, a refusal too, readable by its cross-origin isolated page. A prod gateway
//! never starts with them (`src/config.rs`'s test).

use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use ngfxe_digest::sha256;
use ngfxe_gateway::{Config, DIAG_MAX, DIAG_V1, Env, Gate, Source};
use ngfxe_host_fetch::Canned;

mod support;

use support::Running;

/// The development app's origin.
const APP: &str = "https://app-dev.ngfxe.com";

/// Its access code's cookie.
const COOKIE: &str = "__Secure-ngfxe_code_dev";

const SESSION: &str = "3f2a9c1b0d4e5f67";

/// Dev's configuration on its own loopback ports, the gate on a code, the diagnostics on as `diag` says.
fn dev(diag: bool) -> Config {
    let mut c = support::prod(Source::Network);
    c.env = Env::Dev;
    c.origin = APP.to_owned();
    c.cookie = COOKIE.to_owned();
    c.gate = Gate::Hashes(vec![sha256(b"code-now")]);
    c.diag = diag;
    c
}

/// A gateway of `cfg` over a canned internet of no pages.
fn start(cfg: Config) -> Running {
    support::start(cfg, Arc::new(Canned::new()))
}

/// An answer's status, its headers (names lower case) and its body.
fn send(addr: SocketAddr, raw: &[u8]) -> (u16, Vec<(String, String)>, String) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    s.write_all(raw).unwrap();
    // by its length: a 204 carries none (RFC 9110 §8.6)
    let g = support::read_one(&mut s, |status| status == 204);
    let body = g.text();
    (g.status, g.headers, body)
}

/// A POST of `body` to the diagnostics' path, from client `ip`, with the app's origin and the gate's cookie.
fn post(r: &Running, ip: &str, ct: &str, body: &str) -> (u16, Vec<(String, String)>, String) {
    let lines = format!("Origin: {APP}\r\nCookie: {COOKIE}=code-now\r\n");
    post_with(r, ip, &lines, ct, body)
}

/// A POST of `body` to the diagnostics' path, from client `ip`, with the header lines `lines` (its origin, its cookie).
fn post_with(r: &Running, ip: &str, lines: &str, ct: &str, body: &str) -> (u16, Vec<(String, String)>, String) {
    let head = format!(
        "POST {DIAG_V1} HTTP/1.1\r\nHost: gw-dev.ngfxe.com\r\n{lines}CF-Connecting-IP: {ip}\r\nContent-Type: {ct}\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    send(r.api, format!("{head}{body}").as_bytes())
}

/// An answer's header, by its lower-case name.
fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn batch(seq: u64, events: &str) -> String {
    format!(r#"{{"wire":1,"session":"{SESSION}","seq":{seq},"events":[{events}]}}"#)
}

#[test]
fn unknown_unless_the_gateway_takes_them() {
    let r = start(dev(false));
    let (status, _, _) = post(
        &r,
        "198.51.100.7",
        "text/plain",
        &batch(0, r#"{"kind":"bars","shown":true}"#),
    );
    assert_eq!(status, 404);
}

#[test]
fn each_event_is_one_line_its_unknown_fields_dropped_no_address() {
    let r = start(dev(true));
    let body = batch(
        3,
        r#"{"kind":"beat","t":40012,"speed_pct":99,"wasm_mb":182.5,"est":{"layer_mb":96.4},"secret":"x"},
           {"kind":"error","source":"window","message":"failed at 192.0.2.44"},
           {"kind":"nope","t":1}"#,
    );
    let (status, headers, text) = post(&r, "198.51.100.7", "text/plain", &body);
    assert_eq!(status, 204, "{text}");
    assert!(
        headers
            .iter()
            .any(|(k, v)| k == "access-control-allow-origin" && v == APP)
    );
    let lines: Vec<serde_json::Value> = r
        .lines()
        .iter()
        .filter(|l| l.contains("\"event\":\"diag\""))
        .map(|l| serde_json::from_str(l.split_once(' ').unwrap().1).unwrap())
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    let beat = &lines[0];
    assert_eq!(
        (&beat["env"], &beat["kind"], &beat["session"], &beat["seq"]),
        (&"dev".into(), &"beat".into(), &SESSION.into(), &3.into())
    );
    assert_eq!(beat["est"]["layer_mb"], 96.4);
    assert!(beat.get("secret").is_none());
    assert_eq!(lines[1]["message"], "failed at <ip>");
    for l in r.lines().iter().filter(|l| l.contains("diag")) {
        assert!(!l.contains("198.51.100.7") && !l.contains("client"), "{l}");
    }
}

#[test]
fn its_bounds_type_and_bucket() {
    let r = start(dev(true));
    let big = "a".repeat(DIAG_MAX + 1);
    assert_eq!(post(&r, "198.51.100.8", "text/plain", &big).0, 413);
    assert_eq!(
        post(&r, "198.51.100.8", "application/x-www-form-urlencoded", "a=1").0,
        415
    );
    assert_eq!(post(&r, "198.51.100.8", "text/plain", "{\"wire\":1}").0, 400);
    let ok = batch(0, r#"{"kind":"bars","shown":true}"#);
    // the bucket: twenty, then refused with the wait
    let mut refused = None;
    for _ in 0..25 {
        let (status, headers, _) = post(&r, "198.51.100.9", "text/plain", &ok);
        if status == 429 {
            refused = headers.into_iter().find(|(k, _)| k == "retry-after");
            break;
        }
        assert_eq!(status, 204);
    }
    assert!(refused.is_some(), "the bucket refuses past its burst, with Retry-After");
    assert_eq!(post(&r, "198.51.100.10", "text/plain", &ok).0, 204, "another client");
}

#[test]
fn every_answer_to_the_app_is_readable_under_its_isolation() {
    // the app's page is cross-origin isolated (`require-corp`): it reads an answer sent in CORS mode by the app's origin
    // and credentials, and one sent without (a beacon) by the resource policy; a refusal as well as a batch taken
    let on = start(dev(true));
    let off = start(dev(false));
    let ok = batch(0, r#"{"kind":"bars","shown":true}"#);
    let (ip, plain) = ("198.51.100.22", "text/plain");
    let no_code = post_with(&on, ip, &format!("Origin: {APP}\r\n"), plain, &ok);
    let busy = (0..25)
        .map(|_| post(&on, "198.51.100.23", plain, &ok))
        .find(|a| a.0 == 429)
        .expect("the bucket refuses past its burst");
    let big = "a".repeat(DIAG_MAX + 1);
    let form = "application/x-www-form-urlencoded";
    let answers = [
        ("taken", 204, post(&on, ip, plain, &ok)),
        ("off", 404, post(&off, ip, plain, &ok)),
        ("no code", 403, no_code),
        ("too large", 413, post(&on, ip, plain, &big)),
        ("another type", 415, post(&on, ip, form, "a=1")),
        ("not a batch", 400, post(&on, ip, plain, "{\"wire\":1}")),
        ("busy", 429, busy),
    ];
    for (why, want, (status, headers, _)) in &answers {
        assert_eq!(status, want, "{why}");
        for (k, v) in [
            ("access-control-allow-origin", APP),
            ("access-control-allow-credentials", "true"),
            ("access-control-expose-headers", "Retry-After"),
            ("cross-origin-resource-policy", "same-site"),
            ("vary", "Origin"),
        ] {
            assert_eq!(header(headers, k), Some(v), "{why}: {k}");
        }
    }
    // a preflight from the app's origin is answered for it
    let pre = format!(
        "OPTIONS {DIAG_V1} HTTP/1.1\r\nHost: gw-dev.ngfxe.com\r\nOrigin: {APP}\r\nAccess-Control-Request-Method: POST\r\n\
         Access-Control-Request-Headers: content-type\r\nConnection: close\r\n\r\n"
    );
    let (status, headers, _) = send(on.api, pre.as_bytes());
    assert_eq!(status, 204);
    assert_eq!(header(&headers, "access-control-allow-origin"), Some(APP));
    assert_eq!(header(&headers, "access-control-allow-credentials"), Some("true"));
    // another origin: refused without CORS, the resource policy kept
    let evil = format!("Origin: https://evil.example\r\nCookie: {COOKIE}=code-now\r\n");
    let (status, headers, _) = post_with(&on, "198.51.100.24", &evil, "text/plain", &ok);
    assert_eq!(status, 403);
    assert_eq!(header(&headers, "access-control-allow-origin"), None);
    assert_eq!(header(&headers, "cross-origin-resource-policy"), Some("same-site"));
}
