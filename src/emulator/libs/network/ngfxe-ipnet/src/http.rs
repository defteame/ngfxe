// SPDX-License-Identifier: MPL-2.0

//! The operator's HTTP service on its gateway (RFC 9112): an origin server on port 80 for the operator's site, and on
//! port 8080 the proxy the phone's settings name. One request per connection, answered by [`crate::gate::handle`] and
//! closed (`Connection: close`); a POST's body is read by its `Content-Length`. With the internet port on
//! ([`crate::inet`]), a request [`route`] sends to [`Route::Internet`] is taken before this service sees it and becomes
//! a pending fetch or is answered at once.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_transcode::{APP_ACCEPT, Profile, is_app};

use crate::tcp::Conn;
use crate::{gate, pictures};

/// Largest request head \[S\]: the TCP window.
pub const HEAD_MAX: usize = crate::tcp::WINDOW as usize;

/// The octets of a piece of an answer whose length isn't named ([`gate::Resp::in_pieces`]) \[S\].
const PIECE: usize = 500;

/// Where a request goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Route<'a> {
    /// The operator's site, with the path.
    Local(&'a [u8]),
    /// The internet, with the host and path.
    Internet(&'a [u8], &'a [u8]),
}

/// A request head as read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Request<'a> {
    /// The method.
    pub method: &'a [u8],
    /// The request target as sent.
    pub target: &'a [u8],
    /// The version (`HTTP/1.1`).
    pub version: &'a [u8],
    /// The Host header, if any.
    pub host: Option<&'a [u8]>,
    /// The Accept header, if any.
    pub accept: Option<&'a [u8]>,
    /// The User-Agent header, if any.
    pub user_agent: Option<&'a [u8]>,
    /// The head's length, blank line included.
    pub head_len: usize,
}

impl Request<'_> {
    /// Whether it is of HTTP/1.0 (or names no version).
    #[must_use]
    pub fn old(&self) -> bool {
        self.version != b"HTTP/1.1"
    }
}

/// Trims spaces and tabs, and a trailing CR.
fn trim(mut s: &[u8]) -> &[u8] {
    while let [b' ' | b'\t', r @ ..] = s {
        s = r;
    }
    while let [r @ .., b' ' | b'\t' | b'\r'] = s {
        s = r;
    }
    s
}

/// The end of the request head in `b` (the index past its blank line), if it has come.
#[must_use]
pub fn head_end(b: &[u8]) -> Option<usize> {
    b.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| i + 4)
        .or_else(|| b.windows(2).position(|w| w == b"\n\n").map(|i| i + 2))
}

/// Reads the request head in `b`; `None` until its blank line comes, or if the request line is malformed.
#[must_use]
pub fn parse_request(b: &[u8]) -> Option<Request<'_>> {
    let end = head_end(b)?;
    let head = &b[..end];
    let mut lines = head.split(|&c| c == b'\n');
    let first = trim(lines.next()?);
    let mut parts = first.split(|&c| c == b' ').filter(|p| !p.is_empty());
    let (method, target, version) = (parts.next()?, parts.next()?, parts.next().unwrap_or(b"HTTP/1.0"));
    let mut r = Request {
        method,
        target,
        version,
        host: None,
        accept: None,
        user_agent: None,
        head_len: end,
    };
    for l in lines {
        let Some(c) = l.iter().position(|&x| x == b':') else {
            continue;
        };
        let (name, value) = (trim(&l[..c]), trim(&l[c + 1..]));
        if name.eq_ignore_ascii_case(b"host") {
            r.host = Some(value);
        } else if name.eq_ignore_ascii_case(b"accept") {
            r.accept = Some(value);
        } else if name.eq_ignore_ascii_case(b"user-agent") {
            r.user_agent = Some(value);
        }
    }
    Some(r)
}

/// Splits an absolute URI `http://host[:port]/path` into its host (the port dropped) and path (`/` when empty).
#[must_use]
pub fn split_url(u: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = u
        .strip_prefix(b"http://")
        .or_else(|| (u.len() > 7 && u[..7].eq_ignore_ascii_case(b"http://")).then(|| &u[7..]))?;
    let slash = rest.iter().position(|&c| c == b'/').unwrap_or(rest.len());
    let authority = &rest[..slash];
    let host = authority
        .iter()
        .position(|&c| c == b':')
        .map_or(authority, |c| &authority[..c]);
    let path = if slash == rest.len() { &b"/"[..] } else { &rest[slash..] };
    Some((host, path))
}

