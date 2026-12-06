// SPDX-License-Identifier: MPL-2.0

//! The admin port, reachable inside the server only (the fence lets nothing but the node reach it; operators use
//! `kubectl port-forward`): `/livez` (the process answers), `/readyz` (the API listens; falls at the stop), `/metrics`
//! ([`crate::metrics`]), with `NGFXE_GW_LOG_DIR` a day's log (`/log/<YYYY-MM-DD>`), and the operator's commands
//! ([`crate::blocks`]): `/abuse/<YYYY-MM-DD>`, `/block-id`, `/block`, `/unblock`, `/blocks`. Plain HTTP/1.1 by hand:
//! one request head of at most 1 KiB read within 5 s, its answer written, the connection closed.
//!
//! The metrics port (`NGFXE_GW_METRICS_PORT`) is served the same way and answers `GET /metrics` alone, the admin port's
//! text; anything else is `404`. A scraper is let reach it, never the admin port's addresses and commands.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

use crate::Gateway;
use crate::days::DayLines;

/// The admin port's requests answered at once at most \[S\]; past them a connection is closed unanswered, so a slow
/// client never holds the probes behind it.
const ADMIN_MAX: usize = 4;

/// Which port a listener serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Port {
    /// The admin port: every path above.
    Admin,
    /// The metrics port: `GET /metrics` alone.
    Metrics,
}

/// Serves the port: one request per connection, each on its own task, four at once.
pub(crate) async fn serve(l: TcpListener, ready: Arc<AtomicBool>, gw: Arc<Gateway>, port: Port) {
    let busy = Arc::new(Semaphore::new(ADMIN_MAX));
    loop {
        let Ok((s, _)) = l.accept().await else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        let Ok(permit) = Arc::clone(&busy).try_acquire_owned() else {
            continue;
        };
        let (ready, gw) = (Arc::clone(&ready), Arc::clone(&gw));
        tokio::spawn(async move {
            let _permit = permit;
            let _ = tokio::time::timeout(Duration::from_secs(60), request(s, &ready, &gw, port)).await;
        });
    }
}

/// An answer's head.
fn answer_head(status: u16, len: u64) -> String {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        405 => "Method Not Allowed",
        503 => "Service Unavailable",
        _ => "Not Found",
    };
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
    )
}

/// A short answer, and the connection closed.
async fn answer(s: &mut TcpStream, status: u16, body: &str) {
    let _ = s.write_all(answer_head(status, body.len() as u64).as_bytes()).await;
    let _ = s.write_all(body.as_bytes()).await;
    let _ = s.shutdown().await;
}

/// A day's lines (the log's, the abuse store's): those in memory, or a whole file streamed (it may be far larger than
/// the container's memory).
async fn day_lines(s: &mut TcpStream, lines: DayLines) {
    let path = match lines {
        DayLines::File(path) => path,
        DayLines::Text(text) => return answer(s, 200, &text).await,
        DayLines::NotADay => return answer(s, 404, "a day is YYYY-MM-DD\n").await,
    };
    let file = tokio::fs::File::open(path).await.ok();
    let len = match &file {
        Some(f) => f.metadata().await.ok().map(|m| m.len()),
        None => None,
    };
    match (file, len) {
        (Some(f), Some(len)) => {
            if s.write_all(answer_head(200, len).as_bytes()).await.is_ok() {
                let _ = tokio::io::copy(&mut f.take(len), s).await;
            }
            let _ = s.shutdown().await;
        }
        _ => answer(s, 404, "no lines of that day\n").await,
    }
}

/// A day, `YYYY-MM-DD`, of `ms`.
fn day_of(ms: u64) -> String {
    ngfxe_host::clock::date_text(i64::try_from(ms / crate::limits::DAY_MS).unwrap_or(0))
}

