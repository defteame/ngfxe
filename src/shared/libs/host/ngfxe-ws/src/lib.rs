// SPDX-License-Identifier: MPL-2.0

//! The server side of WebSocket (RFC 6455): the handshake key, client frames checked and joined, and a blocking reader.
//! The core does no I/O of its own. As far as a link needs it: the accept key of the opening handshake (§4.2.2; the
//! request's checks are its user's), the frames (§5): binary and text messages, fragments reassembled, ping answered
//! with pong, close answered with close; a client's frames must be masked and a server's are not (§5.1).
//!
//! The core reads bytes its user holds: [`parse_header`] checks a client's frame header at the front of a buffer as
//! soon as its octets allow (or says how many more it needs), [`parse_frame`] takes a whole frame off it, a
//! [`Reassembler`] turns the frames into [`Event`]s and writes nothing, and [`close_reply`] is a close's answer. The
//! gateway's relay runs it over its socket's buffer on its own runtime. The blocking reader, [`recv`], runs it over
//! any reader and writer, reading exactly the octets each step needs: `ngfxe bridge`'s links with a web page
//! (`ngfxe-hostlink`'s bridge `Server`).

use std::io::{self, Read, Write};

/// The GUID a server appends to the client's key (§4.2.2).
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
/// The largest message a link takes (a PC tool's burst is far smaller; a larger one is a protocol error).
pub const MESSAGE_MAX: usize = 1 << 20;

/// The close codes its users send (§7.4.1; 1013 is IANA's registry's).
pub mod close {
    /// Done: the purpose fulfilled (an idle socket closed).
    pub const NORMAL: u16 = 1000;
    /// The server is going away.
    pub const GOING_AWAY: u16 = 1001;
    /// The peer broke the protocol (an unmasked frame, a reserved bit, an unknown opcode).
    pub const PROTOCOL: u16 = 1002;
    /// A message of a kind the endpoint does not take (text where binary is spoken).
    pub const UNSUPPORTED: u16 = 1003;
    /// A message whose content does not decode.
    pub const INVALID: u16 = 1007;
    /// A message past the endpoint's bound.
    pub const TOO_BIG: u16 = 1009;
    /// Try again later (a limit reached).
    pub const TRY_LATER: u16 = 1013;
}

/// `Sec-WebSocket-Accept` for a client's `Sec-WebSocket-Key` (§4.2.2): base64 of SHA-1 of the key and the GUID.
#[must_use]
pub fn accept_key(key: &str) -> String {
    let mut h = ngfxe_digest::Sha1::new();
    h.update(key.trim().as_bytes());
    h.update(GUID.as_bytes());
    ngfxe_digest::base64(&h.finalize())
}

/// A message's kind.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Bytes.
    Binary,
    /// UTF-8 text.
    Text,
}

/// What a read gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// A whole data message.
    Data(Kind, Vec<u8>),
    /// The client closed (the close was answered).
    Closed,
}

/// A frame's opcode (§5.2): the six this side reads; the others are reserved, and a frame of one breaks the protocol.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Opcode {
    /// A message's fragment after its first.
    Continuation,
    /// A text message's first frame.
    Text,
    /// A binary message's first frame.
    Binary,
    /// A close (§5.5.1).
    Close,
    /// A ping (§5.5.2).
    Ping,
    /// A pong (§5.5.3).
    Pong,
}

impl Opcode {
    /// The opcode of a frame's low four bits, unless they are a reserved one.
    const fn from_bits(bits: u8) -> Option<Self> {
        match bits {
            0x0 => Some(Self::Continuation),
            0x1 => Some(Self::Text),
            0x2 => Some(Self::Binary),
            0x8 => Some(Self::Close),
            0x9 => Some(Self::Ping),
            0xA => Some(Self::Pong),
            _ => None,
        }
    }

    /// Its four bits.
    #[must_use]
    pub const fn bits(self) -> u8 {
        match self {
            Self::Continuation => 0x0,
            Self::Text => 0x1,
            Self::Binary => 0x2,
            Self::Close => 0x8,
            Self::Ping => 0x9,
            Self::Pong => 0xA,
        }
    }

