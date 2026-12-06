// SPDX-License-Identifier: MPL-2.0

//! **HTTP servers for a test** on a free loopback port: each connection on its own thread, one request, closed;
//! a server lives as long as the test's process. A page and its files are served by `vite preview`
//! (`ngfxe_tests::web`); nothing here is a server of ngfxe's.
//!
//! - [`serve_folder`]: a published images folder at a prefix — `GET` and `HEAD`, a file's byte ranges
//!   (`Range: bytes=N-[M]`), the bytes as they are (no content coding), a `404` for anything else — for the trials
//!   whose client fetches images and needs no page (the CLI's `images fetch`, the desktop's core, `@ngfxe/core` under
//!   Node). [`serve_folder_counted`] counts every request it took.
//! - [`serve_routes`]: a fixed answer by path and every request kept, for an HTTP client's tests (the fetcher's, the
//!   gateway's hosted client's).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The type a file is sent as, by its extension.
fn kind(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("json") => "application/json",
        Some("gz") => "application/gzip",
        _ => "application/octet-stream",
    }
}

fn answer(mut s: &TcpStream, status: &str, head: &[(String, String)], body: &[u8], send_body: bool) {
    let mut out = format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in head {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    let _ = s.write_all(out.as_bytes());
    if send_body {
        let _ = s.write_all(body);
    }
    end(s);
}

/// Ends an answer with a FIN: the client's read ends here even while another handle to the socket lives on.
fn end(s: &TcpStream) {
    let _ = s.shutdown(Shutdown::Write);
}

fn connection(dir: &Path, prefix: &str, s: TcpStream) {
    let mut r = BufReader::new(&s);
    let mut line = String::new();
    if r.read_line(&mut line).is_err() {
        return;
    }
    let mut range = None;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).is_err() || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':')
            && k.trim().eq_ignore_ascii_case("range")
        {
            range = Some(v.trim().to_owned());
        }
    }
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let head_only = method == "HEAD";
    let path = target.split('?').next().unwrap_or("");
    let file = path
        .strip_prefix(prefix)
        .filter(|rel| !rel.is_empty() && !rel.split('/').any(|p| p.is_empty() || p == "." || p == ".."))
        .map(|rel| dir.join(rel))
        .filter(|f| f.is_file());
    let (Some(file), true) = (file, method == "GET" || head_only) else {
        answer(&s, "404 Not Found", &[], b"no such file\n", true);
        return;
    };
    let Ok(bytes) = std::fs::read(&file) else {
        answer(&s, "404 Not Found", &[], b"no such file\n", true);
        return;
    };
    let size = bytes.len();
    let mut head = vec![
        (String::from("Content-Type"), kind(&file).to_owned()),
        (String::from("Accept-Ranges"), String::from("bytes")),
    ];
    let wanted = range.as_deref().and_then(|r| r.strip_prefix("bytes=")).and_then(|r| {
        let (a, b) = r.split_once('-')?;
        let start: usize = a.parse().ok()?;
        let end: usize = if b.is_empty() {
            size.checked_sub(1)?
        } else {
            b.parse::<usize>().ok()?.min(size.checked_sub(1)?)
        };
        Some((start, end))
    });
    match (range.is_some(), wanted) {
        (true, Some((start, end))) if start <= end && end < size => {
            head.push((String::from("Content-Range"), format!("bytes {start}-{end}/{size}")));
            answer(&s, "206 Partial Content", &head, &bytes[start..=end], !head_only);
        }
        (true, _) => {
            head.push((String::from("Content-Range"), format!("bytes */{size}")));
            answer(&s, "416 Range Not Satisfiable", &head, b"", false);
        }
        (false, _) => answer(&s, "200 OK", &head, &bytes, !head_only),
    }
}

/// `dir` served at `prefix` (`/images/`) on a free loopback port: its address.
///
/// # Panics
///
/// When no loopback port can be bound.
#[must_use]
pub fn serve_folder(dir: &Path, prefix: &str) -> SocketAddr {
    serve_folder_counted(dir, prefix).0
}

