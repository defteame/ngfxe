// SPDX-License-Identifier: MPL-2.0

//! **Streaming** (`--net stream=on`): the operator's streaming server on the gateway ([`crate::GATEWAY`]): RTSP 1.0
//! (RFC 2326) on TCP [`PORT`], and its one clip in RTP (RFC 3550) over UDP from [`SERVER_PORT`], RTCP from the port
//! after it. Streams come from the operator's own server alone, never from the internet: the clip is the project's own
//! test patterns, built-in sounds the network is given ([`Clip`]). A phone's request names its maker's description of
//! it on the internet (`x-wap-profile`); the server never asks for it. The operator's home page has a link to the clip
//! ([`ADDRESS`], [`crate::site::home`]).
//!
//! **What a phone asks** \[C:run: the 6230's 05.50, *Media › Media player › Go to address*, `rtsp://operator`\]:
//! `DESCRIBE` (no `OPTIONS` first), then `SETUP` of the track with
//! `Transport: RTP/AVP/UDP;unicast;client_port=1024-1025`, then `PLAY` with `Range: npt=00.000-…`; the player shows
//! "Loading" and plays once the packets come. `PAUSE`, `TEARDOWN`, and `GET_PARAMETER` or `OPTIONS` to keep a
//! session are answered too.
//!
//! **Audio alone**: the description is one AMR track. 05.50 refuses every description with both an audio and a video
//! track (it resets the connection about a second after the answer, sends no `SETUP` and shows nothing), and takes
//! either track alone (the crate's README lists the descriptions tried).
//!
//! **RTP** \[S\]: payload type [`PAYLOAD_TYPE`], [`FRAMES_PER_PACKET`] AMR frames (400 ms) a packet, in RFC 4867's
//! octet-aligned form (§4.4): the codec mode request 15 (none), a table-of-contents entry a frame (the F bit, the frame
//! type, Q 1), then each frame's speech bits in 26.101's order of importance, padded to whole octets. A frame the
//! network has not been given goes as NO_DATA (frame type 15, no bits). The packet holding frame k of a play goes at
//! the PLAY's tick plus k × 20 ms of guest time; the marker bit is set on a play's first. The clip's mode is the
//! network's choice, fixed for the run ([`Clip::new`]); the description allows any mode (no `mode-set`).
//!
//! **RTCP** \[S\]: a sender report with the source's CNAME every [`RTCP_EVERY_MS`] of a play, and at the clip's end a
//! last one with a BYE. The phone's own reports to either port are counted and need no answer. Its NTP time is the
//! guest time from [`NTP_EPOCH`].
//!
//! **Sessions** \[S\]: one at a time; a `SETUP` without a session replaces it. A session ends at `TEARDOWN`, when the
//! phone closes its connection, or after [`TIMEOUT_S`] seconds with no word from it (a request or an RTCP packet).
//!
//! **State** is the section `net.stream` ([`SECTION`]), registered only with `--net stream=on`: the counts and the
//! session. The clip's frames are the network's, never state.

use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use ngfxe_emu_state::{Visit, Visitor};

use crate::http::{self, header};
use crate::tcp::Conn;

/// The clip's address: the gateway by the operator's name ([`crate::dns::ZONE`]). The server has one clip and gives it
/// whatever the path, but a phone may want one: the 6600's and the 7610's players refuse an address without \[C:run\].
pub const ADDRESS: &str = "rtsp://operator/clip.3gp";
/// The server's TCP port.
pub const PORT: u16 = 554;
/// The section's leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("net.stream", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 1;

/// The longest request head kept while it arrives; a longer one is answered 400 and the connection closed.
pub const HEAD_MAX: usize = 4096;
/// The longest request body read (`GET_PARAMETER`, `SET_PARAMETER`).
pub const BODY_MAX: usize = 1024;

