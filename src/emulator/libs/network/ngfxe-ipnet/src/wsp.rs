// SPDX-License-Identifier: MPL-2.0

//! The operator's minimal WAP 1.x gateway (WAP-230 WSP, WAP-224 WTP) for browsers set up with a gateway IP address
//! and session mode (RM-37's \[C\]): UDP 9201 (connection-oriented, over [`crate::wtp`]) and 9200 (connectionless).
//! Requests (headers as text by [`crate::wsph`]) are answered by [`crate::gate::handle`] for a browser that takes
//! compiled WML ([`ngfxe_transcode::xml::wbxml`]). A URL outside the operator's names gets the "not connected" page;
//! with the internet port on, [`crate::inet`] takes such a Get, Head or Post first and answers the held WTP
//! transaction through `Wap::result`.
//!
//! **WSP** (WAP-230 §8.2): Connect → ConnectReply (a session id and no capabilities, so the client's proposals stand;
//! the Connect's headers become the session's default request headers). Get, Head, Post and the other methods of
//! table 34 → Reply (status, content type, headers, and a body except for Head). Disconnect ends the session.
//! Connectionless: the same methods and Reply behind a transaction id octet.
//!
//! A page or picture the gateway makes is no larger than the browser takes: its session's Client-SDU-Size
//! (`Wap::takes`), or the standard's default without a session (`ROOM_CL`). What a site or an app sends as it is
//! may be larger: over a session the transaction aborts and the phone says so; without one it goes out whole
//! (`reply_cl`).

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_media::wsp as enc;
use ngfxe_transcode::{Profile, notice};

use crate::wtp::{self, TRANS, Trans};
use crate::{gate, inet, wire, wsph};

/// Connectionless WSP's port.
pub const PORT_CL: u16 = 9200;
/// Connection-oriented WSP's port.
pub const PORT_CO: u16 = 9201;
/// Sessions at once \[S\].
pub const SESSIONS: usize = 4;

/// WSP PDU types (WAP-230 table 34): session …
const CONNECT: u8 = 0x01;
pub(crate) const CONNECT_REPLY: u8 = 0x02;
pub(crate) const REPLY: u8 = 0x04;
const DISCONNECT: u8 = 0x05;
const RESUME: u8 = 0x09;
/// … Get-form methods (a URI and headers) …
pub(crate) const GET: u8 = 0x40;
const OPTIONS: u8 = 0x41;
pub(crate) const HEAD: u8 = 0x42;
const DELETE: u8 = 0x43;
const TRACE: u8 = 0x44;
/// … and Post-form methods (a URI, headers, a content type and data).
pub(crate) const POST: u8 = 0x60;
const PUT: u8 = 0x61;
/// The abort reason `PROTOERR` (WAP-230 table 35), for a PDU this side does not answer.
const PROTOERR: u8 = 0xE0;
/// The octets of a Reply before the body of a page or picture the gateway makes ([`reply_pdu`]): the type, the status,
/// the headers' length and a content type of one octet.
const REPLY_HEAD: usize = 4;
/// The largest body of a page or picture the gateway makes for a connectionless browser, which proposes no size: §8.3.3's
/// default less the transaction id and the Reply's head.
pub(crate) const ROOM_CL: usize = wtp::SDU_DEFAULT - 1 - REPLY_HEAD;

/// Most octets of a Connect's headers a session keeps \[S\].
pub const SESSION_HEADERS_MAX: usize = 1_024;

/// One WSP session.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Session {
    /// In use.
    pub active: bool,
    /// The client's address.
    pub remote: [u8; 4],
    /// The client's port.
    pub rport: u16,
    /// The session id.
    pub id: u32,
    /// Client-SDU-Size (WAP-230 §8.3.2.1), the largest reply the client takes (0: none proposed, or no limit;
    /// `Wap::takes`).
    pub client_sdu: u32,
    /// The Connect's headers, the session's defaults (WAP-230 §8.2.2.1), at most [`SESSION_HEADERS_MAX`].
    pub headers: Vec<u8>,
}