/// `dir` served at `prefix` as [`serve_folder`] serves it: its address, and the count of requests it took.
///
/// # Panics
///
/// When no loopback port can be bound.
#[must_use]
pub fn serve_folder_counted(dir: &Path, prefix: &str) -> (SocketAddr, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let addr = listener.local_addr().expect("its address");
    let (dir, prefix): (PathBuf, String) = (dir.to_path_buf(), prefix.to_owned());
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&hits);
    std::thread::spawn(move || {
        for s in listener.incoming().map_while(Result::ok) {
            counted.fetch_add(1, Ordering::Relaxed);
            let (d, p) = (dir.clone(), prefix.clone());
            std::thread::spawn(move || connection(&d, &p, s));
        }
    });
    (addr, hits)
}

/// A path's answer from [`serve_routes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// The request target it answers, its query included.
    pub path: String,
    /// The status code.
    pub status: u16,
    /// Header lines sent before `Connection: close`, each ending in `\r\n`.
    pub headers: String,
    /// The body.
    pub body: Vec<u8>,
    /// No answer: the connection is held until the client lets it go.
    pub hang: bool,
}

impl Route {
    /// `path` answered with `status`, `headers` (lines ending in `\r\n`) and `body`.
    #[must_use]
    pub fn new(path: &str, status: u16, headers: impl Into<String>, body: impl Into<Vec<u8>>) -> Route {
        Route {
            path: path.to_owned(),
            status,
            headers: headers.into(),
            body: body.into(),
            hang: false,
        }
    }

    /// `path` never answered.
    #[must_use]
    pub fn hanging(path: &str) -> Route {
        Route {
            hang: true,
            ..Route::new(path, 0, "", Vec::new())
        }
    }
}

/// A request a server of [`serve_routes`] took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    /// The request line and the header lines, each ending in `\r\n` (the empty line left out).
    pub head: String,
    /// The body: `Content-Length` octets.
    pub body: Vec<u8>,
}

/// The requests a server of [`serve_routes`] took, in the order it read them.
pub type Seen = Arc<Mutex<Vec<Request>>>;

/// `routes` served on a free loopback port: its port and the requests it took. A path no route names gets `404` and
/// `none`; an answer is `HTTP/1.1 <status> X`, its `Content-Length`, the route's headers and `Connection: close`.
///
/// # Panics
///
/// When no loopback port can be bound.
#[must_use]
pub fn serve_routes(routes: Vec<Route>) -> (u16, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let seen: Seen = Arc::default();
    let kept = Arc::clone(&seen);
    let routes = Arc::new(routes);
    std::thread::spawn(move || {
        for c in listener.incoming().map_while(Result::ok) {
            let (routes, kept) = (Arc::clone(&routes), Arc::clone(&kept));
            std::thread::spawn(move || route(c, &routes, &kept));
        }
    });
    (port, seen)
}

