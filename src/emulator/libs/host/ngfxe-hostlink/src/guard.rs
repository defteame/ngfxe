// SPDX-License-Identifier: MPL-2.0

//! The guard on a tool's connection: one that starts as a browser's does is closed before a byte of it reaches the phone.
//!
//! Any page in a browser can make it connect to a port on this computer and send a request there, whose body is the
//! page's choice. The phone's cable and air know no request from noise, so the far end checks: each new connection's
//! first bytes are held until they are seen to be a browser's or not ([`Guard::take`]).
//!
//! What a browser sends first is known, and is all that is refused: a tool that nobody has seen here yet still works.
//!
//! - HTTP: a method and the request's target (`POST /…`), whatever method the page chose.
//! - TLS: its hello.
//! - WebRTC, three ways \[C:run\] (Chrome 158, from a page of a public site, which asks the person nothing first): a STUN
//!   request to a TURN server, one to a peer with its length in front, and for a peer behind a proxy an old SSL hello.
//!   STUN has its cookie at a fixed place, and nothing of these is the page's choice before it.
//!
//! What a PC tool sends is none of these: an FBUS frame or its preamble (0x55, 0x1E), a SIR frame (0xFF, 0xC0) or an AT
//! command, which ends with its line. The guard judges bytes, never silence: a connection that says nothing (a virtual
//! machine's serial port, or a browser's that was opened and never used) stays, and has the link for as long as it likes.

/// How many bytes are held: text this long that is neither a line nor a frame is no PC tool's.
pub const HOLD_MAX: usize = 1_024;

/// What the first bytes are.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
enum Verdict {
    /// Not known yet: they could still be either.
    Open,
    /// A PC tool's.
    Tool,
    /// A browser's.
    Web,
}

/// What becomes of the bytes just read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// Held until more come.
    Held,
    /// For the phone, with those held before them.
    Pass(Vec<u8>),
    /// Not a PC tool: close the connection. None of its bytes may reach the phone.
    Refused,
}

/// One connection's guard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Guard {
    held: Vec<u8>,
    /// The first bytes were a tool's: the rest pass untouched.
    tool: bool,
}

impl Guard {
    /// Takes the next bytes of the connection.
    pub fn take(&mut self, bytes: &[u8]) -> Taken {
        if self.tool {
            return Taken::Pass(bytes.to_vec());
        }
        self.held.extend_from_slice(bytes);
        match judge(&self.held) {
            Verdict::Open => Taken::Held,
            Verdict::Tool => {
                self.tool = true;
                Taken::Pass(core::mem::take(&mut self.held))
            }
            Verdict::Web => {
                self.held.clear();
                Taken::Refused
            }
        }
    }
}

/// The characters of an HTTP method (RFC 9110's `tchar`). FBUS's preamble, 0x55, is one of them (`U`).
const fn is_method(b: u8) -> bool {
    b.is_ascii_alphanumeric()
        || matches!(
            b,
            b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
        )
}

/// STUN's cookie (RFC 8489), the same in every message.
const COOKIE: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];
/// The longest first message of a browser's to a peer: its names are at most 256 characters each.
const STUN_MAX: usize = 1_024;

/// Whether the cookie stands at `at`; `None`: as far as the bytes go, it may.
fn cookie(first: &[u8], at: usize) -> Option<bool> {
    let here = first.get(at..).unwrap_or_default();
    let n = here.len().min(COOKIE.len());
    if here.get(..n) != COOKIE.get(..n) {
        return Some(false);
    }
    (n == COOKIE.len()).then_some(true)
}

/// Whether the bytes start a WebRTC connection; `None`: they may. What is held for it is only what could be a browser's
/// own message, so that a tool's short opening is never kept from the phone.
fn webrtc(first: &[u8]) -> Option<bool> {
    let word = |at: usize| Some(usize::from(u16::from_be_bytes([*first.get(at)?, *first.get(at + 1)?])));
    if cookie(first, 4) == Some(true) || cookie(first, 6) == Some(true) {
        return Some(true);
    }
    // a hello of SSL 2's form for version 3: its length with the top bit, 1, the version
    let hello = match first {
        [0x80, n, 0x01, 0x03, ..] if *n > 0 => return Some(true),
        [0x80] => true,
        [0x80, n, rest @ ..] => *n > 0 && matches!(rest, [] | [0x01]),
        _ => false,
    };
    // a request's type, its length, the cookie
    let request = |at: usize| {
        first.get(at).is_none_or(|b| *b == 0)
            && first.get(at + 1).is_none_or(|b| *b != 0)
            && word(at + 2).is_none_or(|n| n % 4 == 0)
            && cookie(first, at + 4).is_none()
    };
    // the same with the length of it all in front
    let framed = match word(0) {
        None => first.first().is_none_or(|b| usize::from(*b) <= STUN_MAX >> 8),
        Some(n) => (20..=STUN_MAX).contains(&n) && word(4).is_none_or(|inner| inner + 20 == n) && request(2),
    };
    if hello || request(0) || framed {
        None
    } else {
        Some(false)
    }
}

