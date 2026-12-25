// SPDX-License-Identifier: MPL-2.0

//! A PC at the far end of the phone's FBUS cable, on a socket.
//!
//! `--fbus-tcp` puts the phone's FBUS UART on a TCP port, untouched. This is the PC: `ngfxe-pc`'s FBUS v2 framing as
//! a DKU-5 carries it ([`frame`]), its session with the tools' sequence numbers and ACKs (`ngfxe_pc::fbus::link`),
//! and the requests gnokii 0.6.31 (`nk6510.c`) and Gammu 1.42 (`n6510.c`, `dct4func.c`) make, byte for byte
//! ([`seq`]), on a [`Wire`] and its clock ([`Link`]). Nothing here knows an answer: the phone's answers are decoded
//! ([`decode`]), and a request the phone leaves unanswered is [`Error::NoAnswer`].
//!
//! Each run is a new session, as with the tools. gnokii sets bit 0x20 in its first frame's sequence byte ("initialise
//! the sequence counter in the phone"); Gammu does not. RH-20 06.34 ACKs a frame whose sequence it did not expect with
//! bit 7 set and does not act on it (04.08 and the RM-37 builds do not), so on 06.34 a Gammu session straight after
//! another session can go unanswered. [`Link::finish`] ends a session so that it is answered.

pub mod seq;

use std::fmt;
use std::io;
use std::ops::{Deref, DerefMut};
use std::time::Duration;

pub use ngfxe_pc::fbus::link::{PUMP_SLICE, REQUEST_TIMEOUT};
pub use ngfxe_pc::fbus::{Ack, Dialect, Frame, Memory, Message, Trace, decode, frame};
use ngfxe_pc::io::{Io, Waiting};

use crate::drive::drive;
use crate::wire::{TcpWire, Wire};

/// How long [`Link::connect`] keeps trying while the emulator is not listening yet.
pub const CONNECT_PATIENCE: Duration = Duration::from_secs(30);

/// Why a sequence stopped.
#[derive(Debug)]
pub enum Error {
    /// The phone did not answer, or answered something else.
    NoAnswer(String),
    /// An answer too short for what its decoder reads there.
    Malformed(String),
    /// The connection broke.
    Io(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoAnswer(s) | Error::Malformed(s) => f.write_str(s),
            Error::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<ngfxe_pc::fbus::Error> for Error {
    fn from(e: ngfxe_pc::fbus::Error) -> Self {
        match e {
            ngfxe_pc::fbus::Error::NoAnswer(s) | ngfxe_pc::fbus::Error::NotServed(s) => Error::NoAnswer(s),
            ngfxe_pc::fbus::Error::Malformed(s) => Error::Malformed(s),
        }
    }
}

/// One session on the cable: [`ngfxe_pc::fbus::Link`] over a wire and its clock. It derefs to the inner link's fields
/// (the sequence counter, the messages, ACKs and frames received).
pub struct Link<W: Wire> {
    wire: W,
    io: Io,
    inner: ngfxe_pc::fbus::Link,
    rx: Box<[u8]>,
}

impl<W: Wire> fmt::Debug for Link<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.fmt(f)
    }
}

impl<W: Wire> Deref for Link<W> {
    type Target = ngfxe_pc::fbus::Link;

    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl<W: Wire> DerefMut for Link<W> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

impl Link<TcpWire> {
    /// A session on `--fbus-tcp`'s address `addr` (`[HOST:]PORT`), retrying for up to [`CONNECT_PATIENCE`] while
    /// nothing listens.
    ///
    /// # Errors
    ///
    /// The host's, when no connection could be made.
    pub fn connect(addr: &str, dialect: Dialect) -> io::Result<Link<TcpWire>> {
        Ok(Link::new(TcpWire::connect(addr, CONNECT_PATIENCE)?, dialect))
    }
}

impl<W: Wire> Link<W> {
    /// A session of `dialect` over `wire`.
    pub fn new(wire: W, dialect: Dialect) -> Link<W> {
        let io = Io::new(wire.now());
        Link {
            inner: ngfxe_pc::fbus::Link::new(io.clone(), dialect),
            io,
            wire,
            rx: vec![0u8; 65536].into_boxed_slice(),
        }
    }

    /// Traces every frame both ways to `trace`.
    #[must_use]
    pub fn with_trace(mut self, trace: Trace) -> Link<W> {
        self.inner = self.inner.with_trace(trace);
        self
    }

    /// The wire's clock.
    pub fn now(&self) -> Duration {
        self.wire.now()
    }

    /// The wire, given back.
    pub fn into_wire(self) -> W {
        self.wire
    }

    /// Runs one of the engine's operations on the wire to its end.
    ///
    /// # Errors
    ///
    /// The operation's; the host's, when the connection is broken.
    pub fn run<'a, T>(
        &'a mut self,
        op: impl FnOnce(&'a mut ngfxe_pc::fbus::Link) -> Waiting<'a, Result<T, ngfxe_pc::fbus::Error>>,
    ) -> Result<T, Error> {
        let Link { wire, io, inner, rx } = self;
        Ok(drive(wire, io, rx, op(inner))??)
    }

    /// Ends the session: the phone expects the next tool to start at sequence number 0
    /// ([`ngfxe_pc::fbus::link::closing_frame`]).
    ///
    /// # Errors
    ///
    /// The host's, when the connection is broken.
    pub fn finish(&mut self) -> Result<(), Error> {
        self.run(|l| {
            Box::pin(async move {
                l.finish();
                Ok(())
            })
        })
    }

    /// Reads what has arrived, waiting up to `timeout`; false when the phone's end closed.
    ///
    /// # Errors
    ///
    /// The host's, when the connection is broken.
    pub fn pump(&mut self, timeout: Duration) -> Result<bool, Error> {
        self.run(|l| Box::pin(async move { Ok(l.pump(timeout).await) }))
    }

    /// Sends, and waits (10 s) for the phone's message of type `reply` (default `typ`) whose message id is one of
    /// `msgids` (default any).
    ///
    /// # Errors
    ///
    /// [`Error::NoAnswer`] when none came; the host's, when the connection is broken.
    pub fn request(
        &mut self,
        typ: u8,
        payload: &[u8],
        reply: Option<u8>,
        msgids: Option<&[u8]>,
    ) -> Result<Message, Error> {
        self.request_within(typ, payload, reply, msgids, REQUEST_TIMEOUT)
    }

    /// [`Link::request`] with its patience given.
    ///
    /// # Errors
    ///
    /// As [`Link::request`].
    pub fn request_within(
        &mut self,
        typ: u8,
        payload: &[u8],
        reply: Option<u8>,
        msgids: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Message, Error> {
        self.run(|l| l.request_within(typ, payload, reply, msgids, timeout))
    }
}
