// SPDX-License-Identifier: MPL-2.0

//! An `ngfxe-pc` operation on a [`Wire`]: the engine polled, its bytes sent, the wire read until its next deadline,
//! the wire's clock as its clock.
//!
//! The loop reads exactly as the blocking peers do: an engine waiting for an answer sets the deadline of its current
//! read slice (200 ms on the cable, 50 ms in the air), so each `recv` here waits as long as the blocking peer's did
//! and returns as soon as bytes arrive, stamped with the wire's clock. Bytes the engine wrote during a poll go out
//! before the next read, in order.

use core::future::Future;
use core::pin::pin;
use core::task::Poll;
use std::io;
use std::time::Duration;

use ngfxe_pc::io::{Io, poll_once};

use crate::wire::{Recv, Wire};

/// How long a read waits when the engine names no deadline (it waits for bytes alone).
const IDLE_SLICE: Duration = Duration::from_millis(200);

/// Runs `fut`, an operation of an engine on `io`, over `wire` to its end; `rx` is the read buffer (its size is the
/// most one read takes).
///
/// # Errors
///
/// The host's, when the connection is broken (a close is the engine's to see, not an error).
pub fn drive<W: Wire + ?Sized, T>(wire: &mut W, io: &Io, rx: &mut [u8], fut: impl Future<Output = T>) -> io::Result<T> {
    let mut fut = pin!(fut);
    io.tick(wire.now());
    loop {
        let r = poll_once(io, fut.as_mut());
        let out = io.output();
        if !out.is_empty() {
            wire.send(&out)?;
        }
        if let Poll::Ready(v) = r {
            return Ok(v);
        }
        let now = wire.now();
        let timeout = io.deadline().map_or(IDLE_SLICE, |d| d.saturating_sub(now));
        match wire.recv(rx, timeout)? {
            Recv::Data(n) => io.input(wire.now(), &rx[..n]),
            Recv::Quiet => io.tick(wire.now()),
            Recv::Closed => io.close(wire.now()),
        }
    }
}
