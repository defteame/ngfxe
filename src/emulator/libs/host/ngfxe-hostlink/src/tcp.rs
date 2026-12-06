// SPDX-License-Identifier: MPL-2.0

//! The native [`Endpoint`]: a TCP port on the host, over `std::net`.
//!
//! Security: the default address is 127.0.0.1. Another host may connect only when the address given is `*` or
//! `0.0.0.0` (every interface), which the user asks for explicitly (`ngfxe_emu_session::spec::parse_listen`).
//!
//! The listener is `std`'s, which sets `SO_REUSEADDR` only off Windows, so on Windows a port another socket holds is
//! refused as in use. The backlog is `std`'s (128); the poll refuses a second client. A failure to bind carries the
//! host's error number (`(error 10048)`).
//!
//! A read or a write that finds the connection closed or broken drops the client, with the same counts as a poll, and
//! the next [`Endpoint::check`] or [`Endpoint::poll`] reports it. So the `client gone` line is printed even when a tool
//! closes as soon as it has its answer (the pump writes the answer, then reads, and the close lands in between).

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};

use crate::endpoint::{Counts, Endpoint, IN_CAP, OUT_CAP, Polled};

/// The refusal for a listen spec that does not parse.
pub const BAD_SPEC: &str = "want PORT or ADDR:PORT (ADDR an IPv4 address, localhost or *)";

/// A TCP endpoint.
#[derive(Debug)]
pub struct TcpEndpoint {
    listener: TcpListener,
    client: Option<TcpStream>,
    addr: String,
    peer: String,
    out: Vec<u8>,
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
    pub fn open(spec: &str) -> Result<TcpEndpoint, String> {
        let Some(a) = ngfxe_emu_session::spec::parse_listen(spec) else {
            return Err(String::from(BAD_SPEC));
        };
        let sa = SocketAddrV4::new(Ipv4Addr::from(a.ip), a.port);
        let listener = TcpListener::bind(sa).map_err(|e| say("cannot bind the address (in use?)", &e))?;
        listener.set_nonblocking(true).map_err(|e| say("cannot listen", &e))?;
        let addr = listener.local_addr().map_or_else(|_| sa.to_string(), |l| l.to_string());
        Ok(TcpEndpoint {
            listener,
            client: None,
            addr,
            peer: String::new(),
            out: Vec::new(),
            inb: Vec::new(),
            n: Counts::default(),
            unreported: false,
        })
    }

    fn drop_client(&mut self) {
        self.client = None;
        self.peer.clear();
        self.n.dropped += self.out.len() as u64;
        self.out.clear();
    }

    /// Sends what is held; false if the client has gone.
    fn flush(&mut self) -> bool {
        let Some(c) = self.client.as_mut() else { return true };
        let (written, there) = write_held(c, &mut self.out);
        self.n.bytes_out += written as u64;
        there
    }

    /// Takes what the client has sent, as far as there is room; false when the client has gone. Reading at every poll
    /// notices a close even while the client's last bytes are unread.
    fn drain(&mut self) -> bool {
        let Some(c) = self.client.as_mut() else { return true };
        let mut buf = [0u8; IN_CAP];
        while self.inb.len() < IN_CAP {
            let room = IN_CAP - self.inb.len();
            match c.read(&mut buf[..room]) {
                Ok(0) => return false,
                Ok(k) => {
                    self.n.bytes_in += k as u64;
                    self.inb.extend_from_slice(&buf[..k]);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::Interrupted => return true,
                Err(_) => return false,
            }
        }
        true
    }
}

impl Endpoint for TcpEndpoint {
    fn poll(&mut self) -> Polled {
        let mut ev = Polled {
            gone: self.check(),
            new: false,
        };
        while let Ok((s, peer)) = self.listener.accept() {
            if self.client.is_some() {
                drop(s); // the cable has one far end
                self.n.refused += 1;
                continue;
            }
            let _ = s.set_nonblocking(true);
            let _ = s.set_nodelay(true);
            self.client = Some(s);
            self.peer = peer.to_string();
            self.n.clients += 1;
            ev.new = true;
        }
        ev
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
