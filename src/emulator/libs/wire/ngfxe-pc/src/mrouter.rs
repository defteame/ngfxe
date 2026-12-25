// SPDX-License-Identifier: MPL-2.0

//! The PC's end of mRouter, the way a Symbian phone of 2003 reaches a PC over a serial line (Series 60 1.x and 2.x,
//! UIQ): the line carries PPP ([`crate::ppp`]), the PC is the only other host on it, and each service is a TCP port.
//!
//! **What the phone does**, read in the 6600's software (5.53.0) \[C:fw\]:
//!
//! 1. it starts PPP as the calling side and asks the name server it is given for `wsockhost.mrouter`;
//! 2. it connects to that address at port 3004 and sends four octets, `20 00 02 00`;
//! 3. it waits for four octets, whatever they are, and sends its [`Details`]: items of a tag, a length in octets (both
//!    32 bits, least significant octet first) and a text in UTF-16, an empty item of tag 0 last;
//! 4. it keeps that connection for as long as the PC is there, and its services listen at the ports its details name
//!    (`ECTCPADAPTER:3000`, `CONTPRO:3002`, `BACKUPPRO:3003`).
//!
//! [`Router`] is the PC's host on the line, a state machine; [`Session`] runs it over a [`Line`].

mod router;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use serde::Serialize;

pub use router::{Router, Socket};

use crate::error::Error;
use crate::io::Line;
use crate::trace::Log;

/// The port the phone logs in at.
pub const LOGIN_PORT: u16 = 3004;
/// The name the phone looks the PC up by.
pub const HOST: &str = "wsockhost.mrouter";

/// What a phone says of itself as it logs in.
///
/// Two items of the login tell one handset from another (the machine's identity, tag 1, and its Bluetooth address, tag
/// 2). Nothing here needs them, so they are left out as they are read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Details {
    /// The phone's name (tag 0x11): its Bluetooth name, or `No name`.
    pub name: String,
    /// Its maker (3).
    pub maker: String,
    /// Its model (4): the 6600 gives the number of its machine, 270513117 \[C:run\], which every 6600 has.
    pub model: String,
    /// The line, as the phone names it (0x10): `Infrared`, `Bluetooth`, `Cable`.
    pub line: String,
    /// Its system (0x21): `SymbianOS`.
    pub system: String,
    /// The services it starts for the PC, and their ports (0x22 each).
    pub services: Vec<Service>,
}

/// A service of the phone's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Service {
    /// Its name.
    pub name: String,
    /// Its TCP port on the phone.
    pub port: u16,
}

/// How a session is set up.
#[derive(Default)]
pub struct Options {
    /// The protocol log; `None` is quiet.
    pub log: Option<Log>,
    /// Tells this end's PPP packets from its own come back.
    pub seed: u32,
}

impl fmt::Debug for Options {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Options")
            .field("log", &self.log.is_some())
            .field("seed", &self.seed)
            .finish()
    }
}

/// A phone that has logged in, on its line.
pub struct Session<L> {
    line: L,
    router: Router,
    log: Option<Log>,
}

impl<L> fmt::Debug for Session<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("router", &self.router)
            .finish_non_exhaustive()
    }
}

impl<L: Line> Session<L> {
    /// Waits on `line` for the phone to start PPP and log in.
    ///
    /// # Errors
    /// [`Error::Timeout`] when it has not in `timeout`: the message says how far it came. The line's.
    pub async fn login(line: L, options: Options, timeout: Duration) -> Result<Session<L>, Error> {
        let now = line.io().now();
        let mut s = Session {
            line,
            router: Router::new(options.seed, now),
            log: options.log,
        };
        let deadline = now + timeout;
        while s.router.details().is_none() {
            if s.line.io().now() >= deadline {
                return Err(Error::Timeout(String::from(s.router.stage())));
            }
            s.step(deadline).await?;
        }
        Ok(s)
    }

    /// What the phone said of itself.
    #[must_use]
    pub fn details(&self) -> Option<&Details> {
        self.router.details()
    }

    /// Keeps the phone's line for `time`; ends early when the phone logs out or lets go of the line.
    ///
    /// # Errors
    /// The line's, but not its end.
    pub async fn hold(&mut self, time: Duration) -> Result<(), Error> {
        let until = self.line.io().now() + time;
        while self.router.details().is_some() && self.line.io().now() < until {
            match self.step(until).await {
                Ok(_) => {}
                Err(Error::Closed) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Logs the phone out and ends PPP; the line is left to its owner.
    ///
    /// # Errors
    /// The line's.
    pub async fn close(mut self) -> Result<L, Error> {
        self.router.close();
        let until = self.line.io().now() + Duration::from_millis(500);
        while self.line.io().now() < until {
            match self.step(until).await {
                Ok(_) => {}
                Err(Error::Closed) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(self.line)
    }

    /// One turn: what is ready goes out, and what comes in by `until` is taken. Whether something came.
    async fn step(&mut self, until: Duration) -> Result<bool, Error> {
        self.router.input(self.line.io().now(), &[]);
        let out = self.router.output();
        self.tell();
        if !out.is_empty() {
            self.line.send(&out)?;
        }
        let due = self.router.next_due().map_or(until, |t| t.min(until));
        let got = self.line.receive(due).await?;
        self.router.input(self.line.io().now(), &got);
        self.tell();
        Ok(!got.is_empty())
    }

    /// The router's lines, to the log and the port's notes.
    fn tell(&mut self) {
        let t = self.line.io().now().as_secs_f64();
        for line in self.router.notes() {
            if let Some(l) = self.log.as_mut() {
                l(&format!("{t:8.3} .. {line}"));
            }
            self.line.io().note(&line);
        }
    }
}

/// `work` in a session of its own with the phone that calls on `line`: it logs in within `timeout`, and is logged out
/// after the work.
///
/// # Errors
/// As [`Session::login`]'s, the work's and the line's.
pub async fn visit<L: Line, T>(
    line: L,
    options: Options,
    timeout: Duration,
    work: impl AsyncFnOnce(&mut Session<L>) -> Result<T, Error>,
) -> Result<T, Error> {
    // on the heap: a job's future has room for one like this in each of its arms
    let session = async move {
        let mut s = Session::login(line, options, timeout).await?;
        let done = work(&mut s).await?;
        s.close().await?;
        Ok(done)
    };
    Box::pin(session).await
}

/// UTF-16, least significant octet first, as text.
fn text(b: &[u8]) -> String {
    let units = b.chunks_exact(2).map(|u| u16::from_le_bytes([u[0], u[1]]));
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}