/// The server's RTP port; RTCP is the next.
pub const SERVER_PORT: u16 = 6970;
/// The clip's RTP payload type (dynamic, RFC 3551).
pub const PAYLOAD_TYPE: u8 = 97;
/// **\[S\]** AMR frames a packet: 400 ms, which keeps the one packet-data timeslot below 85 % at every coding scheme in
/// the mode the network chooses for it.
pub const FRAMES_PER_PACKET: u32 = 20;
/// An AMR frame, milliseconds.
pub const FRAME_MS: u64 = 20;
/// The RTP clock's samples a frame (8 kHz).
pub const FRAME_SAMPLES: u32 = 160;
/// **\[S\]** Between sender reports, milliseconds.
pub const RTCP_EVERY_MS: u64 = 5_000;
/// **\[S\]** A session with no word from the phone for this long ends, seconds (the `Session` header's `timeout`).
pub const TIMEOUT_S: u64 = 60;
/// **\[S\]** The NTP time of guest tick 0: 2004-01-01 00:00 UTC, seconds since 1900.
pub const NTP_EPOCH: u64 = 3_281_904_000;
/// The source's CNAME in its RTCP packets.
pub const CNAME: &str = "ngfxe@10.64.0.1";
/// **\[S\]** The first session's number; each `SETUP` that opens one takes the next (8 hex digits in `Session`).
const SESSION_BASE: u32 = 0x5EED_0000;

/// An AMR mode (26.101): its frame type, RFC 4867's FT (0 for 4.75 kbit/s to 7 for 12.2), and its speech bits.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Mode {
    /// The frame type.
    pub ft: u8,
    /// The speech bits of a frame.
    pub bits: u16,
}

impl Mode {
    /// AMR 12.2 kbit/s.
    pub const AMR_12_2: Mode = Mode { ft: 7, bits: 244 };
    /// AMR 10.2 kbit/s.
    pub const AMR_10_2: Mode = Mode { ft: 6, bits: 204 };
    /// AMR 7.95 kbit/s.
    pub const AMR_7_95: Mode = Mode { ft: 5, bits: 159 };
    /// AMR 4.75 kbit/s.
    pub const AMR_4_75: Mode = Mode { ft: 0, bits: 95 };

    /// The octets a frame's bits take, padded.
    #[must_use]
    pub const fn octets(self) -> usize {
        (self.bits as usize).div_ceil(8)
    }

    /// The description's bandwidth (`b=AS`), kbit/s: the speech bits a second, rounded up.
    #[must_use]
    pub const fn kbits(self) -> u32 {
        (self.bits as u32 * 50).div_ceil(1000)
    }
}

/// The clip the network gives the server: its parts in order, each a count of frames and, once the host has given the
/// pattern, its frames in the server's order (each [`Mode::octets`], 26.101's order of importance, the first bit the
/// most significant). Wiring and the host's sounds, never state.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Clip {
    mode: Option<Mode>,
    parts: Vec<(u32, Option<Arc<[u8]>>)>,
}

impl core::fmt::Debug for Clip {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let given = self.parts.iter().filter(|p| p.1.is_some()).count();
        write!(
            f,
            "Clip({:?}, {} frames, {given} of {} parts given)",
            self.mode,
            self.frames(),
            self.parts.len()
        )
    }
}

impl Clip {
    /// A clip in `mode` of parts of `counts` frames each, none given yet.
    #[must_use]
    pub fn new(mode: Mode, counts: &[u32]) -> Clip {
        Clip {
            mode: Some(mode),
            parts: counts.iter().map(|&n| (n, None)).collect(),
        }
    }

    /// Its mode.
    #[must_use]
    pub fn mode(&self) -> Option<Mode> {
        self.mode
    }

    /// Its frames.
    #[must_use]
    pub fn frames(&self) -> u32 {
        self.parts.iter().map(|p| p.0).sum()
    }

    /// Whether part `k` is given.
    #[must_use]
    pub fn given(&self, k: usize) -> bool {
        self.parts.get(k).is_some_and(|p| p.1.is_some())
    }