/// Where `r` goes: the operator's names ([`crate::dns::ZONE`]) and address are its site ([`gate::own_host`]); any other
/// host is the internet.
#[must_use]
pub fn route<'a>(r: &Request<'a>) -> Route<'a> {
    let (host, path) = (host_of(r), split_url(r.target).map_or(r.target, |(_, path)| path));
    if gate::own_host(host) {
        Route::Local(path)
    } else {
        Route::Internet(host, path)
    }
}

/// The host `r` is for, without its port: its target's, or its Host header's.
#[must_use]
pub(crate) fn host_of<'a>(r: &Request<'a>) -> &'a [u8] {
    split_url(r.target).map_or_else(
        || {
            let h = r.host.unwrap_or(b"");
            h.iter().position(|&c| c == b':').map_or(h, |c| &h[..c])
        },
        |(host, _)| host,
    )
}

/// What the service did with a connection's input, for the trace.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Served {
    /// The head or a POST's body is incomplete.
    Waiting,
    /// A request answered: the request line with User-Agent and Accept, the status, the body length, and every
    /// request header.
    Answered(Vec<u8>, String, usize, String),
    /// Closed without a request.
    Closed,
}

/// Largest request body the gateway takes \[S\] (a form, or a multimedia message sent through the proxy); the picture
/// server takes a larger one ([`pictures::BODY_MAX`]).
pub const BODY_MAX: usize = 300 * 1024 - HEAD_MAX;
const _: () = assert!(HEAD_MAX + pictures::BODY_MAX <= crate::tcp::RECV_MAX);

/// Every header line of the head `h` as `(name, value)`.
#[must_use]
pub fn headers(h: &[u8]) -> Vec<(String, String)> {
    let mut v = Vec::new();
    for l in h.split(|&c| c == b'\n').skip(1) {
        let Some(c) = l.iter().position(|&x| x == b':') else {
            continue;
        };
        let (name, value) = (trim(&l[..c]), trim(&l[c + 1..]));
        v.push((
            String::from_utf8_lossy(name).into_owned(),
            String::from_utf8_lossy(value).into_owned(),
        ));
    }
    v
}

/// The value of the first header in `hs` named `name` (any case).
#[must_use]
pub(crate) fn header<'a>(hs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    hs.iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Writes `r` as an HTTP/1.1 response (`head_only`: no body); without a content type (a page as served whose site named
/// none), no `Content-Type` header; in pieces (RFC 9112 §7.1), no `Content-Length`.
pub fn write_resp(out: &mut Vec<u8>, r: &gate::Resp, head_only: bool) {
    out.extend_from_slice(b"HTTP/1.1 ");
    out.extend_from_slice(gate::status_text(r.status).as_bytes());
    if !r.content_type.is_empty() {
        out.extend_from_slice(b"\r\nContent-Type: ");
        out.extend_from_slice(r.content_type.as_bytes());
    }
    if r.in_pieces {
        out.extend_from_slice(b"\r\nTransfer-Encoding: chunked");
    } else {
        out.extend_from_slice(b"\r\nContent-Length: ");
        out.extend_from_slice(alloc::format!("{}", r.body.len()).as_bytes());
    }
    for (k, v) in &r.headers {
        out.extend_from_slice(b"\r\n");
        out.extend_from_slice(k.as_bytes());
        out.extend_from_slice(b": ");
        out.extend_from_slice(v.as_bytes());
    }
    out.extend_from_slice(b"\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n");
    if head_only {
        return;
    }
    if !r.in_pieces {
        out.extend_from_slice(&r.body);
        return;
    }
    for piece in r.body.chunks(PIECE) {
        out.extend_from_slice(alloc::format!("{:x}\r\n", piece.len()).as_bytes());
        out.extend_from_slice(piece);
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"0\r\n\r\n");
}