    /// A control frame's (§5.5): a close, a ping or a pong.
    const fn is_control(self) -> bool {
        matches!(self, Self::Close | Self::Ping | Self::Pong)
    }
}

/// A frame's bytes as a server writes it (unmasked, final).
#[must_use]
pub fn frame(opcode: Opcode, payload: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(payload.len() + 10);
    f.push(0x80 | opcode.bits());
    match payload.len() {
        n if n < 126 => f.push(n as u8),
        n if n <= 0xFFFF => {
            f.push(126);
            f.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            f.push(127);
            f.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    f.extend_from_slice(payload);
    f
}

/// Writes a data message.
///
/// # Errors
/// The stream's.
pub fn send<W: Write>(w: &mut W, kind: Kind, payload: &[u8]) -> io::Result<()> {
    let op = match kind {
        Kind::Text => Opcode::Text,
        Kind::Binary => Opcode::Binary,
    };
    w.write_all(&frame(op, payload))?;
    w.flush()
}

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.to_owned())
}

/// Why a client's frame, or the message it is part of, is refused (the server fails the connection: §7.1.7).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// It breaks the protocol (§5, close code 1002): a reserved bit set, no mask, an unknown opcode, a control frame
    /// fragmented or past 125 octets, a continuation with no message, a new message inside a fragmented one (the
    /// words say which).
    Protocol(&'static str),
    /// A message past the reader's bound (close code 1009), refused as soon as its length is known, before its octets
    /// are read.
    TooBig,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Protocol(why) => why,
            Self::TooBig => "a message past the endpoint's bound",
        })
    }
}

impl std::error::Error for FrameError {}

/// A refusal as a read's error ([`io::ErrorKind::InvalidData`], the refusal its inner value).
fn refused(e: FrameError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e)
}

/// The octets of a frame's extended payload length after its second octet `b1` (§5.2): none, 2 (126) or 8 (127).
const fn extended(b1: u8) -> usize {
    match b1 & 0x7F {
        126 => 2,
        127 => 8,
        _ => 0,
    }
}

/// The payload length of a frame whose second octet is `b1` and whose extended length is `ext` (§5.2: network order).
fn length(b1: u8, ext: &[u8]) -> u64 {
    match b1 & 0x7F {
        126 | 127 => ext.iter().fold(0, |n, &b| n << 8 | u64::from(b)),
        n => u64::from(n),
    }
}

/// A client's frame header, checked (§5.2).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The message's last frame.
    pub fin: bool,
    /// What the frame is.
    pub opcode: Opcode,
    /// The payload's octets: at most the bound the header was read with.
    pub len: usize,
    /// The masking key (§5.3).
    pub mask: [u8; 4],
    /// The header's octets, the masking key's included: where the payload starts.
    pub header_len: usize,
}

/// What the front of a buffer holds of a client's frame header ([`parse_header`]).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Peek {
    /// The header, whole and checked.
    Header(Header),
    /// Not yet whole: this many more octets before it can be read further (a blocking reader reads exactly them, so it
    /// never takes the next frame's).
    More(usize),
}