    /// Gives part `k` its frames (as many as it counts, each [`Mode::octets`]); a part given already, out of range or of
    /// the wrong length is left.
    pub fn give(&mut self, k: usize, frames: Arc<[u8]>) {
        let Some(octets) = self.mode.map(Mode::octets) else {
            return;
        };
        if let Some(p) = self.parts.get_mut(k)
            && p.1.is_none()
            && frames.len() == p.0 as usize * octets
        {
            p.1 = Some(frames);
        }
    }

    /// Frame `i`'s bits, if its part is given.
    #[must_use]
    pub fn frame(&self, i: u32) -> Option<&[u8]> {
        let octets = self.mode?.octets();
        let mut at = i;
        for (n, data) in &self.parts {
            if at < *n {
                let d = data.as_deref()?;
                let o = at as usize * octets;
                return d.get(o..o + octets);
            }
            at -= n;
        }
        None
    }
}

/// The one session.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    /// Its number, the `Session` header's value (0: none).
    pub id: u32,
    /// The phone's address.
    pub phone: [u8; 4],
    /// The phone's RTP port (its RTCP port the next).
    pub rtp_port: u16,
    /// RTP goes.
    pub playing: bool,
    /// The frame the play started at.
    pub from: u32,
    /// The frame the play stops before.
    pub until: u32,
    /// The PLAY's tick.
    pub play_at: u64,
    /// Frames sent since the PLAY.
    pub sent: u32,
    /// The next RTP sequence number.
    pub seq: u16,
    /// The RTP timestamp of the clip's first frame.
    pub ts0: u32,
    /// RTP packets sent in the session.
    pub packets: u32,
    /// Their payloads' octets.
    pub octets: u32,
    /// When the next sender report is due, ticks.
    pub rtcp_at: u64,
    /// RTCP packets the phone sent.
    pub heard: u32,
    /// The tick the phone last said something (a request or an RTCP packet).
    pub heard_at: u64,
}

impl Session {
    /// Its synchronisation source: its number.
    #[must_use]
    pub const fn ssrc(&self) -> u32 {
        self.id
    }
}

/// The operator's streaming server.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stream {
    /// Sessions opened.
    pub sessions: u32,
    /// Requests answered.
    pub requests: u32,
    /// The session.
    pub session: Session,
    /// The clip (wiring and the host's sounds, never state).
    pub clip: Clip,
}

impl Visit for Stream {
    fn visit(&mut self, v: &mut dyn Visitor) {
        v.field("sessions");
        v.u32(&mut self.sessions);
        v.field("requests");
        v.u32(&mut self.requests);
        let s = &mut self.session;
        v.field("s.id");
        v.u32(&mut s.id);
        v.field("s.phone");
        v.bytes(&mut s.phone);
        v.field("s.rtp_port");
        v.u16(&mut s.rtp_port);
        v.field("s.playing");
        v.bool(&mut s.playing);
        v.field("s.from");
        v.u32(&mut s.from);
        v.field("s.until");
        v.u32(&mut s.until);
        v.field("s.play_at");
        v.u64(&mut s.play_at);
        v.field("s.sent");
        v.u32(&mut s.sent);
        v.field("s.seq");
        v.u16(&mut s.seq);
        v.field("s.ts0");
        v.u32(&mut s.ts0);
        v.field("s.packets");
        v.u32(&mut s.packets);
        v.field("s.octets");
        v.u32(&mut s.octets);
        v.field("s.rtcp_at");
        v.u64(&mut s.rtcp_at);
        v.field("s.heard");
        v.u32(&mut s.heard);
        v.field("s.heard_at");
        v.u64(&mut s.heard_at);
    }
}

/// What serving a connection did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Served {
    /// Nothing whole has arrived yet.
    Waiting,
    /// The phone closed the connection.
    Closed,
    /// Requests answered, each its trace: the request line, the status, and the request's headers.
    Answered(Vec<Answer>),
}