/// A request's head into `buf`, read until its empty line, the buffer's end or the stream's: its length.
async fn read_head(s: &mut TcpStream, buf: &mut [u8]) -> usize {
    let mut n = 0;
    while n < buf.len() {
        match s.read(&mut buf[n..]).await {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
        let head = &buf[..n];
        if head.windows(4).any(|w| w == b"\r\n\r\n") || head.windows(2).any(|w| w == b"\n\n") {
            break;
        }
    }
    n
}

/// One request.
async fn request(mut s: TcpStream, ready: &AtomicBool, gw: &Gateway, port: Port) {
    let mut buf = [0u8; 1024];
    let Ok(n) = tokio::time::timeout(Duration::from_secs(5), read_head(&mut s, &mut buf)).await else {
        return;
    };
    let text = String::from_utf8_lossy(&buf[..n]);
    let mut first = text.lines().next().unwrap_or_default().split(' ');
    let (method, target) = (first.next().unwrap_or_default(), first.next().unwrap_or_default());
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if port == Port::Metrics {
        return match (method, path) {
            ("GET", "/metrics") => answer(&mut s, 200, &gw.render_metrics(ready.load(Ordering::SeqCst))).await,
            _ => answer(&mut s, 404, "no such path").await,
        };
    }
    let arg = |name: &str| {
        query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v)
    };
    let now = gw.clock().now_ms();
    if let Some(day) = path.strip_prefix("/log/")
        && let Some(lines) = gw.config().log_day(day)
    {
        if method != "GET" {
            return answer(&mut s, 405, "GET\n").await;
        }
        return day_lines(&mut s, lines).await;
    }
    // the operator's: never shipped, never on the API's port
    if let Some(day) = path.strip_prefix("/abuse/") {
        if method != "GET" {
            return answer(&mut s, 405, "GET\n").await;
        }
        return day_lines(&mut s, gw.abuse().day(day)).await;
    }
    let (status, body) = match (method, path) {
        ("GET", "/livez") => (200, String::from("live")),
        ("GET", "/metrics") => (200, gw.render_metrics(ready.load(Ordering::SeqCst))),
        ("GET", "/readyz") if ready.load(Ordering::SeqCst) => (200, String::from("ready")),
        ("GET", "/readyz") => (503, String::from("not ready")),
        ("GET", "/block-id") => {
            let client = match (arg("client"), arg("address").and_then(|a| a.parse::<IpAddr>().ok())) {
                (Some(hash), _) => gw.log().who(hash, now),
                (None, Some(ip)) => Some(crate::limits::Key::of(ip).client),
                (None, None) => None,
            };
            match client {
                Some(c) => (200, format!("{}\n", gw.blocks().id(&c))),
                None => (404, String::from("no client of that hash today (or ?address=<ip>)\n")),
            }
        }
        ("POST", "/block") => {
            let days = arg("days").map_or(Some(crate::blocks::BLOCK_DAYS), |d| d.parse::<u64>().ok());
            match (arg("id").filter(|i| crate::blocks::is_id(i)), days) {
                (Some(id), Some(days @ 1..=crate::blocks::BLOCK_DAYS_MAX)) => {
                    // to 00:00 UTC of the day it ends, as NGFXE_GW_BLOCKS writes it
                    let day = (now / crate::limits::DAY_MS).saturating_add(days);
                    let until = day.saturating_mul(crate::limits::DAY_MS);
                    gw.blocks().block(id, until);
                    let end = day_of(until);
                    (
                        200,
                        format!(
                            "blocked {id} until {end} 00:00 UTC; kept across restarts by NGFXE_GW_BLOCKS's {id}:{end}\n"
                        ),
                    )
                }
                _ => (
                    400,
                    format!(
                        "POST /block?id=<16 hexadecimal digits>&days=<1 to {}>\n",
                        crate::blocks::BLOCK_DAYS_MAX
                    ),
                ),
            }
        }
        ("POST", "/unblock") => match arg("id") {
            Some(id) if gw.blocks().unblock(id) => (
                200,
                format!("{id} unblocked until a restart: take it out of NGFXE_GW_BLOCKS too\n"),
            ),
            _ => (404, String::from("no such block\n")),
        },
        ("GET", "/blocks") => {
            let mut out = String::new();
            for (id, b) in gw.blocks().list(now) {
                let end = if b.until == u64::MAX {
                    String::from("no end")
                } else {
                    format!("until {}", day_of(b.until))
                };
                let kept = if b.kept { "NGFXE_GW_BLOCKS" } else { "the admin port's" };
                out.push_str(&format!("{id} {end} {kept}\n"));
            }
            (200, out)
        }
        (_, "/block" | "/unblock") => (405, String::from("POST\n")),
        _ => (404, String::from("no such path")),
    };
    answer(&mut s, status, &body).await;
}

/// `ngfxe-gateway health`: asks `addr`'s `/readyz` (Compose's health check; distroless has no shell).
///
/// # Errors
///
/// It did not answer ready.
pub fn health(addr: SocketAddr) -> Result<(), String> {
    use std::io::{Read as _, Write as _};
    let mut s =
        std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|e| format!("{addr}: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    write!(s, "GET /readyz HTTP/1.1\r\nHost: health\r\nConnection: close\r\n\r\n").map_err(|e| e.to_string())?;
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    if out.starts_with("HTTP/1.1 200") {
        Ok(())
    } else {
        Err(format!("{addr}: {}", out.lines().next().unwrap_or("no answer")))
    }
}