fn route(c: TcpStream, routes: &[Route], seen: &Seen) {
    let mut r = BufReader::new(&c);
    let mut head = String::new();
    let mut len = 0usize;
    loop {
        let mut l = String::new();
        if r.read_line(&mut l).unwrap_or(0) == 0 {
            return;
        }
        if l == "\r\n" {
            break;
        }
        if let Some(v) = l.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
        head.push_str(&l);
    }
    let mut body = vec![0u8; len];
    let _ = r.read_exact(&mut body);
    let path = head.split(' ').nth(1).unwrap_or("/").to_owned();
    seen.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Request { head, body });
    let none = Route::new(&path, 404, "", b"none".to_vec());
    let found = routes.iter().find(|x| x.path == path).unwrap_or(&none);
    if found.hang {
        // held until the client closes, or a minute
        let _ = c.set_read_timeout(Some(Duration::from_secs(60)));
        let _ = r.read_to_end(&mut Vec::new());
        return;
    }
    let mut w = &c;
    let _ = write!(
        w,
        "HTTP/1.1 {} X\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n",
        found.status,
        found.body.len(),
        found.headers
    );
    let _ = w.write_all(&found.body);
    end(w);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::TempDir;

    fn get(addr: SocketAddr, path: &str, range: Option<&str>) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        let range = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n{range}\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn a_file_whole_and_by_its_range_and_nothing_else() {
        let scratch = TempDir::new("http").expect("a scratch directory");
        let dir = scratch.path();
        std::fs::write(dir.join("a.json"), b"0123456789").unwrap();
        let addr = serve_folder(dir, "/images/");
        let whole = get(addr, "/images/a.json", None);
        assert!(
            whole.starts_with("HTTP/1.1 200") && whole.contains("application/json") && whole.ends_with("0123456789")
        );
        let part = get(addr, "/images/a.json", Some("bytes=4-"));
        assert!(
            part.starts_with("HTTP/1.1 206")
                && part.contains("Content-Range: bytes 4-9/10")
                && part.ends_with("456789")
        );
        assert!(get(addr, "/images/a.json", Some("bytes=20-")).starts_with("HTTP/1.1 416"));
        for missing in ["/images/b.json", "/a.json", "/images/../a.json", "/images/"] {
            assert!(get(addr, missing, None).starts_with("HTTP/1.1 404"), "{missing}");
        }
    }

    /// On Windows a socket's clone is an inheritable handle: a child process started meanwhile keeps the connection
    /// open after the server lets it go (and resets it when it exits), while a socket shared by reference ends at once.
    /// The premise of clippy.toml's `[inherit]` ban: when std's clone stops being inheritable, the first check fails.
    #[cfg(windows)]
    #[test]
    fn a_cloned_socket_outlives_its_server_in_a_child_process() {
        let close_beside_a_child = |clone: bool| {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
            let a = Arc::new(l.accept().unwrap().0);
            #[allow(clippy::disallowed_methods, reason = "the clone whose handle a child inherits")]
            let held: Box<dyn Send> = if clone {
                Box::new(a.try_clone().unwrap())
            } else {
                Box::new(Arc::clone(&a))
            };
            let mut child = std::process::Command::new("ping")
                .args(["-n", "4", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            drop(held);
            drop(a);
            c.set_read_timeout(Some(Duration::from_millis(1000))).unwrap();
            let got = c.read(&mut [0u8; 1]);
            let _ = child.kill();
            let _ = child.wait();
            got
        };
        assert!(
            close_beside_a_child(true).is_err(),
            "the child keeps a clone's connection open"
        );
        assert_eq!(
            close_beside_a_child(false).unwrap(),
            0,
            "a shared socket ends with its server"
        );
    }

    fn ask(port: u16, request: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    #[test]
    fn routes_answer_by_path_and_keep_each_request() {
        let (port, seen) = serve_routes(vec![
            Route::new("/a?q", 302, "Location: /b\r\n", Vec::new()),
            Route::new("/b", 200, "Content-Type: text/plain\r\n", b"bee".to_vec()),
            Route::hanging("/slow"),
        ]);
        assert_eq!(
            ask(port, "GET /a?q HTTP/1.1\r\nHost: x\r\n\r\n"),
            "HTTP/1.1 302 X\r\nContent-Length: 0\r\nLocation: /b\r\nConnection: close\r\n\r\n"
        );
        assert!(ask(port, "POST /b HTTP/1.1\r\nContent-Length: 3\r\n\r\na=1").ends_with("\r\n\r\nbee"));
        assert!(ask(port, "GET /c HTTP/1.1\r\n\r\n").starts_with("HTTP/1.1 404 X\r\n"));
        let mut slow = TcpStream::connect(("127.0.0.1", port)).unwrap();
        slow.write_all(b"GET /slow HTTP/1.1\r\n\r\n").unwrap();
        // kept once read, then held unanswered
        let t0 = std::time::Instant::now();
        while seen.lock().unwrap().len() < 4 && t0.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        slow.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        assert!(slow.read(&mut [0u8; 1]).is_err(), "no answer");
        drop(slow);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 4);
        assert_eq!(seen[0].head, "GET /a?q HTTP/1.1\r\nHost: x\r\n");
        assert_eq!(
            seen[1],
            Request {
                head: String::from("POST /b HTTP/1.1\r\nContent-Length: 3\r\n"),
                body: b"a=1".to_vec()
            }
        );
    }
}