/// What a connection that starts with `first` is, by its first [`HOLD_MAX`] bytes, however they were cut.
fn judge(first: &[u8]) -> Verdict {
    let first = first.get(..HOLD_MAX).unwrap_or(first);
    match webrtc(first) {
        Some(true) => return Verdict::Web,
        Some(false) => {}
        None => return Verdict::Open,
    }
    let open = if first.len() < HOLD_MAX {
        Verdict::Open
    } else {
        Verdict::Web
    };
    // a server skips empty lines before a request
    let at = first.iter().position(|b| !matches!(b, b'\r' | b'\n'));
    let Some(first) = at.and_then(|at| first.get(at..)) else {
        return open;
    };
    // TLS: a handshake record of version 3
    match first {
        [0x16] => return open,
        [0x16, 0x03, ..] => return Verdict::Web,
        _ => {}
    }
    // HTTP: a method, a space, the target. A method of its own choosing is as good as a known one
    let method = first.iter().take_while(|b| is_method(**b)).count();
    let target = match first.get(method) {
        None => return open,
        Some(b' ') if method > 0 => first.get(method + 1..).unwrap_or_default(),
        Some(_) => return Verdict::Tool,
    };
    match target.first() {
        None => return open,
        Some(b'/' | b'*') => return Verdict::Web,
        Some(_) => {}
    }
    // a whole address as the target (`CONNECT host:port HTTP/1.1`): told by the line's end
    let line = target.iter().take_while(|b| matches!(**b, b' '..=b'~')).count();
    let text = target.get(..line).unwrap_or_default();
    if text.windows(5).any(|w| w == b"HTTP/") {
        Verdict::Web
    } else if line < target.len() {
        Verdict::Tool
    } else {
        open
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A version request as `ngfxe fbus identify` and gnokii send it.
    const FRAME: [u8; 16] = [
        0x1E, 0x00, 0x0C, 0x1B, 0x00, 0x08, 0x00, 0x01, 0x00, 0x07, 0x01, 0x00, 0x01, 0x60, 0x13, 0x75,
    ];

    /// What a page's WebRTC sent to a port of this computer first, cut after the parts that are always there (Chrome 158):
    /// a request for a TURN server's help, a check of a peer (its length in front), and one of a peer behind a proxy.
    const TURN: [u8; 28] = [
        0x00, 0x03, 0x00, 0x08, 0x21, 0x12, 0xA4, 0x42, 0x2F, 0x67, 0x74, 0x63, 0x74, 0x55, 0x6E, 0x4F, 0x45, 0x6C,
        0x64, 0x67, 0x00, 0x19, 0x00, 0x04, 0x11, 0x00, 0x00, 0x00,
    ];
    const PEER: [u8; 24] = [
        0x00, 0x64, 0x00, 0x01, 0x00, 0x50, 0x21, 0x12, 0xA4, 0x42, 0x4D, 0x56, 0x39, 0x56, 0x4B, 0x46, 0x54, 0x69,
        0x41, 0x70, 0x57, 0x4D, 0x00, 0x06,
    ];
    const PEER_SSL: [u8; 24] = [
        0x80, 0x46, 0x01, 0x03, 0x01, 0x00, 0x2D, 0x00, 0x00, 0x00, 0x10, 0x01, 0x00, 0x80, 0x03, 0x00, 0x80, 0x07,
        0x00, 0xC0, 0x06, 0x00, 0x40, 0x02,
    ];

    /// Gives `all` to a guard in pieces of `n`: what passed, and whether it was refused.
    fn run(all: &[u8], n: usize) -> (Vec<u8>, bool) {
        let mut g = Guard::default();
        let mut out = Vec::new();
        for p in all.chunks(n) {
            match g.take(p) {
                Taken::Held => {}
                Taken::Pass(b) => out.extend(b),
                Taken::Refused => return (out, true),
            }
        }
        (out, false)
    }

    #[test]
    fn a_web_request_never_passes_however_it_is_cut() {
        let long = format!("POST /{} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n", "a".repeat(5_000));
        let own = format!("{} /x HTTP/1.1\r\n\r\n", "U".repeat(300));
        let endless = "U".repeat(HOLD_MAX + 9);
        let heads: [&[u8]; 17] = [
            b"GET / HTTP/1.1\r\nHost: 127.0.0.1:5555\r\n\r\n",
            b"POST /x?y=1 HTTP/1.1\r\nHost: 127.0.0.1:5555\r\nContent-Length: 18\r\n\r\n",
            b"HEAD / HTTP/1.1\r\n\r\n",
            b"PUT /f HTTP/1.1\r\n\r\n",
            b"PATCH /f HTTP/1.1\r\n\r\n",
            b"DELETE /f HTTP/1.1\r\n\r\n",
            b"OPTIONS * HTTP/1.1\r\n\r\n",
            b"CONNECT 127.0.0.1:5555 HTTP/1.1\r\n\r\n",
            b"GET http://127.0.0.1:5555/ HTTP/1.1\r\n\r\n",
            b"\r\nPOST / HTTP/1.1\r\n\r\n",
            b"\x16\x03\x01\x02\x00\x01\x00\x01\xFC\x03\x03",
            &TURN,
            &PEER,
            &PEER_SSL,
            long.as_bytes(),
            own.as_bytes(),
            endless.as_bytes(),
        ];
        for head in heads {
            let mut all = head.to_vec();
            all.extend(FRAME);
            for n in [1, 2, 3, 7, 64, 1_000, all.len()] {
                let (passed, refused) = run(&all, n);
                let shown = String::from_utf8_lossy(head.get(..20.min(head.len())).unwrap_or_default());
                assert!(refused, "{shown:?} in pieces of {n}");
                assert!(passed.is_empty(), "{shown:?} in pieces of {n}: {passed:02X?}");
            }
        }
    }

    #[test]
    fn a_pc_tools_first_bytes_pass_untouched() {
        let preamble = |n: usize| {
            let mut v = vec![0x55; n];
            v.extend(FRAME);
            v
        };
        let mut suite = b"at&f\r\n\0UUUU".to_vec();
        suite.extend([
            0x1E, 0x00, 0x10, 0xD7, 0x00, 0x08, 0x00, 0x00, 0x05, 0x12, 0x04, 0x00, 0x01, 0x60,
        ]);
        let openings: [(&str, Vec<u8>); 17] = [
            ("a frame alone", FRAME.to_vec()),
            ("gnokii's preamble", preamble(55)),
            ("Gammu's preamble", preamble(128)),
            ("the DKU-5's start", b"AT\r\n".to_vec()),
            ("gnokii's AT start", b"AT*NOKIAFBUS\r".to_vec()),
            ("Nokia PC Suite's start", suite),
            ("an AT command with a value", b"AT+CMGF=1\r".to_vec()),
            ("a dialled number", b"ATD +358 7180\r".to_vec()),
            ("IrDA's extra BOFs", vec![0xFF, 0xFF, 0xFF, 0xC0, 0xFF, 0x3F, 0x01]),
            ("a bare BOF", vec![0xC0, 0xFF, 0x93, 0xC1]),
            ("0x16 without TLS's version", vec![0x16, 0x55, 0x1E]),
            ("OBEX's CONNECT", vec![0x80, 0x00, 0x07, 0x10, 0x00, 0x20, 0x00]),
            ("a Phonet message", vec![0x1B, 0x00, 0x10, 0x1B, 0x00, 0x08, 0x00, 0x01]),
            (
                "the older bus",
                vec![0x1F, 0x00, 0x1D, 0x40, 0x00, 0x02, 0xC8, 0x01, 0x80],
            ),
            ("a line held low first", vec![0x00, 0x00]),
            ("one low byte, then a frame", [&[0x00][..], &FRAME].concat()),
            ("a byte that asks who is there", vec![0x05]),
        ];
        for (what, bytes) in openings {
            for n in [1, 2, 5, bytes.len()] {
                assert_eq!(run(&bytes, n), (bytes.clone(), false), "{what} in pieces of {n}");
            }
        }
    }

    /// What follows a tool's first bytes is the tool's, whatever it looks like (a page written to the phone).
    #[test]
    fn only_the_first_bytes_are_judged() {
        let mut g = Guard::default();
        assert_eq!(g.take(&FRAME), Taken::Pass(FRAME.to_vec()));
        let page = b"GET / HTTP/1.1\r\nHost: x\r\n\r\n";
        assert_eq!(g.take(page), Taken::Pass(page.to_vec()));
    }
}
