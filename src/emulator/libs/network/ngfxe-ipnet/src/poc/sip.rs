// SPDX-License-Identifier: MPL-2.0

//! The part of SIP (RFC 3261) that 3.17's client uses: reading a message's start line, headers by name
//! (case-insensitive; the client sends the long forms) and body; writing a response that echoes the request's dialogue
//! headers, and the service's session description.

use alloc::string::String;
use alloc::vec::Vec;

/// A parsed SIP message: a request (`method`, `uri`) or a response (`status`), its headers in order, its body.
#[derive(Debug)]
pub struct Msg<'a> {
    /// The request's method; empty for a response.
    pub method: &'a str,
    /// The request's URI; empty for a response.
    pub uri: &'a str,
    /// The response's status code; 0 for a request.
    pub status: u16,
    /// The headers, name and value, in order.
    pub headers: Vec<(&'a str, &'a str)>,
    /// The body.
    pub body: &'a str,
}

impl<'a> Msg<'a> {
    /// The first header named `name` (case-insensitive).
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&'a str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| *v)
    }

    /// Every header named `name`, in order.
    pub fn all(&self, name: &str) -> impl Iterator<Item = &'a str> + '_ {
        let name = String::from(name);
        self.headers
            .iter()
            .filter(move |(n, _)| n.eq_ignore_ascii_case(&name))
            .map(|(_, v)| *v)
    }

    /// The CSeq header's number and method.
    #[must_use]
    pub fn cseq(&self) -> Option<(u32, &'a str)> {
        let c = self.header("CSeq")?;
        let (n, m) = c.trim().split_once(' ')?;
        Some((n.trim().parse().ok()?, m.trim()))
    }
}

/// Reads a SIP message; `None` for anything else (not UTF-8, no start line, a header without a colon).
#[must_use]
pub fn parse(d: &[u8]) -> Option<Msg<'_>> {
    let text = core::str::from_utf8(d).ok()?;
    let (head, body) = match text.split_once("\r\n\r\n") {
        Some((h, b)) => (h, b),
        None => (text.trim_end_matches("\r\n"), ""),
    };
    let mut lines = head.split("\r\n");
    let first = lines.next()?;
    let mut m = Msg {
        method: "",
        uri: "",
        status: 0,
        headers: Vec::new(),
        body,
    };
    if let Some(rest) = first.strip_prefix("SIP/2.0 ") {
        m.status = rest.get(..3)?.parse().ok()?;
    } else {
        let mut it = first.split(' ');
        m.method = it.next()?;
        m.uri = it.next()?;
        if it.next()? != "SIP/2.0" || m.method.is_empty() {
            return None;
        }
    }
    for l in lines {
        let (n, v) = l.split_once(':')?;
        m.headers.push((n.trim(), v.trim()));
    }
    Some(m)
}

/// The user part of a SIP URI in a header or start line (`alice <sip:alice@net>;tag=x` → `alice`).
#[must_use]
pub fn user_of(s: &str) -> Option<&str> {
    let at = s.find("sip:")? + 4;
    let rest = &s[at..];
    let end = rest.find(['@', '>', ';', ' '])?;
    rest.get(..end).filter(|u| !u.is_empty())
}

/// The `tag` parameter of a From or To header.
#[must_use]
pub fn tag_of(s: &str) -> Option<&str> {
    let i = s.find(";tag=")? + 5;
    let rest = &s[i..];
    Some(rest.split([';', ' ', '>']).next().unwrap_or(rest))
}

/// The value of a header's parameter `key` (`;expires=3600`).
#[must_use]
pub fn param<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    s.split(';').skip(1).find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim().eq_ignore_ascii_case(key).then_some(v.trim())
    })
}

/// The first media port of a session description (`m=audio 49154 RTP/AVP 105` → 49154).
#[must_use]
pub fn sdp_port(body: &str) -> Option<u16> {
    body.split("\r\n").find_map(|l| {
        l.strip_prefix("m=")
            .and_then(|m| m.split(' ').nth(1))
            .and_then(|p| p.parse().ok())
    })
}

/// The session description's name (`s=group attachment`); `-` without one.
#[must_use]
pub fn sdp_name(body: &str) -> &str {
    body.split("\r\n").find_map(|l| l.strip_prefix("s=")).unwrap_or("-")
}