/// The WAP gateway's state.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Wap {
    /// The WTP transactions.
    pub trans: [Trans; TRANS],
    /// The WSP sessions.
    pub sessions: [Session; SESSIONS],
    /// The next session identifier.
    pub next_session: u32,
    /// Methods answered.
    pub n_methods: u32,
    /// Sessions connected.
    pub n_connects: u32,
    /// Results sent again.
    pub n_again: u32,
    /// Datagrams not read.
    pub n_bad: u32,
}

/// A uintvar (WAP-230 §8.1.2) at `k`: its value and the index past it.
fn uintvar(p: &[u8], mut k: usize) -> Option<(u32, usize)> {
    let v = enc::uintvar(p, &mut k)?;
    Some((v, k))
}

/// The WSP status octet of an HTTP status code (WAP-230 table 36: 1xx–4xx at 0x10–0x4F, 5xx from 0x60).
#[must_use]
pub fn status_octet(code: u16) -> u8 {
    let r = (code % 100).min(0x1F) as u8;
    match code / 100 {
        1 => 0x10 + r,
        2 => 0x20 + r,
        3 => 0x30 + r,
        4 => 0x40 + r,
        5 => 0x60 + r,
        _ => 0x60,
    }
}

/// Writes a media type: a well-known one as its short integer (WINA's table), else as text.
fn put_media(o: &mut Vec<u8>, t: &str) {
    match enc::content_type_code(t) {
        Some(c) => o.push(0x80 | c),
        None => {
            o.extend(t.split(';').next().unwrap_or("").trim().bytes().filter(|&c| c != 0));
            o.push(0);
        }
    }
}

/// Writes a content type (WAP-230 §8.4.2.24): the media type alone, or with a `charset` the general form (a length,
/// the media type, and the charset as well-known parameter 0x01 with its MIBenum, §8.4.2.4, or as the text parameter
/// `charset` if [`enc::charset_mib`] lacks it). Only a page as served has a site charset to carry.
fn put_content_type(o: &mut Vec<u8>, t: &str) {
    let Some(cs) = ngfxe_transcode::charset::of_content_type(t).filter(|c| !c.is_empty()) else {
        return put_media(o, t);
    };
    let mut v = Vec::new();
    put_media(&mut v, t);
    match enc::charset_mib(&cs) {
        Some(mib) => {
            v.push(0x81);
            enc::put_integer(&mut v, mib);
        }
        None => {
            v.extend_from_slice(b"charset\0");
            v.extend(cs.bytes().filter(|&c| c != 0 && c < 0x80));
            v.push(0);
        }
    }
    enc::put_value_length(o, v.len());
    o.extend_from_slice(&v);
}

/// Writes a header: `Location` as its well-known field with a text value, any other as a text name and value (an
/// application header, WAP-230 §8.4.2.6) \[S\].
fn put_header(o: &mut Vec<u8>, name: &str, value: &str) {
    if name.eq_ignore_ascii_case("location") {
        o.push(0x80 | 0x1C);
    } else {
        o.extend(name.bytes().filter(|&c| c != 0 && c < 0x80));
        o.push(0);
    }
    enc::put_text(o, value);
}

/// Answers `req` through the gateway, writes the WSP Reply into `out` and returns the gateway's answer.
fn reply(req: &gate::Req, ctx: &mut gate::Ctx<'_>, head: bool, out: &mut Vec<u8>) -> gate::Resp {
    let resp = gate::handle(req, true, ctx);
    reply_pdu(&resp, head, out);
    resp
}

/// Writes the WSP Reply carrying `resp` into `out`: `[Reply][status][headers length][content type][headers][data]`
/// (WAP-230 §8.2.3.3), without data for `head`.
pub(crate) fn reply_pdu(resp: &gate::Resp, head: bool, out: &mut Vec<u8>) {
    let mut hs = Vec::new();
    put_content_type(&mut hs, &resp.content_type);
    for (k, v) in &resp.headers {
        put_header(&mut hs, k, v);
    }
    out.push(REPLY);
    out.push(status_octet(resp.status));
    enc::put_uintvar(out, hs.len() as u32);
    out.extend_from_slice(&hs);
    if !head {
        out.extend_from_slice(&resp.body);
    }
}