/// The client's frame header at the front of `buf`, checked as soon as its octets allow: a reserved bit, no mask or an
/// unknown opcode once the first two are there (§5.2); a control frame past 125 octets or fragmented (§5.5), or a
/// payload past `max`, once its length is.
///
/// # Errors
/// [`FrameError::Protocol`] for a frame that breaks the protocol, [`FrameError::TooBig`] for a payload past `max`.
pub fn parse_header(buf: &[u8], max: usize) -> Result<Peek, FrameError> {
    let &[b0, b1, ..] = buf else {
        return Ok(Peek::More(2 - buf.len()));
    };
    if b0 & 0x70 != 0 {
        return Err(FrameError::Protocol("a reserved bit is set"));
    }
    if b1 & 0x80 == 0 {
        return Err(FrameError::Protocol("a client's frame is not masked"));
    }
    let Some(opcode) = Opcode::from_bits(b0 & 0x0F) else {
        return Err(FrameError::Protocol("an unknown opcode"));
    };
    let fin = b0 & 0x80 != 0;
    let at = 2 + extended(b1);
    let Some(ext) = buf.get(2..at) else {
        return Ok(Peek::More(at - buf.len()));
    };
    let len = length(b1, ext);
    // a control frame is whole and short: 125 octets at most, never fragmented (§5.5)
    if opcode.is_control() && (len > 125 || !fin) {
        return Err(FrameError::Protocol("a control frame fragmented or past 125 octets"));
    }
    let len = usize::try_from(len)
        .ok()
        .filter(|&n| n <= max)
        .ok_or(FrameError::TooBig)?;
    let Some(&[m0, m1, m2, m3]) = buf.get(at..at + 4) else {
        return Ok(Peek::More(at + 4 - buf.len()));
    };
    Ok(Peek::Header(Header {
        fin,
        opcode,
        len,
        mask: [m0, m1, m2, m3],
        header_len: at + 4,
    }))
}

/// A payload unmasked in place with its frame's masking key (§5.3); the same masks it.
pub fn unmask(payload: &mut [u8], mask: [u8; 4]) {
    for (i, b) in payload.iter_mut().enumerate() {
        *b ^= mask[i % 4];
    }
}

/// The first whole client's frame of `buf`, if one is there yet: its header ([`parse_header`]'s checks, a payload past
/// `max` refused as soon as its length is read) and its payload unmasked. The frame took `header_len + len` octets.
///
/// # Errors
/// [`parse_header`]'s.
pub fn parse_frame(buf: &[u8], max: usize) -> Result<Option<(Header, Vec<u8>)>, FrameError> {
    let Peek::Header(h) = parse_header(buf, max)? else {
        return Ok(None);
    };
    let Some(body) = buf.get(h.header_len..h.header_len.saturating_add(h.len)) else {
        return Ok(None);
    };
    let mut payload = body.to_vec();
    unmask(&mut payload, h.mask);
    Ok(Some((h, payload)))
}

/// What a client's frames come to ([`Reassembler::push`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A whole data message, its fragments joined.
    Message(Kind, Vec<u8>),
    /// A ping and its payload, which a pong carries back.
    Ping(Vec<u8>),
    /// A pong.
    Pong,
    /// The client's close and its payload, its code and reason ([`close_reply`] answers it).
    Close(Vec<u8>),
}

/// A client's frames joined into messages, a message at most its bound. It answers nothing itself: its user answers a
/// ping or a close as it sees fit.
#[derive(Clone, Debug)]
pub struct Reassembler {
    max: usize,
    msg: Option<(Kind, Vec<u8>)>,
}

impl Reassembler {
    /// One whose messages, joined, are at most `max` octets.
    #[must_use]
    pub const fn new(max: usize) -> Self {
        Self { max, msg: None }
    }

    /// A frame (its header's `fin` and `opcode`, its payload unmasked): the event it completes, or none for a message's
    /// fragment short of its last.
    ///
    /// # Errors
    /// [`FrameError::Protocol`] for a continuation with no message or a new message inside a fragmented one,
    /// [`FrameError::TooBig`] for a message joined past the bound.
    pub fn push(&mut self, fin: bool, opcode: Opcode, payload: Vec<u8>) -> Result<Option<Event>, FrameError> {
        match opcode {
            Opcode::Close => return Ok(Some(Event::Close(payload))),
            Opcode::Ping => return Ok(Some(Event::Ping(payload))),
            Opcode::Pong => return Ok(Some(Event::Pong)),
            Opcode::Continuation => {
                let Some((_, buf)) = self.msg.as_mut() else {
                    return Err(FrameError::Protocol("a continuation with no message"));
                };
                if buf.len() + payload.len() > self.max {
                    return Err(FrameError::TooBig);
                }
                buf.extend_from_slice(&payload);
            }
            Opcode::Text | Opcode::Binary => {
                if self.msg.is_some() {
                    return Err(FrameError::Protocol("a new message inside a fragmented one"));
                }
                let kind = if opcode == Opcode::Text {
                    Kind::Text
                } else {
                    Kind::Binary
                };
                self.msg = Some((kind, payload));
            }
        }
        Ok(if fin {
            self.msg.take().map(|(k, b)| Event::Message(k, b))
        } else {
            None
        })
    }
}

