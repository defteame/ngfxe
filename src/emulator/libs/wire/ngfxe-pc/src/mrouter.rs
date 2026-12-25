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

pub mod calendar;
pub mod contacts;
pub mod files;
mod router;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use ngfxe_bytes::endian::le_u32;
use ngfxe_tcpip::tcp::State;
use serde::Serialize;

pub use router::{Router, Socket};

use crate::error::Error;
use crate::io::{Io, Line};
use crate::trace::Log;

/// The port the phone logs in at.
pub const LOGIN_PORT: u16 = 3004;
/// The port of the phone's services that the PC starts by name, as its details name it, and where they do not.
const LIBRARIES: (&str, u16) = ("ECTCPADAPTER", 3000);
/// The version a PC says it is to such a service. The file service takes 6 to 31 and refuses any other as not
/// supported, the agenda service does not look \[C:fw\].
const VERSION: u8 = 6;
/// The name the phone looks the PC up by.
pub const HOST: &str = "wsockhost.mrouter";

/// How long the phone may say nothing while it is asked something \[S\].
const ANSWER: Duration = Duration::from_secs(30);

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
    /// How long the phone may say nothing while it is asked something.
    patience: Duration,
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
            patience: ANSWER,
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

    /// The port of the phone's line.
    fn io(&self) -> &Io {
        self.line.io()
    }

    /// Runs the line until `done` has something, for as long as the phone says something in time.
    async fn wait<T>(&mut self, mut done: impl FnMut(&mut Router) -> Option<T>) -> Result<T, Error> {
        let mut last = self.io().now();
        loop {
            if let Some(t) = done(&mut self.router) {
                return Ok(t);
            }
            if self.router.details().is_none() {
                return Err(Error::Closed); // it logged out, or its link went down
            }
            let until = last + self.patience;
            if self.io().now() >= until {
                return Err(Error::Timeout(String::from("the phone stopped answering")));
            }
            if self.step(until).await? {
                last = self.io().now();
            }
        }
    }

    /// The port of the phone's service `name`; `usual` where its details do not say it.
    fn port(&self, (name, usual): (&str, u16)) -> u16 {
        self.details()
            .and_then(|d| d.services.iter().find(|v| v.name.eq_ignore_ascii_case(name)))
            .map_or(usual, |v| v.port)
    }

    /// Connects to `port` of the phone.
    async fn connect(&mut self, port: u16) -> Result<Socket, Error> {
        let s = self.router.connect(port);
        let open = match s {
            Some(s) => {
                self.wait(|r| match r.socket(s) {
                    None => Some(false),
                    Some(c) => (c.state == State::Established).then_some(true),
                })
                .await?
            }
            None => false,
        };
        s.filter(|_| open)
            .ok_or_else(|| Error::Protocol(format!("the phone takes no connection at its port {port}")))
    }

    /// Starts the service in the library `name`, the phone's `what`.
    ///
    /// Behind port 3000 \[C:fw: the 6600's 5.53.0\] the PC names a service in forty octets: a zero, the name in
    /// thirty-two, and a version. The phone loads the library of that name from its `System\Libs` and answers with an
    /// error number, 0 for none. From there each message is its length in four octets and its body.
    async fn library(&mut self, name: &str, what: &str) -> Result<Socket, Error> {
        let socket = self.connect(self.port(LIBRARIES)).await?;
        let mut hello = alloc::vec![0u8; 40];
        hello[4..4 + name.len()].copy_from_slice(name.as_bytes());
        hello[36] = VERSION;
        self.write(socket, &hello)?;
        let answer = self.read(socket, 4).await?;
        match le_u32(&answer, 0).map(u32::cast_signed) {
            Some(0) => Ok(socket),
            e => Err(Error::Protocol(format!(
                "the phone did not start its {what} service: its error number is {}",
                e.unwrap_or(0)
            ))),
        }
    }

    /// Sends `bytes` on `s` as soon as the line has room.
    fn write(&mut self, s: Socket, bytes: &[u8]) -> Result<(), Error> {
        let c = self.router.socket(s).ok_or_else(ended)?;
        c.send.extend_from_slice(bytes);
        Ok(())
    }

    /// The next `n` bytes on `s`.
    async fn read(&mut self, s: Socket, n: usize) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        let whole = self
            .wait(|r| {
                let Some(c) = r.socket(s) else {
                    return Some(false);
                };
                let take = (n - out.len()).min(c.recv.len());
                out.extend(c.recv.drain(..take));
                if out.len() == n {
                    Some(true)
                } else {
                    c.peer_fin.then_some(false)
                }
            })
            .await?;
        if whole { Ok(out) } else { Err(ended()) }
    }

    /// Closes `s`.
    fn end(&mut self, s: Socket) {
        if let Some(c) = self.router.socket(s) {
            c.close();
        }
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

/// The phone ended a connection to one of its services; the line itself may go on.
fn ended() -> Error {
    Error::Protocol(String::from("the phone ended the connection to its service"))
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