/// The connectionless Reply carrying `resp` under transaction id `tid`, and whether it is another: this mode has no
/// abort, so where `resp` is more than a datagram carries, a page saying so goes in its place.
pub(crate) fn reply_cl(tid: u8, resp: &gate::Resp, head: bool) -> (Vec<u8>, bool) {
    let write = |r: &gate::Resp| {
        let mut o = alloc::vec![tid];
        reply_pdu(r, head, &mut o);
        o
    };
    let o = write(resp);
    if o.len() <= wire::UDP_DATA_MAX {
        return (o, false);
    }
    let p = Profile::of(true, "").within(ROOM_CL);
    let what = ["The page is too large for the phone."];
    (write(&inet::resp_of(notice(&p, 502, "Too large", &what, None))), true)
}

/// What the gateway did, for the trace.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Did {
    /// Nothing to trace.
    Quiet,
    /// A session connected: its id, and its Connect's capabilities and headers as text.
    Connected(u32, String),
    /// A method answered: the URI, the status text, the body length, and the method with the request's headers.
    Answered(Vec<u8>, String, usize, String),
}

/// Reads the content type at the start of `block` (a short integer, a text, or a length and its data): the media type
/// without parameters ("" for a number WINA's table lacks) and the octets used. A minimal reader for a Post's type.
fn content_type_at(block: &[u8]) -> (String, usize) {
    match block.first() {
        Some(&c) if c >= 0x80 => (enc::content_type_name(c & 0x7F).unwrap_or("").into(), 1),
        Some(&c) if c >= 32 => {
            let e = block.iter().position(|&x| x == 0).map_or(block.len(), |e| e + 1);
            (String::from_utf8_lossy(&block[..e.saturating_sub(1)]).into_owned(), e)
        }
        Some(_) => {
            let mut at = 0;
            let len = enc::value_length(block, &mut at).unwrap_or(0);
            let ct = match block.get(at) {
                Some(&x) if x >= 0x80 => enc::content_type_name(x & 0x7F).unwrap_or("").into(),
                Some(_) => {
                    let s = &block[at..(at + len).min(block.len())];
                    let e = s.iter().position(|&x| x == 0).unwrap_or(s.len());
                    String::from_utf8_lossy(&s[..e]).into_owned()
                }
                None => String::new(),
            };
            (ct, at + len)
        }
        None => (String::new(), 0),
    }
}

/// Reads a method's request of PDU type `ty`, with the session's headers as defaults, and a trace line. `pdu` starts
/// at the URI length (Get: URI length, URI, headers; Post: URI length, headers length, URI, content type and headers,
/// data; WAP-230 §8.2.3.1–2).
pub(crate) fn method_req(ty: u8, pdu: &[u8], session: &[u8]) -> Option<(gate::Req, String)> {
    let (n, k) = uintvar(pdu, 0)?;
    let (hlen, k) = if ty >= POST {
        let (h, k2) = uintvar(pdu, k)?;
        (Some(h), k2)
    } else {
        (None, k)
    };
    let uri = pdu.get(k..k + n as usize)?;
    let k = k + n as usize;
    let (content_type, hdrs, body): (String, &[u8], &[u8]) = match hlen {
        Some(h) => {
            let block = pdu.get(k..k + h as usize)?;
            let (ct, used) = content_type_at(block);
            (
                ct,
                block.get(used.min(block.len())..).unwrap_or(&[]),
                &pdu[k + h as usize..],
            )
        }
        None => (String::new(), &pdu[k..], &[][..]),
    };
    let method = match ty {
        OPTIONS => "OPTIONS",
        HEAD => "HEAD",
        DELETE => "DELETE",
        TRACE => "TRACE",
        POST => "POST",
        PUT => "PUT",
        _ => "GET",
    };
    let mut headers = wsph::read(session);
    for (k2, v) in wsph::read(hdrs) {
        // a method's header replaces the session's of the same name
        headers.retain(|(n2, _)| !n2.eq_ignore_ascii_case(&k2));
        headers.push((k2, v));
    }
    let trace = alloc::format!("{method} [{}]", wsph::line(&headers));
    Some((
        gate::Req {
            method: String::from(method),
            url: String::from_utf8_lossy(uri).into_owned(),
            headers,
            content_type,
            body: body.to_vec(),
        },
        trace,
    ))
}