/// One request answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// The request line.
    pub request: String,
    /// The status sent.
    pub status: u16,
    /// The request's headers, as one line.
    pub headers: String,
    /// What a PLAY started, for the host's note (`, AMR 4.75 kbit/s from 0.000 s to 32.080 s to 10.64.1.5:1024`);
    /// else empty.
    pub detail: String,
}

/// A datagram the server sends from the gateway.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Out {
    /// The phone's address.
    pub dst: [u8; 4],
    /// The server's port.
    pub src_port: u16,
    /// The phone's port.
    pub dst_port: u16,
    /// The datagram.
    pub data: Vec<u8>,
}

/// What a poll did: the datagrams to send and the notes for the host.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    /// The datagrams, in order.
    pub out: Vec<Out>,
    /// The notes.
    pub notes: Vec<String>,
}

/// The session description (SDP, RFC 4566, as 3GPP's packet-switched streaming has it) of the clip in `mode`,
/// `frames` long.
#[must_use]
pub fn sdp(mode: Mode, frames: u32) -> String {
    let [a, b, c, d] = crate::GATEWAY;
    let kbits = mode.kbits();
    let lines = [
        String::from("v=0"),
        format!("o=- 1 1 IN IP4 {a}.{b}.{c}.{d}"),
        String::from("s=ngfxe"),
        String::from("c=IN IP4 0.0.0.0"),
        format!("b=AS:{kbits}"),
        String::from("t=0 0"),
        String::from("a=control:*"),
        format!("a=range:npt=0-{}", Npt(frames)),
        format!("m=audio 0 RTP/AVP {PAYLOAD_TYPE}"),
        format!("b=AS:{kbits}"),
        format!("a=rtpmap:{PAYLOAD_TYPE} AMR/8000/1"),
        format!("a=fmtp:{PAYLOAD_TYPE} octet-align=1"),
        String::from("a=control:trackID=1"),
    ];
    let mut out = String::new();
    for l in lines {
        out.push_str(&l);
        out.push_str("\r\n");
    }
    out
}

/// A clip position in frames as an NPT time, seconds with milliseconds (`32.080`).
struct Npt(u32);

impl core::fmt::Display for Npt {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let ms = u64::from(self.0) * FRAME_MS;
        write!(f, "{}.{:03}", ms / 1000, ms % 1000)
    }
}

/// A mode's bit rate as text (`4.75 kbit/s`).
struct Kbits(Mode);

impl core::fmt::Display for Kbits {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self.0.ft {
            0 => "4.75 kbit/s",
            1 => "5.15 kbit/s",
            2 => "5.9 kbit/s",
            3 => "6.7 kbit/s",
            4 => "7.4 kbit/s",
            5 => "7.95 kbit/s",
            6 => "10.2 kbit/s",
            _ => "12.2 kbit/s",
        })
    }
}

/// The start of a `Range: npt=` value as a frame (rounded to the nearest; `now` and an empty start: `None`).
fn npt_start(range: &str) -> Option<u32> {
    let v = range.trim().strip_prefix("npt=")?;
    let start = v.split('-').next()?.trim();
    if start.is_empty() || start == "now" {
        return None;
    }
    // npt-sec (`12.5`) or npt-hhmmss (`0:00:12.5`)
    let mut secs_ms = 0u64;
    for part in start.split(':') {
        let (whole, frac) = part.split_once('.').unwrap_or((part, ""));
        let w: u64 = whole.parse().ok()?;
        let mut ms = 0u64;
        for (k, ch) in frac.chars().take(3).enumerate() {
            ms += u64::from(ch.to_digit(10)?) * [100, 10, 1][k];
        }
        secs_ms = secs_ms * 60 + w * 1000 + ms;
    }
    u32::try_from((secs_ms + FRAME_MS / 2) / FRAME_MS).ok()
}

