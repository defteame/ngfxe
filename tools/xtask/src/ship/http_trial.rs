// SPDX-License-Identifier: MPL-2.0

//! What an HTTP trial of the hosted site's servers asks and tallies -- `gateway image`'s tests of the relay's image
//! and `app local-trial`'s of the local stack: a request on a connection of its own, its answer read whole
//! ([`raw`], [`Got`], [`header`]), the gateway's internet API asked as a page asks it ([`fetch_from`]), a loopback
//! port ([`addr`]), a wait for a condition ([`wait`]), and the checks' tally, one line each ([`Checks`]).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use ngfxe_emu_proto::payload::{NetAnswer, NetAsk, NetMethod, NetRequest};

/// The checks' tally: each check's line as it is asked, and the closing line.
pub(crate) struct Checks {
    /// The command's name, at the head of each line.
    label: &'static str,
    passed: usize,
    failed: Vec<String>,
}

impl Checks {
    pub(crate) fn new(label: &'static str) -> Checks {
        Checks {
            label,
            passed: 0,
            failed: Vec::new(),
        }
    }

    pub(crate) fn check(&mut self, what: &str, ok: bool) {
        println!("{}: {} {what}", self.label, if ok { "ok  " } else { "FAIL" });
        if ok {
            self.passed += 1;
        } else {
            self.failed.push(what.to_owned());
        }
    }

    /// A check that could not be asked here: said loudly, neither passed nor failed.
    pub(crate) fn skip(&self, what: &str, why: &str) {
        println!("{}: SKIP {what}: {why}", self.label);
    }

    pub(crate) fn report(&self) -> Result<bool> {
        println!(
            "{}: {} checks passed, {} failed{}",
            self.label,
            self.passed,
            self.failed.len(),
            if self.failed.is_empty() {
                String::new()
            } else {
                format!(": {}", self.failed.join("; "))
            }
        );
        Ok(self.failed.is_empty())
    }
}

pub(crate) fn addr(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

pub(crate) fn wait(limit: Duration, f: impl Fn() -> bool) -> bool {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

/// An answer: status, headers (names lower case), body.
pub(crate) type Got = (u16, Vec<(String, String)>, Vec<u8>);

pub(crate) fn header<'a>(h: &'a [(String, String)], name: &str) -> Option<&'a str> {
    h.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

/// One request on a connection of its own (closed after it), its answer read to the end.
pub(crate) fn raw(to: SocketAddr, req: &[u8]) -> Result<Got> {
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(3))?;
    s.set_read_timeout(Some(Duration::from_secs(30)))?;
    s.write_all(req)?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf)?;
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n").context("no head")?;
    let head = String::from_utf8_lossy(&buf[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .context("no status")?;
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    Ok((status, headers, buf[end + 4..].to_vec()))
}

/// … from the page of `origin`.
pub(crate) fn fetch_from(to: SocketAddr, origin: &str, url: &str) -> Result<NetAnswer> {
    let body = ngfxe_emu_proto::encode_value(&NetRequest {
        id: 1,
        ask: NetAsk::Fetch {
            method: NetMethod::Get,
            url: url.to_owned(),
            headers: Vec::new(),
            body: Vec::new(),
        },
    })
    .map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let mut req = format!(
        "POST /api/internet/v1 HTTP/1.1\r\nHost: gw\r\nOrigin: {origin}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .into_bytes();
    req.extend_from_slice(&body);
    let (status, _, body) = raw(to, &req)?;
    if status != 200 {
        bail!("{url}: {status} {}", String::from_utf8_lossy(&body));
    }
    ngfxe_emu_proto::decode_value(&body).map_err(|e| anyhow::anyhow!("{url}: {e:?}"))
}
