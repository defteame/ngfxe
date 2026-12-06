// SPDX-License-Identifier: MPL-2.0

//! The wire a peer talks over, and the wall clock it keeps its timeouts by.
//!
//! A peer is a host: its timeouts are wall-clock timeouts, like gnokii's, Gammu's and a PC's IrDA stack's, while the
//! emulator at the other end keeps its guest time no more than 4 ms ahead of the wall clock while a client is
//! connected. So a [`Wire`] carries its clock: [`TcpWire`] is a socket and [`std::time::Instant`]; a test's wire can
//! be a scripted phone on a clock it moves itself.
//!
//! The address is `[HOST:]PORT`, the host `127.0.0.1` when left out, as `--fbus-tcp` and `--ir-tcp` print it on their
//! `listening on` lines.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// What a wait for bytes found.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Recv {
    /// This many bytes arrived (at least one).
    Data(usize),
    /// Nothing arrived in the time given.
    Quiet,
    /// The far end closed the connection.
    Closed,
}

/// A byte pipe to the phone's cable or air, and the clock the peer's timeouts run on.
pub trait Wire {
    /// Sends all of `bytes`.
    ///
    /// # Errors
    ///
    /// The host's, when the connection is broken.
    fn send(&mut self, bytes: &[u8]) -> io::Result<()>;

    /// Waits up to `timeout` (at least a millisecond) for bytes, and puts what arrived into `buf`.
    ///
    /// # Errors
    ///
    /// The host's, when the connection is broken (a close is [`Recv::Closed`], not an error).
    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<Recv>;

    /// The wall clock: monotonic, from an origin of the wire's choosing.
    fn now(&self) -> Duration;
}

/// How long one connection attempt may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The pause between attempts while the emulator is not listening yet.
pub const CONNECT_RETRY: Duration = Duration::from_millis(250);

// the engines' reader of a peer's timeout in seconds (`--boot-timeout`, `--timeout`): a negative one is none
pub use ngfxe_pc::io::secs;

/// `[HOST:]PORT` split at its last `:`, the host `127.0.0.1` when empty; `None` when the port is not a number.
#[must_use]
pub fn split_addr(addr: &str) -> Option<(String, u16)> {
    let (host, port) = addr.rsplit_once(':').unwrap_or(("", addr));
    let port = port.trim().parse::<u16>().ok()?;
    let host = host.trim().trim_start_matches('[').trim_end_matches(']');
    Some((
        if host.is_empty() {
            String::from("127.0.0.1")
        } else {
            String::from(host)
        },
        port,
    ))
}

/// A TCP connection to `--fbus-tcp` or `--ir-tcp`, with `TCP_NODELAY` set (each frame leaves when it is written).
#[derive(Debug)]
pub struct TcpWire {
    sock: TcpStream,
    t0: Instant,
}

impl TcpWire {
    /// Connects to `addr` (`[HOST:]PORT`), trying again every [`CONNECT_RETRY`] for `patience` while nothing listens
    /// (the emulator may still be starting).
    ///
    /// # Errors
    ///
    /// [`ErrorKind::InvalidInput`] for an address that does not parse; the last attempt's error once `patience` is
    /// spent.
    pub fn connect(addr: &str, patience: Duration) -> io::Result<TcpWire> {
        let t0 = Instant::now();
        let Some((host, port)) = split_addr(addr) else {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                format!("{addr}: want [HOST:]PORT"),
            ));
        };
        let sock = loop {
            match connect_once(&host, port) {
                Ok(s) => break s,
                Err(e) => {
                    if t0.elapsed() > patience {
                        return Err(e);
                    }
                    std::thread::sleep(CONNECT_RETRY);
                }
            }
        };
        sock.set_nodelay(true)?;
        sock.set_write_timeout(Some(CONNECT_TIMEOUT))?;
        Ok(TcpWire { sock, t0 })
    }
}

/// One attempt at every address `host` resolves to.
fn connect_once(host: &str, port: u16) -> io::Result<TcpStream> {
    let mut last = io::Error::new(ErrorKind::NotFound, format!("{host}: no address"));
    for a in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&a, CONNECT_TIMEOUT) {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

impl Wire for TcpWire {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.sock.write_all(bytes)
    }

    fn recv(&mut self, buf: &mut [u8], timeout: Duration) -> io::Result<Recv> {
        self.sock
            .set_read_timeout(Some(timeout.max(Duration::from_millis(1))))?;
        match self.sock.read(buf) {
            Ok(0) => Ok(Recv::Closed),
            Ok(n) => Ok(Recv::Data(n)),
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) =>
            {
                Ok(Recv::Quiet)
            }
            Err(e) => Err(e),
        }
    }

    fn now(&self) -> Duration {
        self.t0.elapsed()
    }
}

#[cfg(test)]
mod tests {
    use super::split_addr;

    #[test]
    fn addresses_split_at_the_last_colon() {
        assert_eq!(split_addr("12345"), Some((String::from("127.0.0.1"), 12345)));
        assert_eq!(split_addr(":12345"), Some((String::from("127.0.0.1"), 12345)));
        assert_eq!(split_addr("127.0.0.1:60123"), Some((String::from("127.0.0.1"), 60123)));
        assert_eq!(split_addr("localhost:7"), Some((String::from("localhost"), 7)));
        assert_eq!(split_addr("[::1]:7"), Some((String::from("::1"), 7)));
        assert_eq!(split_addr("host:port"), None);
        assert_eq!(split_addr(""), None);
    }
}
