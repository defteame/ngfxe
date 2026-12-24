// SPDX-License-Identifier: MPL-2.0

//! The native [`Endpoint`]: a TCP port on the host, over `std::net`.
//!
//! Security: the default address is 127.0.0.1. Another host may connect only when the address given is `*` or
//! `0.0.0.0` (every interface), which the user asks for explicitly (`ngfxe_emu_session::spec::parse_listen`). A browser
//! connects from this computer too, so a connection that starts as a browser's does (HTTP, TLS, WebRTC) is closed and
//! counted before any of it can be read here ([`crate::guard`]). One that says nothing has the link, as a tool's may.
//!
//! A port another program holds, on any address, is refused as in use ([`crate::bind`]). The backlog is 128; the poll
//! refuses a second client. A failure to bind carries the host's error number (`(error 10048)`).
//!
//! A client that takes none of the bytes held for it for [`STALL`] is dropped as well: it would keep every other tool out.
//!
//! A read or a write that finds the connection closed or broken drops the client, with the same counts as a poll, and
//! the next [`Endpoint::check`] or [`Endpoint::poll`] reports it. So the `client gone` line is printed even when a tool
//! closes as soon as it has its answer (the pump writes the answer, then reads, and the close lands in between).

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::time::Instant;

use crate::endpoint::{Counts, Endpoint, IN_CAP, OUT_CAP, Opens, Polled, STALL};
use crate::guard::{Guard, Taken};
use crate::state::{LinkState, NoLink};

/// The refusal for a listen spec that does not parse.
pub const BAD_SPEC: &str = "want PORT or ADDR:PORT (ADDR an IPv4 address, localhost or *)";

/// A TCP endpoint.
#[derive(Debug)]
pub struct TcpEndpoint {
    listener: TcpListener,
    client: Option<TcpStream>,
    /// The client's guard: what it holds is not read yet, and is lost if the client closes.
    guard: Guard,
    addr: String,
    peer: String,
    out: Vec<u8>,
    /// Since when the client has taken none of `out`.
    stuck: Option<Instant>,
    inb: Vec<u8>,
    n: Counts,
    /// A read or a write dropped the client, and no check or poll has reported it yet.
    unreported: bool,
}

/// A reason, with the host's error number when there is one.
pub(crate) fn say(msg: &str, e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) if code != 0 => format!("{msg} (error {code})"),
        _ => String::from(msg),
    }
}