/// A close frame's bytes (unmasked, a server's): `code` and the `reason`'s first 123 octets (§5.5.1).
#[must_use]
pub fn close_frame(code: u16, reason: &str) -> Vec<u8> {
    let mut body = code.to_be_bytes().to_vec();
    let mut end = reason.len().min(123);
    while !reason.is_char_boundary(end) {
        end -= 1;
    }
    body.extend_from_slice(&reason.as_bytes()[..end]);
    frame(Opcode::Close, &body)
}

/// A server's answer to a client's close whose payload is `payload` (§5.5.1): a close with the client's code, if it
/// gave one.
#[must_use]
pub fn close_reply(payload: &[u8]) -> Vec<u8> {
    frame(Opcode::Close, payload.get(..2).unwrap_or(&[]))
}

/// Reads the next data message from a client, answering pings and a close on `w` (the same connection); fragments are
/// joined. A frame that is not masked, a reserved bit set, an unknown opcode or a message past [`MESSAGE_MAX`] is an
/// error (§5.1, §5.2: the server fails the connection), each refused at its header, before the octets after it.
///
/// # Errors
/// The stream's, and the protocol's refusals ([`io::ErrorKind::InvalidData`], a [`FrameError`] inside).
pub fn recv<R: Read, W: Write>(r: &mut R, w: &mut W) -> io::Result<Message> {
    recv_within(r, w, MESSAGE_MAX)
}

/// [`recv`] with messages of at most `max` octets: one past it is refused before its octets are read.
fn recv_within<R: Read, W: Write>(r: &mut R, w: &mut W, max: usize) -> io::Result<Message> {
    let mut joined = Reassembler::new(max);
    loop {
        let h = read_header(r, max)?;
        let mut payload = vec![0u8; h.len];
        r.read_exact(&mut payload)?;
        unmask(&mut payload, h.mask);
        match joined.push(h.fin, h.opcode, payload).map_err(refused)? {
            Some(Event::Message(k, b)) => return Ok(Message::Data(k, b)),
            Some(Event::Ping(p)) => {
                w.write_all(&frame(Opcode::Pong, &p))?;
                w.flush()?;
            }
            Some(Event::Close(p)) => {
                let _ = w.write_all(&close_reply(&p));
                let _ = w.flush();
                return Ok(Message::Closed);
            }
            Some(Event::Pong) | None => {}
        }
    }
}

/// A client's frame header read off `r`: exactly its octets, the checks made as each part of it arrives.
fn read_header<R: Read>(r: &mut R, max: usize) -> io::Result<Header> {
    // two octets, an extended length of at most eight, the masking key's four
    let mut h = [0u8; 14];
    let mut have = 0;
    loop {
        match parse_header(&h[..have], max).map_err(refused)? {
            Peek::Header(header) => return Ok(header),
            Peek::More(n) => {
                r.read_exact(&mut h[have..have + n])?;
                have += n;
            }
        }
    }
}

/// A server's frame as a client reads it (unmasked; a test's or a tool's client): its opcode and payload, whole.
/// Fragments are not joined, pings not answered.
///
/// # Errors
/// The stream's; a masked frame, one of an unknown opcode, or one past `max` ([`io::ErrorKind::InvalidData`]).
pub fn read_frame<R: Read>(r: &mut R, max: usize) -> io::Result<(Opcode, Vec<u8>)> {
    let mut h = [0u8; 10];
    r.read_exact(&mut h[..2])?;
    if h[1] & 0x80 != 0 {
        return Err(bad("a server's frame is masked"));
    }
    let opcode = Opcode::from_bits(h[0] & 0x0F).ok_or_else(|| bad("an unknown opcode"))?;
    let at = 2 + extended(h[1]);
    r.read_exact(&mut h[2..at])?;
    let len = usize::try_from(length(h[1], &h[2..at])).map_err(|_| bad("a frame past the address space"))?;
    if len > max {
        return Err(refused(FrameError::TooBig));
    }
    let mut data = vec![0u8; len];
    r.read_exact(&mut data)?;
    Ok((opcode, data))
}