/// `trace` with what the gateway did, if anything.
fn with_what(trace: String, what: &str) -> String {
    if what.is_empty() {
        trace
    } else {
        alloc::format!("{trace}; gateway: {what}")
    }
}

impl Wap {
    /// The session of the browser at `remote:rport`.
    pub(crate) fn session(&self, remote: [u8; 4], rport: u16) -> Option<&Session> {
        self.sessions
            .iter()
            .find(|s| s.active && s.remote == remote && s.rport == rport)
    }

    /// The largest body, in octets, of a page or picture the gateway makes for the browser at `remote:rport`, so that
    /// its Reply is no longer than the session takes ([`Wap::takes`]).
    #[must_use]
    pub(crate) fn room(&self, remote: [u8; 4], rport: u16, sar: bool) -> usize {
        self.takes(remote, rport, sar).saturating_sub(REPLY_HEAD)
    }

    /// Handles a connectionless WSP datagram (port 9200); returns the answer's payload and what was done.
    pub(crate) fn connectionless(&mut self, data: &[u8], ctx: &mut gate::Ctx<'_>) -> (Option<Vec<u8>>, Did) {
        let (Some(&tid), Some(&ty)) = (data.first(), data.get(1)) else {
            self.n_bad = self.n_bad.wrapping_add(1);
            return (None, Did::Quiet);
        };
        if !(GET..=TRACE).contains(&ty) && !(POST..=PUT).contains(&ty) {
            return (None, Did::Quiet);
        }
        let Some((req, trace)) = method_req(ty, &data[2..], &[]) else {
            return (None, Did::Quiet);
        };
        ctx.room = ROOM_CL;
        let resp = gate::handle(&req, true, ctx);
        let (out, _) = reply_cl(tid, &resp, ty == HEAD);
        self.n_methods = self.n_methods.wrapping_add(1);
        let status = gate::status_text(resp.status);
        (
            Some(out),
            Did::Answered(
                req.url.into_bytes(),
                status,
                resp.body.len(),
                with_what(trace, &resp.what),
            ),
        )
    }

    /// Answers a WSP PDU carried by a class 2 Invoke from `remote:rport`, whose WTP re-assembles with `sar`; returns
    /// the reply PDU and what was done.
    fn wsp_co(
        &mut self,
        remote: [u8; 4],
        rport: u16,
        sar: bool,
        pdu: &[u8],
        ctx: &mut gate::Ctx<'_>,
    ) -> (Option<Vec<u8>>, Did) {
        let Some(&ty) = pdu.first() else {
            return (None, Did::Quiet);
        };
        match ty {
            CONNECT => {
                // version, capabilities length, headers length, capabilities, headers (§8.2.2.1)
                let version = pdu.get(1).copied().unwrap_or(0);
                let (caps_len, k) = uintvar(pdu, 2).unwrap_or((0, 2));
                let (hdr_len, k) = uintvar(pdu, k).unwrap_or((0, k));
                let caps = pdu.get(k..k + caps_len as usize).unwrap_or(&[]);
                let k = k + caps_len as usize;
                let hdrs = pdu.get(k..k + hdr_len as usize).unwrap_or(&[]);
                let c = wsph::read_caps(caps);
                let id = self.next_session.max(1);
                self.next_session = id.wrapping_add(1);
                let slot = self
                    .sessions
                    .iter()
                    .position(|s| s.active && s.remote == remote && s.rport == rport)
                    .or_else(|| self.sessions.iter().position(|s| !s.active))
                    .unwrap_or(0);
                self.sessions[slot] = Session {
                    active: true,
                    remote,
                    rport,
                    id,
                    client_sdu: c.client_sdu,
                    headers: hdrs[..hdrs.len().min(SESSION_HEADERS_MAX)].to_vec(),
                };
                self.n_connects = self.n_connects.wrapping_add(1);
                let mut o = alloc::vec![CONNECT_REPLY];
                enc::put_uintvar(&mut o, id);
                enc::put_uintvar(&mut o, 0); // no capabilities: the client's proposals stand (§6.3.2.1, step 4)
                enc::put_uintvar(&mut o, 0); // no headers
                let info = alloc::format!(
                    "version {}.{}, capabilities client-sdu={} server-sdu={} options=0x{:02X} method-requests={} \
                     push-requests={} client-msg={} server-msg={}; headers [{}]",
                    version >> 4,
                    version & 15,
                    c.client_sdu,
                    c.server_sdu,
                    c.options,
                    c.method_requests,
                    c.push_requests,
                    c.client_msg,
                    c.server_msg,
                    wsph::line(&wsph::read(hdrs))
                );
                (Some(o), Did::Connected(id, info))
            }
            RESUME => (Some(alloc::vec![REPLY, 0x20, 0x00]), Did::Quiet),
            GET..=TRACE | POST..=PUT => {
                let defaults = self.session(remote, rport).map(|s| &s.headers[..]).unwrap_or_default();
                let Some((req, trace)) = method_req(ty, &pdu[1..], defaults) else {
                    return (None, Did::Quiet);
                };
                let mut out = Vec::new();
                ctx.room = self.room(remote, rport, sar);
                let resp = reply(&req, ctx, ty == HEAD, &mut out);
                self.n_methods = self.n_methods.wrapping_add(1);
                let status = gate::status_text(resp.status);
                (
                    Some(out),
                    Did::Answered(
                        req.url.into_bytes(),
                        status,
                        resp.body.len(),
                        with_what(trace, &resp.what),
                    ),
                )
            }
            _ => (None, Did::Quiet),
        }
    }