/// Writes as much of `out` as the non-blocking stream `s` takes now, removing it from `out`. Returns the octets
/// written, and false when the far end has gone (a write of nothing, or an error other than a full buffer).
pub(crate) fn write_held(s: &mut impl Write, out: &mut Vec<u8>) -> (usize, bool) {
    let mut written = 0;
    while !out.is_empty() {
        match s.write(out) {
            Ok(0) => return (written, false),
            Ok(k) => {
                written += k;
                out.drain(..k);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => {
                return (written, true);
            }
            Err(_) => return (written, false),
        }
    }
    (written, true)
}

impl TcpEndpoint {
    /// Listens on `spec`: `PORT` or `ADDR:PORT`, ADDR an IPv4 address, `localhost` or `*`. Port 0 takes a free one
    /// ([`Endpoint::addr`] gives it).
    ///
    /// # Errors
    ///
    /// The reason: [`BAD_SPEC`], or the host's refusal to bind or listen.
    pub fn open(spec: &str) -> Result<TcpEndpoint, NoLink> {
        let failed = |words: String| NoLink {
            state: LinkState::Failed { why: words.clone() },
            words,
        };
        let Some(a) = ngfxe_emu_session::spec::parse_listen(spec) else {
            return Err(failed(String::from(BAD_SPEC)));
        };
        let sa = SocketAddrV4::new(Ipv4Addr::from(a.ip), a.port);
        let listener = crate::bind::listen(sa).map_err(|e| {
            let words = say("cannot bind the address (in use?)", &e);
            if crate::bind::taken(&e) {
                NoLink {
                    state: LinkState::PortTaken { port: a.port },
                    words,
                }
            } else {
                failed(words)
            }
        })?;
        listener
            .set_nonblocking(true)
            .map_err(|e| failed(say("cannot listen", &e)))?;
        let addr = listener.local_addr().map_or_else(|_| sa.to_string(), |l| l.to_string());
        Ok(TcpEndpoint {
            listener,
            client: None,
            guard: Guard::default(),
            addr,
            peer: String::new(),
            out: Vec::new(),
            stuck: None,
            inb: Vec::new(),
            n: Counts::default(),
            unreported: false,
        })
    }

    fn drop_client(&mut self) {
        self.client = None;
        self.guard = Guard::default();
        self.peer.clear();
        self.n.dropped += self.out.len() as u64;
        self.out.clear();
        self.stuck = None;
    }

    /// Sends what is held; false if the client has gone, or takes nothing any more (counted).
    fn flush(&mut self) -> bool {
        let Some(c) = self.client.as_mut() else { return true };
        let (written, there) = write_held(c, &mut self.out);
        self.n.bytes_out += written as u64;
        if written > 0 || self.out.is_empty() {
            self.stuck = None;
            return there;
        }
        let stalled = there && self.stuck.get_or_insert_with(Instant::now).elapsed() >= STALL;
        self.n.stalled += u64::from(stalled);
        there && !stalled
    }

    /// Takes what the client has sent, as far as there is room; false when the client has gone, or is no PC tool
    /// (counted). Reading at every poll notices a close even while the client's last bytes are unread.
    fn drain(&mut self) -> bool {
        let Some(c) = self.client.as_mut() else { return true };
        let mut buf = [0u8; IN_CAP];
        while self.inb.len() < IN_CAP {
            let room = IN_CAP - self.inb.len();
            match c.read(&mut buf[..room]) {
                Ok(0) => return false,
                Ok(k) => match self.guard.take(&buf[..k]) {
                    Taken::Held => {}
                    Taken::Pass(b) => {
                        self.n.bytes_in += b.len() as u64;
                        self.inb.extend_from_slice(&b);
                    }
                    Taken::Refused => {
                        self.n.not_tools += 1;
                        return false;
                    }
                },
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => return true,
                Err(_) => return false,
            }
        }
        true
    }

    /// [`Endpoint::poll`]'s second half: takes the client that waits and refuses the others; `gone` is what the first
    /// half found.
    fn admit(&mut self, gone: bool) -> Polled {
        let mut ev = Polled { gone, new: false };
        while let Ok((s, peer)) = self.listener.accept() {
            // the client may have closed since it was last looked at, and this be the same tool again; one that came in
            // this poll was never reported, so its end is not either
            let left = self.check();
            ev.gone |= left && !ev.new;
            if self.client.is_some() {
                drop(s); // the cable has one far end
                self.n.refused += 1;
                continue;
            }
            let _ = s.set_nonblocking(true);
            let _ = s.set_nodelay(true);
            self.client = Some(s);
            self.peer = peer.to_string();
            // a request is usually here already: closed before it counts as a client
            let before = self.n.not_tools;
            let _ = self.drain();
            if self.n.not_tools > before {
                self.drop_client();
                continue;
            }
            self.n.clients += 1;
            ev.new = true;
        }
        ev
    }
}

impl Endpoint for TcpEndpoint {
    fn poll(&mut self) -> Polled {
        let gone = self.check();
        self.admit(gone)
    }

    fn check(&mut self) -> bool {
        if self.client.is_some() && (!self.flush() || !self.drain()) {
            self.drop_client();
            return true;
        }
        core::mem::take(&mut self.unreported)
    }

    fn connected(&self) -> bool {
        self.client.is_some()
    }

    fn read(&mut self, buf: &mut [u8]) -> usize {
        if buf.is_empty() {
            return 0;
        }
        if self.client.is_some() && !self.drain() {
            self.drop_client(); // closed, or broken
            self.unreported = true;
        }
        let k = self.inb.len().min(buf.len());
        buf[..k].copy_from_slice(&self.inb[..k]);
        self.inb.drain(..k);
        k
    }

    fn write(&mut self, bytes: &[u8]) -> usize {
        if bytes.is_empty() {
            return 0;
        }
        if self.client.is_none() {
            self.n.dropped += bytes.len() as u64;
            return 0;
        }
        let room = OUT_CAP - self.out.len();
        let take = bytes.len().min(room);
        self.n.dropped += (bytes.len() - take) as u64;
        self.out.extend_from_slice(&bytes[..take]);
        if !self.flush() {
            self.drop_client();
            self.unreported = true;
        }
        take
    }

    fn addr(&self) -> &str {
        &self.addr
    }

    fn peer(&self) -> &str {
        &self.peer
    }

    fn counts(&self) -> Counts {
        self.n
    }
}

/// A port is bound at once: the opening is its result, taken by the first step.
impl Opens for TcpEndpoint {
    type Opening = Option<Result<TcpEndpoint, NoLink>>;

    fn begin(_: &[String], _: &str, listen: &str, _: u64) -> Self::Opening {
        Some(TcpEndpoint::open(listen))
    }

    fn step(o: &mut Self::Opening, _: u64) -> Result<TcpEndpoint, LinkState> {
        match o.take() {
            Some(Ok(ep)) => Ok(ep),
            Some(Err(no)) => Err(no.state),
            None => Err(LinkState::Off),
        }
    }

    fn over(o: &Self::Opening) -> bool {
        o.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The poll's second half until it did something, for a wall second at most.
    fn admitted(ep: &mut TcpEndpoint) -> Polled {
        let (t0, refused) = (Instant::now(), ep.n.refused);
        loop {
            let p = ep.admit(false);
            if p != Polled::default() || ep.n.refused > refused || t0.elapsed().as_secs() >= 1 {
                return p;
            }
            std::thread::yield_now();
        }
    }

    /// A tool that closes and connects again after the poll has looked for its close, before it takes the ones that
    /// wait, is served; a second tool beside a live one is refused there as anywhere.
    #[test]
    fn a_close_and_a_connect_inside_a_poll_are_gone_and_new() {
        let mut ep = TcpEndpoint::open("127.0.0.1:0").expect("listening");
        let addr = ep.addr().to_owned();
        let connect = || TcpStream::connect(&addr).expect("a client connects");
        let first = connect();
        assert_eq!(admitted(&mut ep), Polled { gone: false, new: true });

        assert!(!ep.check(), "still there");
        drop(first);
        while !matches!(ep.client.as_ref().expect("held").peek(&mut [0]), Ok(0)) {
            std::thread::yield_now();
        }
        let next = connect();
        assert_eq!(admitted(&mut ep), Polled { gone: true, new: true });
        assert_eq!(ep.peer(), next.local_addr().expect("its address").to_string());
        assert_eq!((ep.n.clients, ep.n.refused), (2, 0));

        assert!(!ep.check(), "still there");
        let _second = connect();
        assert_eq!(admitted(&mut ep), Polled::default());
        assert_eq!(ep.peer(), next.local_addr().expect("its address").to_string());
        assert_eq!((ep.n.clients, ep.n.refused), (2, 1));
    }
}
