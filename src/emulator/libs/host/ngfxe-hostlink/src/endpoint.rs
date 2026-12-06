// SPDX-License-Identifier: MPL-2.0

//! The far end of a cable: a byte-stream endpoint a host tool connects to. It knows nothing about phones, FBUS or
//! IrDA.
//!
//! One client at a time, as a cable has one far end: while one is connected, a second is accepted, closed at once and
//! counted. Everything is non-blocking and polled from the frontend's thread: no threads, no callbacks, no locks.
//! Bytes the client cannot take yet are held (up to [`OUT_CAP`]) and sent at the next poll; past that they are
//! dropped and counted, so a cable never stalls the phone. Bytes the client sent are read ahead up to [`IN_CAP`]; the
//! rest wait in the host's socket (TCP flow control).
//!
//! Natively the endpoint is a TCP port (`tcp::TcpEndpoint`); on the web, a WebSocket to `ngfxe bridge`.

/// Bytes held for a client that is not keeping up.
pub const OUT_CAP: usize = 65_536;
/// Bytes read ahead of the reader.
pub const IN_CAP: usize = 8_192;

/// What a poll saw. Both are set when a tool closed its connection and the next one opened since the last poll.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Polled {
    /// The client left (an orderly close or a broken connection).
    pub gone: bool,
    /// A client came.
    pub new: bool,
}

/// An endpoint's counts.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Counts {
    /// Bytes received from clients.
    pub bytes_in: u64,
    /// Bytes sent to clients.
    pub bytes_out: u64,
    /// Bytes dropped: no client, the hold full, or the client gone with bytes held.
    pub dropped: u64,
    /// Clients accepted.
    pub clients: u64,
    /// Clients refused while one was connected.
    pub refused: u64,
}

/// A host link's far end, polled by the frontend.
pub trait Endpoint {
    /// Notices a client that has gone (seen here, not only at the next read) and accepts a waiting one if none is
    /// connected. Never blocks. Bytes a client sent before it closed stay readable.
    fn poll(&mut self) -> Polled;

    /// The first half of [`Endpoint::poll`]: sends what is held, reads what the client sent, and drops a client that
    /// has gone. True when it did, or when a read or a write dropped the client since the last check or poll. A
    /// frontend that writes a slice's bytes before its poll calls this first ([`crate::Links::check`]).
    fn check(&mut self) -> bool;

    /// Whether a client is connected.
    fn connected(&self) -> bool;

    /// Bytes from the client, up to `buf.len()`; 0 when none are waiting.
    fn read(&mut self, buf: &mut [u8]) -> usize;

    /// Bytes to the client, sent now or held for the next poll. Returns how many were taken: all, unless the hold is
    /// full (the rest are counted as dropped). Without a client every byte is dropped, as on an open cable.
    fn write(&mut self, bytes: &[u8]) -> usize;

    /// The address actually bound: `127.0.0.1:5555`.
    fn addr(&self) -> &str;

    /// The connected client: `127.0.0.1:61234`, or empty.
    fn peer(&self) -> &str;

    /// The counts.
    fn counts(&self) -> Counts;

    /// The session's guest time, given before each poll. A far end in process (the virtual PC) runs on it; a socket
    /// ignores it.
    fn tick(&mut self, guest: core::time::Duration) {
        let _ = guest;
    }

    /// Whether guest time must follow the wall while a client is connected: yes for a tool on a socket, no for the
    /// virtual PC, which runs on guest time.
    fn paced(&self) -> bool {
        true
    }

    /// The cable plugged back in after a restore: a far end in process drops what it was doing with the phone before
    /// the restore.
    fn replug(&mut self) {}

    /// How the end-of-run report names it: `tcp ADDR`.
    fn describe(&self) -> String {
        format!("tcp {}", self.addr())
    }
}