/// The end of a `Range: npt=` value as a frame, if it names one.
fn npt_end(range: &str) -> Option<u32> {
    let v = range.trim().strip_prefix("npt=")?;
    let end = v.split_once('-')?.1.trim();
    if end.is_empty() {
        return None;
    }
    npt_start(&format!("npt={end}"))
}

/// The client's RTP port in a `Transport` it asked for (`client_port=1024-1025`), over UDP only.
fn client_port(asked: &str) -> Option<u16> {
    let first = asked.split(',').next()?;
    if first.contains("interleaved") || first.to_ascii_uppercase().contains("/TCP") {
        return None;
    }
    let ports = first.split(';').find_map(|p| p.trim().strip_prefix("client_port="))?;
    ports.split('-').next()?.trim().parse().ok()
}

/// The reason phrase of `status`.
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        454 => "Session Not Found",
        455 => "Method Not Valid in This State",
        461 => "Unsupported Transport",
        _ => "Not Implemented",
    }
}

/// Queues an answer on `c`: the status line, `CSeq`, the server, `extra` headers, and `body`.
fn write(c: &mut Conn, status: u16, cseq: &str, extra: &[&str], body: &str) {
    let mut head = format!(
        "RTSP/1.0 {status} {}\r\nCSeq: {cseq}\r\nServer: ngfxe\r\n",
        reason(status)
    );
    for h in extra {
        head.push_str(h);
        head.push_str("\r\n");
    }
    if !body.is_empty() {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    c.send.extend_from_slice(head.as_bytes());
    c.send.extend_from_slice(body.as_bytes());
}

/// Ticks of `frames` frames at `ms` ticks a millisecond.
const fn frame_ticks(frames: u32, ms: u64) -> u64 {
    frames as u64 * FRAME_MS * ms
}

impl Stream {
    /// The clip's length in frames.
    #[must_use]
    pub fn frames(&self) -> u32 {
        self.clip.frames()
    }

    /// Whether the clip is wanted: the phone has asked the server something (the network then asks for its sounds).
    #[must_use]
    pub fn wanted(&self) -> bool {
        self.requests > 0
    }

    /// Serves connection `c` at tick `now` (`ms` ticks a millisecond): every whole request that has arrived, answered in
    /// order.
    pub fn serve(&mut self, c: &mut Conn, now: u64, ms: u64) -> Served {
        if !c.writable() {
            return Served::Waiting;
        }
        let mut recv = core::mem::take(&mut c.recv);
        let mut answered = Vec::new();
        loop {
            let Some(r) = http::parse_request(&recv) else {
                if recv.len() > HEAD_MAX {
                    write(c, 400, "0", &[], "");
                    c.close();
                    answered.push(Answer {
                        request: String::from("(too long)"),
                        status: 400,
                        headers: String::new(),
                        detail: String::new(),
                    });
                    recv.clear();
                }
                break;
            };
            let hs = http::headers(&recv[..r.head_len]);
            let body = header(&hs, "content-length")
                .and_then(|v| v.trim().parse::<usize>().ok())
                .unwrap_or(0)
                .min(BODY_MAX);
            if recv.len() < r.head_len + body {
                break;
            }
            let request = String::from_utf8_lossy(recv[..r.head_len].split(|&x| x == b'\n').next().unwrap_or(&[]))
                .trim_end()
                .into();
            let method = String::from_utf8_lossy(r.method).into_owned();
            let uri = String::from_utf8_lossy(r.target).into_owned();
            let status = self.answer(c, now, ms, &method, &uri, &hs);
            let s = &self.session;
            let detail = if method == "PLAY" && status == 200 {
                let [a, b, cc, d] = s.phone;
                format!(
                    ", AMR {} from {} s to {} s to {a}.{b}.{cc}.{d}:{}",
                    Kbits(self.clip.mode().unwrap_or(Mode::AMR_12_2)),
                    Npt(s.from),
                    Npt(s.until),
                    s.rtp_port
                )
            } else {
                String::new()
            };
            answered.push(Answer {
                request,
                status,
                headers: hs
                    .iter()
                    .map(|(k, v)| format!("{k}: {v}"))
                    .collect::<Vec<_>>()
                    .join(" | "),
                detail,
            });
            recv.drain(..r.head_len + body);
        }
        let closed = c.peer_fin;
        c.recv = recv;
        if !answered.is_empty() {
            return Served::Answered(answered);
        }
        if closed {
            c.close();
            return Served::Closed;
        }
        Served::Waiting
    }

    /// The session ends (its RTP stops).
    pub fn end_session(&mut self) {
        self.session = Session::default();
    }

    /// Answers one request at `now`; its status.
    fn answer(&mut self, c: &mut Conn, now: u64, ms: u64, method: &str, uri: &str, hs: &[(String, String)]) -> u16 {
        self.requests = self.requests.wrapping_add(1);
        let cseq = header(hs, "cseq").unwrap_or("0").trim();
        let named = header(hs, "session").and_then(|s| u32::from_str_radix(s.split(';').next()?.trim(), 16).ok());
        let ours = self.session.id != 0 && named == Some(self.session.id);
        if ours {
            self.session.heard_at = now;
        }
        let session_line = format!("Session: {:08X}", self.session.id);
        match method {
            "OPTIONS" => {
                let public = "Public: OPTIONS, DESCRIBE, SETUP, PLAY, PAUSE, TEARDOWN, GET_PARAMETER";
                write(c, 200, cseq, &[public], "");
                200
            }
            "DESCRIBE" => {
                let Some(mode) = self.clip.mode() else {
                    write(c, 404, cseq, &[], "");
                    return 404;
                };
                let base = if uri.ends_with('/') {
                    String::from(uri)
                } else {
                    format!("{uri}/")
                };
                let cb = format!("Content-Base: {base}");
                write(
                    c,
                    200,
                    cseq,
                    &[&cb, "Content-Type: application/sdp"],
                    &sdp(mode, self.frames()),
                );
                200
            }
            "SETUP" => {
                if !uri.trim_end_matches('/').ends_with("trackID=1") {
                    write(c, 404, cseq, &[], "");
                    return 404;
                }
                let asked = header(hs, "transport").unwrap_or("");
                let Some(port) = client_port(asked) else {
                    write(c, 461, cseq, &[], "");
                    return 461;
                };
                if !ours {
                    self.sessions = self.sessions.wrapping_add(1);
                    self.session = Session {
                        id: SESSION_BASE.wrapping_add(self.sessions),
                        seq: (self.sessions as u16).wrapping_mul(1000),
                        ts0: self.sessions.wrapping_mul(1_000_000),
                        heard_at: now,
                        ..Session::default()
                    };
                }
                let s = &mut self.session;
                s.phone = c.remote;
                s.rtp_port = port;
                let first = asked.split(',').next().unwrap_or("RTP/AVP/UDP;unicast").trim();
                let tr = format!(
                    "Transport: {first};server_port={SERVER_PORT}-{};ssrc={:08X}",
                    SERVER_PORT + 1,
                    s.ssrc()
                );
                let se = format!("Session: {:08X};timeout={TIMEOUT_S}", s.id);
                write(c, 200, cseq, &[&tr, &se], "");
                200
            }
            "PLAY" => {
                if !ours {
                    write(c, 454, cseq, &[], "");
                    return 454;
                }
                let total = self.frames();
                let s = &mut self.session;
                let range = header(hs, "range").unwrap_or("");
                let from = npt_start(range).unwrap_or(s.from + s.sent).min(total);
                let until = npt_end(range).map_or(total, |e| e.clamp(from, total));
                s.playing = true;
                s.from = from;
                s.until = until;
                s.play_at = now;
                s.sent = 0;
                s.rtcp_at = now + RTCP_EVERY_MS * ms;
                let track = if uri.trim_end_matches('/').ends_with("trackID=1") {
                    String::from(uri.trim_end_matches('/'))
                } else {
                    format!("{}/trackID=1", uri.trim_end_matches('/'))
                };
                let rg = format!("Range: npt={}-{}", Npt(from), Npt(until));
                let info = format!(
                    "RTP-Info: url={track};seq={};rtptime={}",
                    s.seq,
                    s.ts0.wrapping_add(from.wrapping_mul(FRAME_SAMPLES))
                );
                write(c, 200, cseq, &[&session_line, &rg, &info], "");
                200
            }
            "PAUSE" => {
                if !ours {
                    write(c, 454, cseq, &[], "");
                    return 454;
                }
                let s = &mut self.session;
                if s.playing {
                    s.from += s.sent;
                    s.sent = 0;
                    s.playing = false;
                }
                write(c, 200, cseq, &[&session_line], "");
                200
            }
            "TEARDOWN" => {
                if !ours {
                    write(c, 454, cseq, &[], "");
                    return 454;
                }
                write(c, 200, cseq, &[], "");
                self.end_session();
                200
            }
            "GET_PARAMETER" | "SET_PARAMETER" => {
                let extra: Vec<&str> = if ours {
                    alloc::vec![session_line.as_str()]
                } else {
                    Vec::new()
                };
                write(c, 200, cseq, &extra, "");
                200
            }
            _ => {
                write(c, 501, cseq, &[], "");
                501
            }
        }
    }

    /// A datagram from the phone at `src` to the server's port `port` at `now`: its RTCP, counted while it is the
    /// session's phone.
    pub fn heard(&mut self, now: u64, src: [u8; 4], port: u16) {
        let s = &mut self.session;
        if s.id != 0 && src == s.phone && (port == SERVER_PORT || port == SERVER_PORT + 1) {
            s.heard = s.heard.wrapping_add(1);
            s.heard_at = now;
        }
    }

    /// The earliest tick the server has something to do: the next packet or report of a play, or a session's timeout.
    #[must_use]
    pub fn next_due(&self, ms: u64) -> Option<u64> {
        let s = &self.session;
        if s.id == 0 {
            return None;
        }
        let timeout = s.heard_at + TIMEOUT_S * 1000 * ms;
        if !s.playing {
            return Some(timeout);
        }
        Some(timeout.min(s.play_at + frame_ticks(s.sent, ms)).min(s.rtcp_at))
    }

    /// Sends what is due at `now` (`ms` ticks a millisecond): a play's packets, its reports, the end of the clip; ends a
    /// session the phone has left.
    pub fn poll(&mut self, now: u64, ms: u64) -> Sent {
        let mut done = Sent::default();
        if self.session.id == 0 {
            return done;
        }
        if now >= self.session.heard_at + TIMEOUT_S * 1000 * ms {
            done.notes.push(format!(
                "the operator's streaming server: session {:08X} timed out",
                self.session.id
            ));
            self.end_session();
            return done;
        }
        while self.session.playing {
            let s = self.session;
            let k = s.from + s.sent;
            if s.play_at + frame_ticks(s.sent, ms) > now {
                break;
            }
            if k >= s.until {
                // the play's end: a last report and a BYE
                done.out.push(self.rtcp(now, ms, true));
                self.session.playing = false;
                self.session.from = k;
                self.session.sent = 0;
                done.notes.push(format!(
                    "the operator's streaming server: the clip played to {} s ({} packets)",
                    Npt(k),
                    self.session.packets
                ));
                break;
            }
            let n = FRAMES_PER_PACKET.min(s.until - k);
            let p = self.packet(k, n, s.sent == 0);
            let s = &mut self.session;
            s.octets = s.octets.wrapping_add((p.len() - 12) as u32);
            s.packets = s.packets.wrapping_add(1);
            s.seq = s.seq.wrapping_add(1);
            s.sent += n;
            done.out.push(Out {
                dst: s.phone,
                src_port: SERVER_PORT,
                dst_port: s.rtp_port,
                data: p,
            });
        }
        if self.session.playing && now >= self.session.rtcp_at {
            done.out.push(self.rtcp(now, ms, false));
            self.session.rtcp_at += RTCP_EVERY_MS * ms;
        }
        done
    }

    /// The RTP packet of frames `k` to `k + n`, the marker set on a play's first.
    fn packet(&self, k: u32, n: u32, first: bool) -> Vec<u8> {
        let s = &self.session;
        let mode = self.clip.mode().unwrap_or(Mode::AMR_12_2);
        let mut p = Vec::with_capacity(13 + n as usize * (1 + mode.octets()));
        p.push(0x80);
        p.push(if first { 0x80 } else { 0 } | PAYLOAD_TYPE);
        p.extend_from_slice(&s.seq.to_be_bytes());
        p.extend_from_slice(&s.ts0.wrapping_add(k.wrapping_mul(FRAME_SAMPLES)).to_be_bytes());
        p.extend_from_slice(&s.ssrc().to_be_bytes());
        // the payload header: no codec mode request
        p.push(0xF0);
        for i in 0..n {
            let ft = if self.clip.frame(k + i).is_some() { mode.ft } else { 15 };
            let more = if i + 1 < n { 0x80 } else { 0 };
            p.push(more | ft << 3 | 0x04);
        }
        for i in 0..n {
            if let Some(f) = self.clip.frame(k + i) {
                p.extend_from_slice(f);
            }
        }
        p
    }

    /// A compound RTCP packet at `now`: the sender report and the CNAME, with a BYE at the clip's end.
    fn rtcp(&self, now: u64, ms: u64, bye: bool) -> Out {
        let s = &self.session;
        let hz = ms * 1000;
        let secs = now / hz.max(1);
        let frac = (u128::from(now % hz.max(1)) << 32) / u128::from(hz.max(1));
        let elapsed = (now.saturating_sub(s.play_at) / ms.max(1)) * 8;
        let rtp_now = s
            .ts0
            .wrapping_add(s.from.wrapping_mul(FRAME_SAMPLES))
            .wrapping_add(elapsed as u32);
        let mut p = Vec::with_capacity(64);
        // SR (RFC 3550 §6.4.1): no report blocks
        p.extend_from_slice(&[0x80, 200, 0, 6]);
        p.extend_from_slice(&s.ssrc().to_be_bytes());
        p.extend_from_slice(&((NTP_EPOCH + secs) as u32).to_be_bytes());
        p.extend_from_slice(&(frac as u32).to_be_bytes());
        p.extend_from_slice(&rtp_now.to_be_bytes());
        p.extend_from_slice(&s.packets.to_be_bytes());
        p.extend_from_slice(&s.octets.to_be_bytes());
        // SDES (§6.5): the CNAME, then the end, padded to 32 bits
        let mut chunk = Vec::from(s.ssrc().to_be_bytes());
        chunk.push(1);
        chunk.push(CNAME.len() as u8);
        chunk.extend_from_slice(CNAME.as_bytes());
        chunk.push(0);
        while chunk.len() % 4 != 0 {
            chunk.push(0);
        }
        p.extend_from_slice(&[0x81, 202]);
        p.extend_from_slice(&((chunk.len() / 4) as u16).to_be_bytes());
        p.extend_from_slice(&chunk);
        if bye {
            // BYE (§6.6)
            p.extend_from_slice(&[0x81, 203, 0, 1]);
            p.extend_from_slice(&s.ssrc().to_be_bytes());
        }
        Out {
            dst: s.phone,
            src_port: SERVER_PORT + 1,
            dst_port: s.rtp_port.wrapping_add(1),
            data: p,
        }
    }
}

#[cfg(test)]
mod tests;