/// A client's frame (masked with `mask`): what a test's client writes.
#[must_use]
pub fn client_frame(opcode: Opcode, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
    let mut f = frame(opcode, payload);
    let at = f.len() - payload.len();
    f[1] |= 0x80;
    let mut masked = f.split_off(at);
    unmask(&mut masked, mask);
    f.extend_from_slice(&mask);
    f.extend(masked);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A client's frame of the reserved opcode 3.
    fn reserved(payload: &[u8]) -> Vec<u8> {
        let mut f = client_frame(Opcode::Binary, payload, [0; 4]);
        f[0] = (f[0] & 0xF0) | 0x3;
        f
    }

    /// Whether a read failed for a message past its bound.
    fn too_big(e: &io::Error) -> bool {
        e.get_ref().and_then(|i| i.downcast_ref()) == Some(&FrameError::TooBig)
    }

    #[test]
    fn the_rfcs_handshake_example() {
        // RFC 6455 §1.3
        assert_eq!(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn frames_round_trip_with_pings_and_fragments() {
        let mut wire = Vec::new();
        wire.extend(client_frame(Opcode::Ping, b"hi", [1, 2, 3, 4]));
        // a binary message in two fragments
        let mut first = client_frame(Opcode::Binary, b"ab", [9, 8, 7, 6]);
        first[0] &= 0x7F;
        wire.extend(first);
        wire.extend(client_frame(Opcode::Continuation, &[0u8; 300], [5, 5, 5, 5]));
        wire.extend(client_frame(Opcode::Text, b"text", [0, 0, 0, 0]));
        wire.extend(client_frame(Opcode::Close, &[0x03, 0xE8], [1, 1, 1, 1]));
        let mut r = wire.as_slice();
        let mut out = Vec::new();
        let m = recv(&mut r, &mut out).unwrap();
        let mut want = b"ab".to_vec();
        want.extend([0u8; 300]);
        assert_eq!(m, Message::Data(Kind::Binary, want));
        assert_eq!(out, frame(Opcode::Pong, b"hi"), "the ping answered");
        assert_eq!(
            recv(&mut r, &mut out).unwrap(),
            Message::Data(Kind::Text, b"text".to_vec())
        );
        assert_eq!(recv(&mut r, &mut out).unwrap(), Message::Closed);
        assert_eq!(
            &out[out.len() - 4..],
            close_reply(&[0x03, 0xE8]),
            "the close answered with its code"
        );
        // an unmasked frame is refused
        let unmasked = frame(Opcode::Binary, b"x");
        assert!(recv(&mut unmasked.as_slice(), &mut Vec::new()).is_err());
        assert_eq!(frame(Opcode::Binary, &vec![0u8; 70_000])[1], 127);
    }

    #[test]
    fn a_bound_refuses_a_message_past_it_and_a_client_reads_a_servers_frames() {
        let wire = client_frame(Opcode::Binary, &[7u8; 40], [1, 2, 3, 4]);
        let e = recv_within(&mut wire.as_slice(), &mut Vec::new(), 39).unwrap_err();
        assert!(too_big(&e), "{e}");
        assert!(recv_within(&mut wire.as_slice(), &mut Vec::new(), 40).is_ok());
        // two fragments past the bound together
        let mut two = client_frame(Opcode::Binary, &[1u8; 30], [0, 0, 0, 0]);
        two[0] &= 0x7F;
        two.extend(client_frame(Opcode::Continuation, &[2u8; 30], [0, 0, 0, 0]));
        assert!(too_big(
            &recv_within(&mut two.as_slice(), &mut Vec::new(), 40).unwrap_err()
        ));
        assert!(!too_big(&bad("x")));
        // a control frame past 125 octets, or fragmented, breaks the protocol (§5.5)
        let long_ping = client_frame(Opcode::Ping, &[0u8; 126], [1, 2, 3, 4]);
        let e = recv_within(&mut long_ping.as_slice(), &mut Vec::new(), 1024).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{e}");
        assert!(!too_big(&e));
        let mut cut_ping = client_frame(Opcode::Ping, b"x", [1, 2, 3, 4]);
        cut_ping[0] &= 0x7F;
        assert!(recv_within(&mut cut_ping.as_slice(), &mut Vec::new(), 1024).is_err());
        let ping = client_frame(Opcode::Ping, &[0u8; 125], [1, 2, 3, 4]);
        let mut wire = ping;
        wire.extend(client_frame(Opcode::Binary, b"ok", [0, 0, 0, 0]));
        let mut out = Vec::new();
        assert_eq!(
            recv_within(&mut wire.as_slice(), &mut out, 1024).unwrap(),
            Message::Data(Kind::Binary, b"ok".to_vec()),
            "125 octets: a ping answered"
        );
        // a close frame: the code and the reason, cut at a character's end
        let c = close_frame(close::TRY_LATER, &"é".repeat(70));
        let (op, body) = read_frame(&mut c.as_slice(), 1024).unwrap();
        assert_eq!((op, &body[..2]), (Opcode::Close, &1013u16.to_be_bytes()[..]));
        assert_eq!(body.len(), 2 + 122, "61 two-octet characters of the 123 octets");
        let (op, body) = read_frame(&mut frame(Opcode::Binary, b"hi").as_slice(), 2).unwrap();
        assert_eq!((op, body.as_slice()), (Opcode::Binary, &b"hi"[..]));
        assert!(
            read_frame(&mut wire.as_slice(), 1024).is_err(),
            "a masked frame is a client's"
        );
        let mut odd = frame(Opcode::Binary, b"");
        odd[0] = 0x83;
        assert!(read_frame(&mut odd.as_slice(), 2).is_err(), "a reserved opcode");
        let mid = frame(Opcode::Binary, &[3; 300]);
        assert_eq!(read_frame(&mut mid.as_slice(), 300).unwrap().1, vec![3; 300]);
        assert!(too_big(&read_frame(&mut mid.as_slice(), 299).unwrap_err()));
    }

    #[test]
    fn a_clients_frames_are_read_whole_and_checked() {
        let f = client_frame(Opcode::Binary, b"hello", [1, 2, 3, 4]);
        // a frame not yet whole is none yet, at every length short of it
        for n in 0..f.len() {
            assert_eq!(parse_frame(&f[..n], 1024), Ok(None), "{n} octets");
        }
        let mut two = f.clone();
        two.extend_from_slice(&client_frame(Opcode::Ping, b"p", [5, 6, 7, 8]));
        let (h, payload) = parse_frame(&two, 1024).unwrap().unwrap();
        assert_eq!(
            (h.fin, h.opcode, payload.as_slice(), h.header_len + h.len),
            (true, Opcode::Binary, &b"hello"[..], f.len())
        );
        // 126 and 127: the longer lengths
        let mid = client_frame(Opcode::Binary, &[7; 300], [9, 9, 9, 9]);
        assert_eq!(parse_frame(&mid, 1024).unwrap().unwrap().1, vec![7; 300]);
        let mut long = vec![0x82, 0xFF];
        long.extend_from_slice(&u64::MAX.to_be_bytes());
        assert_eq!(
            parse_frame(&long, 1024),
            Err(FrameError::TooBig),
            "refused at its length"
        );
        assert_eq!(parse_frame(&mid, 299), Err(FrameError::TooBig));
        // unmasked, a reserved bit, an unknown opcode, a control frame long or cut
        assert!(matches!(
            parse_frame(&frame(Opcode::Binary, b"x"), 1024),
            Err(FrameError::Protocol(_))
        ));
        let mut rsv = f.clone();
        rsv[0] |= 0x40;
        assert!(matches!(parse_frame(&rsv, 1024), Err(FrameError::Protocol(_))));
        assert!(matches!(
            parse_frame(&reserved(b""), 1024),
            Err(FrameError::Protocol(_))
        ));
        let mut ping = vec![0x89, 0x80 | 126, 0, 126, 0, 0, 0, 0];
        ping.extend_from_slice(&[0; 126]);
        assert!(
            matches!(parse_frame(&ping, 1024), Err(FrameError::Protocol(_))),
            "a ping past 125 octets"
        );
        let mut cut = client_frame(Opcode::Ping, b"", [0; 4]);
        cut[0] &= 0x7F;
        assert!(matches!(parse_frame(&cut, 1024), Err(FrameError::Protocol(_))));
    }

    #[test]
    fn a_header_asks_for_exactly_the_octets_it_lacks() {
        let f = client_frame(Opcode::Binary, &[1; 300], [4, 3, 2, 1]);
        assert_eq!(parse_header(&[], 1024), Ok(Peek::More(2)));
        assert_eq!(parse_header(&f[..2], 1024), Ok(Peek::More(2)), "the 16-bit length");
        assert_eq!(parse_header(&f[..3], 1024), Ok(Peek::More(1)));
        assert_eq!(parse_header(&f[..4], 1024), Ok(Peek::More(4)), "the masking key");
        let want = Header {
            fin: true,
            opcode: Opcode::Binary,
            len: 300,
            mask: [4, 3, 2, 1],
            header_len: 8,
        };
        assert_eq!(parse_header(&f[..8], 1024), Ok(Peek::Header(want)));
        assert_eq!(
            parse_header(&f, 1024),
            Ok(Peek::Header(want)),
            "the payload is not the header's"
        );
        // refused as soon as the octets say so: the bound at the length, before the masking key
        assert_eq!(parse_header(&f[..4], 299), Err(FrameError::TooBig));
        // an unknown opcode at its first two octets: a reader never waits for, nor reads, its payload
        let unknown = reserved(&[0; 40]);
        assert!(matches!(
            parse_header(&unknown[..2], 1024),
            Err(FrameError::Protocol(_))
        ));
        let e = recv(&mut &unknown[..2], &mut Vec::new()).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{e}");
    }

    #[test]
    fn frames_join_into_events_and_nothing_is_answered_by_itself() {
        let mut r = Reassembler::new(4);
        assert_eq!(r.push(false, Opcode::Text, b"ab".to_vec()), Ok(None));
        assert_eq!(
            r.push(true, Opcode::Ping, b"p".to_vec()),
            Ok(Some(Event::Ping(b"p".to_vec())))
        );
        assert_eq!(r.push(true, Opcode::Pong, Vec::new()), Ok(Some(Event::Pong)));
        assert!(matches!(
            r.push(true, Opcode::Binary, Vec::new()),
            Err(FrameError::Protocol(_))
        ));
        assert_eq!(
            r.push(true, Opcode::Continuation, b"cd".to_vec()),
            Ok(Some(Event::Message(Kind::Text, b"abcd".to_vec())))
        );
        assert!(matches!(
            r.push(true, Opcode::Continuation, Vec::new()),
            Err(FrameError::Protocol(_))
        ));
        assert_eq!(r.push(false, Opcode::Binary, b"abc".to_vec()), Ok(None));
        assert_eq!(
            r.push(true, Opcode::Continuation, b"de".to_vec()),
            Err(FrameError::TooBig)
        );
        let mut r = Reassembler::new(4);
        assert_eq!(
            r.push(true, Opcode::Close, vec![0x03, 0xE9, b'x']),
            Ok(Some(Event::Close(vec![0x03, 0xE9, b'x'])))
        );
        assert_eq!(close_reply(&[0x03, 0xE9, b'x']), frame(Opcode::Close, &[0x03, 0xE9]));
        assert_eq!(
            close_reply(&[0x03]),
            frame(Opcode::Close, &[]),
            "no whole code: none echoed"
        );
    }
}