/// A response to `req`: the status line, the request's `Via`s, `From`, `To` (with `tag` if it has none), `Call-ID`
/// and `CSeq`, then `extra` (whole lines, each ending in CRLF) and the body with its length.
#[must_use]
pub fn response(req: &Msg<'_>, code: u16, reason: &str, tag: &str, extra: &str, body: &str) -> Vec<u8> {
    let mut o = alloc::format!("SIP/2.0 {code} {reason}\r\n");
    for v in req.all("Via") {
        o.push_str("Via: ");
        o.push_str(v);
        o.push_str("\r\n");
    }
    if let Some(f) = req.header("From") {
        o.push_str("From: ");
        o.push_str(f);
        o.push_str("\r\n");
    }
    if let Some(t) = req.header("To") {
        o.push_str("To: ");
        o.push_str(t);
        if tag_of(t).is_none() {
            o.push_str(";tag=");
            o.push_str(tag);
        }
        o.push_str("\r\n");
    }
    for h in ["Call-ID", "CSeq"] {
        if let Some(v) = req.header(h) {
            o.push_str(h);
            o.push_str(": ");
            o.push_str(v);
            o.push_str("\r\n");
        }
    }
    o.push_str(extra);
    if !body.is_empty() {
        o.push_str("Content-Type: application/sdp\r\n");
    }
    o.push_str(&alloc::format!("Content-Length: {}\r\n\r\n", body.len()));
    o.push_str(body);
    o.into_bytes()
}

/// The heartbeat interval the client offers and the answer repeats (`a=poc-rtp-heartbeat`), seconds.
pub const HEARTBEAT_S: u32 = 20 * 60;

/// The service's session description, named `name` like the offer: address `addr`, one `port` for voice and talk
/// control, and the codec and framing the client offers (AMR 5.15 kbit/s, 160 ms a packet, `STP` control).
#[must_use]
pub fn sdp_answer(addr: &str, port: u16, name: &str) -> String {
    alloc::format!(
        "v=0\r\no=poc 0 0 IN IP4 {addr}\r\ns={name}\r\nc=IN IP4 {addr}\r\nt=0 0\r\n\
         m=audio {port} RTP/AVP 105\r\na=ptime:160\r\na=maxptime:160\r\na=rtpmap:105 AMR/8000\r\n\
         a=fmtp:105 mode-set=1; octet-align=0\r\nm=control {port} RTP/POC 104\r\na=poc-rtpmode:STP\r\n\
         a=poc-rtp-heartbeat:{HEARTBEAT_S}\r\na=poc-version:1\r\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A REGISTER with 3.17's headers (the session description shortened).
    const REGISTER: &str = "REGISTER sip:operator SIP/2.0\r\nVia: SIP/2.0/UDP 10.64.1.5;branch=z9hG4bKdddccc\r\n\
        To: me <sip:me@operator>\r\nFrom: me <sip:me@operator>;tag=444433\r\nMax-Forwards: 70\r\n\
        Call-ID: 2222222222222222@10.64.1.5\r\nCSeq: 2 REGISTER\r\nContact: me <sip:me@10.64.1.5>\r\n\
        Expires: 60\r\nContent-Type: application/sdp\r\nContent-Length: 60\r\n\r\nv=0\r\ns=logon\r\n\
        m=audio 49154 RTP/AVP 105\r\nm=control 49154 RTP/POC 104\r\n";

    #[test]
    fn a_request_reads_and_its_answer_echoes_the_dialogue() {
        let m = parse(REGISTER.as_bytes()).unwrap();
        assert_eq!((m.method, m.uri, m.status), ("REGISTER", "sip:operator", 0));
        assert_eq!(m.cseq(), Some((2, "REGISTER")));
        assert_eq!(user_of(m.header("from").unwrap()), Some("me"));
        assert_eq!(tag_of(m.header("From").unwrap()), Some("444433"));
        assert_eq!(sdp_port(m.body), Some(49154));
        assert_eq!(sdp_name(m.body), "logon");
        let r = response(&m, 200, "OK", "p1", "Expires: 60\r\n", "");
        let r = parse(&r).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.header("To"), Some("me <sip:me@operator>;tag=p1"));
        assert_eq!(r.header("Via"), Some("SIP/2.0/UDP 10.64.1.5;branch=z9hG4bKdddccc"));
        assert_eq!(r.header("Content-Length"), Some("0"));
    }

    #[test]
    fn a_group_address_and_parameters_read() {
        assert_eq!(user_of("sip:team&me@operator"), Some("team&me"));
        assert_eq!(user_of("<sip:echo@operator>;tag=x"), Some("echo"));
        assert_eq!(param("alice <sip:alice@1.2.3.4>;expires=0", "expires"), Some("0"));
        assert!(parse(b"hello").is_none());
        assert!(parse(b"\x00\x01").is_none());
        assert_eq!(parse(b"SIP/2.0 200 OK\r\nCSeq: 5 NOTIFY\r\n\r\n").unwrap().status, 200);
    }
}