/// Serves connection `c` (proxy and origin server alike): reads the request, answers it through [`gate::handle`] and
/// closes the connection.
pub fn serve(c: &mut Conn, ctx: &mut gate::Ctx<'_>) -> Served {
    if !c.writable() {
        return Served::Waiting;
    }
    let recv = core::mem::take(&mut c.recv);
    let Some(r) = parse_request(&recv) else {
        if recv.len() >= HEAD_MAX {
            let resp = gate::Resp {
                status: 400,
                content_type: String::from("text/plain"),
                headers: Vec::new(),
                body: Vec::from(&b"bad request\n"[..]),
                what: String::new(),
                in_pieces: false,
            };
            write_resp(&mut c.send, &resp, false);
            c.close();
            return Served::Answered(
                Vec::from(&b"(too long)"[..]),
                gate::status_text(400),
                resp.body.len(),
                String::new(),
            );
        }
        let closed = c.peer_fin;
        c.recv = recv;
        if closed {
            c.close();
            return Served::Closed;
        }
        return Served::Waiting;
    };
    let head = &recv[..r.head_len];
    let hs = headers(head);
    // an unreadable Content-Length counts as none: no body
    let content_len = header(&hs, "content-length")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let picture = pictures::is_for(&r);
    if content_len > if picture { pictures::BODY_MAX } else { BODY_MAX } {
        let resp = if picture {
            ctx.pictures.too_large(content_len)
        } else {
            gate::Resp {
                status: 413,
                content_type: String::from("text/plain"),
                headers: Vec::new(),
                body: Vec::from(&b"too large\n"[..]),
                what: String::new(),
                in_pieces: false,
            }
        };
        write_resp(&mut c.send, &resp, false);
        c.close();
        return Served::Answered(
            Vec::from(r.method),
            gate::status_text(resp.status),
            resp.body.len(),
            String::new(),
        );
    }
    let have = recv.len() - r.head_len;
    if have < content_len && !c.peer_fin {
        if picture {
            ctx.pictures.coming(c.iss, &recv[r.head_len..], content_len);
        }
        c.recv = recv;
        return Served::Waiting;
    }
    let body = recv[r.head_len..r.head_len + content_len.min(have)].to_vec();
    let mut line = Vec::from(r.method);
    line.push(b' ');
    let mut url = String::new();
    if split_url(r.target).is_none() {
        // origin form: the URL from the Host header (a CONNECT's `host:port` is shown as it came)
        if r.target.starts_with(b"/") {
            line.extend_from_slice(b"http://");
            line.extend_from_slice(r.host.unwrap_or(b""));
        }
        url.push_str("http://");
        url.push_str(&String::from_utf8_lossy(r.host.unwrap_or(b"")));
    }
    line.extend_from_slice(r.target);
    url.push_str(&String::from_utf8_lossy(r.target));
    for (what, v) in [(&b" [user-agent: "[..], r.user_agent), (&b" [accept: "[..], r.accept)] {
        if let Some(v) = v {
            line.extend_from_slice(what);
            line.extend_from_slice(v);
            line.push(b']');
        }
    }
    let head_only = r.method == b"HEAD";
    let content_type = header(&hs, "content-type").map(String::from).unwrap_or_default();
    let all = crate::wsph::line(&hs);
    let req = gate::Req {
        method: String::from_utf8_lossy(r.method).into_owned(),
        url,
        headers: hs,
        content_type,
        body,
    };
    let accept = if is_app(&req.headers, None) {
        String::from(APP_ACCEPT)
    } else {
        gate::accept_of(&req)
    };
    let resp = gate::handle(&req, false, ctx).to(&Profile::of(false, &accept), r.old());
    write_resp(&mut c.send, &resp, head_only);
    c.close();
    let used = (r.head_len + content_len).min(recv.len());
    c.recv = Vec::from(&recv[used..]);
    let all = if resp.what.is_empty() {
        all
    } else {
        alloc::format!("{all} | gateway: {}", resp.what)
    };
    Served::Answered(line, gate::status_text(resp.status), resp.body.len(), all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_request_is_read() {
        let b = b"GET http://home.operator/ HTTP/1.1\r\nHost: home.operator\r\nAccept: application/vnd.wap.xhtml+xml, */*\r\n\r\n";
        let r = parse_request(b).unwrap();
        assert_eq!(
            (r.method, r.target, r.version),
            (&b"GET"[..], &b"http://home.operator/"[..], &b"HTTP/1.1"[..])
        );
        assert_eq!(r.host, Some(&b"home.operator"[..]));
        assert_eq!(r.head_len, b.len());
        assert_eq!(route(&r), Route::Local(b"/"));
        assert!(parse_request(&b[..20]).is_none());
    }

    #[test]
    fn hosts_and_paths_route() {
        assert_eq!(split_url(b"http://a.b:8080"), Some((&b"a.b"[..], &b"/"[..])));
        assert_eq!(split_url(b"HTTP://x/y?z"), Some((&b"x"[..], &b"/y?z"[..])));
        let b = b"GET /help HTTP/1.0\nHost: example.org:80\n\n";
        let r = parse_request(b).unwrap();
        assert_eq!(route(&r), Route::Internet(b"example.org", b"/help"));
    }

    #[test]
    fn an_answer_is_written() {
        let mut o = Vec::new();
        write_resp(&mut o, &gate::Resp::ok("text/plain", Vec::from(&b"hi"[..])), false);
        assert_eq!(
            o,
            b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\nhi"
        );
    }

    /// A CONNECT no tunnel took (the relay off) is refused here; its line names the `host:port` it asked for once,
    /// as an origin-form request's names its Host before its path.
    #[test]
    fn a_connects_line_names_its_host_once() {
        let mut jar = crate::cookie::Jar::default();
        let mut ctx = gate::Ctx {
            name: b"Net",
            jar: &mut jar,
            content: ngfxe_emu_core::net_options::Content::Adapted,
            room: usize::MAX,
            mms: None,
            sync: None,
            pictures: &mut pictures::Pictures::default(),
            apps: &crate::apps::NONE,
            stream: false,
        };
        let mut line_of = |req: &[u8]| {
            let mut c = Conn {
                state: crate::tcp::State::Established,
                recv: req.to_vec(),
                ..Conn::default()
            };
            match serve(&mut c, &mut ctx) {
                Served::Answered(line, ..) => String::from_utf8(line).unwrap(),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            line_of(b"CONNECT echo.relay.test:443 HTTP/1.1\r\nHost: echo.relay.test\r\n\r\n"),
            "CONNECT echo.relay.test:443"
        );
        assert_eq!(
            line_of(b"GET /a HTTP/1.1\r\nHost: home.operator\r\n\r\n"),
            "GET http://home.operator/a"
        );
    }

    /// A CONNECT to the operator's own hosts, by name or address, is refused with the status any other site's gets, so
    /// that the phone says there is no secure connection; the same hosts still answer a GET.
    #[test]
    fn a_connect_to_the_operators_hosts_is_refused_as_any_other() {
        let mut jar = crate::cookie::Jar::default();
        let mut mmsc = crate::mms::Mmsc::default();
        let mut ctx = gate::Ctx {
            name: b"Net",
            jar: &mut jar,
            content: ngfxe_emu_core::net_options::Content::Served,
            room: usize::MAX,
            mms: Some(&mut mmsc),
            sync: None,
            pictures: &mut pictures::Pictures::default(),
            apps: &crate::apps::NONE,
            stream: false,
        };
        let mut status_of = |req: String| {
            let mut c = Conn {
                state: crate::tcp::State::Established,
                recv: req.into_bytes(),
                ..Conn::default()
            };
            match serve(&mut c, &mut ctx) {
                Served::Answered(_, status, ..) => status,
                other => panic!("{other:?}"),
            }
        };
        let connect = |to: &str, host: &str| alloc::format!("CONNECT {to}:443 HTTP/1.1\r\nHost: {host}\r\n\r\n");
        let foreign = status_of(connect("get.test", "get.test:443"));
        assert_eq!(foreign, "502 Bad Gateway");
        for host in [
            "wap.operator",
            "home.operator",
            crate::GATEWAY_TEXT,
            crate::sample::HOST,
            crate::mms::HOST,
            crate::apps::HOST,
        ] {
            // the Host header with the port, as the 6600 sends it, and without
            for named in [alloc::format!("{host}:443"), String::from(host)] {
                assert_eq!(status_of(connect(host, &named)), foreign, "{host} named {named}");
            }
        }
        assert_eq!(
            status_of(String::from(
                "GET http://wap.operator/ HTTP/1.1\r\nHost: wap.operator\r\n\r\n"
            )),
            "200 OK"
        );
    }

    /// Input that fills `HEAD_MAX` without a complete head is answered 400.
    #[test]
    fn a_head_too_long_is_a_bad_request() {
        let mut c = Conn {
            state: crate::tcp::State::Established,
            recv: alloc::vec![b'x'; HEAD_MAX],
            ..Conn::default()
        };
        let mut jar = crate::cookie::Jar::default();
        let mut ctx = gate::Ctx {
            name: b"Net",
            jar: &mut jar,
            content: ngfxe_emu_core::net_options::Content::Adapted,
            room: usize::MAX,
            mms: None,
            sync: None,
            pictures: &mut pictures::Pictures::default(),
            apps: &crate::apps::NONE,
            stream: false,
        };
        assert_eq!(
            serve(&mut c, &mut ctx),
            Served::Answered(
                Vec::from(&b"(too long)"[..]),
                String::from("400 Bad Request"),
                12,
                String::new()
            )
        );
        assert_eq!(
            c.send,
            b"HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nContent-Length: 12\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\nbad request\n"
        );
    }
}