    /// Takes a class 0 Invoke's WSP PDU `body` (no answer): a Disconnect ends the sessions of `remote:rport`.
    pub(crate) fn invoke_class_0(&mut self, remote: [u8; 4], rport: u16, body: &[u8]) {
        if body.first() == Some(&DISCONNECT) {
            for s in &mut self.sessions {
                if s.remote == remote && s.rport == rport {
                    *s = Session::default();
                }
            }
        }
    }

    /// Answers a class 2 Invoke's WSP PDU `body` (whole or re-assembled); `h` is the Invoke's first octet.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn invoke(
        &mut self,
        now: u64,
        remote: [u8; 4],
        rport: u16,
        tid: u16,
        h: u8,
        body: &[u8],
        ctx: &mut gate::Ctx<'_>,
    ) -> (Vec<Vec<u8>>, Did) {
        let mut out = Vec::new();
        // SAR unless GTR and TTR are both set (§8.2.2); a re-assembled Invoke's last packet has TTR alone
        let sar = wtp::sar(h);
        let (pdu, did) = self.wsp_co(remote, rport, sar, body, ctx);
        // GTR and TTR for the trace (WAP-224 §8.2.2)
        let flags = alloc::format!("; invoke 0x{h:02X} GTR {} TTR {}", (h >> 2) & 1, (h >> 1) & 1);
        let did = match did {
            Did::Connected(id, info) => Did::Connected(id, info + &flags),
            Did::Answered(u, s, n, t) => Did::Answered(u, s, n, t + &flags),
            d => d,
        };
        let Some(pdu) = pdu else {
            // nothing to answer: abort the transaction (USER, PROTOERR)
            out.push(wtp::abort(tid, wtp::ABORT_USER, PROTOERR));
            return (out, Did::Quiet);
        };
        out.extend(self.result(now, remote, rport, tid, sar, pdu));
        (out, did)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::wire::Ends;

    /// `application/vnd.wap.wmlc` as a short integer.
    const WMLC: u8 = 0x94;

    pub(crate) fn ctx() -> gate::Ctx<'static> {
        gate::Ctx {
            name: b"Net",
            jar: alloc::boxed::Box::leak(alloc::boxed::Box::default()),
            content: ngfxe_emu_core::net_options::Content::Adapted,
            room: usize::MAX,
            mms: None,
            sync: None,
            pictures: alloc::boxed::Box::leak(alloc::boxed::Box::default()),
            apps: &crate::apps::NONE,
            stream: false,
        }
    }

    pub(crate) fn last(d: Vec<Did>) -> Did {
        d.into_iter().rfind(|d| *d != Did::Quiet).unwrap_or(Did::Quiet)
    }

    pub(crate) fn ends() -> Ends {
        Ends {
            src: crate::GATEWAY,
            dst: [10, 64, 1, 5],
            src_port: PORT_CO,
            dst_port: 49152,
        }
    }

    #[test]
    fn uintvars_are_wap_230s() {
        let mut o = Vec::new();
        enc::put_uintvar(&mut o, 0x87A5);
        assert_eq!(o, [0x82, 0x8F, 0x25], "WAP-230 figure 12");
        assert_eq!(uintvar(&o, 0), Some((0x87A5, 3)));
        o.clear();
        enc::put_uintvar(&mut o, 0);
        assert_eq!(o, [0]);
        assert_eq!(
            (
                status_octet(200),
                status_octet(404),
                status_octet(502),
                status_octet(302)
            ),
            (0x20, 0x44, 0x62, 0x32)
        );
    }

    /// A connectionless Reply goes whole up to what a datagram carries; over that a page that says so goes instead, short
    /// enough for any such browser.
    #[test]
    fn a_connectionless_reply_too_large_for_a_datagram_says_so() {
        let most = wire::UDP_DATA_MAX - 1 - REPLY_HEAD;
        let whole = gate::Resp::ok("image/gif", alloc::vec![7; most]);
        let (o, another) = reply_cl(9, &whole, false);
        assert_eq!((o.len(), another), (wire::UDP_DATA_MAX, false));
        assert_eq!(o[..5], [9, REPLY, 0x20, 1, 0x9D]);
        let long = gate::Resp::ok("image/gif", alloc::vec![7; most + 1]);
        assert!(!reply_cl(9, &long, true).1, "a Head's reply has no body");
        let (o, another) = reply_cl(9, &long, false);
        assert_eq!((&o[..3], another), (&[9, REPLY, 0x62][..], true));
        assert!(o.len() < wtp::SDU_DEFAULT);
        assert!(String::from_utf8_lossy(&o).contains("The page is too large for the phone."));
    }

    /// A type with a charset is written in the general form; one without, as a short integer or text.
    #[test]
    fn a_content_type_carries_its_charset() {
        let ct = |t: &str| {
            let mut o = Vec::new();
            put_content_type(&mut o, t);
            o
        };
        assert_eq!(ct("application/vnd.wap.wmlc"), [WMLC]);
        assert_eq!(ct("image/x-icon"), b"image/x-icon\0");
        assert_eq!(ct("text/html"), [0x82]);
        // text/html; charset=utf-8: a length, the type, the charset parameter, UTF-8's MIBenum 106
        assert_eq!(ct("text/html; charset=utf-8"), [0x03, 0x82, 0x81, 0xEA]);
        // windows-1251 is MIBenum 2251: a long integer of two octets
        assert_eq!(
            ct("text/vnd.wap.wml;charset=\"Windows-1251\""),
            [0x05, 0x88, 0x81, 0x02, 0x08, 0xCB]
        );
        // type and charset without numbers: text and a text parameter (over 30 octets: the length quote)
        let x = ct("text/x-a; charset=x-b");
        assert_eq!(x[0] as usize, x.len() - 1);
        assert_eq!(&x[1..], b"text/x-a\0charset\0x-b\0");
        let x = ct("text/x-thing; charset=x-mystery");
        assert_eq!(&x[..2], [31, 31]);
        assert_eq!(&x[2..], b"text/x-thing\0charset\0x-mystery\0");
        // reads back what it wrote
        let (name, used) = content_type_at(&ct("text/html; charset=utf-8"));
        assert_eq!((name.as_str(), used), ("text/html", 4));
    }

    #[test]
    fn a_session_and_a_get() {
        let mut w = Wap::default();
        // Invoke, class 2, TID 1: Connect 1.0, Client-SDU-Size 3000, Accept: application/vnd.wap.wmlc
        let (out, did) = w.wtp(
            0,
            &ends(),
            &[
                0x0E, 0x00, 0x01, 0x12, 0x01, 0x10, 0x04, 0x02, 0x03, 0x80, 0x97, 0x38, 0x80, 0x94,
            ],
            &mut ctx(),
        );
        let Did::Connected(1, info) = last(did.clone()) else {
            panic!("{did:?}")
        };
        assert!(
            info.contains("client-sdu=3000") && info.contains("Accept: application/vnd.wap.wmlc"),
            "{info}"
        );
        assert!(info.ends_with("GTR 1 TTR 1"), "{info}");
        assert_eq!(w.sessions[0].client_sdu, 3000);
        assert_eq!(out, [alloc::vec![0x16, 0x80, 0x01, CONNECT_REPLY, 0x01, 0x00, 0x00]]);
        // the initiator's Ack ends the transaction
        let (out, _) = w.wtp(0, &ends(), &[0x18, 0x00, 0x01], &mut ctx());
        assert!(out.is_empty());
        assert!(w.trans.iter().all(|t| !t.active));
        // Get http://home.operator/: a Reply with a WBXML deck
        let uri = b"http://home.operator/";
        let mut inv = alloc::vec![0x0E, 0x00, 0x02, 0x12, 0x40, uri.len() as u8];
        inv.extend_from_slice(uri);
        let (out, did) = w.wtp(0, &ends(), &inv, &mut ctx());
        let Did::Answered(u, status, _, trace) = last(did.clone()) else {
            panic!("{did:?}")
        };
        assert_eq!((u.as_slice(), status.as_str()), (&uri[..], "200 OK"));
        assert!(trace.starts_with("GET [Accept: application/vnd.wap.wmlc]"), "{trace}");
        let r = &out[0];
        assert_eq!(&r[..7], &[0x16, 0x80, 0x02, REPLY, 0x20, 0x01, WMLC]);
        assert_eq!(&r[7..11], &[0x03, 0x04, 0x6A, 0x00], "a WBXML deck");
        // repeated (RID): the same Result, RID set
        inv[0] |= 1;
        let (again, _) = w.wtp(1, &ends(), &inv, &mut ctx());
        assert_eq!(again[0][0], 0x17);
        assert_eq!(&again[0][1..], &r[1..]);
        // no Ack: the timer sends it again
        let due = w.next_due(26_000).unwrap();
        let p = w.poll(due, 26_000);
        assert_eq!(p.len(), 1);
    }

    #[test]
    fn a_post_is_read_whole() {
        let mut w = Wap::default();
        let uri = b"http://home.operator/t/e";
        let body = b"q=abc&h=x+y";
        // Post: URI length, headers length, URI, content type (x-www-form-urlencoded), data
        let mut inv = alloc::vec![0x0E, 0x00, 0x03, 0x12, 0x60, uri.len() as u8, 0x01];
        inv.extend_from_slice(uri);
        inv.push(0x80 | 0x12);
        inv.extend_from_slice(body);
        let (out, did) = w.wtp(0, &ends(), &inv, &mut ctx());
        let Did::Answered(_, status, _, trace) = last(did.clone()) else {
            panic!("{did:?}")
        };
        assert_eq!(status, "200 OK");
        assert!(trace.starts_with("POST"), "{trace}");
        // the echo page names the method and the fields
        let deck = &out[0];
        let text = String::from_utf8_lossy(deck);
        assert!(text.contains("POST application/x-www-form-urlencoded"), "{text}");
        assert!(text.contains("h = [x y]"), "{text}");
    }

    #[test]
    fn connectionless_gets_are_answered() {
        let mut w = Wap::default();
        let uri = b"http://example.org/";
        let mut d = alloc::vec![0x07, 0x40, uri.len() as u8];
        d.extend_from_slice(uri);
        let (r, did) = w.connectionless(&d, &mut ctx());
        let r = r.unwrap();
        assert_eq!(&r[..5], &[0x07, REPLY, 0x62, 0x01, WMLC]);
        assert!(matches!(did, Did::Answered(_, ref s, _, _) if s == "502 Bad Gateway"));
    }
}
